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
    matches!(role,"application"|"frame"|"dialog"|"window"|"button"|"push button"|"toggle button"|"check box"|"radio button"|"menu"|"menu item"|"page tab")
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

#[cfg(test)]
mod fixture_tests{
    use super::*;
    use std::{io::{BufRead,BufReader},process::{Child,Command,Stdio},sync::mpsc,time::Duration};
    struct Fixture(Child);
    impl Drop for Fixture{fn drop(&mut self){let _=self.0.kill();let _=self.0.wait();}}
    fn application<'a>(api:&'a Api,pid:u32)->Result<Owned<'a>>{
        let root=api.root()?;let n=api.children(root.p)?;
        ensure!(n<=128,"application inventory truncated");
        let mut found=None;
        for i in 0..n{
            let app=api.child(root.p,i)?;
            if api.pid(app.p)?==pid{ensure!(found.is_none(),"duplicate application PID");found=Some(app);}
        }
        found.ok_or_else(||anyhow::anyhow!("fixture application absent"))
    }
    fn frame(api:&Api,app:&Owned<'_>,pid:u32,seq:u32)->Result<ControlFrame>{
        let mut f=ControlFrame{pid,sequence:seq,complete:true,nodes:Vec::new()};
        walk(api,app.p,Vec::new(),&mut f.nodes,&mut f.complete)?;
        ensure!(api.pid(app.p)?==pid,"application identity changed");
        f.validate()?;ensure!(f.complete,"incomplete fixture frame");Ok(f)
    }
    fn select<'a>(api:&'a Api,app:&Owned<'a>,expected:&Control)->Result<Owned<'a>>{
        ensure!(matches!(expected.role.as_str(),"button"|"push button")&&expected.label.is_some()&&!expected.path.is_empty(),"not an approved fixture button");
        let mut current=None;
        for &i in &expected.path{
            let parent=current.as_ref().map(|o:&Owned<'_>|o.p).unwrap_or(app.p);
            ensure!((i as usize)<api.children(parent)?,"stale path");
            current=Some(api.child(parent,i as usize)?);
        }
        let target=current.ok_or_else(||anyhow::anyhow!("missing target"))?;
        unsafe{(api.clear)(target.p);}
        ensure!(api.string(target.p,api.role,128)?==expected.role,"stale role");
        ensure!(Some(api.string(target.p,api.name,512)?)==expected.label,"stale label");
        Ok(target)
    }
    fn invoke_fixture_button(api:&Api,app:&Owned<'_>,pid:u32,expected:&Control)->Result<u128>{
        type GetIface=unsafe extern "C" fn(Obj)->Obj;
        type ActionName=unsafe extern "C" fn(Obj,c_int,*mut ErrPtr)->*mut c_char;
        type DoAction=unsafe extern "C" fn(Obj,c_int,*mut ErrPtr)->c_int;
        macro_rules! sym {($n:literal,$t:ty)=>{{
            let p=unsafe{libc::dlsym(api._lib,concat!($n,"\0").as_ptr().cast())};
            ensure!(!p.is_null(),"missing action ABI symbol: {}",$n);
            unsafe{std::mem::transmute::<*mut c_void,$t>(p)}
        }};}
        let get=sym!("atspi_accessible_get_action_iface",GetIface);
        let count=sym!("atspi_action_get_n_actions",GetInt);
        let name=sym!("atspi_action_get_action_name",ActionName);
        let invoke=sym!("atspi_action_do_action",DoAction);
        let target=select(api,app,expected)?;
        ensure!(api.pid(target.p)?==pid,"target PID differs");
        let raw=unsafe{get(target.p)};ensure!(!raw.is_null(),"button has no Action interface");
        let iface=Owned{api,p:raw};let mut e=null_mut();
        let n=unsafe{count(iface.p,&mut e)};api.error(e)?;ensure!(n==1,"fixture must expose exactly one action");
        e=null_mut();let label=unsafe{name(iface.p,0,&mut e)};
        let result=api.error(e).and_then(|_|{
            ensure!(!label.is_null(),"action name missing");
            let s=unsafe{CStr::from_ptr(label)}.to_str()?;
            ensure!(matches!(s,"click"|"press"|"activate"),"unexpected fixture action: {s}");Ok(())
        });
        if !label.is_null(){unsafe{(api.free)(label.cast())}}result?;
        // Re-resolve immediately before dispatch, require the same live proxy.
        let fresh=select(api,app,expected)?;
        ensure!(fresh.p==target.p&&api.pid(fresh.p)?==pid,"target changed before dispatch");
        let start=Instant::now();e=null_mut();
        let ok=unsafe{invoke(iface.p,0,&mut e)};
        let elapsed=start.elapsed().as_micros();api.error(e)?;
        ensure!(ok!=0,"fixture action reported failure");
        Ok(elapsed)
    }
    #[test]
    #[ignore="requires dedicated Xvfb/D-Bus GTK fixture; explicitly run by Linux G2 CI"]
    fn native_fixture_invocation(){
        let mut child=Fixture(Command::new("/usr/bin/python3").arg("tools/g2_gtk_fixture.py")
            .stdin(Stdio::null()).stdout(Stdio::piped()).spawn().unwrap());
        let pid=child.0.id();let out=child.0.stdout.take().unwrap();
        let (tx,rx)=mpsc::channel();
        std::thread::spawn(move||{for line in BufReader::new(out).lines(){match line{Ok(s)=>{if tx.send(s).is_err(){break;}},Err(_)=>break}}});
        assert_eq!(rx.recv_timeout(Duration::from_secs(10)).unwrap(),"READY");
        let _guard=SESSION.lock().unwrap();let session=Session::start().unwrap();let api=&session.api;
        let started=Instant::now();
        let app=loop{
            match application(api,pid){Ok(a)=>break a,Err(e)=>{assert!(started.elapsed()<Duration::from_secs(8),"{e:#}");std::thread::sleep(Duration::from_millis(100));}}
        };
        let mut times=Vec::new();let mut verified=Vec::new();
        let mut before=frame(api,&app,pid,1).unwrap();
        for trial in 0..20u32{
            let label=if trial==0{"Verify fixture".to_owned()}else{format!("Verified {trial}")};
            let matches:Vec<_>=before.nodes.iter().filter(|n|matches!(n.role.as_str(),"button"|"push button")&&n.label.as_deref()==Some(label.as_str())).collect();
            assert_eq!(matches.len(),1,"ambiguous fixture button");
            let expected=matches[0].clone();
            let mut stale=expected.clone();stale.label=Some("stale label".into());
            assert!(invoke_fixture_button(api,&app,pid,&stale).is_err());
            assert!(rx.try_recv().is_err(),"stale selector triggered action");
            let start=Instant::now();
            let native_us=invoke_fixture_button(api,&app,pid,&expected).unwrap();
            assert_eq!(rx.recv_timeout(Duration::from_secs(3)).unwrap(),format!("CLICK {}",trial+1));
            let after=frame(api,&app,pid,trial+2).unwrap();
            let mut changed=expected.clone();changed.label=Some(format!("Verified {}",trial+1));
            assert!(after.exact(&changed).is_ok(),"postcondition not observed");
            assert!(after.exact(&expected).is_err(),"old label still present");
            assert!(!serde_json::to_string(&after).unwrap().contains("PRIVATE_FIXTURE_CANARY_752"));
            times.push(native_us);verified.push(start.elapsed().as_micros());before=after;
        }
        assert!(rx.try_recv().is_err(),"extra invocation detected");
        let mut sorted=times.clone();sorted.sort_unstable();
        println!("G2_NATIVE_FIXTURE_RESULT {}",serde_json::json!({"trials":20,"verified":20,
            "stale_selectors_rejected":20,"unexpected_clicks":0,"dispatch_us":times,
            "dispatch_p95_us":sorted[18],"verified_us":verified,"scope":"single disposable GTK button; not gate qualification"}));
    }
}
