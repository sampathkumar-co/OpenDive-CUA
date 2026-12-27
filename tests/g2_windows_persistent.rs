#![cfg(windows)]
use std::{io::Write,process::{Command,Stdio}};
use serde_json::{json,Value};

#[test]
#[ignore = "requires hosted interactive Windows desktop; explicit G2 CI"]
fn persistent_windows_observation_cli(){
    let d=tempfile::tempdir().unwrap();
    let plan=d.path().join("plan.json");
    std::fs::write(&plan,serde_json::to_vec(&json!({"version":1,"steps":[{"type":"desktop_inspect"},{"type":"desktop_inspect"}]})).unwrap()).unwrap();
    let run=|approval:&[u8]| {
        let mut child=Command::new(env!("CARGO_BIN_EXE_opendive")).arg(d.path())
            .args(["--execute","--trusted-workspace","--desktop","--plan"]).arg(&plan)
            .env("OPENDIVE_SUPERVISED_STDIN","1")
        .stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
        child.stdin.take().unwrap().write_all(approval).unwrap();
        let result=child.wait_with_output().unwrap();
        let events=String::from_utf8(result.stdout).unwrap().lines().map(|l|serde_json::from_str::<Value>(l).unwrap()).filter(|v|v["route"]=="desktop").collect::<Vec<_>>();
        (result.status.success(),events)
    };
    let (ok,events)=run(b"y\ny\n");
    assert!(ok,"two approved desktop observations failed");
    assert_eq!(events.len(),2);
    let pid=events[0]["observation"]["worker_pid"].as_u64().unwrap();
    assert!(pid>0);
    for (i,e) in events.iter().enumerate(){
        assert_eq!(e["ok"],true);
        assert_eq!(e["observation"]["worker_pid"],pid);
        assert_eq!(e["observation"]["session_action_index"],i+1);
        assert_eq!(e["observation"]["adapter"],"win32_read_only");
        assert_eq!(e["observation"]["observation_complete"],true);
        assert_eq!(e["observation"]["window_identity_verified"],false);
        assert_eq!(e["observation"]["effect_verified"],false);
        assert!(e["observation"].get("verified").is_none());
    }
    let (ok,events)=run(b"y\nn\n");
    assert!(!ok);
    assert_eq!(events.len(),1);
    assert_eq!(events[0]["ok"],true);
    println!("G2_WINDOWS_PERSISTENT_READ_ONLY verified=2 denial=1 worker_reused=true");
}
