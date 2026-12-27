//! Native Win32 read-only discovery. No input injection, no launch, no shell.
//! Desktop brokers must independently pin targets before dispatch.
#![cfg(windows)]
use anyhow::{ensure,Result};
use crate::semantic::{Snapshot,Window,MAX_WINDOWS};
use std::ffi::c_void;
type Hwnd=*mut c_void;
#[link(name="user32")]
extern "system"{
    fn EnumWindows(callback:unsafe extern "system" fn(Hwnd,isize)->i32,param:isize)->i32;
    fn IsWindowVisible(hwnd:Hwnd)->i32;
    fn IsWindowEnabled(hwnd:Hwnd)->i32;
    fn GetLastActivePopup(hwnd:Hwnd)->Hwnd;
    fn IsWindow(hwnd:Hwnd)->i32;
    fn GetAncestor(hwnd:Hwnd,flags:u32)->Hwnd;
    fn GetWindowThreadProcessId(hwnd:Hwnd,pid:*mut u32)->u32;
    fn GetWindowTextW(hwnd:Hwnd,text:*mut u16,max:i32)->i32;
    fn GetClassNameW(hwnd:Hwnd,text:*mut u16,max:i32)->i32;
}
struct Context{snapshot:Snapshot,unstable:bool}
unsafe extern "system" fn collect(hwnd:Hwnd,param:isize)->i32{
    let ctx=&mut *(param as *mut Context);
    if IsWindowVisible(hwnd)==0{return 1;}
    if ctx.snapshot.windows.len()>=MAX_WINDOWS{ctx.snapshot.truncated=true;return 0;}
    let mut pid=0;
    let thread=GetWindowThreadProcessId(hwnd,&mut pid);
    if thread==0||pid==0{ctx.unstable=true;return 1;}
    let mut title=[0u16;513];
    let mut class=[0u16;257];
    // Only the start of a very long title counts. It does not stop work in other windows.
    let title_len=GetWindowTextW(hwnd,title.as_mut_ptr(),title.len() as i32).min(511);
    let class_len=GetClassNameW(hwnd,class.as_mut_ptr(),class.len() as i32);
    if title_len<0||class_len<=0||class_len as usize>=class.len()-1{
        ctx.unstable=true;return 1;
    }
    let mut after=0;
    if GetWindowThreadProcessId(hwnd,&mut after)!=thread||after!=pid||IsWindowVisible(hwnd)==0{
        ctx.unstable=true;return 1;
    }
    ctx.snapshot.windows.push(Window{handle:hwnd as usize as u64,pid,
        class:String::from_utf16_lossy(&class[..class_len as usize]),
        name:String::from_utf16_lossy(&title[..title_len as usize])});
    1
}
/// Child HWNDs can still accept targeted messages when a modal dialog
/// disables their owner. Refuse the write and require fresh popup discovery.
pub(crate) fn mutation_ready(root:&Window)->Result<()>{
    revalidate_root(root)?;
    let h=root.handle as usize as Hwnd;
    ensure!(unsafe{IsWindowEnabled(h)!=0},"disabled root, inspect active dialog before mutation");
    Ok(())
}
pub(crate) fn validate_popup(owner:&Window,popup:&Window,created:u64)->Result<()>{
    #[link(name="user32")]extern "system"{fn GetWindow(h:Hwnd,cmd:u32)->Hwnd;}
    ensure!(owner.pid==popup.pid && owner.handle!=popup.handle,"popup requires distinct same-process owner");
    let (_pin,start)=crate::windows_edit::process(popup.pid)?;
    ensure!(created==start,"popup process lifetime changed");
    revalidate_root(owner)?;
    mutation_ready(popup)?;
    let owner_hwnd=owner.handle as usize as Hwnd;
    if unsafe{IsWindowEnabled(owner_hwnd)==0}{
        ensure!(unsafe{GetLastActivePopup(owner_hwnd)} as usize as u64==popup.handle,"modal popup changed");
    }
    ensure!(unsafe{GetWindow(popup.handle as usize as Hwnd,4)} as usize as u64==owner.handle,"popup owner changed");
    Ok(())
}
pub fn inspect()->Result<Snapshot>{
    let mut ctx=Context{snapshot:Snapshot{windows:Vec::with_capacity(MAX_WINDOWS),truncated:false},unstable:false};
    let status=unsafe{EnumWindows(collect,&mut ctx as *mut Context as isize)};
    ensure!(status!=0||ctx.snapshot.truncated,"EnumWindows failed");
    // Partial observations are explicit and cannot be used for selection.
    ctx.snapshot.truncated|=ctx.unstable;
    ctx.snapshot.validate()?;
    Ok(ctx.snapshot)
}

