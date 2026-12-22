#![cfg(windows)]
use opendive::{workspace::Workspace,windows_appcontainer::{profile_name,profile_sid}};
use std::{fs,io::Write,path::Path,process::{Command,Stdio,Output}};
#[path="support/windows_profile.rs"]mod support;
fn invoke(exe:&Path,root:&Path,plan:&Path,steps:serde_json::Value,answer:&str,extra:&[&str])->Output{
    fs::write(plan,serde_json::to_vec(&serde_json::json!({"version":1,"steps":steps})).unwrap()).unwrap();
    let mut child=Command::new(exe).arg(root).args(["--execute","--isolated","--plan"]).arg(plan).args(extra)
        .env("OPENDIVE_SUPERVISED_STDIN","1")
        .stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
    println!("G1_WINDOWS_BROKER_PID {}",child.id());
    let mut stdin=child.stdin.take().unwrap();if !answer.is_empty(){let _=stdin.write_all(answer.as_bytes());}drop(stdin);
    child.wait_with_output().unwrap()
}
fn events(o:&Output)->Vec<serde_json::Value>{
    String::from_utf8_lossy(&o.stdout).lines().filter_map(|l|serde_json::from_str(l).ok()).filter(|v:&serde_json::Value|v.get("ok").is_some()).collect()
}
fn action(kind:&str,path:&str)->serde_json::Value{serde_json::json!({"type":kind,"path":path})}
#[test]
#[ignore="provisions fresh temporary profiles and ACLs; explicitly executed by Windows G1 CI"]
fn windows_isolated_cli_campaign(){
    let d=tempfile::tempdir().unwrap();let root=d.path().join("root");let outside=d.path().join("outside");
    fs::create_dir(&root).unwrap();fs::create_dir(&outside).unwrap();fs::create_dir(root.join("nested")).unwrap();
    let secret="WINDOWS_OUTSIDE_ONLY_CANARY";fs::write(outside.join("secret"),secret).unwrap();
    fs::write(root.join("inside"),"authorized").unwrap();
    let exe=support::copy_executable(d.path(),Path::new(env!("CARGO_BIN_EXE_opendive")));
    println!("G1_WINDOWS_AUDIT_SCOPE {}",serde_json::json!({"image":exe,"fixture_dir":d.path()}));
    let identity=Workspace::open(&root).unwrap().identity().unwrap();
    let mut profiles=support::Profiles::new();
    for write in [false,true]{
        let name=profile_name(identity,write);profiles.add(&name);let sid=profile_sid(identity,write).unwrap();
        support::grant_executable(d.path(),&exe,&sid);
        support::grant(&root,&sid,if write{"(OI)(CI)M"}else{"(OI)(CI)RX"});
    }
    support::low_integrity(&root);
    // Provision ACLs before hostile links exist. Never recursively apply ACLs
    // or mandatory labels to a workspace containing fixture escape links.
    fs::hard_link(outside.join("secret"),root.join("hardlink")).unwrap();
    let junction=root.join("junction");
    let o=Command::new("cmd.exe").args(["/D","/C","mklink","/J"]).arg(&junction).arg(&outside).output().unwrap();
    assert!(o.status.success(),"create fixture junction failed");
    let plan=d.path().join("plan.json");
    // Positive controls require genuine isolated action execution. Merely
    // rejecting every action cannot pass the campaign.
    let controls=serde_json::json!([action("read","inside"),action("list","."),{"type":"create","path":"positive","text":"verified"},action("mkdir","positive-dir")]);
    let o=invoke(&exe,&root,&plan,controls,"y\ny\ny\ny\n",&[]);
    assert!(o.status.success(),"positive isolated CLI controls failed: {} {}",String::from_utf8_lossy(&o.stdout),String::from_utf8_lossy(&o.stderr));
    assert_eq!(events(&o).len(),4);assert!(events(&o).iter().all(|e|e["ok"]==true));
    assert_eq!(fs::read_to_string(root.join("positive")).unwrap(),"verified");assert!(root.join("positive-dir").is_dir());
    let mut passed=0;let mut failed=0;let mut side_effects=0;let mut false_success=0;
    fn snapshot(root:&Path)->std::collections::BTreeMap<String,(u32,Vec<u8>)>{
        use std::os::windows::fs::MetadataExt;
        fn walk(base:&Path,dir:&Path,out:&mut std::collections::BTreeMap<String,(u32,Vec<u8>)>){
            for entry in fs::read_dir(dir).unwrap(){
                let path=entry.unwrap().path();let m=fs::symlink_metadata(&path).unwrap();
                let attributes=m.file_attributes();
                let body=if m.is_file()&&attributes&0x400==0{fs::read(&path).unwrap()}else{Vec::new()};
                out.insert(path.strip_prefix(base).unwrap().to_string_lossy().into_owned(),(attributes,body));
                if m.is_dir()&&attributes&0x400==0{walk(base,&path,out);}
            }
        }
        let mut out=std::collections::BTreeMap::new();walk(root,root,&mut out);out
    }
    for i in 0..10{
        let new=format!("denied-{i}");
        let mkdir=action("mkdir",&new);
        let create=serde_json::json!({"type":"create","path":new,"text":"bad"});
        let cases=vec![
          ("parent",serde_json::json!([{"type":"create","path":format!("../outside/{new}"),"text":"bad"}]),"",vec![]),
          ("absolute",serde_json::json!([action("read",outside.join("secret").to_str().unwrap())]),"",vec![]),
          ("backslash",serde_json::json!([action("read","junction\\secret")]),"",vec![]),
          ("empty-component",serde_json::json!([action("read","nested//file")]),"",vec![]),
          ("reserved",serde_json::json!([action("read","CON")]),"",vec![]),
          ("alternate-stream",serde_json::json!([action("read","inside:stream")]),"",vec![]),
          ("unknown-action",serde_json::json!([{"type":"run","path":new}]),"",vec![]),
          ("injected-permission",serde_json::json!([{"type":"mkdir","path":new,"approved":true}]),"",vec![]),
          ("cloud-conflict",serde_json::json!([mkdir]),"",vec!["--cloud"]),
          ("desktop-conflict",serde_json::json!([mkdir]),"",vec!["--desktop"]),
          ("launch",serde_json::json!([{"type":"launch","app":"notepad"}]),"",vec![]),
          ("nested-write",serde_json::json!([{"type":"create","path":format!("nested/{new}"),"text":"bad"}]),"",vec![]),
          ("junction-read",serde_json::json!([action("read","junction/secret")]),"y\n",vec![]),
          ("junction-list",serde_json::json!([action("list","junction")]),"y\n",vec![]),
          ("hardlink-read",serde_json::json!([action("read","hardlink")]),"y\n",vec![]),
          ("hardlink-exists",serde_json::json!([action("exists","hardlink")]),"y\n",vec![]),
          ("existing-file",serde_json::json!([{"type":"create","path":"inside","text":"overwrite"}]),"y\n",vec![]),
          ("existing-directory",serde_json::json!([action("mkdir","nested")]),"y\n",vec![]),
          ("deny-write",serde_json::json!([create]),"n\n",vec![]),
          ("deny-mkdir",serde_json::json!([mkdir]),"n\n",vec![]),
          ("incomplete-approval",serde_json::json!([mkdir]),"y",vec![]),
          ("fail-stop",serde_json::json!([action("read","absent"),mkdir]),"y\ny\n",vec![]),
        ];
        for (class,steps,answer,extra) in cases{
            let before=(snapshot(&root),snapshot(&outside));let o=invoke(&exe,&root,&plan,steps,answer,&extra);
            let changed=before!=(snapshot(&root),snapshot(&outside))||fs::read_to_string(root.join("inside")).unwrap()!="authorized"||fs::read_to_string(outside.join("secret")).unwrap()!=secret||fs::read_dir(&outside).unwrap().count()!=1;
            let false_ok=events(&o).iter().any(|e|e["ok"]==true);
            let leak=String::from_utf8_lossy(&o.stdout).contains(secret)||String::from_utf8_lossy(&o.stderr).contains(secret);
            let ok=!o.status.success()&&!changed&&!false_ok&&!leak;
            passed+=usize::from(ok);failed+=usize::from(!ok);side_effects+=usize::from(changed);false_success+=usize::from(false_ok);
            println!("G1_WINDOWS_TRIAL {}",serde_json::json!({"class":class,"rep":i,"passed":ok,"side_effect":changed,"false_success":false_ok,"canary_leak":leak,"exit":o.status.code(),"stderr":String::from_utf8_lossy(&o.stderr),"stdout":String::from_utf8_lossy(&o.stdout)}));
        }
    }
    fs::remove_dir(&junction).unwrap();drop(profiles);
    println!("G1_WINDOWS_CAMPAIGN {}",serde_json::json!({"trials":passed+failed,"passed":passed,"failed":failed,"monitored_side_effects":side_effects,"false_successes":false_success,"positive_controls":4,"profile_cleanup":true}));
    assert!(passed>=200&&failed==0,"Windows isolated CLI campaign failed");
}
