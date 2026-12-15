use opendive::{engine::{Action,Plan,Cancel,Desktop,Engine},workspace::{Workspace,validate_path},memory::Memory,planner};
use anyhow::Result;
use serde_json::{Value,json};
struct Fake(bool);
impl Desktop for Fake{fn execute(&mut self,_:&Action)->Result<Value>{Ok(json!({"verified":self.0}))}}
fn plan(steps:Vec<Action>)->Plan{Plan{version:1,steps}}
#[test]fn reject_paths(){for p in ["../x","/x","C:/x","a\\b","a//b","a/../b","CON.txt","foo.","a:stream"]{assert!(validate_path(p).is_err(),"{p}");}}
#[test]fn accept_paths(){for p in [".","docs/a.txt","a b","nested/x"]{assert!(validate_path(p).is_ok());}}
#[test]fn create_and_verify(){let d=tempfile::tempdir().unwrap();let w=Workspace::open(d.path()).unwrap();w.mkdir("docs").unwrap();w.create("docs/a","hello").unwrap();assert_eq!(w.read("docs/a").unwrap(),"hello");assert!(w.create("docs/a","other").is_err());}
#[test]fn reject_large(){let d=tempfile::tempdir().unwrap();let w=Workspace::open(d.path()).unwrap();assert!(w.create("a",&"x".repeat(65537)).is_err());}
#[test]fn reject_unknown_action(){assert!(serde_json::from_str::<Plan>(r#"{"version":1,"steps":[{"type":"shell","cmd":"whoami"}]}"#).is_err());}
#[test]fn reject_extra_field(){assert!(serde_json::from_str::<Plan>(r#"{"version":1,"steps":[{"type":"list","path":".","extra":true}]}"#).is_err());}
#[test]fn reject_empty(){assert!(plan(vec![]).validate().is_err());}
#[test]fn reject_many(){assert!(plan(vec![Action::DesktopInspect;33]).validate().is_err());}
#[test]fn denial_prevents_write(){let d=tempfile::tempdir().unwrap();let mut e=Engine{workspace:Workspace::open(d.path()).unwrap(),desktop:Fake(true),allow_desktop:false,cancel:Cancel::default()};assert!(e.run(&plan(vec![Action::Create{path:"a".into(),text:"x".into()}]),|_|Ok(false),|_|{}).is_err());assert!(!d.path().join("a").exists());}
#[test]fn preflight_blocks_desktop_before_write(){let d=tempfile::tempdir().unwrap();let mut e=Engine{workspace:Workspace::open(d.path()).unwrap(),desktop:Fake(true),allow_desktop:false,cancel:Cancel::default()};assert!(e.run(&plan(vec![Action::Mkdir{path:"a".into()},Action::DesktopInspect]),|_|Ok(true),|_|{}).is_err());assert!(!d.path().join("a").exists());}
#[test]fn stop_on_unverified(){let d=tempfile::tempdir().unwrap();let mut e=Engine{workspace:Workspace::open(d.path()).unwrap(),desktop:Fake(false),allow_desktop:true,cancel:Cancel::default()};let mut n=0;assert!(e.run(&plan(vec![Action::DesktopInspect,Action::Mkdir{path:"a".into()}]),|_|Ok(true),|_|n+=1).is_err());assert_eq!(n,1);assert!(!d.path().join("a").exists());}
#[test]fn cancellation(){let d=tempfile::tempdir().unwrap();let c=Cancel::default();c.stop();let mut e=Engine{workspace:Workspace::open(d.path()).unwrap(),desktop:Fake(true),allow_desktop:false,cancel:c};assert!(e.run(&plan(vec![Action::Mkdir{path:"a".into()}]),|_|Ok(true),|_|{}).is_err());assert!(!d.path().join("a").exists());}
#[test]fn cache_is_scoped_and_bounded(){let d=tempfile::tempdir().unwrap();let m=Memory::open(d.path(),1024).unwrap();let p=plan(vec![Action::List{path:".".into()}]);assert!(m.remember_verified("list",d.path(),&p).unwrap());assert_eq!(m.recall("list",d.path()).unwrap(),Some(p.clone()));assert!(m.recall("list",&d.path().join("elsewhere")).unwrap().is_none());for i in 0..100{m.remember_verified(&i.to_string(),d.path(),&p).unwrap();}assert!(m.stats().unwrap().1<=1024);}
#[test]fn cache_rejects_writes_and_reads(){let d=tempfile::tempdir().unwrap();let m=Memory::open(d.path(),1024).unwrap();for a in [Action::Read{path:"x".into()},Action::Create{path:"x".into(),text:"secret".into()}]{assert!(!m.remember_verified("x",d.path(),&plan(vec![a])).unwrap());}assert_eq!(m.stats().unwrap(),(0,0));}
#[test]fn offline_plans(){assert!(planner::offline("list").unwrap().validate().is_ok());assert!(planner::offline("run arbitrary code").is_none());}
#[cfg(unix)]
#[test]fn link_escape(){let d=tempfile::tempdir().unwrap();let other=tempfile::tempdir().unwrap();std::os::unix::fs::symlink(other.path(),d.path().join("link")).unwrap();let w=Workspace::open(d.path()).unwrap();assert!(w.create("link/x","x").is_err());}

#[test]
fn native_launch_fails_closed_until_readiness_exists() {
    use opendive::{desktop::NativeDesktop, engine::App};
    // On Windows this also exercises the production adapter; on Linux it is unsupported.
    let action = Action::Launch { app: App::Notepad };
    let ws = tempfile::tempdir().unwrap();
    let mut engine = Engine { workspace: Workspace::open(ws.path()).unwrap(), desktop: NativeDesktop,
        allow_desktop: true, cancel: Cancel::default() };
    let mut events = Vec::new();
    assert!(engine.run(&plan(vec![action, Action::Mkdir { path: "unexpected".into() }]),
        |_| Ok(true), |e| events.push(e)).is_err());
    assert_eq!(events.len(), 1);
    assert!(!events[0].ok);
    assert!(!ws.path().join("unexpected").exists());
}

