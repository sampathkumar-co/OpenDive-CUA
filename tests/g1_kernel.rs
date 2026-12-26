// Run in a separate test process: Landlock cannot be undone.
#![cfg(target_os="linux")]
use std::{process::Command,io::Write};
#[test]
fn kernel_boundary_child() {
    if let Ok(root)=std::env::var("OPENDIVE_LANDLOCK_TEST_ROOT") {
        let outside=std::path::Path::new(&root).parent().unwrap().join("outside");
        opendive::isolation::restrict_workspace(std::path::Path::new(&root)).expect("Landlock ABI 4+ required for this test");
        assert_eq!(std::fs::read_to_string(std::path::Path::new(&root).join("inside")).unwrap(),"inside");
        std::fs::OpenOptions::new().write(true).create_new(true).open(std::path::Path::new(&root).join("created")).unwrap().write_all(b"ok").unwrap();
        assert!(std::fs::read_to_string(outside.join("secret")).is_err());
        assert!(std::fs::write(outside.join("escape"),"bad").is_err());
        assert!(std::fs::read_to_string(std::path::Path::new(&root).join("escape/secret")).is_err());
        assert!(std::net::TcpListener::bind("127.0.0.1:0").is_err());
        assert_eq!(std::net::UdpSocket::bind("127.0.0.1:0").unwrap_err().kind(),std::io::ErrorKind::PermissionDenied);
        assert_eq!(std::os::unix::net::UnixStream::pair().unwrap_err().kind(),std::io::ErrorKind::PermissionDenied);
        // Parent has a listening socket: denial cannot be explained by refusal.
        let addr=std::env::var("OPENDIVE_LANDLOCK_TEST_ADDR").unwrap();
        let err=std::net::TcpStream::connect(addr).unwrap_err();
        assert_eq!(err.kind(),std::io::ErrorKind::PermissionDenied);
        return;
    }
    let base=tempfile::tempdir().unwrap();
    let root=base.path().join("root");let outside=base.path().join("outside");
    std::fs::create_dir(&root).unwrap();std::fs::create_dir(&outside).unwrap();
    std::fs::write(root.join("inside"),"inside").unwrap();
    std::fs::write(outside.join("secret"),"secret").unwrap();
    std::os::unix::fs::symlink(&outside,root.join("escape")).unwrap();
    let server=std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let output=Command::new(std::env::current_exe().unwrap())
        .args(["--exact","kernel_boundary_child","--nocapture"])
        .env("OPENDIVE_LANDLOCK_TEST_ROOT",&root)
        .env("OPENDIVE_LANDLOCK_TEST_ADDR",server.local_addr().unwrap().to_string())
        .output().unwrap();
    std::io::stdout().write_all(&output.stdout).unwrap();
    std::io::stderr().write_all(&output.stderr).unwrap();
    assert!(output.status.success(),"kernel test failed (including unavailable Landlock)");
    assert!(!outside.join("escape").exists());
    assert_eq!(std::fs::read_to_string(outside.join("secret")).unwrap(),"secret");
    assert_eq!(std::fs::read_to_string(root.join("created")).unwrap(),"ok");
}

#[test]
fn moved_parent_denied_by_kernel(){
    use std::{path::Path,time::{Duration,Instant},fs};
    use rustix::fs::{open,Mode,OFlags,mkdirat};
    fn await_path(p:&Path){
        let start=Instant::now();
        while !p.exists(){assert!(start.elapsed()<Duration::from_secs(5),"fixture handshake timed out");std::thread::sleep(Duration::from_millis(2));}
    }
    if let Ok(root)=std::env::var("OPENDIVE_MOVED_PARENT_TEST_ROOT"){
        let root=Path::new(&root);
        let parent=open(root.join("parent"),OFlags::PATH|OFlags::DIRECTORY|OFlags::CLOEXEC,Mode::empty()).unwrap();
        opendive::isolation::restrict_workspace(root).unwrap();
        fs::OpenOptions::new().write(true).create_new(true).open(root.join("ready")).unwrap();
        await_path(&root.join("go"));
        assert!(mkdirat(&parent,"escaped",Mode::RUSR|Mode::WUSR|Mode::XUSR).is_err(),"kernel allowed write through relocated parent");
        return;
    }
    let base=tempfile::tempdir().unwrap();let root=base.path().join("root");let outside=base.path().join("outside");
    fs::create_dir(&root).unwrap();fs::create_dir(&outside).unwrap();fs::create_dir(root.join("parent")).unwrap();
    let mut child=Command::new(std::env::current_exe().unwrap()).args(["--exact","moved_parent_denied_by_kernel","--nocapture"])
        .env("OPENDIVE_MOVED_PARENT_TEST_ROOT",&root).spawn().unwrap();
    let start=Instant::now();
    while !root.join("ready").exists(){
        if let Some(status)=child.try_wait().unwrap(){panic!("child exited before handshake: {status}");}
        if start.elapsed()>=Duration::from_secs(5){let _=child.kill();let _=child.wait();panic!("child handshake timed out");}
        std::thread::sleep(Duration::from_millis(2));
    }
    fs::rename(root.join("parent"),outside.join("parent")).unwrap();fs::write(root.join("go"),"go").unwrap();
    assert!(child.wait().unwrap().success());
    assert!(!outside.join("parent/escaped").exists());
}

#[test]
fn read_only_action_cannot_mutate_workspace(){
    use std::{fs,path::Path};
    if let Ok(root)=std::env::var("OPENDIVE_READ_ONLY_TEST_ROOT"){
        let root=Path::new(&root);
        opendive::isolation::restrict_workspace_access(root,false).unwrap();
        assert_eq!(fs::read_to_string(root.join("inside")).unwrap(),"original");
        assert!(fs::OpenOptions::new().write(true).open(root.join("inside")).is_err());
        assert!(fs::OpenOptions::new().write(true).create_new(true).open(root.join("new")).is_err());
        assert!(fs::create_dir(root.join("newdir")).is_err());
        assert!(fs::remove_file(root.join("inside")).is_err());
        assert!(fs::rename(root.join("inside"),root.join("renamed")).is_err());
        return;
    }
    let root=tempfile::tempdir().unwrap();fs::write(root.path().join("inside"),"original").unwrap();
    let status=Command::new(std::env::current_exe().unwrap()).args(["--exact","read_only_action_cannot_mutate_workspace","--nocapture"])
        .env("OPENDIVE_READ_ONLY_TEST_ROOT",root.path()).status().unwrap();
    assert!(status.success());assert_eq!(fs::read_to_string(root.path().join("inside")).unwrap(),"original");
    assert_eq!(fs::read_dir(root.path()).unwrap().count(),1);
}
