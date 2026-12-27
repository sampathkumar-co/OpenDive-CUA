//! Reduced privileges for Windows filesystem workers only.
//! This does not confine ACLs to the workspace or remove network capabilities.
#![cfg(windows)]
use anyhow::{ensure,Result};
use std::{ffi::c_void,os::windows::io::{AsRawHandle,FromRawHandle,OwnedHandle}};
type Handle=*mut c_void;
#[repr(C)]
struct SidAttributes{sid:*mut c_void,attributes:u32}
#[link(name="kernel32")]
extern "system"{fn GetCurrentProcess()->Handle;}
#[link(name="advapi32")]
extern "system"{
    fn OpenProcessToken(process:Handle,access:u32,token:*mut Handle)->i32;
    fn CreateWellKnownSid(kind:i32,domain:*mut c_void,sid:*mut c_void,size:*mut u32)->i32;
    fn CreateRestrictedToken(token:Handle,flags:u32,disable_count:u32,disable:*const SidAttributes,delete_count:u32,delete:*const c_void,restrict_count:u32,restrict:*const SidAttributes,new_token:*mut Handle)->i32;
    fn ImpersonateLoggedOnUser(token:Handle)->i32;
    fn RevertToSelf()->i32;
}
pub struct ReducedToken { _token:OwnedHandle }
impl ReducedToken{
    pub fn enter()->Result<Self>{
        let mut original=std::ptr::null_mut();
        ensure!(unsafe{OpenProcessToken(GetCurrentProcess(),0x0002|0x0008|0x0004,&mut original)}!=0,
            "open worker token: {}",std::io::Error::last_os_error());
        let original=unsafe{OwnedHandle::from_raw_handle(original)};
        let mut sid=[0u32;24];let mut len=std::mem::size_of_val(&sid) as u32;
        ensure!(unsafe{CreateWellKnownSid(26,std::ptr::null_mut(),sid.as_mut_ptr().cast(),&mut len)}!=0,
            "create administrators SID: {}",std::io::Error::last_os_error());
        let disable=SidAttributes{sid:sid.as_mut_ptr().cast(),attributes:0};
        let mut reduced=std::ptr::null_mut();
        // DISABLE_MAX_PRIVILEGE and deny-only administrators; no privilege or ACL grants.
        ensure!(unsafe{CreateRestrictedToken(original.as_raw_handle(),1,1,&disable,0,std::ptr::null(),0,std::ptr::null(),&mut reduced)}!=0,
            "create reduced worker token: {}",std::io::Error::last_os_error());
        let reduced=unsafe{OwnedHandle::from_raw_handle(reduced)};
        ensure!(unsafe{ImpersonateLoggedOnUser(reduced.as_raw_handle())}!=0,
            "impersonate reduced worker token: {}",std::io::Error::last_os_error());
        Ok(Self{_token:reduced})
    }
}
impl Drop for ReducedToken{fn drop(&mut self){if unsafe{RevertToSelf()}==0{std::process::abort();}}}
