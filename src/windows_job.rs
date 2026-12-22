//! Windows process-tree lifetime containment, not an ACL sandbox.
#![cfg(windows)]
use anyhow::{ensure,Result};
use std::{ffi::c_void,mem::{size_of,zeroed},os::windows::{io::{AsRawHandle,FromRawHandle,OwnedHandle},process::ChildExt},process::Child};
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
    fn IsProcessInJob(process:Handle,job:Handle,result:*mut i32)->i32;
    fn OpenProcess(access:u32,inherit:i32,pid:u32)->Handle;
    fn ResumeThread(thread:Handle)->u32;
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
    pub fn contains_pid(&self,pid:u32)->Result<bool>{
        ensure!(pid>0,"invalid worker PID");
        let raw=unsafe{OpenProcess(0x1000,0,pid)};
        ensure!(!raw.is_null(),"open worker identity: {}",std::io::Error::last_os_error());
        let process=unsafe{OwnedHandle::from_raw_handle(raw)};
        self.contains_process(&process)
    }
    // Check the exact pinned process handle, rather than reopening a PID
    // that may have been recycled between identity and membership checks.
    pub fn contains_process(&self,process:&OwnedHandle)->Result<bool>{
        let mut inside=0;
        ensure!(unsafe{IsProcessInJob(process.as_raw_handle(),self.0.as_raw_handle(),&mut inside)}!=0,"query job membership: {}",std::io::Error::last_os_error());
        Ok(inside!=0)
    }
    // The handle is retained by the pinned Rust toolchain. Resuming through it
    // avoids a system-wide thread snapshot and never reopens a recycled ID.
    pub fn resume_suspended(child:&Child)->Result<()>{
        let thread=child.main_thread_handle();
        ensure!(unsafe{ResumeThread(thread.as_raw_handle())}==1,
            "resume contained worker primary thread: {}",std::io::Error::last_os_error());
        Ok(())
    }
}
