//! Native read-only Linux accessibility observation using the installed libatspi ABI.
//! No new Cargo dependency; libraries are loaded only after desktop consent.
//! One session is reused across a bounded series in a supervised process.
#![cfg(target_os="linux")]
use anyhow::{bail,ensure,Result};
use libc::{c_char,c_int,c_void};
use std::{ffi::CStr,ptr::null_mut,sync::Mutex,time::Instant};
use crate::controls::{Control,ControlFrame,MAX_NODES,MAX_DEPTH,MAX_SAMPLES};
type Obj=*mut c_void;
type ErrPtr=*mut c_void;
type GetInt=unsafe extern "C" fn(Obj,*mut ErrPtr)->c_int;
type GetString=unsafe extern "C" fn(Obj,*mut ErrPtr)->*mut c_char;
type GetChild=unsafe extern "C" fn(Obj,c_int,*mut ErrPtr)->Obj;
type GetPid=unsafe extern "C" fn(Obj,*mut ErrPtr)->u32;
type Free=unsafe extern "C" fn(Obj);
static SESSION:Mutex<()>=Mutex::new(());
struct Api{
    _lib:Obj,init:unsafe extern "C" fn()->c_int,exit:unsafe extern "C" fn()->c_int,
    timeout:unsafe extern "C" fn(c_int,c_int),desktop:unsafe extern "C" fn(c_int)->Obj,
    count:GetInt,child:GetChild,pid:GetPid,role:GetString,name:GetString,
    clear:Free,unref:Free,free:Free,error_free:Free,
}
impl Api{
    fn load()->Result<Self>{
        let lib=unsafe{libc::dlopen(c"libatspi.so.0".as_ptr(),libc::RTLD_NOW|libc::RTLD_LOCAL)};
        ensure!(!lib.is_null(),"AT-SPI runtime unavailable (install libatspi2.0-0)");
        macro_rules! sym {($name:literal,$ty:ty)=>{{
            let p=unsafe{libc::dlsym(lib,concat!($name,"\0").as_ptr().cast())};
            if p.is_null(){bail!("required AT-SPI symbol unavailable: {}",$name);}
            unsafe{std::mem::transmute::<*mut c_void,$ty>(p)}
        }};}
        // Retain the library for process lifetime; GLib may retain internal references.
        Ok(Self{_lib:lib,init:sym!("atspi_init",unsafe extern "C" fn()->c_int),
            exit:sym!("atspi_exit",unsafe extern "C" fn()->c_int),
            timeout:sym!("atspi_set_timeout",unsafe extern "C" fn(c_int,c_int)),
            desktop:sym!("atspi_get_desktop",unsafe extern "C" fn(c_int)->Obj),
            count:sym!("atspi_accessible_get_child_count",GetInt),
            child:sym!("atspi_accessible_get_child_at_index",GetChild),
            pid:sym!("atspi_accessible_get_process_id",GetPid),
            role:sym!("atspi_accessible_get_role_name",GetString),
            name:sym!("atspi_accessible_get_name",GetString),
            clear:sym!("atspi_accessible_clear_cache",Free),
            unref:sym!("g_object_unref",Free),free:sym!("g_free",Free),error_free:sym!("g_error_free",Free)})
    }
    fn error(&self,e:ErrPtr)->Result<()>{
        if !e.is_null(){unsafe{(self.error_free)(e)};bail!("AT-SPI remote method failed");}Ok(())
    }
    fn root(&self)->Result<Owned<'_>>{
        let p=unsafe{(self.desktop)(0)};ensure!(!p.is_null(),"accessible desktop unavailable");Ok(Owned{api:self,p})
    }
    fn children(&self,p:Obj)->Result<usize>{
        unsafe{(self.clear)(p);}
        let mut e=null_mut();let n=unsafe{(self.count)(p,&mut e)};self.error(e)?;
        ensure!(n>=0,"invalid accessibility child count");Ok(n as usize)
    }
    fn child(&self,p:Obj,i:usize)->Result<Owned<'_>>{
        let mut e=null_mut();let q=unsafe{(self.child)(p,i as c_int,&mut e)};
        if let Err(err)=self.error(e){if !q.is_null(){unsafe{(self.unref)(q)}};return Err(err);}
        ensure!(!q.is_null(),"accessible child disappeared");Ok(Owned{api:self,p:q})
    }
    fn pid(&self,p:Obj)->Result<u32>{
        let mut e=null_mut();let n=unsafe{(self.pid)(p,&mut e)};self.error(e)?;ensure!(n>0,"invalid accessible pid");Ok(n)
    }
    fn string(&self,p:Obj,f:GetString,limit:usize)->Result<String>{
        let mut e=null_mut();let s=unsafe{f(p,&mut e)};
        let r=self.error(e).and_then(|_|{
            ensure!(!s.is_null(),"accessible string unavailable");
            let bytes=unsafe{CStr::from_ptr(s)}.to_bytes();
            ensure!(bytes.len()<=limit,"accessible string exceeds budget");
            Ok(std::str::from_utf8(bytes)?.to_owned())
        });
        if !s.is_null(){unsafe{(self.free)(s.cast())}}r
    }
}
struct Owned<'a>{api:&'a Api,p:Obj}
impl Drop for Owned<'_>{fn drop(&mut self){unsafe{(self.api.unref)(self.p)}}}
struct Session{api:Api}
impl Session{
    fn start()->Result<Self>{
        ensure!(std::env::var_os("DBUS_SESSION_BUS_ADDRESS").is_some(),"no explicit desktop session bus");
        let api=Api::load()?;
        let status=unsafe{(api.init)()};ensure!(status==0||status==1,"AT-SPI initialization failed: {status}");
        unsafe{(api.timeout)(250,500)};
        Ok(Self{api})
    }
}
impl Drop for Session{fn drop(&mut self){unsafe{(self.api.exit)();}}}
fn safe_label_role(role:&str)->bool{
    matches!(role,"application"|"frame"|"dialog"|"window"|"push button"|"toggle button"|"check box"|"radio button"|"menu"|"menu item"|"page tab")
}
fn walk(api:&Api,p:Obj,path:Vec<u32>,nodes:&mut Vec<Control>,complete:&mut bool)->Result<()>{
    if nodes.len()>=MAX_NODES||path.len()>MAX_DEPTH{*complete=false;return Ok(());}
    unsafe{(api.clear)(p);}
    let role=api.string(p,api.role,128)?;
    // No Text, Value, EditableText, password names or unrestricted label collection.
    let label=if safe_label_role(&role){Some(api.string(p,api.name,512)?)}else{None};
    nodes.push(Control{path:path.clone(),role,label});
    let n=api.children(p)?;
    for i in 0..n{
        if nodes.len()>=MAX_NODES||path.len()>=MAX_DEPTH{*complete=false;break;}
        let child=api.child(p,i)?;let mut next=path.clone();next.push(i as u32);
        walk(api,child.p,next,nodes,complete)?;
    }
    Ok(())
}
pub fn inventory()->Result<serde_json::Value>{
    let _lock=SESSION.lock().map_err(|_|anyhow::anyhow!("AT-SPI session poisoned"))?;
    let s=Session::start()?;let api=&s.api;let root=api.root()?;
    let n=api.children(root.p)?;ensure!(n<=128,"application inventory truncated");
    let mut applications=Vec::new();
    for i in 0..n{
        let app=api.child(root.p,i)?;
        applications.push(serde_json::json!({"pid":api.pid(app.p)?,"name":api.string(app.p,api.name,512)?}));
    }
    Ok(serde_json::json!({"verified":true,"adapter":"linux_atspi_read_only","applications":applications}))
}
pub fn observe(pid:u32,samples:u8)->Result<serde_json::Value>{
    ensure!(pid>0&&(1..=MAX_SAMPLES).contains(&samples),"invalid observation scope");
    let _lock=SESSION.lock().map_err(|_|anyhow::anyhow!("AT-SPI session poisoned"))?;
    let s=Session::start()?;let api=&s.api;
    let mut frames=Vec::new();let mut timings=Vec::new();
    for seq in 1..=samples{
        let start=Instant::now();let root=api.root()?;
        let n=api.children(root.p)?;ensure!(n<=128,"application inventory truncated");
        let mut target=None;
        for i in 0..n{
            let app=api.child(root.p,i)?;
            if api.pid(app.p)?==pid{ensure!(target.is_none(),"ambiguous application PID");target=Some(app);}
        }
        let target=target.ok_or_else(||anyhow::anyhow!("target application absent"))?;
        let mut frame=ControlFrame{pid,sequence:seq as u32,complete:true,nodes:Vec::new()};
        walk(api,target.p,Vec::new(),&mut frame.nodes,&mut frame.complete)?;
        ensure!(api.pid(target.p)?==pid,"application changed during observation");
        frame.validate()?;
        ensure!(frame.complete,"control observation truncated");
        timings.push(start.elapsed().as_micros());frames.push(frame);
    }
    Ok(serde_json::json!({"verified":true,"adapter":"linux_atspi_read_only","session_initializations":1,
        "frames":frames,"observation_us":timings}))
}
