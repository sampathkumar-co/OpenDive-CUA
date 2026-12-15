#![cfg(windows)]
use opendive::workspace::Workspace;
use std::fs;
#[test]
fn windows_root_handle_blocks_rename(){
    let d=tempfile::tempdir().unwrap();let root=d.path().join("root");
    fs::create_dir(&root).unwrap();fs::write(root.join("note"),"original").unwrap();
    let ws=Workspace::open(&root).unwrap();
    assert!(fs::rename(&root,d.path().join("moved")).is_err());
    assert_eq!(ws.read("note").unwrap(),"original");
    drop(ws);fs::rename(&root,d.path().join("moved")).unwrap();
}
#[test]
fn windows_hardlink_denied(){
    let d=tempfile::tempdir().unwrap();let outside=tempfile::tempdir().unwrap();
    fs::write(outside.path().join("secret"),"external").unwrap();
    fs::hard_link(outside.path().join("secret"),d.path().join("linked")).unwrap();
    let w=Workspace::open(d.path()).unwrap();
    assert!(w.read("linked").is_err());assert!(w.exists("linked").is_err());
    assert!(w.create("linked","bad").is_err());
    assert_eq!(fs::read_to_string(outside.path().join("secret")).unwrap(),"external");
}
#[test]
fn windows_nested_junction_denied(){
    let d=tempfile::tempdir().unwrap();let outside=tempfile::tempdir().unwrap();
    fs::write(outside.path().join("secret"),"external").unwrap();
    let link=d.path().join("junction");
    let status=std::process::Command::new("cmd.exe").args(["/D","/C","mklink","/J"]).arg(&link).arg(outside.path()).status().unwrap();
    assert!(status.success(),"test junction could not be created");
    let w=Workspace::open(d.path()).unwrap();
    assert!(w.read("junction/secret").is_err());assert!(w.list("junction").is_err());
    assert!(w.create("junction/new","bad").is_err());assert!(!outside.path().join("new").exists());
    drop(w);fs::remove_dir(link).unwrap();
}
