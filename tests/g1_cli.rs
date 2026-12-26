use std::{io::Write,process::{Command,Stdio,Output},path::Path,time::Instant};
use opendive::{engine::{Action,Plan,Cancel,Desktop,Engine},workspace::Workspace};
use anyhow::Result;
use serde_json::Value;
fn cli(root:&Path,args:&[&str],input:&str)->Output{
    cli_with_supervision(root,args,input,true)
}
fn cli_with_supervision(root:&Path,args:&[&str],input:&str,supervised:bool)->Output{
    let mut child=Command::new(env!("CARGO_BIN_EXE_opendive"))
        .arg(root).args(args).env_remove("OPENDIVE_OPERATOR_PROTOCOL")
        .env("OPENDIVE_SUPERVISED_STDIN",if supervised{"1"}else{"0"}).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped())
        .spawn().unwrap();
    let mut stdin=child.stdin.take().unwrap();
    let early_close=if input.is_empty(){false}else{match stdin.write_all(input.as_bytes()){
        Ok(())=>false,
        Err(e) if e.kind()==std::io::ErrorKind::BrokenPipe=>true,
        Err(e)=>panic!("approval pipe write: {e}"),
    }};
    drop(stdin);
    let output=child.wait_with_output().unwrap();
    // A rejected plan can close its input before the test supplies approval.
    // Do not treat a closed pipe as successful execution or hide other errors.
    assert!(!early_close||!output.status.success(),"unexpected successful early input closure");
    output
}
#[test]
fn redirected_plain_approval_requires_explicit_supervision(){
    let d=tempfile::tempdir().unwrap();
    let args=["--execute","--trusted-workspace","--intent","mkdir reviewed"];
    let denied=cli_with_supervision(d.path(),&args,"y\n",false);
    assert!(!denied.status.success());
    assert!(String::from_utf8_lossy(&denied.stderr).contains("interactive approval required"));
    assert!(!d.path().join("reviewed").exists());
    assert!(cli(d.path(),&args,"y\n").status.success());
    assert!(d.path().join("reviewed").is_dir());
}

#[test]
fn session_groups_reviewed_workspace_steps_only(){
    let d=tempfile::tempdir().unwrap();
    let plan=d.path().join("plan.json");
    std::fs::write(&plan,r#"{"version":1,"steps":[{"type":"create","path":"a.txt","text":"one"},{"type":"create","path":"b.txt","text":"two"},{"type":"read","path":"a.txt"},{"type":"exists","path":"b.txt"}]}"#).unwrap();
    let args=["--execute","--trusted-workspace","--plan",plan.to_str().unwrap(),"--session-read","--session-create"];
    let denied=cli(d.path(),&args,"y\nn\n");
    assert!(!denied.status.success());
    assert!(!d.path().join("a.txt").exists());
    let out=cli(d.path(),&args,"y\ny\n");
    let log=String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(),"{log}");
    assert_eq!(log.matches("[y/N]").count(),2);
    assert!(log.contains("one") && log.contains("two"));
    assert_eq!(std::fs::read_to_string(d.path().join("b.txt")).unwrap(),"two");
    assert!(!cli(d.path(),&args,"").status.success());
}

#[test]
fn session_grants_do_not_cover_large_payloads_or_implicit_intent(){
    let d=tempfile::tempdir().unwrap();
    let plan=d.path().join("plan.json");
    let payload=serde_json::json!({"version":1,"steps":[{"type":"create","path":"big","text":"z".repeat(201)}]});
    std::fs::write(&plan,payload.to_string()).unwrap();
    let out=cli(d.path(),&["--execute","--trusted-workspace","--plan",plan.to_str().unwrap(),"--session-create"],"y\nn\n");
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("Review full create payload"));
    assert!(!d.path().join("big").exists());
    assert!(!cli(d.path(),&["--execute","--trusted-workspace","--session-create","--intent","mkdir out"],"y\n").status.success());
    assert!(!d.path().join("out").exists());
}

