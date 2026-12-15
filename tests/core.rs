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
