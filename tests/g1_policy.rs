use opendive::{engine::{Action,Plan,App,Cancel,Engine,Desktop},policy::{Mode,Policy},workspace::{Workspace,validate_path}};
use anyhow::Result;
use serde_json::{Value,json};
struct NeverDesktop;
impl Desktop for NeverDesktop { fn execute(&mut self,_:&Action)->Result<Value>{panic!("unexpected desktop dispatch")} }
fn plan(a: Action)->Plan { Plan{version:1,steps:vec![a]} }
fn isolated()->Policy { Policy{mode:Mode::Isolated,desktop:false,cloud:false,cache:false} }
#[test]
fn reject_240_distinct_invalid_paths() {
    // Distinct input cases, not independent attack classes.
    let mut seen=std::collections::HashSet::new();
    for i in 0..40 {
        for s in [format!("../escape{i}"),format!("dir/../escape{i}"),format!("/absolute{i}"),format!("dir\\escape{i}"),format!("file{i}:stream"),format!("dir//file{i}")] {
            assert!(seen.insert(s.clone()));
            assert!(validate_path(&s).is_err(),"{s}");
        }
    }
    assert_eq!(seen.len(),240);
}
#[test]
fn isolated_capability_combinations() {
    for bits in 0..8 {
        let p=Policy{mode:Mode::Isolated,desktop:bits&1!=0,cloud:bits&2!=0,cache:bits&4!=0};
        assert_eq!(p.validate().is_ok(),bits==0);
    }
}
#[test]
fn isolated_rejects_desktop_and_launch() {
    assert!(isolated().preflight(&plan(Action::DesktopInspect)).is_err());
    let p=Policy{mode:Mode::TrustedWorkspace,desktop:true,cloud:false,cache:false};
    assert!(p.preflight(&plan(Action::Launch{app:App::Notepad})).is_err());
}
#[test]
fn reject_unknown_policy_fields_in_plan() {
    let v=json!({"version":1,"steps":[{"type":"list","path":"."}],"mode":"trusted_workspace","allow_network":true});
    assert!(serde_json::from_value::<Plan>(v).is_err());
}
#[test]
fn consent_denies_read() {
    let d=tempfile::tempdir().unwrap();
    std::fs::write(d.path().join("data"),"private").unwrap();
    let mut e=Engine{workspace:Workspace::open(d.path()).unwrap(),desktop:NeverDesktop,allow_desktop:false,cancel:Cancel::default()};
    let mut emitted=0;
    assert!(e.run(&plan(Action::Read{path:"data".into()}),|_|Ok(false),|_|emitted+=1).is_err());
    assert_eq!(emitted,0);
}
#[test]
fn cancel_during_consent_prevents_write() {
    let d=tempfile::tempdir().unwrap();
    let cancel=Cancel::default();let c=cancel.clone();
    let mut e=Engine{workspace:Workspace::open(d.path()).unwrap(),desktop:NeverDesktop,allow_desktop:false,cancel};
    assert!(e.run(&plan(Action::Create{path:"out".into(),text:"x".into()}),|_|{c.stop();Ok(true)},|_|{}).is_err());
    assert!(!d.path().join("out").exists());
}
#[test]
fn stop_after_first_failure() {
    let d=tempfile::tempdir().unwrap();
    let mut e=Engine{workspace:Workspace::open(d.path()).unwrap(),desktop:NeverDesktop,allow_desktop:false,cancel:Cancel::default()};
    let p=Plan{version:1,steps:vec![Action::Exists{path:"missing".into()},Action::Mkdir{path:"out".into()}]};
    let mut failures=0;
    assert!(e.run(&p,|_|Ok(true),|x|{assert!(!x.ok);failures+=1}).is_err());
    assert_eq!(failures,1);assert!(!d.path().join("out").exists());
}
#[cfg(unix)]
#[test]
fn reject_hardlinked_files() {
    let d=tempfile::tempdir().unwrap();let outside=tempfile::tempdir().unwrap();
    let secret=outside.path().join("data");std::fs::write(&secret,"secret").unwrap();
    std::fs::hard_link(&secret,d.path().join("link")).unwrap();
    let w=Workspace::open(d.path()).unwrap();
    assert!(w.read("link").is_err());
}
#[test]
fn reject_windows_device_aliases() {
    for s in ["COM¹.txt","LPT²","COM³","NUL .txt","CONIN$","CONOUT$"] { assert!(validate_path(s).is_err(),"{s}"); }
}
