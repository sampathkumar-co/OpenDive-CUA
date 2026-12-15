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
