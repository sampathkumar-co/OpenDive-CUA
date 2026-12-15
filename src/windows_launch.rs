//! Only explicit, classic, session-scoped system applications. No arbitrary
//! command lines, shell associations, activation of existing instances, or
//! claim of readiness from a successful spawn alone.
use anyhow::{ensure,Result,Context};
use crate::engine::ScopedApp;
use std::{cell::RefCell,process::{Child,Command,Stdio},time::{Instant,Duration},ffi::c_void,os::windows::io::AsRawHandle};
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
struct OwnedApp(Child);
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
    let mut owned=OwnedApp(Command::new(&exe).current_dir(&dir).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().context("system application launch")?);
    in_job(owned.0.as_raw_handle())?;
    let dispatch=start.elapsed().as_micros();
    let pid=owned.0.id();
    // Allow a slow hosted desktop to become ready; still bounded by the
    // existing 15-second worker action deadline. No dispatch timer change.
    let deadline=Instant::now()+Duration::from_secs(10);
    loop{
        ensure!(owned.0.try_wait()?.is_none(),"application exited or delegated launch; no success");
        let snapshot=crate::windows_discovery::inspect()?;ensure!(!snapshot.truncated,"incomplete postlaunch inventory");
        let matches:Vec<_>=snapshot.windows.into_iter().filter(|w|w.pid==pid&&!w.name.is_empty()&&!before.windows.iter().any(|old|old.handle==w.handle)).collect();
        if matches.len()==1{
            let window=matches.into_iter().next().unwrap();
            crate::windows_edit::root_check(&window)?;
            let (_,created)=crate::windows_edit::process(pid)?;
            APPS.with(|a|a.borrow_mut().push(owned));
            return Ok(json!({"verified":true,"adapter":"scoped_system_launch","window":window,"process_created":created,"dispatch_us":dispatch,"ready_us":start.elapsed().as_micros(),"lifetime":"supervised plan only"}));
        }
        ensure!(matches.len()<=1,"ambiguous application window");
        ensure!(Instant::now()<deadline,"application window not ready after 10 seconds; same-PID visible window required");
        std::thread::sleep(Duration::from_millis(20));
    }
}
