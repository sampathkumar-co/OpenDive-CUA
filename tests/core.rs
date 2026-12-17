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
    // Engine rejects the entire plan before dispatch.
    assert!(events.is_empty());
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

#[cfg(target_os="linux")]
#[test]
fn linux_create_rejects_symlink_and_existing_targets() {
    let d=tempfile::tempdir().unwrap();let outside=tempfile::tempdir().unwrap();
    std::os::unix::fs::symlink(outside.path(),d.path().join("escape")).unwrap();
    let ws=Workspace::open(d.path()).unwrap();
    assert!(ws.create("escape/new","no").is_err());
    assert!(ws.mkdir("escape/newdir").is_err());
    assert!(!outside.path().join("new").exists());
    assert!(!outside.path().join("newdir").exists());
    ws.create("inside","first").unwrap();
    assert!(ws.create("inside","second").is_err());
    assert_eq!(ws.read("inside").unwrap(),"first");
}
#[cfg(target_os="linux")]
#[test]
fn linux_writes_follow_pinned_root_not_replacement() {
    let d=tempfile::tempdir().unwrap();
    let root=d.path().join("root");let saved=d.path().join("saved");
    std::fs::create_dir(&root).unwrap();
    let ws=Workspace::open(&root).unwrap();
    std::fs::rename(&root,&saved).unwrap();std::fs::create_dir(&root).unwrap();
    ws.mkdir("newdir").unwrap();ws.create("newdir/file","original").unwrap();
    assert!(!root.join("newdir").exists());
    assert_eq!(std::fs::read_to_string(saved.join("newdir/file")).unwrap(),"original");
}


#[test]
fn existence_is_boolean_but_invalid_paths_fail_closed(){
    let d=tempfile::tempdir().unwrap();
    let mut e=Engine{workspace:Workspace::open(d.path()).unwrap(),desktop:Fake(true),allow_desktop:false,cancel:Cancel::default()};
    e.workspace.create("present","data").unwrap();
    for (path,expected) in [(".",true),("present",true),("missing",false),("missing/child",false)]{
        let mut events=Vec::new();
        e.run(&plan(vec![Action::Exists{path:path.into()}]),|_|Ok(true),|event|events.push(event)).unwrap();
        assert_eq!(events.len(),1);
        assert!(events[0].ok);
        assert_eq!(events[0].observation["exists"],json!(expected));
    }
    assert!(e.workspace.probe("../outside").is_err());
    assert!(e.workspace.probe("present/child").is_err());
}
#[cfg(unix)]
#[test]
fn existence_rejects_links_instead_of_reporting_absence(){
    let d=tempfile::tempdir().unwrap();
    let w=Workspace::open(d.path()).unwrap();
    std::os::unix::fs::symlink(d.path().join("missing"),d.path().join("dangling")).unwrap();
    assert!(w.probe("dangling").is_err());
    assert!(w.probe("dangling/child").is_err());
}
#[test]
fn largest_accepted_file_can_be_read_back(){
    let d=tempfile::tempdir().unwrap();
    let w=Workspace::open(d.path()).unwrap();
    let text="x".repeat(opendive::workspace::MAX_FILE_BYTES);
    w.create("max",&text).unwrap();
    assert_eq!(w.read("max").unwrap(),text);
    std::fs::write(d.path().join("too-large"),"x".repeat(opendive::workspace::MAX_FILE_BYTES+1)).unwrap();
    assert!(w.read("too-large").is_err());
}


#[cfg(unix)]
#[test]
fn list_does_not_invent_lossy_names_or_hide_unsupported_count(){
    use std::os::unix::ffi::OsStringExt;
    let d=tempfile::tempdir().unwrap();
    for name in ["safe.txt","a:b.txt","a\u{202E}b","trailing."]{
        std::fs::write(d.path().join(name),"x").unwrap();
    }
    std::fs::write(d.path().join(std::ffi::OsString::from_vec(vec![b'x',0xff])),"x").unwrap();
    let mut e=Engine{workspace:Workspace::open(d.path()).unwrap(),desktop:Fake(true),allow_desktop:false,cancel:Cancel::default()};
    let mut events=Vec::new();
    e.run(&plan(vec![Action::List{path:".".into()}]),|_|Ok(true),|ev|events.push(ev)).unwrap();
    assert_eq!(events[0].observation,json!({"entries":["safe.txt"],"unsupported":4}));
    assert!(e.workspace.list(".").is_err());
}
