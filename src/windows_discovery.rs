//! Native Win32 read-only discovery. No input injection, no launch, no shell.
//! A future persistent UI Automation COM adapter is still needed for G2.
#![cfg(windows)]
use anyhow::{ensure,Result};
use crate::semantic::{Snapshot,Window,MAX_WINDOWS};
use std::ffi::c_void;
type Hwnd=*mut c_void;
#[link(name="user32")]
extern "system"{
    fn EnumWindows(callback:unsafe extern "system" fn(Hwnd,isize)->i32,param:isize)->i32;
    fn IsWindowVisible(hwnd:Hwnd)->i32;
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
    let title_len=GetWindowTextW(hwnd,title.as_mut_ptr(),title.len() as i32);
    let class_len=GetClassNameW(hwnd,class.as_mut_ptr(),class.len() as i32);
    if title_len<0||class_len<=0||title_len as usize>=title.len()-1||class_len as usize>=class.len()-1{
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
pub fn inspect()->Result<Snapshot>{
    let mut ctx=Context{snapshot:Snapshot{windows:Vec::with_capacity(MAX_WINDOWS),truncated:false},unstable:false};
    let status=unsafe{EnumWindows(collect,&mut ctx as *mut Context as isize)};
    ensure!(status!=0||ctx.snapshot.truncated,"EnumWindows failed");
    // Partial observations are explicit and cannot be used for selection.
    ctx.snapshot.truncated|=ctx.unstable;
    ctx.snapshot.validate()?;
    Ok(ctx.snapshot)
}

 // For an already approved exact HWND, independently verify only that root.
 // Global discovery still rejects incomplete inventories; unrelated window
 // churn must not invalidate identity checks of a previously selected root.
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