// A bounded read-only graph of visible windows and their process identities.
// Process-parent and owner edges are observations, never activation ownership
// or permission to dispatch into another process.
pub fn graph()->Result<serde_json::Value>{
    use std::{collections::{BTreeMap,BTreeSet},os::windows::io::{AsRawHandle,FromRawHandle,OwnedHandle}};
    use serde_json::json;
    #[repr(C)] struct ProcEntry{size:u32,usage:u32,pid:u32,heap:usize,module:u32,threads:u32,parent:u32,priority:i32,flags:u32,name:[u16;260]}
    #[link(name="kernel32")]extern "system"{
        fn CreateToolhelp32Snapshot(flags:u32,pid:u32)->Hwnd;
        fn Process32FirstW(h:Hwnd,p:*mut ProcEntry)->i32;
        fn Process32NextW(h:Hwnd,p:*mut ProcEntry)->i32;
    }
    #[link(name="user32")]extern "system"{fn GetWindow(h:Hwnd,cmd:u32)->Hwnd;}
    let started=std::time::Instant::now();
    let snapshot=inspect()?;let pids:BTreeSet<_>=snapshot.windows.iter().map(|w|w.pid).collect();
    let mut pinned=BTreeMap::new();let mut unresolved=Vec::new();
    for pid in &pids{match crate::windows_edit::process(*pid){Ok((handle,created))=>{pinned.insert(*pid,(handle,created));},Err(_)=>unresolved.push(*pid)}}
    let raw=unsafe{CreateToolhelp32Snapshot(2,0)};
    ensure!(!raw.is_null()&&raw as isize!=-1,"process graph snapshot unavailable");
    let handle=unsafe{OwnedHandle::from_raw_handle(raw)};
    let mut row:ProcEntry=unsafe{std::mem::zeroed()};row.size=std::mem::size_of::<ProcEntry>() as u32;
    ensure!(unsafe{Process32FirstW(handle.as_raw_handle(),&mut row)}!=0,"process graph inventory unavailable");
    let mut parents=BTreeMap::new();let mut enumerated=0u32;
    loop{
        enumerated+=1;ensure!(enumerated<=65536,"process graph inventory budget");
        if pinned.contains_key(&row.pid){
            let n=row.name.iter().position(|x|*x==0).unwrap_or(260);
            parents.insert(row.pid,(row.parent,String::from_utf16_lossy(&row.name[..n])));
        }
        if unsafe{Process32NextW(handle.as_raw_handle(),&mut row)}==0{
            ensure!(std::io::Error::last_os_error().raw_os_error()==Some(18),"process graph enumeration incomplete");break
        }
    }
    let mut processes=Vec::new();
    for (pid,(_,created)) in &pinned{
        if let Some((parent,name))=parents.get(pid){
            let parent=pinned.get(parent).filter(|(_,pc)|*pc<*created).map(|(_,pc)|json!({"pid":parent,"process_created":pc}));
            processes.push(json!({"pid":pid,"process_created":created,"image_name":name,"observed_parent":parent}));
        }else{unresolved.push(*pid);}
    }
    let mut windows=Vec::new();let handles:BTreeSet<_>=snapshot.windows.iter().map(|w|w.handle).collect();
    for window in &snapshot.windows{
        if let Some((_,created))=pinned.get(&window.pid){
            let owner=unsafe{GetWindow(window.handle as usize as Hwnd,4)} as usize as u64;
            let hwnd=window.handle as usize as Hwnd;
            let active=unsafe{GetLastActivePopup(hwnd)} as usize as u64;
            // A routing hint only. A modal target still requires a fresh
            // approved scope, identity, direct ownership and enabled state.
            let popup=snapshot.windows.iter().find(|w|w.handle==active&&w.pid==window.pid&&active!=window.handle);
            windows.push(json!({"window":window,"process_created":created,
                "enabled":unsafe{IsWindowEnabled(hwnd)!=0},"last_active_popup":popup.map(|w|w.handle),"observed_owner":if handles.contains(&owner){Some(owner)}else{None},"owner_unresolved":owner!=0&&!handles.contains(&owner)}));
        }
    }
    let fresh=inspect()?;
    let stable=!snapshot.truncated&&!fresh.truncated&&snapshot.windows.len()==fresh.windows.len()&&snapshot.windows.iter().all(|w|fresh.windows.contains(w));
    for (pid,(_,created)) in &pinned{
        if crate::windows_edit::process(*pid).map(|(_,x)|x).ok()!=Some(*created){unresolved.push(*pid);}
    }
    unresolved.sort_unstable();unresolved.dedup();
    Ok(json!({"verified":true,"adapter":"win32_window_graph","windows":windows,"processes":processes,"unresolved_pids":unresolved,"snapshot_stable":stable,"graph_complete":stable&&unresolved.is_empty(),"authorization":"observation_only","observation_us":started.elapsed().as_micros()}))
}

 /// After a change: still the same window, whatever its title says by now. Many programs
 /// mark unsaved changes there.
 pub(crate) fn same_root(expected:&Window)->Result<Window>{
     ensure!(expected.handle<=usize::MAX as u64,"invalid root handle");
     let h=expected.handle as usize as Hwnd;
     ensure!(unsafe{IsWindow(h)!=0&&GetAncestor(h,2)==h&&IsWindowVisible(h)!=0},"stale or non-root window");
     let mut ctx=Context{snapshot:Snapshot{windows:Vec::with_capacity(1),truncated:false},unstable:false};
     unsafe{collect(h,&mut ctx as *mut Context as isize);}
     ensure!(!ctx.unstable&&!ctx.snapshot.truncated,"approved root identity changed");
     let now=ctx.snapshot.windows.pop().filter(|now|now.handle==expected.handle&&now.pid==expected.pid&&now.class==expected.class);
     now.ok_or_else(||anyhow::anyhow!("approved root identity changed"))
 }
 // Revalidate a previously selected exact root without depending on unrelated
 // desktop windows. Initial inventories still reject incomplete selection.
 pub(crate) fn revalidate_root(expected:&Window)->Result<()>{
     Snapshot{windows:vec![expected.clone()],truncated:false}.validate()?;
     ensure!(expected.handle<=usize::MAX as u64,"invalid root handle");
     let h=expected.handle as usize as Hwnd;
     ensure!(unsafe{IsWindow(h)!=0&&GetAncestor(h,2)==h&&IsWindowVisible(h)!=0},"stale or non-root window");
     let mut ctx=Context{snapshot:Snapshot{windows:Vec::with_capacity(1),truncated:false},unstable:false};
     unsafe{collect(h,&mut ctx as *mut Context as isize);}
     ensure!(!ctx.unstable&&!ctx.snapshot.truncated&&ctx.snapshot.windows.len()==1&&ctx.snapshot.windows[0]==*expected,"approved root identity changed");
     ensure!(unsafe{IsWindow(h)!=0&&GetAncestor(h,2)==h&&IsWindowVisible(h)!=0},"root changed during verification");
     Ok(())
 }
