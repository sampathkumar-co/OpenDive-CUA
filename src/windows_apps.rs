//! Read-only installed catalog and window identity, plus explicit packaged
//! activation. Activation may reuse an existing app; it never grants ownership,
//! terminates it, focuses a different window, or authorizes later input.
use anyhow::{ensure,Result,Context};
use serde_json::{json,Value};
use crate::{app_identity::{AppIdentity,query_valid},semantic::Window};
use std::{ffi::{c_char,c_void},os::windows::io::{AsRawHandle,OwnedHandle},time::{Duration,Instant}};
#[repr(C)]
#[derive(Clone)]
struct Row{name:[u16;513],id:[u16;513],target:[u16;1025]}
extern "C"{
 fn od_app_catalog(q:*const u16,exact:u32,out:*mut Row,cap:u32,count:*mut u32,truncated:*mut u32,skipped:*mut u32)->*const c_char;
 fn od_app_open(id:*const u16)->*const c_char;
 fn od_window_raise(handle:usize,pid:u32)->*const c_char;
 fn od_app_activate(id:*const u16,pid:*mut u32)->*const c_char;
}
#[link(name="kernel32")]extern "system"{
 fn GetApplicationUserModelId(h:*mut c_void,len:*mut u32,id:*mut u16)->i32;
 fn QueryFullProcessImageNameW(h:*mut c_void,flags:u32,name:*mut u16,len:*mut u32)->i32;
 fn WaitForSingleObject(h:*mut c_void,ms:u32)->u32;
 fn GetCurrentThreadId()->u32;fn GetTickCount()->u32;
}
#[link(name="user32")]extern "system"{
 fn GetForegroundWindow()->*mut c_void;fn SetForegroundWindow(h:*mut c_void)->i32;fn IsWindow(h:*mut c_void)->i32;fn IsHungAppWindow(h:*mut c_void)->i32;
 fn GetWindowThreadProcessId(h:*mut c_void,pid:*mut u32)->u32;fn AttachThreadInput(from:u32,to:u32,on:i32)->i32;fn GetLastInputInfo(info:*mut [u32;2])->i32;
 fn GetAncestor(h:*mut c_void,flags:u32)->*mut c_void;fn IsWindowEnabled(h:*mut c_void)->i32;fn GetAsyncKeyState(key:i32)->i16;fn SendInput(count:u32,inputs:*const c_void,size:i32)->u32;
}
#[link(name="advapi32")]extern "system"{
 fn OpenProcessToken(process:*mut c_void,access:u32,token:*mut *mut c_void)->i32;
 fn GetTokenInformation(token:*mut c_void,class:u32,out:*mut u32,size:u32,needed:*mut u32)->i32;
}
/// Whether a program runs as administrator. Windows may refuse to say, which it does then.
fn elevated(h:&OwnedHandle)->bool{
 let mut token=std::ptr::null_mut();
 if unsafe{OpenProcessToken(h.as_raw_handle(),8,&mut token)}==0{return std::io::Error::last_os_error().raw_os_error()==Some(5);}
 let token=unsafe{<OwnedHandle as std::os::windows::io::FromRawHandle>::from_raw_handle(token)};
 let(mut on,mut needed)=(0u32,0u32);
 unsafe{GetTokenInformation(token.as_raw_handle(),20,&mut on,4,&mut needed)!=0&&on!=0}
}
/// Whether this window no longer exists.
pub(crate) fn gone(window:u64)->bool{unsafe{IsWindow(window as usize as *mut c_void)==0}}
/// The window that has the keyboard.
pub(crate) fn keyboard()->Option<u64>{let h=unsafe{GetForegroundWindow()};(!h.is_null()).then_some(h as usize as u64)}
/// The program that has the keyboard.
pub(crate) fn keyboard_of()->Option<u32>{let mut pid=0;unsafe{GetWindowThreadProcessId(GetForegroundWindow(),&mut pid);}(pid!=0).then_some(pid)}
/// Whether a window belongs to another one, such as its dialog, or keeps it from being used.
pub(crate) fn belongs(window:u64,to:u64)->bool{
 let(window,to)=(window as usize as *mut c_void,to as usize as *mut c_void);
 unsafe{GetAncestor(window,3)==GetAncestor(to,3)||IsWindowEnabled(to)==0}
}
/// Whether the user clicked since this was last asked.
fn clicked()->bool{[1,2,4].into_iter().fold(false,|any,button|unsafe{GetAsyncKeyState(button)}!=0||any)}
/// What the keyboard is used for right before a step.
pub(crate) fn before_step()->Option<u64>{let _=clicked();keyboard()}
/// How long nobody has typed or clicked.
pub(crate) fn idle_for()->std::time::Duration{
 let mut last=[8u32,0];
 if unsafe{GetLastInputInfo(&mut last)}==0{return std::time::Duration::MAX;}
 std::time::Duration::from_millis(unsafe{GetTickCount()}.wrapping_sub(last[1]).into())
}
/// A step took the keyboard away while the user was typing somewhere else. What they type next
/// must not land in the program that Live works in, so it goes back at once.
/// A menu command clicks by itself, so after one that says nothing about the user.
pub(crate) fn after_step(before:Option<u64>,pid:u32,operator:Option<u32>,menu:bool){
 let Some(before)=before else{return;};
 let(mut last,mut other)=([8u32,0],0);
 unsafe{GetWindowThreadProcessId(before as usize as *mut c_void,&mut other);}
 if operator==Some(other){return;}
 if !menu&&(clicked()||unsafe{GetLastInputInfo(&mut last)==0||GetTickCount().wrapping_sub(last[1])>=1500}){return;}
 return_to(before,pid,false);
}
/// Give the keyboard back to the window that had it, if a step moved it to the program `pid`
/// and the user did not touch anything in the last moment. It is a courtesy and may fail.
pub(crate) fn give_back(before:u64,pid:u32){return_to(before,pid,true);}
fn return_to(before:u64,pid:u32,idle:bool){
 unsafe{
  let(now,old)=(GetForegroundWindow(),before as usize as *mut c_void);
  let(mut owner,mut other)=(0,0);
  if now.is_null()||now==old||IsWindow(old)==0||IsHungAppWindow(now)!=0||IsHungAppWindow(old)!=0{return;}
  let thread=GetWindowThreadProcessId(now,&mut owner);GetWindowThreadProcessId(old,&mut other);
  if owner!=pid||other==pid{return;}
  let mut last=[8u32,0];
  if idle&&(GetLastInputInfo(&mut last)==0||GetTickCount().wrapping_sub(last[1])<700){return;}
  let me=GetCurrentThreadId();
  let joined=thread!=me&&AttachThreadInput(me,thread,1)!=0;
  // Often Windows lets only the program with the latest input do this.
  // A mouse event that moves nothing and presses nothing makes that this one.
  if SetForegroundWindow(old)==0{let nothing=[0u64;5];SendInput(1,nothing.as_ptr().cast(),40);
   // A menu that is just closing holds the keyboard a moment longer.
   for _ in 0..6{if SetForegroundWindow(old)!=0||GetForegroundWindow()!=now{break;}std::thread::sleep(std::time::Duration::from_millis(40));}}
  if joined{AttachThreadInput(me,thread,0);}
 }
}
fn check(p:*const c_char)->Result<()>{
 if !p.is_null(){anyhow::bail!("{}",unsafe{std::ffi::CStr::from_ptr(p)}.to_string_lossy());}Ok(())
}
fn wide(s:&str)->Vec<u16>{s.encode_utf16().chain(std::iter::once(0)).collect()}
fn decode(s:&[u16])->Result<String>{let end=s.iter().position(|x|*x==0).context("unterminated catalog field")?;Ok(String::from_utf16(&s[..end])?)}
/// The program file behind a Start menu entry, if that is what it is.
fn program(target:&str)->Option<String>{let path=target.to_lowercase();(path.get(1..3)==Some(":\\")&&path.ends_with(".exe")&&!path.ends_with("\\msiexec.exe")).then_some(path)}
fn catalog(q:&str,exact:bool)->Result<(Vec<AppIdentity>,bool,u32)>{let(apps,_,truncated,skipped)=catalog_programs(q,exact)?;Ok((apps,truncated,skipped))}
fn catalog_programs(q:&str,exact:bool)->Result<(Vec<AppIdentity>,Vec<Option<String>>,bool,u32)>{
 if !exact{query_valid(q)?;}else{ensure!(!q.is_empty()&&q.encode_utf16().count()<=512&&!q.chars().any(char::is_control),"invalid exact app id");}
 let q=wide(q);let mut rows=vec![Row{name:[0;513],id:[0;513],target:[0;1025]};64];let(mut count,mut truncated,mut skipped)=(0,0,0);
 check(unsafe{od_app_catalog(q.as_ptr(),u32::from(exact),rows.as_mut_ptr(),64,&mut count,&mut truncated,&mut skipped)})?;
 ensure!(count<=64&&truncated<=1,"catalog result budget");
 let (mut apps,mut programs)=(Vec::new(),Vec::new());
 for r in &rows[..count as usize]{
  let app=AppIdentity{name:decode(&r.name)?,app_id:decode(&r.id)?};app.validate()?;apps.push(app);programs.push(program(&decode(&r.target)?));
 }
 Ok((apps,programs,truncated!=0,skipped))
}
pub fn discover(q:&str)->Result<Value>{
 let start=Instant::now();let(apps,programs,truncated,skipped)=catalog_programs(q,false)?;
 Ok(json!({"verified":true,"adapter":"windows_apps_folder","apps":apps,"programs":programs,"truncated":truncated,"unresolved_catalog_items":skipped,"authorization":"observation_only","complete_installed_software_inventory":false,"observation_us":start.elapsed().as_micros()}))
}
fn identity(h:&OwnedHandle)->Result<Option<String>>{
 let mut buf=[0u16;513];let mut len=buf.len() as u32;
 let code=unsafe{GetApplicationUserModelId(h.as_raw_handle(),&mut len,buf.as_mut_ptr())};
 if code==15703{return Ok(None);} // APPMODEL_ERROR_NO_APPLICATION
 ensure!(code==0&&len>0&&len as usize<=buf.len(),"process application identity unavailable ({})",code);
 Ok(Some(decode(&buf)?))
}
fn image_path(h:&OwnedHandle)->Result<std::path::PathBuf>{
 let mut buf=vec![0u16;32768];let mut n=buf.len() as u32;
 ensure!(unsafe{QueryFullProcessImageNameW(h.as_raw_handle(),0,buf.as_mut_ptr(),&mut n)}!=0&&n>0&&(n as usize)<buf.len(),"process image unavailable");
 Ok(std::path::PathBuf::from(String::from_utf16(&buf[..n as usize])?))
}
/// The whole path tells programs with equal file names apart.
fn image_full(h:&OwnedHandle)->Result<String>{Ok(image_path(h)?.to_str().context("process image path unavailable")?.to_lowercase())}
fn image(h:&OwnedHandle)->Result<String>{
 let path=image_path(h)?;
 Ok(path.file_name().and_then(|p|p.to_str()).context("process image name unavailable")?.to_owned())
}
fn live(h:&OwnedHandle)->Result<()>{ensure!(unsafe{WaitForSingleObject(h.as_raw_handle(),0)}==258,"application process exited");Ok(())}
pub fn window_identity(root:&Window)->Result<Value>{
 crate::windows_edit::root_check(root)?;
 let(h,created)=crate::windows_edit::process(root.pid)?;
 let own=crate::windows_edit::process(std::process::id()).is_ok_and(|(own,_)|elevated(&own));
 let high=!own&&elevated(&h);
 let (pid,process_created,app_id,image_name,path,hosted)=if root.class=="ApplicationFrameWindow"{
  let value=crate::windows_hosted::discover(root)?;
  let scope:crate::semantic::HostedScope=serde_json::from_value(value["scope"].clone())?;
  let(child,child_created)=crate::windows_edit::process(scope.child.pid)?;
  ensure!(scope.child_created==child_created&&scope.host_created==created,"hosted identity changed");
  let app_id=identity(&child)?;let name=image(&child)?;let path=image_full(&child)?;
  live(&child)?;crate::windows_hosted::verify(&scope)?;
  (scope.child.pid,child_created,app_id,name,path,Some(scope))
 }else{(root.pid,created,identity(&h)?,image(&h)?,image_full(&h)?,None)};
 crate::windows_edit::root_check(root)?;live(&h)?;
 Ok(json!({"verified":true,"window":root,"root_process_created":created,"pid":pid,"process_created":process_created,"app_id":app_id,"image_name":image_name,"image_path":path,"elevated":high,"hosted":hosted,"authorization":"observation_only","owned_process":false}))
}
/// Open an ordinary Start menu program and wait for its window. The window must belong to
/// the very file that the Start menu names. Nothing is ended if that fails.
/// Show a window above the others without giving it the keyboard.
pub fn raise(window:&Window,created:u64)->Result<Value>{
 crate::windows_edit::root_check(window)?;
 let(_process,now)=crate::windows_edit::process(window.pid)?;
 ensure!(now==created,"stale window process");
 check(unsafe{od_window_raise(usize::try_from(window.handle)?,window.pid)})?;
 Ok(json!({"verified":true}))
}
pub fn open(app:&AppIdentity)->Result<Value>{
 app.validate()?;
 let(matches,programs,truncated,_)=catalog_programs(&app.app_id,true)?;
 ensure!(!truncated&&matches.len()==1&&matches[0]==*app,"installed identity absent, changed or ambiguous");
 let path=programs[0].clone().context("this Start menu entry is not an ordinary program")?;
 let before=crate::windows_discovery::inspect()?;ensure!(!before.truncated,"incomplete snapshot of open windows");
 let start=Instant::now();
 check(unsafe{od_app_open(wide(&app.app_id).as_ptr())})?;
 let deadline=start+Duration::from_secs(20);let mut previous=None;
 loop{
  ensure!(Instant::now()<deadline,"it was started, but no window of it appeared in time");
  std::thread::sleep(Duration::from_millis(150));
  let snapshot=crate::windows_discovery::inspect()?;
  let found=snapshot.windows.iter().filter(|w|!w.name.is_empty()&&!w.class.to_lowercase().contains("splash")&&!before.windows.iter().any(|old|old.handle==w.handle))
   .find_map(|w|window_identity(w).ok().filter(|identity|identity["image_path"].as_str()==Some(path.as_str())));
  // It counts once it stays as it is.
  if found.is_some()&&found==previous{
   return Ok(json!({"verified":true,"adapter":"start_menu_open","application":app,"scope_proposal":found,"ready_us":start.elapsed().as_micros(),"owned_process":false}));
  }
  previous=found;
 }
}
pub fn activate(app:&AppIdentity,allow_existing:bool)->Result<Value>{
 app.packaged_id()?;ensure!(allow_existing,"activation may reuse existing application; explicit acknowledgement required");
 let (matches,truncated,_)=catalog(&app.app_id,true)?;
 ensure!(!truncated&&matches.len()==1&&matches[0]==*app,"installed identity absent, changed or ambiguous");
 let before=crate::windows_discovery::inspect()?;
 ensure!(!before.truncated,"incomplete pre-activation snapshot");
 let start=Instant::now();let mut pid=0;
 check(unsafe{od_app_activate(wide(&app.app_id).as_ptr(),&mut pid)})?;
 let activation_us=start.elapsed().as_micros();
 let verified=(||->Result<Value>{
  let(h,created)=crate::windows_edit::process(pid)?;
  ensure!(identity(&h)?.as_deref()==Some(app.app_id.as_str()),"activated PID application identity mismatch");
  let deadline=Instant::now()+Duration::from_secs(8);
  let mut previous = None;
  loop {
   ensure!(Instant::now()<deadline,"no stable verified application window");
   live(&h)?;
   let snapshot=crate::windows_discovery::inspect()?;
   let mut found=Vec::new();
   if !snapshot.truncated {
    for root in &snapshot.windows {
     // A UWP CoreWindow can appear briefly at the top level before
     // reparenting. Verify it through the stable ApplicationFrameWindow.
     if root.class=="Windows.UI.Core.CoreWindow" {continue;}
     let new_root = !before.windows.iter().any(|old| old.handle==root.handle);
     if !new_root && root.pid!=pid && root.class!="ApplicationFrameWindow" {continue;}
     let Ok(v)=window_identity(root) else {continue};
     if v["app_id"].as_str()!=Some(app.app_id.as_str()) {continue;}
     let direct=v["pid"].as_u64()==Some(pid as u64);
     if direct {
      ensure!(v["process_created"].as_u64()==Some(created),"activation process changed");
     } else if !new_root {continue;}
     found.push((root,v,direct));
    }
   }
   ensure!(found.len()<=1,"activated application window ambiguous");
   let mut current=None;
   if let Some((root,window,direct))=found.pop() {
    // Packaged apps may route a new window to another instance. Never
    // infer a handoff from a title, executable name or existing HWND.
    if previous.as_ref()==Some(&window) {
     let target_pid=u32::try_from(window["pid"].as_u64().context("missing target pid")?)?;
     let (target,stamp)=crate::windows_edit::process(target_pid)?;
     ensure!(window["process_created"].as_u64()==Some(stamp),"window process changed");
     ensure!(identity(&target)?.as_deref()==Some(app.app_id.as_str()),"window app changed");
     ensure!(direct || image_path(&target)?==image_path(&h)?,"handoff executable mismatch");
     ensure!(window_identity(root)?==window,"window changed during verification");
     live(&target)?;
     live(&h)?;
     ensure!(Instant::now()<deadline,"activation verification timed out");
     let route=if direct {"activation_pid"} else {"new_window_same_app"};
     return Ok(json!({"verified":true,"adapter":"packaged_application_activation","application":app,"scope_proposal":window,"activation_pid":pid,"window_match":route,"activation_us":activation_us,"ready_us":start.elapsed().as_micros(),"may_have_reused_existing":true,"owned_process":false,"authorization":"activation_only","input_dispatched":false,"task_completed":false,"automatic_cleanup":false}));
    }
    current=Some(window);
   }
   previous=current;
   std::thread::sleep(Duration::from_millis(100));
  }
 })();
 verified.map_err(|e|anyhow::anyhow!("activation attempted; returned_pid={pid}; outcome uncertain: {e:#}; no process will be terminated or automatically controlled"))
}
