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

#[test]
fn windows_root_relative_operations(){
    let d=tempfile::tempdir().unwrap();let root=d.path().join("root");fs::create_dir(&root).unwrap();
    let ws=Workspace::open(&root).unwrap();
    ws.mkdir("nested").unwrap();ws.create("nested/hello","verified").unwrap();
    assert_eq!(ws.read("nested/hello").unwrap(),"verified");
    assert_eq!(ws.list("nested").unwrap(),vec!["hello"]);
    assert_eq!(ws.list(".").unwrap(),vec!["nested"]);
    assert_eq!(ws.list(".").unwrap(),vec!["nested"]);
    assert!(ws.create("nested/hello","overwrite").is_err());
    assert!(ws.mkdir("nested").is_err());assert!(ws.read("nested").is_err());
    assert_eq!(fs::read_to_string(root.join("nested/hello")).unwrap(),"verified");
}
#[test]
fn windows_relocated_ancestor_cannot_redirect_pinned_root(){
    let d=tempfile::tempdir().unwrap();let ancestor=d.path().join("ancestor");
    let root=ancestor.join("root");fs::create_dir_all(&root).unwrap();fs::write(root.join("note"),"original").unwrap();
    let ws=Workspace::open(&root).unwrap();
    let moved=d.path().join("moved");
    // NTFS may refuse to rename an ancestor that contains a pinned directory.
    // If it allows it, substitute a different directory at the old path.
    if fs::rename(&ancestor,&moved).is_ok(){
        fs::create_dir_all(&root).unwrap();fs::write(root.join("note"),"outside").unwrap();
        assert_eq!(ws.read("note").unwrap(),"original");
        ws.create("verified","inside").unwrap();
        assert!(!root.join("verified").exists());
        assert_eq!(fs::read_to_string(moved.join("root/verified")).unwrap(),"inside");
    }else{
        assert_eq!(ws.read("note").unwrap(),"original");
    }
}
#[test]
fn windows_delete_handle_conflict_fails_closed(){
    use std::os::windows::fs::OpenOptionsExt;
    let d=tempfile::tempdir().unwrap();let root=d.path().join("root");fs::create_dir(&root).unwrap();
    let delete=fs::OpenOptions::new().access_mode(0x10000).share_mode(7).custom_flags(0x02000000).open(&root).unwrap();
    assert!(Workspace::open(&root).is_err(),"pre-existing DELETE access must prevent pinning");
    drop(delete);let ws=Workspace::open(&root).unwrap();
    assert!(fs::OpenOptions::new().access_mode(0x10000).share_mode(7).custom_flags(0x02000000).open(&root).is_err());
    drop(ws);
}