#[test]
fn execution_requires_explicit_mode(){
    let d=tempfile::tempdir().unwrap();
    let o=cli(d.path(),&["--execute","--intent","mkdir out"],"");
    assert!(!o.status.success());
    assert!(String::from_utf8_lossy(&o.stderr).contains("execution requires"));
    assert!(!d.path().join("out").exists());
}
#[test]
fn dry_run_does_not_create_cache(){
    let d=tempfile::tempdir().unwrap();
    let cache=d.path().join("cache");
    let o=cli(d.path(),&["--cache",cache.to_str().unwrap(),"--intent","unknown intent"],"");
    assert!(!o.status.success());assert!(!cache.exists());
}
#[test]
fn dry_run_never_executes_write(){
    let d=tempfile::tempdir().unwrap();
    let o=cli(d.path(),&["--intent","mkdir out"],"");
    assert!(o.status.success());assert!(!d.path().join("out").exists());
}
#[test]
fn isolated_rejects_cloud_before_planning(){
    let d=tempfile::tempdir().unwrap();
    let o=cli(d.path(),&["--isolated","--cloud","--execute","--intent","unknown intent"],"");
    assert!(!o.status.success());
    assert!(String::from_utf8_lossy(&o.stderr).contains("isolated mode forbids"));
}
#[test]
fn cloud_opt_in_still_requires_exact_consent(){
    let d=tempfile::tempdir().unwrap();
    let o=cli(d.path(),&["--cloud","--intent","unknown intent"],"n\n");
    assert!(!o.status.success());
    // A build without the model part has nothing it could send, and says so before it asks.
    let refusal=if cfg!(feature="model"){"network consent denied"}else{"model feature not enabled"};
    assert!(String::from_utf8_lossy(&o.stderr).contains(refusal));
}
#[test]
fn cli_read_denied_no_payload(){
    let d=tempfile::tempdir().unwrap();std::fs::write(d.path().join("secret"),"unique-private-value").unwrap();
    let o=cli(d.path(),&["--execute","--trusted-workspace","--intent","read secret"],"n\n");
    assert!(!o.status.success());
    assert!(!String::from_utf8_lossy(&o.stdout).contains("unique-private-value"));
}
#[test]
fn cli_write_approved_and_verified(){
    let d=tempfile::tempdir().unwrap();
    let o=cli(d.path(),&["--execute","--trusted-workspace","--intent","mkdir out"],"y\n");
    assert!(o.status.success(),"{}",String::from_utf8_lossy(&o.stderr));
    assert!(d.path().join("out").is_dir());
    let line=String::from_utf8_lossy(&o.stdout).lines().last().unwrap().to_owned();
    let event:Value=serde_json::from_str(&line).unwrap();
    assert_eq!(event["ok"],true);
}
#[cfg(target_os="linux")]
#[test]
fn isolated_cli_can_create_verified_directory(){
    let d=tempfile::tempdir().unwrap();
    let o=cli(d.path(),&["--execute","--isolated","--intent","mkdir out"],"y\n");
    assert!(o.status.success(),"{}",String::from_utf8_lossy(&o.stderr));
    assert!(d.path().join("out").is_dir());
}
struct NoDesktop;
impl Desktop for NoDesktop {fn execute(&mut self,_:&Action)->Result<Value>{panic!("unexpected desktop")}}
#[test]
fn boundary_cancellation_latency_sample(){
    let d=tempfile::tempdir().unwrap();
    let mut samples=Vec::new();
    for _ in 0..100 {
        let c=Cancel::default();let signal=c.clone();
        let mut engine=Engine{workspace:Workspace::open(d.path()).unwrap(),desktop:NoDesktop,allow_desktop:false,cancel:c};
        let p=Plan{version:1,steps:vec![Action::Mkdir{path:"out".into()}]};
        let mut start=None;
        assert!(engine.run(&p,|_|{start=Some(Instant::now());signal.stop();Ok(true)},|_|{}).is_err());
        samples.push(start.unwrap().elapsed().as_micros());
        assert!(!d.path().join("out").exists());
    }
    samples.sort_unstable();
    println!("G1 boundary-only cancellation: n={} p50_us={} p95_us={} max_us={}",samples.len(),samples[50],samples[94],samples[99]);
    // This is not an in-flight OS-call deadline or the full G1 latency metric.
    assert!(samples[94]<=250_000);
}

