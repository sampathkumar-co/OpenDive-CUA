//! Narrow native adapter for classic Win32 Edit controls. No arbitrary messages,
//! keyboard injection, button invocation, credentials or file dialogs.
#![cfg(windows)]
use anyhow::{ensure,Result};
use serde_json::{Value,json};
use crate::semantic::{Window,EditTarget};
use std::{ffi::c_void,os::windows::io::{FromRawHandle,OwnedHandle,AsRawHandle},time::Instant};
type H=*mut c_void;
#[repr(C)] struct FileTime{low:u32,high:u32}
#[link(name="kernel32")] extern "system"{
    fn OpenProcess(access:u32,inherit:i32,pid:u32)->H;
    fn GetProcessTimes(h:H,created:*mut FileTime,exit:*mut FileTime,kernel:*mut FileTime,user:*mut FileTime)->i32;
    fn WaitForSingleObject(h:H,ms:u32)->u32;
}
#[link(name="user32")] extern "system"{
    fn IsWindow(h:H)->i32;fn IsWindowVisible(h:H)->i32;fn IsWindowEnabled(h:H)->i32;fn IsWindowUnicode(h:H)->i32;fn GetAncestor(h:H,flags:u32)->H;
    fn GetWindowThreadProcessId(h:H,pid:*mut u32)->u32;
    fn GetClassNameW(h:H,buf:*mut u16,max:i32)->i32;
    fn GetParent(h:H)->H;fn IsChild(parent:H,child:H)->i32;
    fn GetDlgCtrlID(h:H)->i32;fn GetWindowLongPtrW(h:H,index:i32)->isize;
    fn EnumChildWindows(h:H,cb:unsafe extern "system" fn(H,isize)->i32,arg:isize)->i32;
    fn SendMessageTimeoutW(h:H,msg:u32,w:usize,l:isize,flags:u32,ms:u32,out:*mut usize)->isize;
}
pub(crate) fn hwnd(v:u64)->Result<H>{ensure!(v>0&&v<=usize::MAX as u64,"invalid HWND");Ok(v as usize as H)}
pub(crate) fn process(pid:u32)->Result<(OwnedHandle,u64)>{
    let h=unsafe{OpenProcess(0x00101000,0,pid)};ensure!(!h.is_null(),"open target process denied");
    let p=unsafe{OwnedHandle::from_raw_handle(h)};
    let mut a=FileTime{low:0,high:0};let mut b=FileTime{low:0,high:0};let mut c=FileTime{low:0,high:0};let mut d=FileTime{low:0,high:0};
    ensure!(unsafe{GetProcessTimes(h,&mut a,&mut b,&mut c,&mut d)}!=0,"process creation identity unavailable");
    ensure!(unsafe{WaitForSingleObject(h,0)}==258,"target process no longer live");
    Ok((p,(a.high as u64)<<32|a.low as u64))
}
fn class(h:H)->Result<String>{let mut b=[0u16;128];let n=unsafe{GetClassNameW(h,b.as_mut_ptr(),128)};ensure!(n>0&&n<127,"control class unavailable");Ok(String::from_utf16(&b[..n as usize])?)}
fn identify(root:&Window,h:H,created:u64)->Result<EditTarget>{
    let rh=hwnd(root.handle)?;
    ensure!(unsafe{IsWindow(h)!=0&&IsChild(rh,h)!=0&&IsWindowVisible(h)!=0&&IsWindowEnabled(h)!=0},"stale, hidden or disabled edit");
    let mut pid=0;let thread=unsafe{GetWindowThreadProcessId(h,&mut pid)};
    ensure!(pid==root.pid&&thread>0&&class(h)?.eq_ignore_ascii_case("Edit"),"not an approved classic Edit control");
    let style=unsafe{GetWindowLongPtrW(h,-16)} as u32;
    ensure!(style & (0x20|0x800)==0,"password or read-only edit denied");
    let parent=unsafe{GetParent(h)} as usize as u64;
    let t=EditTarget{root:root.clone(),handle:h as usize as u64,parent,thread,control_id:unsafe{GetDlgCtrlID(h)},process_created:created,multiline:style&4!=0};
    t.validate()?;Ok(t)
}
pub(crate) fn root_check(root:&Window)->Result<()>{
    crate::windows_discovery::revalidate_root(root)
}
fn send(h:H,msg:u32,w:usize,l:isize)->Result<usize>{
    let mut n=0;let start=Instant::now();
    // A slow UI thread can legitimately take longer to apply document text.
    // Keep observation deadlines short; give the *single* authorized write
    // up to 2 seconds. Never retry an uncertain mutation, and still require
    // identity and independent readback. The outer 15s deadline is unchanged.
    let timeout_ms=if msg==0x000c{2000}else{500};
    let ok=unsafe{SendMessageTimeoutW(h,msg,w,l,3,timeout_ms,&mut n)};
    if ok==0{
        let error=std::io::Error::last_os_error();
        let operation=match msg{0x000c=>"WM_SETTEXT",0x000d=>"WM_GETTEXT",0x000e=>"WM_GETTEXTLENGTH",_=>"unknown"};
        anyhow::bail!("native {operation} timed out or failed after {} us (Win32 {:?}); outcome uncertain",start.elapsed().as_micros(),error.raw_os_error());
    }
    Ok(n)
}
fn text(h:H)->Result<String>{
    let mut b=[0u16;2050];let n=send(h,0x000d,b.len(),b.as_mut_ptr() as isize)?;
    ensure!(n<=2048,"edit text exceeds bound");Ok(String::from_utf16(&b[..n])?)
}
struct Children{handles:Vec<H>,overflow:bool}
unsafe extern "system" fn collect(h:H,arg:isize)->i32{
    let s=&mut *(arg as *mut Children);
    if s.handles.len()>=256{s.overflow=true;return 0}
    s.handles.push(h);1
}
pub fn observe(root:&Window)->Result<Value>{
    root_check(root)?;let (p,created)=process(root.pid)?;let mut c=Children{handles:Vec::new(),overflow:false};
    unsafe{EnumChildWindows(hwnd(root.handle)?,collect,&mut c as *mut Children as isize);}
    ensure!(!c.overflow,"control inventory incomplete");
    let mut out=Vec::new();
    for h in c.handles{if let Ok(t)=identify(root,h,created){
        let value=text(h)?;ensure!(identify(root,h,created)?==t,"edit identity changed during observation");
        let selection=if unsafe{IsWindowUnicode(h)!=0}{selection_of(h).ok()}else{None};
        ensure!(identify(root,h,created)?==t,"edit changed during selection observation");
        out.push(json!({"target":t,"value":value,"selection":selection}));
        ensure!(out.len()<=32,"edit control budget exceeded");
    }}
    root_check(root)?;ensure!(unsafe{WaitForSingleObject(p.as_raw_handle(),0)}==258,"target process exited");
    Ok(json!({"verified":true,"adapter":"win32_classic_edit","controls":out}))
}
fn selection_of(h:H)->Result<[u16;2]>{
    let raw=send(h,0x00b0,0,0)? as u32; // EM_GETSEL
    ensure!(raw!=u32::MAX,"selection not representable");
    Ok([raw as u16,(raw>>16) as u16])
}
pub fn select_text(target:&EditTarget,expected:&str,before:[u16;2],op:&crate::semantic::EditSelection)->Result<Value>{
    target.validate()?;
    let (a,b)=op.from_selection(expected,before)?;
    let (p,created)=process(target.root.pid)?;
    let h=hwnd(target.handle)?;
    let check_live=||->Result<()>{
        root_check(&target.root)?;
        ensure!(created==target.process_created && unsafe{WaitForSingleObject(p.as_raw_handle(),0)==258 && IsWindowUnicode(h)!=0}
            &&identify(&target.root,h,created)?==*target,"stale edit identity");
        Ok(())
    };
    check_live()?;
    ensure!(before!=[a,b] && text(h)?==expected && selection_of(h)?==before,"edit selection precondition mismatch");
    check_live()?;
    let start=Instant::now();
    send(h,0x00b1,a as usize,b as isize)?; // EM_SETSEL, no keyboard or clipboard
    let dispatch=start.elapsed().as_micros();
    let verifying=Instant::now();
    let verify=||->Result<()>{
        check_live()?;
        ensure!(selection_of(h)?==[a,b] && text(h)?==expected,"selection or text changed");
        check_live()
    };
    verify().map_err(|e|anyhow::anyhow!("selection outcome uncertain: {e}"))?;
    Ok(json!({"verified":true,"adapter":"win32_edit_selection","selection":[a,b],"dispatch_us":dispatch,"verify_us":verifying.elapsed().as_micros()}))
}
pub fn set_text(target:&EditTarget,expected:&str,value:&str)->Result<Value>{
    target.validate()?;root_check(&target.root)?;let (p,created)=process(target.root.pid)?;
    ensure!(created==target.process_created,"stale process creation identity");
    let h=hwnd(target.handle)?;
    ensure!(identify(&target.root,h,created)?==*target,"stale edit selector");
    ensure!(text(h).map_err(|e|anyhow::anyhow!("edit precondition: {e}"))?==expected,"edit precondition mismatch");
    ensure!(target.multiline||!value.contains(['\r','\n']),"single-line edit cannot contain newline");
    let mut wide:Vec<u16>=value.encode_utf16().collect();wide.push(0);
    root_check(&target.root)?;ensure!(identify(&target.root,h,created)?==*target,"stale edit selector");
    ensure!(unsafe{WaitForSingleObject(p.as_raw_handle(),0)}==258,"target exited");
    let start=Instant::now();ensure!(send(h,0x000c,0,wide.as_ptr() as isize)?!=0,"set text failed");let _=send(h,0x00b9,1,0);let dispatch=start.elapsed().as_micros();
    root_check(&target.root)?;ensure!(identify(&target.root,h,created)?==*target,"target changed after dispatch; outcome uncertain");
    ensure!(text(h).map_err(|e|anyhow::anyhow!("edit post-dispatch readback: {e}"))?==value,"independent native readback mismatch");
    Ok(json!({"verified":true,"adapter":"win32_classic_edit","dispatch_us":dispatch,"value":value}))
}

