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
    fn IsProcessInJob(process:Handle,job:Handle,result:*mut i32)->i32;
    fn OpenProcess(access:u32,inherit:i32,pid:u32)->Handle;
    fn CreateToolhelp32Snapshot(flags:u32,pid:u32)->Handle;
    fn Thread32First(snapshot:Handle,entry:*mut ThreadEntry)->i32;
    fn Thread32Next(snapshot:Handle,entry:*mut ThreadEntry)->i32;
    fn OpenThread(access:u32,inherit:i32,tid:u32)->Handle;
    fn GetProcessIdOfThread(thread:Handle)->u32;
    fn ResumeThread(thread:Handle)->u32;
}
#[repr(C)]
struct ThreadEntry{size:u32,usage:u32,thread_id:u32,owner_pid:u32,base_priority:i32,delta_priority:i32,flags:u32}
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
    // std::process closes the initial thread handle. A newly CREATE_SUSPENDED
    // process has one primary thread; enumerate and resume only that thread.
    pub fn resume_suspended(child:&Child)->Result<()>{
        let raw=unsafe{CreateToolhelp32Snapshot(4,0)};
        ensure!(!raw.is_null()&&raw as isize != -1,"snapshot suspended thread: {}",std::io::Error::last_os_error());
        let snapshot=unsafe{OwnedHandle::from_raw_handle(raw)};
        let mut e:ThreadEntry=unsafe{zeroed()};e.size=size_of::<ThreadEntry>() as u32;
        ensure!(unsafe{Thread32First(snapshot.as_raw_handle(),&mut e)}!=0,"thread enumeration failed");
        let mut tid=None;
        loop{
            if e.owner_pid==child.id(){ensure!(tid.is_none(),"unexpected multiple suspended threads");tid=Some(e.thread_id);}
            e.size=size_of::<ThreadEntry>() as u32;
            if unsafe{Thread32Next(snapshot.as_raw_handle(),&mut e)}==0{break;}
        }
        let tid=tid.ok_or_else(||anyhow::anyhow!("suspended primary thread missing"))?;
        let raw=unsafe{OpenThread(0x0802,0,tid)};
        ensure!(!raw.is_null(),"open suspended thread: {}",std::io::Error::last_os_error());
        let thread=unsafe{OwnedHandle::from_raw_handle(raw)};
        ensure!(unsafe{GetProcessIdOfThread(thread.as_raw_handle())}==child.id(),"thread owner mismatch");
        ensure!(unsafe{ResumeThread(thread.as_raw_handle())}==1,"unexpected primary thread suspend count");
        Ok(())
    }
}