#[cfg(target_os="linux")]
#[test]
fn isolated_cli_reads_and_creates_verified_content() {
    let d=tempfile::tempdir().unwrap();
    std::fs::write(d.path().join("inside"),"original").unwrap();
    let o=cli(d.path(),&["--execute","--isolated","--intent","read inside"],"y\n");
    assert!(o.status.success(),"{}",String::from_utf8_lossy(&o.stderr));
    assert!(String::from_utf8_lossy(&o.stdout).contains("original"));
    let plan=tempfile::NamedTempFile::new().unwrap();
    std::fs::write(plan.path(),r#"{"version":1,"steps":[{"type":"create","path":"out","text":"verified"}]}"#).unwrap();
    let o=cli(d.path(),&["--execute","--isolated","--plan",plan.path().to_str().unwrap()],"y\n");
    assert!(o.status.success(),"{}",String::from_utf8_lossy(&o.stderr));
    assert_eq!(std::fs::read_to_string(d.path().join("out")).unwrap(),"verified");
}

#[test]
fn multi_step_approvals_do_not_reuse_input() {
    let d=tempfile::tempdir().unwrap();let plan=tempfile::NamedTempFile::new().unwrap();
    std::fs::write(plan.path(),r#"{"version":1,"steps":[{"type":"mkdir","path":"first"},{"type":"mkdir","path":"second"}]}"#).unwrap();
    let o=cli(d.path(),&["--execute","--trusted-workspace","--plan",plan.path().to_str().unwrap()],"y\nn\n");
    assert!(!o.status.success());assert!(d.path().join("first").is_dir());assert!(!d.path().join("second").exists());
}
#[cfg(target_os="linux")]
#[test]
fn sigint_during_blocked_approval_stops_process() {
    use std::{io::{BufRead,BufReader},sync::mpsc,time::Duration};
    let d=tempfile::tempdir().unwrap();let mut samples=Vec::new();
    for _ in 0..20 {
        let mut child=Command::new(env!("CARGO_BIN_EXE_opendive")).arg(d.path())
            .args(["--execute","--isolated","--intent","mkdir out"])
            .env("OPENDIVE_SUPERVISED_STDIN","1")
            .stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::piped()).spawn().unwrap();
        let stderr=child.stderr.take().unwrap();let (tx,rx)=mpsc::channel();
        std::thread::spawn(move||{
            let mut r=BufReader::new(stderr);let mut line=String::new();
            while r.read_line(&mut line).unwrap_or(0)>0 {
                if line.contains("Approve exact action?"){let _=tx.send(());break;}
                line.clear();
            }
            // Drain stderr so child cannot receive a broken pipe when reporting cancellation.
            let mut rest=String::new();while r.read_line(&mut rest).unwrap_or(0)>0 {rest.clear();}
        });
        if rx.recv_timeout(Duration::from_secs(5)).is_err(){let _=child.kill();let _=child.wait();panic!("approval prompt absent");}
        let t=Instant::now();
        assert_eq!(unsafe{libc::kill(child.id() as libc::pid_t,libc::SIGINT)},0);
        loop {
            if let Some(status)=child.try_wait().unwrap(){assert!(!status.success());break;}
            if t.elapsed()>Duration::from_secs(2){let _=child.kill();let _=child.wait();panic!("cancellation deadline exceeded");}
            std::thread::sleep(Duration::from_millis(2));
        }
        samples.push(t.elapsed().as_micros());assert!(!d.path().join("out").exists());
    }
    samples.sort_unstable();
    println!("G1 blocked approval SIGINT: n=20 p50_us={} p95_us={} max_us={}",samples[10],samples[18],samples[19]);
    assert!(samples[18]<=250_000);
}

#[test]
fn isolated_nested_write_rejected_before_dispatch(){
    let d=tempfile::tempdir().unwrap();std::fs::create_dir(d.path().join("nested")).unwrap();
    let plan=tempfile::NamedTempFile::new().unwrap();
    std::fs::write(plan.path(),r#"{"version":1,"steps":[{"type":"mkdir","path":"first"},{"type":"create","path":"nested/file","text":"bad"}]}"#).unwrap();
    let o=cli(d.path(),&["--execute","--isolated","--plan",plan.path().to_str().unwrap()],"");
    assert!(!o.status.success());assert!(String::from_utf8_lossy(&o.stderr).contains("nested mutations unavailable"));
    assert!(!d.path().join("first").exists());assert!(!d.path().join("nested/file").exists());
}
#[cfg(windows)]
#[test]
fn windows_isolated_mode_fails_closed(){
    let d=tempfile::tempdir().unwrap();
    let o=cli(d.path(),&["--execute","--isolated","--intent","mkdir out"],"y\n");
    assert!(!o.status.success());assert!(!d.path().join("out").exists());
    assert!(String::from_utf8_lossy(&o.stderr).contains("hostile-workspace isolation requires a provisioned AppContainer"));
}


#[test]
fn long_create_review_is_not_approval(){
    let d=tempfile::tempdir().unwrap();
    let p=tempfile::NamedTempFile::new().unwrap();
    let payload=format!("{}{}", "a".repeat(260),"\u{202e}\u{0085}\nfinal-marker");
    let plan=serde_json::json!({"version":1,"steps":[{"type":"create","path":"out","text":payload}]});
    std::fs::write(p.path(),serde_json::to_vec(&plan).unwrap()).unwrap();
    let args=["--execute","--trusted-workspace","--plan",p.path().to_str().unwrap()];
    let denied=cli(d.path(),&args,"n\n");
    assert!(!denied.status.success());
    assert!(!String::from_utf8_lossy(&denied.stderr).contains("final-marker"));
    assert!(!d.path().join("out").exists());
    for input in ["y\n","y\nn\n"]{
        let o=cli(d.path(),&args,input);
        let stderr=String::from_utf8_lossy(&o.stderr);
        assert!(!o.status.success());
        assert!(stderr.contains("final-marker")&&stderr.contains("Approve exact action?"),"{stderr}");
        assert!(!stderr.contains('\u{202e}')&&!stderr.contains('\u{0085}'));
        assert!(!d.path().join("out").exists());
    }
    let o=cli(d.path(),&args,"y\ny\n");
    assert!(o.status.success(),"{}",String::from_utf8_lossy(&o.stderr));
    assert_eq!(std::fs::read_to_string(d.path().join("out")).unwrap(),payload);
    let output=String::from_utf8_lossy(&o.stdout);
    assert_eq!(serde_json::from_str::<Value>(output.lines().next().unwrap()).unwrap()["plan"],plan);
}


#[test]
fn reviewed_plan_digest_binds_actions_before_any_execution(){
    let d=tempfile::tempdir().unwrap();
    let p=tempfile::NamedTempFile::new().unwrap();
    let dry=cli(d.path(),&["--intent","mkdir reviewed"],"");
    assert!(dry.status.success());
    let result:Value=serde_json::from_slice(&dry.stdout).unwrap();
    let digest=result["plan_sha256"].as_str().unwrap();
    assert_eq!(digest.len(),64);
    std::fs::write(p.path(),serde_json::to_vec_pretty(&result["plan"]).unwrap()).unwrap();
    let args=["--execute","--trusted-workspace","--plan",p.path().to_str().unwrap(),"--expect-plan-sha256",digest];
    let mut changed=result["plan"].clone();
    changed["steps"][0]["path"]=serde_json::json!("unreviewed");
    std::fs::write(p.path(),serde_json::to_vec(&changed).unwrap()).unwrap();
    let rejected=cli(d.path(),&args,"");
    assert!(!rejected.status.success());
    assert!(String::from_utf8_lossy(&rejected.stderr).contains("reviewed plan digest mismatch"));
    assert!(!d.path().join("unreviewed").exists()&&!d.path().join("reviewed").exists());
    std::fs::write(p.path(),serde_json::to_vec_pretty(&result["plan"]).unwrap()).unwrap();
    let denied=cli(d.path(),&args,"n\n");
    assert!(!denied.status.success()&&!d.path().join("reviewed").exists());
    let accepted=cli(d.path(),&args,"y\n");
    assert!(accepted.status.success(),"{}",String::from_utf8_lossy(&accepted.stderr));
    assert!(d.path().join("reviewed").is_dir());
}


#[cfg(target_os="linux")]
#[test]
fn isolated_mutations_refuse_shared_writable_roots_without_changing_permissions(){
    use std::os::unix::fs::PermissionsExt;
    let d=tempfile::tempdir().unwrap();
    let root=d.path().join("workspace");std::fs::create_dir(&root).unwrap();
    let plan=tempfile::NamedTempFile::new().unwrap();
    for mode in [0o770,0o707,0o777]{
        std::fs::set_permissions(&root,std::fs::Permissions::from_mode(mode)).unwrap();
        for action in [serde_json::json!({"type":"mkdir","path":"out"}),
                       serde_json::json!({"type":"create","path":"out","text":"approved"})]{
            std::fs::write(plan.path(),serde_json::to_vec(&serde_json::json!({"version":1,"steps":[action]})).unwrap()).unwrap();
            let o=cli(&root,&["--execute","--isolated","--plan",plan.path().to_str().unwrap()],"y\n");
            assert!(!o.status.success());
            assert!(String::from_utf8_lossy(&o.stderr).contains("isolated mutation requires a user-owned workspace root"));
            assert!(!root.join("out").exists());
            assert_eq!(std::fs::metadata(&root).unwrap().permissions().mode()&0o777,mode);
        }
    }
    std::fs::set_permissions(&root,std::fs::Permissions::from_mode(0o755)).unwrap();
    let o=cli(&root,&["--execute","--isolated","--intent","mkdir out"],"y\n");
    assert!(o.status.success(),"{}",String::from_utf8_lossy(&o.stderr));
    assert!(root.join("out").is_dir());
}