// Native document observations do not require a UIA runtime ID. The
// approved HWND/class/thread/parent/process identity is verified separately.
// Only Unicode standard Edit and RichEdit classes, no generic message API.
fn document_identity(root:&Window,h:H,created:u64)->Result<crate::semantic::NativeDocumentTarget>{
    let rh=hwnd(root.handle)?;
    ensure!(unsafe{IsWindow(h)!=0&&IsChild(rh,h)!=0&&GetAncestor(h,2)==rh&&IsWindowVisible(h)!=0&&IsWindowEnabled(h)!=0&&IsWindowUnicode(h)!=0},"native document not a live Unicode child");
    let mut pid=0;let thread=unsafe{GetWindowThreadProcessId(h,&mut pid)};
    let class=class(h)?;
    ensure!(pid==root.pid&&thread>0&&crate::semantic::native_document_class(&class),"unsupported native document class or PID");
    let style=unsafe{GetWindowLongPtrW(h,-16)} as u32;
    ensure!(style&0x20==0,"password document denied");
    let t=crate::semantic::NativeDocumentTarget{root:root.clone(),process_created:created,handle:h as usize as u64,parent:unsafe{GetParent(h)} as usize as u64,thread,control_id:unsafe{GetDlgCtrlID(h)},class,multiline:style&4!=0,read_only:style&0x800!=0};
    t.validate()?;Ok(t)
}
pub fn document_controls(root:&Window)->Result<Value>{
    root_check(root)?;let(p,created)=process(root.pid)?;
    let mut c=Children{handles:Vec::new(),overflow:false};
    unsafe{EnumChildWindows(hwnd(root.handle)?,collect,&mut c as *mut Children as isize);}
    ensure!(!c.overflow,"native document inventory incomplete");
    let mut out=Vec::new();
    for h in c.handles{
        if let Ok(t)=document_identity(root,h,created){
            ensure!(document_identity(root,h,created)?==t,"document identity changed");
            out.push(t);ensure!(out.len()<=128,"native document result budget");
        }
    }
    root_check(root)?;ensure!(unsafe{WaitForSingleObject(p.as_raw_handle(),0)}==258,"document process exited");
    Ok(json!({"verified":true,"adapter":"win32_document_controls","authorization":"observation_only","controls":out,"content_read":false}))
}
pub fn read_document(t:&crate::semantic::NativeDocumentTarget)->Result<Value>{
    t.validate()?;root_check(&t.root)?;let(p,created)=process(t.root.pid)?;
    ensure!(created==t.process_created,"stale native document process");
    let h=hwnd(t.handle)?;
    let start=Instant::now();
    let read=||->Result<(usize,Vec<u16>)>{
        ensure!(document_identity(&t.root,h,created)?==*t,"stale native document identity");
        // WM_GETTEXT is system-marshalled. Refuse documents beyond the
        // documented RichEdit message range, rather than guessing length.
        let length=send(h,0x000e,0,0)?;ensure!(length<=65535,"native document length exceeds supported message range");
        let mut b=vec![0u16;2050];
        ensure!(document_identity(&t.root,h,created)?==*t,"native document changed before read");
        let n=send(h,0x000d,b.len(),b.as_mut_ptr() as isize)?;
        ensure!(n<=2049&&b[n]==0&&!b[..n].contains(&0),"invalid native document reply");
        ensure!(n>0||length==0,"native document returned unexpected empty content");
        ensure!(send(h,0x000e,0,0)?==length&&document_identity(&t.root,h,created)?==*t,"native document changed during read");
        b.truncate(n);Ok((length,b))
    };
    let first=read()?;let second=read()?;ensure!(first==second,"native document changed between observations");
    root_check(&t.root)?;ensure!(document_identity(&t.root,h,created)?==*t&&unsafe{WaitForSingleObject(p.as_raw_handle(),0)}==258,"document scope changed");
    let truncated=first.1.len()>2048||first.0>first.1.len();
    let mut n=first.1.len().min(2048);
    if n<first.1.len()&&n>0&&(0xd800..=0xdbff).contains(&first.1[n-1]){n-=1;}
    Ok(json!({"verified":true,"adapter":"win32_native_document_read","authorization":"observation_only","text":String::from_utf16(&first.1[..n])?,"truncated":truncated,"reported_length":first.0,"observation_us":start.elapsed().as_micros()}))
}

