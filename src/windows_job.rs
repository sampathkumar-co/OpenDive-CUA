//! Windows process-tree lifetime containment, not an ACL sandbox.
#![cfg(windows)]
use anyhow::{ensure,Result};
use std::{ffi::c_void,mem::{size_of,zeroed},os::windows::io::{AsRawHandle,FromRawHandle,OwnedHandle},process::Child};
type Handle=*mut c_void;
#[repr(C)]
struct Basic { process_time:i64,job_time:i64,flags:u32,min_ws:usize,max_ws:usize,active_limit:u32,affinity:usize,priority:u32,scheduling:u32 }
#[repr(C)]
struct Extended { basic:Basic,io:[u64;6],process_memory:usize,job_memory:usize,peak_process:usize,peak_job:usize }
#[link(name="kernel32")]
extern "system" {
    fn CreateJobObjectW(attributes:*const c_void,name:*const u16)->Handle;
    fn SetInformationJobObject(job:Handle,class:i32,info:*const c_void,len:u32)->i32;
    fn AssignProcessToJobObject(job:Handle,process:Handle)->i32;
}
pub struct Job(OwnedHandle);
impl Job {
    pub fn attach(child:&Child)->Result<Self>{
        let raw=unsafe{CreateJobObjectW(std::ptr::null(),std::ptr::null())};
        if raw.is_null(){return Err(std::io::Error::last_os_error().into());}
        let job=Self(unsafe{OwnedHandle::from_raw_handle(raw)});
        let mut limits:Extended=unsafe{zeroed()};
        limits.basic.flags=0x00002000; // JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE
        ensure!(unsafe{SetInformationJobObject(job.0.as_raw_handle(),9,(&limits as *const Extended).cast(),size_of::<Extended>() as u32)}!=0,
            "configure worker job: {}",std::io::Error::last_os_error());
        ensure!(unsafe{AssignProcessToJobObject(job.0.as_raw_handle(),child.as_raw_handle())}!=0,
            "attach worker job: {}",std::io::Error::last_os_error());
        Ok(job)
    }
}
