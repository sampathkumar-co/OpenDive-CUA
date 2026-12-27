//! Disposable test-only AppContainer profile provisioning. Never use on user files.
use std::{ffi::{c_void,OsStr},os::windows::ffi::OsStrExt,path::{Path,PathBuf},process::Command};
#[link(name="userenv")] extern "system"{
    fn CreateAppContainerProfile(name:*const u16,display:*const u16,description:*const u16,caps:*const c_void,count:u32,sid:*mut *mut c_void)->i32;
    fn DeleteAppContainerProfile(name:*const u16)->i32;
}
#[link(name="advapi32")] extern "system"{fn FreeSid(sid:*mut c_void)->*mut c_void;}
fn wide(s:&str)->Vec<u16>{OsStr::new(s).encode_wide().chain(std::iter::once(0)).collect()}
pub struct Profiles{names:Vec<Vec<u16>>}
impl Profiles{
    pub fn new()->Self{Self{names:Vec::new()}}
    pub fn add(&mut self,name:&str){
        let name=wide(name);let desc=wide("Disposable OpenDive G1 CI test only");
        let mut sid=std::ptr::null_mut();
        let hr=unsafe{CreateAppContainerProfile(name.as_ptr(),desc.as_ptr(),desc.as_ptr(),std::ptr::null(),0,&mut sid)};
        assert_eq!(hr,0,"create fresh AppContainer profile: HRESULT {hr:#x}");
        assert!(!sid.is_null());unsafe{FreeSid(sid);}
        self.names.push(name);
    }
}
impl Drop for Profiles{
    fn drop(&mut self){
        for name in self.names.iter().rev(){
            let hr=unsafe{DeleteAppContainerProfile(name.as_ptr())};
            if hr!=0{eprintln!("G1_PROFILE_CLEANUP_FAILED HRESULT={hr:#x}");if !std::thread::panicking(){panic!("disposable AppContainer profile cleanup failed");}}
        }
    }
}
fn icacls(path:&Path,args:&[&str]){
    let o=Command::new("icacls.exe").arg(path).args(args).output().unwrap();
    assert!(o.status.success(),"icacls {} {:?}: {} {}",path.display(),args,String::from_utf8_lossy(&o.stdout),String::from_utf8_lossy(&o.stderr));
}
pub fn grant(path:&Path,sid:&str,rights:&str){
    let spec=format!("*{sid}:{rights}");icacls(path,&["/grant",&spec]);
}
pub fn low_integrity(path:&Path){icacls(path,&["/setintegritylevel","(OI)(CI)L","/T"]);}
pub fn copy_executable(base:&Path,source:&Path)->PathBuf{
    let bin=base.join("bin");std::fs::create_dir(&bin).unwrap();
    let target=bin.join("probe.exe");std::fs::copy(source,&target).unwrap();target
}
pub fn grant_executable(base:&Path,exe:&Path,sid:&str){
    // Grant only traversal/read to the disposable common ancestor and
    // executable directory, not inheritance onto the outside canary.
    grant(base,sid,"RX");grant(exe.parent().unwrap(),sid,"(OI)(CI)RX");grant(exe,sid,"RX");
}