// Explicit full-buffer replacement; never saves a document. RichEdit may
// discard formatting, and that effect is part of the approved action.
pub fn replace_document(t:&crate::semantic::NativeDocumentTarget,expected:&str,value:&str,allow_format_loss:bool)->Result<Value>{
    crate::semantic::validate_native_document_replace(t,expected,value,allow_format_loss)?;
    let overall=Instant::now();root_check(&t.root)?;
    let(p,created)=process(t.root.pid)?;ensure!(created==t.process_created,"stale native document process");
    let h=hwnd(t.handle)?;
    let before=read_document(t)?;
    ensure!(before["truncated"]==false&&before["text"].as_str()==Some(expected),"native document precondition mismatch or truncated");
    let mut wide:Vec<u16>=value.encode_utf16().collect();wide.push(0);
    root_check(&t.root)?;ensure!(document_identity(&t.root,h,created)?==*t&&!t.read_only,"stale or read-only document selector");
    ensure!(unsafe{WaitForSingleObject(p.as_raw_handle(),0)}==258,"document process exited");
    let start=Instant::now();
    // Setting the text of a box with several lines tells its program nothing. Replacing it as typing does
    // reports the change, and keeps undo.
    let plain=t.class.eq_ignore_ascii_case("Edit")||t.class.to_lowercase().contains(".edit.");
    if plain{send(h,0x00b1,0,-1)?;send(h,0x00c2,1,wide.as_ptr() as isize)?;}
    else{ensure!(send(h,0x000c,0,wide.as_ptr() as isize)?!=0,"native document replacement failed; outcome uncertain");}
    // Otherwise the program would close without asking to save.
    let _=send(h,0x00b9,1,0);
    let done=Instant::now();
    let after=read_document(t).map_err(|e|anyhow::anyhow!("document replacement postcondition unavailable; outcome uncertain: {e}"))?;
    ensure!(after["truncated"]==false&&after["text"].as_str()==Some(value),"document replacement postcondition mismatch; outcome uncertain");
    ensure!(unsafe{WaitForSingleObject(p.as_raw_handle(),0)}==258,"document process exited; outcome uncertain");
    Ok(json!({"verified":true,"adapter":"win32_document_replace_plain_text","dispatch_us":done.duration_since(start).as_micros(),"prepare_us":start.duration_since(overall).as_micros(),"verify_us":done.elapsed().as_micros(),"text":value,"format_loss_authorized":allow_format_loss,"save_dispatched":false}))
}