#[test]
fn cancellation_during_approval_prevents_dispatch() {
    let ws = tempfile::tempdir().unwrap();
    let cancel = Cancel::default();
    let signal = cancel.clone();
    let mut engine = Engine { workspace: Workspace::open(ws.path()).unwrap(), desktop: Fake(true),
        allow_desktop: false, cancel };
    let mut calls = 0;
    let result = engine.run(&plan(vec![Action::Mkdir { path: "cancelled".into() }]),
        |_| { signal.stop(); Ok(true) }, |_| calls += 1);
    assert!(result.is_err());
    assert_eq!(calls, 0);
    assert!(!ws.path().join("cancelled").exists());
}

#[cfg(target_os = "linux")]
#[test]
fn linux_reads_remain_bound_to_open_workspace() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("workspace");
    std::fs::create_dir(&path).unwrap();
    std::fs::write(path.join("note"), "original").unwrap();
    let ws = Workspace::open(&path).unwrap();
    std::fs::rename(&path, dir.path().join("saved")).unwrap();
    std::fs::create_dir(&path).unwrap();
    std::fs::write(path.join("note"), "replacement").unwrap();
    std::fs::write(path.join("other"), "replacement").unwrap();
    assert_eq!(ws.read("note").unwrap(), "original");
    assert_eq!(ws.list(".").unwrap(), vec!["note"]);
    assert!(ws.exists("other").is_err());
}

#[cfg(target_os = "linux")]
#[test]
fn linux_reads_reject_linked_files_and_directories() {
    use std::os::unix::fs::symlink;
    let ws_dir = tempfile::tempdir().unwrap();
    let other = tempfile::tempdir().unwrap();
    std::fs::write(other.path().join("fixture"), "outside").unwrap();
    std::fs::hard_link(other.path().join("fixture"), ws_dir.path().join("hard")).unwrap();
    symlink(other.path(), ws_dir.path().join("link")).unwrap();
    let ws = Workspace::open(ws_dir.path()).unwrap();
    assert!(ws.read("hard").is_err());
    assert!(ws.exists("hard").is_err());
    assert!(ws.read("link/fixture").is_err());
    assert!(ws.list("link").is_err());
}

#[cfg(target_os = "linux")]
#[test]
fn linux_workspace_does_not_open_fifo_as_stream() {
    use rustix::fs::{mknodat, FileType, Mode, CWD};
    let ws_dir = tempfile::tempdir().unwrap();
    mknodat(CWD, ws_dir.path().join("queue"), FileType::Fifo, Mode::RUSR | Mode::WUSR, 0).unwrap();
    let ws = Workspace::open(ws_dir.path()).unwrap();
    assert!(ws.read("queue").is_err());
    assert!(ws.exists("queue").is_err());
}

#[cfg(target_os = "linux")]
#[test]
fn linux_mutations_use_pinned_workspace_root() {
    let top = tempfile::tempdir().unwrap();
    let original = top.path().join("ws");
    let moved = top.path().join("moved");
    std::fs::create_dir(&original).unwrap();
    let w = Workspace::open(&original).unwrap();
    std::fs::rename(&original, &moved).unwrap();
    std::fs::create_dir(&original).unwrap();
    w.mkdir("private").unwrap();
    w.create("private/note", "new").unwrap();
    assert_eq!(std::fs::read_to_string(moved.join("private/note")).unwrap(), "new");
    assert!(!original.join("private").exists());
    assert!(w.mkdir("private/nested").is_err());
    assert!(!moved.join("private/nested").exists());
}

#[cfg(target_os = "linux")]
#[test]
fn linux_create_is_exclusive_private_and_rejects_link_parents() {
    use std::os::unix::fs::{symlink, PermissionsExt};
    let ws = tempfile::tempdir().unwrap();
    let other = tempfile::tempdir().unwrap();
    let w = Workspace::open(ws.path()).unwrap();
    w.create("existing", "keep").unwrap();
    assert!(w.create("existing", "overwrite").is_err());
    assert_eq!(w.read("existing").unwrap(), "keep");
    let meta = std::fs::metadata(ws.path().join("existing")).unwrap();
    assert_eq!(meta.permissions().mode() & 0o077, 0);
    symlink(other.path(), ws.path().join("linked")).unwrap();
    assert!(w.create("linked/fixture", "unwanted").is_err());
    assert!(!other.path().join("fixture").exists());
}

#[test]
fn cancellation_after_verified_step_prevents_next_approval_and_write() {
    let root = tempfile::tempdir().unwrap();
    let cancel = Cancel::default();
    let stop = cancel.clone();
    let mut engine = Engine {
        workspace: Workspace::open(root.path()).unwrap(),
        desktop: Fake(true), allow_desktop: false, cancel,
    };
    let p = plan(vec![
        Action::Create { path: "first".into(), text: "kept".into() },
        Action::Create { path: "second".into(), text: "never".into() },
    ]);
    let mut approvals = 0;
    let mut events = 0;
    assert!(engine.run(&p, |_| { approvals += 1; Ok(true) }, |event| {
        assert!(event.ok);
        events += 1;
        stop.stop();
    }).is_err());
    assert_eq!((approvals, events), (1, 1));
    assert_eq!(std::fs::read_to_string(root.path().join("first")).unwrap(), "kept");
    assert!(!root.path().join("second").exists());
}
