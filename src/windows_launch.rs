//! Only explicit, classic, session-scoped system applications. No arbitrary
//! command lines, shell associations, activation of existing instances, or
//! claim of readiness from a successful spawn alone.
use anyhow::{ensure,Result,Context};
use crate::engine::ScopedApp;
use std::{cell::RefCell,process::{Child,Command,Stdio},time::{Instant,Duration},ffi::c_void,os::windows::{io::AsRawHandle,process::CommandExt}};
use serde_json::{Value,json};
type H=*mut c_void;
#[repr(C)] struct ProcEntry{size:u32,usage:u32,pid:u32,heap:usize,module:u32,threads:u32,parent:u32,priority:i32,flags:u32,name:[u16;260]}
#[link(name="kernel32")]extern "system"{
    fn GetSystemDirectoryW(buf:*mut u16,size:u32)->u32;
    fn CreateToolhelp32Snapshot(flags:u32,pid:u32)->H;
    fn Process32FirstW(h:H,p:*mut ProcEntry)->i32;
    fn Process32NextW(h:H,p:*mut ProcEntry)->i32;
    fn IsProcessInJob(process:H,job:H,result:*mut i32)->i32;
    fn GetCurrentProcess()->H;
    fn QueryFullProcessImageNameW(process:H,flags:u32,buf:*mut u16,size:*mut u32)->i32;
}
fn in_job(h:H)->Result<()>{
    let mut inside=0;ensure!(unsafe{IsProcessInJob(h,std::ptr::null_mut(),&mut inside)}!=0&&inside!=0,"scoped app requires supervised job");Ok(())
}
fn existing(name:&str)->Result<bool>{
    use std::os::windows::io::{FromRawHandle,OwnedHandle};
    let raw=unsafe{CreateToolhelp32Snapshot(2,0)};ensure!(!raw.is_null()&&raw as isize != -1,"process snapshot unavailable");
    let h=unsafe{OwnedHandle::from_raw_handle(raw)};let mut p:ProcEntry=unsafe{std::mem::zeroed()};p.size=std::mem::size_of::<ProcEntry>() as u32;
    ensure!(unsafe{Process32FirstW(h.as_raw_handle(),&mut p)}!=0,"process inventory unavailable");
    loop{
        let n=p.name.iter().position(|x|*x==0).unwrap_or(260);
        if String::from_utf16_lossy(&p.name[..n]).eq_ignore_ascii_case(name){return Ok(true)}
        if unsafe{Process32NextW(h.as_raw_handle(),&mut p)}==0{ensure!(std::io::Error::last_os_error().raw_os_error()==Some(18),"process inventory incomplete");return Ok(false)}
    }
}
struct OwnedApp(Child,Option<crate::windows_job::Job>);
impl Drop for OwnedApp{fn drop(&mut self){let _=self.0.kill();}}
thread_local!{static APPS:RefCell<Vec<OwnedApp>>=const{RefCell::new(Vec::new())};}
pub fn launch(app:ScopedApp)->Result<Value>{
    in_job(unsafe{GetCurrentProcess()})?;
    let name=match app{ScopedApp::CharacterMap=>"charmap.exe",ScopedApp::WindowsVersion=>"winver.exe",ScopedApp::Notepad=>"notepad.exe",ScopedApp::Calculator=>"calc.exe",ScopedApp::Paint=>"mspaint.exe"};
    // Legacy launchers can delegate to existing packaged applications. Only
    // disposable CI may probe these until activation ownership is verified.
    if matches!(app,ScopedApp::Notepad|ScopedApp::Calculator|ScopedApp::Paint){
        ensure!(std::env::var("GITHUB_ACTIONS").as_deref()==Ok("true")&&std::env::var("OPENDIVE_DISPOSABLE_WINDOWS_G2").as_deref()==Ok("1"),"legacy application probe requires disposable CI");
        let alternative=match app{ScopedApp::Calculator=>Some("CalculatorApp.exe"),ScopedApp::Paint=>Some("PaintApp.exe"),_=>None};
        if let Some(n)=alternative{ensure!(!existing(n)?,"existing packaged application instance");}
    }
    ensure!(!existing(name)?,"existing application instance; refusing to activate or reuse");
    let mut buf=[0u16;32768];let n=unsafe{GetSystemDirectoryW(buf.as_mut_ptr(),buf.len() as u32)};
    ensure!(n>0&&(n as usize)<buf.len(),"system directory unavailable");
    let dir=std::path::PathBuf::from(String::from_utf16(&buf[..n as usize])?);let exe=dir.join(name);
    ensure!(exe.is_file(),"system application unavailable");
    let before=crate::windows_discovery::inspect()?;ensure!(!before.truncated,"incomplete prelaunch inventory");
    let start=Instant::now();
    let delegated_image=match app{ScopedApp::Calculator=>Some("CalculatorApp.exe"),ScopedApp::Paint=>Some("PaintApp.exe"),_=>None};
    let mut cmd=Command::new(&exe);
    cmd.current_dir(&dir).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    // Only the legacy delegation probes need a distinct app-tree job.
    // Attach before the first instruction, never adopt an existing process.
    if delegated_image.is_some(){cmd.creation_flags(0x00000004);}
    let mut owned=OwnedApp(cmd.spawn().context("system application launch")?,None);
    in_job(owned.0.as_raw_handle())?;
    if delegated_image.is_some(){
        owned.1=Some(crate::windows_job::Job::attach(&owned.0)?);
        crate::windows_job::Job::resume_suspended(&owned.0)?;
    }
    let dispatch=start.elapsed().as_micros();
    let pid=owned.0.id();
    // Allow a slow hosted desktop to become ready; still bounded by the
    // existing 15-second worker action deadline. No dispatch timer change.
    let deadline=Instant::now()+Duration::from_secs(10);
    loop{
        let launcher_live=owned.0.try_wait()?.is_none();
        ensure!(launcher_live||owned.1.is_some(),"application exited or delegated launch; no success");
        let snapshot=crate::windows_discovery::inspect()?;ensure!(!snapshot.truncated,"incomplete postlaunch inventory");
        let mut matches=Vec::new();
        for w in snapshot.windows.into_iter().filter(|w|!w.name.is_empty()&&!before.windows.iter().any(|old|old.handle==w.handle)){
            if w.pid==pid&&launcher_live{
                let (p,created)=crate::windows_edit::process(pid)?;
                matches.push((w,p,created));continue
            }
            if let (Some(job),Some(image))=(&owned.1,delegated_image){
                // A broker-activated packaged app outside this exact nested
                // job is never adopted, targeted, or killed by OpenDive.
                let Ok((p,created))=crate::windows_edit::process(w.pid) else{continue};
                if !job.contains_process(&p)?{continue}
                let mut buf=[0u16;32768];let mut n=buf.len() as u32;
                ensure!(unsafe{QueryFullProcessImageNameW(p.as_raw_handle(),0,buf.as_mut_ptr(),&mut n)}!=0&&n>0&&(n as usize)<buf.len(),"owned descendant image identity unavailable");
                let path=std::path::PathBuf::from(String::from_utf16(&buf[..n as usize])?);
                if path.file_name().and_then(|n|n.to_str()).is_some_and(|n|n.eq_ignore_ascii_case(image)||n.eq_ignore_ascii_case(name)){
                    matches.push((w,p,created));
                }
            }
        }
        if matches.len()==1{
            let (window,p,created)=matches.pop().unwrap();
            crate::windows_edit::root_check(&window)?;
            ensure!(crate::windows_edit::process(window.pid)?.1==created,"application process identity changed");
            if let Some(job)=&owned.1{ensure!(job.contains_process(&p)?,"application escaped owned job");}
            let delegated=window.pid!=pid;
            APPS.with(|a|a.borrow_mut().push(owned));
            return Ok(json!({"verified":true,"adapter":"scoped_system_launch","window":window,"process_created":created,"dispatch_us":dispatch,"ready_us":start.elapsed().as_micros(),"lifetime":"supervised plan only","owned_descendant":delegated}));
        }
        ensure!(matches.len()<=1,"ambiguous application window");
        ensure!(Instant::now()<deadline,"application window not ready after 10 seconds; no owned matching window, external delegation unsupported");
        std::thread::sleep(Duration::from_millis(20));
    }
}
