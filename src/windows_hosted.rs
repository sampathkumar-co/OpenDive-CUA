//! Explicit host-child boundary for packaged Windows apps.
//! Never traverse arbitrary foreign-process UIA subtrees.
use anyhow::{ensure,Result};
use crate::semantic::{Window,HostedScope};
use crate::windows_edit::{hwnd,process,root_check};
use serde_json::{json,Value};
use std::ffi::c_void;
type H=*mut c_void;
#[link(name="user32")]extern "system"{
    fn EnumChildWindows(h:H,cb:unsafe extern "system" fn(H,isize)->i32,param:isize)->i32;
    fn IsWindow(h:H)->i32;fn IsWindowVisible(h:H)->i32;fn IsWindowEnabled(h:H)->i32;
    fn IsChild(parent:H,child:H)->i32;fn GetAncestor(h:H,flag:u32)->H;
    fn GetWindowThreadProcessId(h:H,pid:*mut u32)->u32;
    fn GetClassNameW(h:H,buf:*mut u16,len:i32)->i32;
    fn GetWindowTextW(h:H,buf:*mut u16,len:i32)->i32;
}
fn identify(h:H)->Result<Window>{
    let mut pid=0;ensure!(unsafe{IsWindow(h)!=0&&IsWindowVisible(h)!=0&&GetWindowThreadProcessId(h,&mut pid)!=0}&&pid>0,"host child not visible/live");
    let mut cls=[0u16;257];let mut title=[0u16;513];
    let n=unsafe{GetClassNameW(h,cls.as_mut_ptr(),257)};
    let m=unsafe{GetWindowTextW(h,title.as_mut_ptr(),513)}.min(511);
    ensure!(n>0&&n<256&&m>=0&&m<512,"invalid hosted window labels");
    Ok(Window{handle:h as usize as u64,pid,class:String::from_utf16(&cls[..n as usize])?,name:String::from_utf16(&title[..m as usize])?})
}
pub fn verify(s:&HostedScope)->Result<()>{
    s.validate()?;root_check(&s.host)?;
    let h=hwnd(s.host.handle)?;let c=hwnd(s.child.handle)?;
    ensure!(unsafe{IsChild(h,c)!=0&&GetAncestor(c,2)==h},"hosted child escaped approved root");
    ensure!(identify(c)?==s.child,"hosted child identity changed");
    ensure!(process(s.host.pid)?.1==s.host_created&&process(s.child.pid)?.1==s.child_created,"hosted process identity changed");
    Ok(())
}
/// After a change: the same host and child, whatever their titles say by now.
pub(crate) fn same(s:&HostedScope)->Result<HostedScope>{
    let host=crate::windows_discovery::same_root(&s.host)?;
    let (h,c)=(hwnd(s.host.handle)?,hwnd(s.child.handle)?);
    ensure!(unsafe{IsChild(h,c)!=0&&GetAncestor(c,2)==h},"hosted child escaped approved root");
    let child=identify(c)?;
    ensure!(child.handle==s.child.handle&&child.pid==s.child.pid&&child.class==s.child.class,"hosted child identity changed");
    let now=HostedScope{host,child,..s.clone()};
    ensure!(process(now.host.pid)?.1==s.host_created&&process(now.child.pid)?.1==s.child_created,"hosted process identity changed");
    Ok(now)
}
pub(crate) fn mutation_ready(scope:&HostedScope)->Result<()>{
    verify(scope)?;
    crate::windows_discovery::mutation_ready(&scope.host)?;
    ensure!(unsafe{IsWindowEnabled(hwnd(scope.child.handle)?)!=0},
        "disabled hosted child, inspect active dialog before mutation");
    Ok(())
}
struct Children{items:Vec<H>,overflow:bool}
unsafe extern "system" fn collect(h:H,arg:isize)->i32{
    let s=&mut *(arg as *mut Children);
    if s.items.len()>=256{s.overflow=true;return 0} s.items.push(h);1
}
pub fn discover(host:&Window)->Result<Value>{
    root_check(host)?;ensure!(host.class=="ApplicationFrameWindow","unsupported host");
    let (_,created)=process(host.pid)?;let mut c=Children{items:Vec::new(),overflow:false};
    unsafe{EnumChildWindows(hwnd(host.handle)?,collect,&mut c as *mut Children as isize);}
    ensure!(!c.overflow,"hosted child enumeration incomplete");
    let mut candidates=Vec::new();
    for h in c.items{
        if let Ok(child)=identify(h){
            if child.class=="Windows.UI.Core.CoreWindow"&&child.pid!=host.pid{
                let (_,child_created)=process(child.pid)?;
                let s=HostedScope{host:host.clone(),host_created:created,child,child_created};verify(&s)?;candidates.push(s);
            }
        }
    }
    ensure!(candidates.len()==1,"expected exactly one visible CoreWindow child");
    Ok(json!({"verified":true,"adapter":"win32_hosted_scope","scope":candidates.remove(0)}))
}
