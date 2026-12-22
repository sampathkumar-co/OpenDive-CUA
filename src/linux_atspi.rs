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
#[repr(C)] struct GErrorHeader{domain:u32,code:c_int,message:*const c_char}
type GetInt=unsafe extern "C" fn(Obj,*mut ErrPtr)->c_int;
type GetString=unsafe extern "C" fn(Obj,*mut ErrPtr)->*mut c_char;
type GetChild=unsafe extern "C" fn(Obj,c_int,*mut ErrPtr)->Obj;
type GetPid=unsafe extern "C" fn(Obj,*mut ErrPtr)->u32;
type Free=unsafe extern "C" fn(Obj);
static SESSION:Mutex<()>=Mutex::new(());
#[derive(Debug)]
struct ChildDisappeared;
impl std::fmt::Display for ChildDisappeared{
    fn fmt(&self,f:&mut std::fmt::Formatter<'_>)->std::fmt::Result{f.write_str("accessible child disappeared")}
}
impl std::error::Error for ChildDisappeared{}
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
        if !e.is_null(){let (domain,code)=unsafe{let p=&*e.cast::<GErrorHeader>();(p.domain,p.code)};unsafe{(self.error_free)(e)};bail!("AT-SPI remote method failed (domain {domain}, code {code})");}Ok(())
    }
    fn root(&self)->Result<Owned<'_>>{
        let p=unsafe{(self.desktop)(0)};ensure!(!p.is_null(),"accessible desktop unavailable");Ok(Owned{api:self,p})
    }
    fn children(&self,p:Obj)->Result<usize>{
        // Only retry a read-only, transient negative count. Never retry a
        // mutation, a remote error, or an uncertain dispatch outcome.
        for attempt in 0..3{
            unsafe{(self.clear)(p);}
            let mut e=null_mut();let n=unsafe{(self.count)(p,&mut e)};self.error(e)?;
            if n>=0{return Ok(n as usize);}
            eprintln!("AT-SPI negative child count before dispatch: attempt {}",attempt+1);
            if attempt<2{std::thread::sleep(std::time::Duration::from_millis(10));}
        }
        bail!("invalid accessibility child count after bounded observation retries")
    }
    fn child(&self,p:Obj,i:usize)->Result<Owned<'_>>{
        let mut e=null_mut();let q=unsafe{(self.child)(p,i as c_int,&mut e)};
        if let Err(err)=self.error(e){if !q.is_null(){unsafe{(self.unref)(q)}};return Err(err);}
        if q.is_null(){return Err(ChildDisappeared.into());}Ok(Owned{api:self,p:q})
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
    fn start()->Result<Self>{Self::start_with_timeout(250,500)}
    fn start_with_timeout(timeout:c_int,startup:c_int)->Result<Self>{
        ensure!(std::env::var_os("DBUS_SESSION_BUS_ADDRESS").is_some(),"no explicit desktop session bus");
        let api=Api::load()?;
        let status=unsafe{(api.init)()};ensure!(status==0||status==1,"AT-SPI initialization failed: {status}");
        unsafe{(api.timeout)(timeout,startup)};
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
pub(crate) struct ReadSession {
    session:Session,
    _lock:std::sync::MutexGuard<'static,()>,
}
impl ReadSession {
    pub(crate) fn start()->Result<Self>{
        let lock=SESSION.lock().map_err(|_|anyhow::anyhow!("AT-SPI session poisoned"))?;
        Ok(Self{session:Session::start()?,_lock:lock})
    }
pub(crate) fn inventory(&self)->Result<serde_json::Value>{
    let api=&self.session.api;let root=api.root()?;
    let n=api.children(root.p)?;ensure!(n<=128,"application inventory truncated");
    let mut applications=Vec::new();
    for i in 0..n{
        let app=api.child(root.p,i)?;
        applications.push(serde_json::json!({"pid":api.pid(app.p)?,"name":api.string(app.p,api.name,512)?}));
    }
    Ok(serde_json::json!({"verified":true,"observation_complete":true,"window_identity_verified":false,
        "effect_verified":false,"adapter":"linux_atspi_read_only","applications":applications}))
}
pub(crate) fn observe(&self,pid:u32,samples:u8)->Result<serde_json::Value>{
    ensure!(pid>0&&(1..=MAX_SAMPLES).contains(&samples),"invalid observation scope");
    let api=&self.session.api;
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

}
pub fn inventory()->Result<serde_json::Value>{ReadSession::start()?.inventory()}
pub fn observe(pid:u32,samples:u8)->Result<serde_json::Value>{ReadSession::start()?.observe(pid,samples)}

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
        ensure!(matches!(expected.role.as_str(),"button"|"push button"|"check box"|"toggle button")&&expected.label.is_some()&&!expected.path.is_empty(),"not an approved fixture action control");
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
        let _guard=SESSION.lock().unwrap();let session=Session::start_with_timeout(1000,1000).unwrap();let api=&session.api;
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
    // These text operations are test-only, bound to a fixture we launched.
    // The production adapter never reads Text or invokes EditableText.
    // Fixture-only retained text interfaces. A fresh complete path/PID/role/
    // name check against the retained proxy is required before every mutation.
    type FixtureSetText=unsafe extern "C" fn(Obj,*const c_char,*mut ErrPtr)->c_int;
    type FixtureGetText=unsafe extern "C" fn(Obj,c_int,c_int,*mut ErrPtr)->*mut c_char;
    struct PreparedText<'a>{
        target:Owned<'a>,edit:Owned<'a>,text:Owned<'a>,
        set:FixtureSetText,read:FixtureGetText,
    }
    // Test-only, bounded observation restart. Never retries a dispatch,
    // remote error, identity mismatch, or uncertain postcondition.
    fn restart_read<T>(mut read:impl FnMut()->Result<T>)->Result<T>{
        for attempt in 0..3{
            match read(){
                Ok(v)=>return Ok(v),
                Err(e) if e.downcast_ref::<ChildDisappeared>().is_some()&&attempt<2=>{
                    eprintln!("G2_ATSPI_OBSERVATION_RESTART attempt={} reason=child_disappeared",attempt+1);
                    std::thread::sleep(std::time::Duration::from_millis(10));
                },
                Err(e)=>return Err(e),
            }
        }
        unreachable!()
    }
    #[test]
    fn observation_restart_is_bounded_and_only_for_disappeared_child(){
        let mut n=0;
        let out=restart_read(||{n+=1;if n<3{Err(ChildDisappeared.into())}else{Ok(7)}}).unwrap();
        assert_eq!((n,out),(3,7));
        n=0;
        assert!(restart_read(||->Result<()>{n+=1;Err(ChildDisappeared.into())}).is_err());
        assert_eq!(n,3);
        n=0;
        assert!(restart_read(||->Result<()>{n+=1;anyhow::bail!("stale identity")}).is_err());
        assert_eq!(n,1);
    }
    fn resolve_prepared_text<'a>(api:&'a Api,app:&Owned<'a>,pid:u32,path:&[u32],name:&str)->Result<Owned<'a>>{
        restart_read(||resolve_text_once(api,app,pid,path,name))
    }
    fn resolve_text_once<'a>(api:&'a Api,app:&Owned<'a>,pid:u32,path:&[u32],name:&str)->Result<Owned<'a>>{
        ensure!(!path.is_empty()&&path.len()<=MAX_DEPTH,"invalid text path");
        let mut current=None;
        for &i in path{
            let parent=current.as_ref().map(|o:&Owned<'_>|o.p).unwrap_or(app.p);
            ensure!((i as usize)<api.children(parent)?,"stale text path");
            current=Some(api.child(parent,i as usize)?);
        }
        let target=current.ok_or_else(||anyhow::anyhow!("missing text target"))?;
        unsafe{(api.clear)(target.p);}
        let role=api.string(target.p,api.role,128)?;
        ensure!(matches!(role.as_str(),"text"|"entry"),"not a permitted text role");
        let actual_pid=api.pid(target.p)?;let actual_name=api.string(target.p,api.name,512)?;
        ensure!(actual_pid==pid&&actual_name==name,"stale text identity: pid_match={}, name_match={}",actual_pid==pid,actual_name==name);
        Ok(target)
    }
    fn prepare_text<'a>(api:&'a Api,app:&Owned<'a>,pid:u32,path:&[u32],name:&str)->Result<PreparedText<'a>>{
        type GetIface=unsafe extern "C" fn(Obj)->Obj;
        macro_rules! sym {($n:literal,$t:ty)=>{{
            let p=unsafe{libc::dlsym(api._lib,concat!($n,"\0").as_ptr().cast())};
            ensure!(!p.is_null(),"missing fixture text ABI: {}",$n);
            unsafe{std::mem::transmute::<*mut c_void,$t>(p)}
        }};}
        let target=resolve_prepared_text(api,app,pid,path,name)?;
        let get_edit=sym!("atspi_accessible_get_editable_text_iface",GetIface);
        let get_read=sym!("atspi_accessible_get_text_iface",GetIface);
        let edit=unsafe{get_edit(target.p)};ensure!(!edit.is_null(),"EditableText missing");
        let edit=Owned{api,p:edit};
        let text=unsafe{get_read(target.p)};ensure!(!text.is_null(),"Text missing");
        let text=Owned{api,p:text};
        Ok(PreparedText{target,edit,text,set:sym!("atspi_editable_text_set_text_contents",FixtureSetText),read:sym!("atspi_text_get_text",FixtureGetText)})
    }
    fn fixture_text_prepared(api:&Api,app:&Owned<'_>,pid:u32,path:&[u32],name:&str,value:&str,prepared:&PreparedText<'_>)->Result<u128>{
        ensure!(value.len()<=256,"fixture value too large");
        let value_c=std::ffi::CString::new(value)?;
        let phase=Instant::now();
        let fresh=resolve_prepared_text(api,app,pid,path,name)?;
        ensure!(fresh.p==prepared.target.p,"retained text target replaced");
        let revalidate_us=phase.elapsed().as_micros();
        let mut e=null_mut();let start=Instant::now();
        let ok=unsafe{(prepared.set)(prepared.edit.p,value_c.as_ptr(),&mut e)};
        let elapsed=start.elapsed().as_micros();api.error(e)?;ensure!(ok!=0,"text set failed");
        let read_start=Instant::now();e=null_mut();
        let raw=unsafe{(prepared.read)(prepared.text.p,0,-1,&mut e)};
        let result=api.error(e).and_then(|_|{
            ensure!(!raw.is_null(),"text verification missing");
            ensure!(unsafe{CStr::from_ptr(raw)}.to_str()?==value,"text readback mismatch");Ok(())
        });
        if !raw.is_null(){unsafe{(api.free)(raw.cast())}}result?;
        println!("G2_TEXT_PHASE {}",serde_json::json!({"name":name,"resolve_us":0,"interface_us":0,"revalidate_us":revalidate_us,"dispatch_us":elapsed,"readback_us":read_start.elapsed().as_micros(),"oracle_only":false,"prepared":true}));
        Ok(elapsed)
    }
    fn fixture_text(api:&Api,app:&Owned<'_>,pid:u32,path:&[u32],name:&str,value:&str,oracle_only:bool)->Result<u128>{
        type GetIface=unsafe extern "C" fn(Obj)->Obj;
        type SetText=unsafe extern "C" fn(Obj,*const c_char,*mut ErrPtr)->c_int;
        type GetText=unsafe extern "C" fn(Obj,c_int,c_int,*mut ErrPtr)->*mut c_char;
        macro_rules! sym {($n:literal,$t:ty)=>{{
            let p=unsafe{libc::dlsym(api._lib,concat!($n,"\0").as_ptr().cast())};
            ensure!(!p.is_null(),"missing fixture text ABI: {}",$n);
            unsafe{std::mem::transmute::<*mut c_void,$t>(p)}
        }};}
        let resolve=||resolve_prepared_text(api,app,pid,path,name);
        ensure!(value.len()<=256,"fixture value too large");
        let phase=Instant::now();let target=resolve()?;let resolve_us=phase.elapsed().as_micros();let phase=Instant::now();
        let get_edit=sym!("atspi_accessible_get_editable_text_iface",GetIface);
        let get_read=sym!("atspi_accessible_get_text_iface",GetIface);
        let set=sym!("atspi_editable_text_set_text_contents",SetText);
        let read=sym!("atspi_text_get_text",GetText);
        // A missing interface is a read-side failure. Re-observe only the
        // exact same live accessible before dispatch; never replay a write.
        let mut attempt=0;
        let (edit,text)=loop{
            let fresh=resolve()?;
            ensure!(fresh.p==target.p,"text target replaced before interface acquisition");
            let e=unsafe{get_edit(fresh.p)};
            let t=unsafe{get_read(fresh.p)};
            let e=(!e.is_null()).then(||Owned{api,p:e});
            let t=(!t.is_null()).then(||Owned{api,p:t});
            match (e,t){
                (Some(e),Some(t))=>break (e,t),
                _=>{
                    ensure!(attempt<2,"EditableText or Text missing after bounded observation");
                    attempt+=1;
                    eprintln!("G2_ATSPI_INTERFACE_RESTART attempt={attempt} phase=before_dispatch");
                    std::thread::sleep(Duration::from_millis(10));
                }
            }
        };
        let interface_us=phase.elapsed().as_micros();let phase=Instant::now();
        let fresh=resolve()?;ensure!(fresh.p==target.p,"text target replaced");let revalidate_us=phase.elapsed().as_micros();
        let value_c=std::ffi::CString::new(value)?;
        let mut e=null_mut();let start=Instant::now();
        let ok=unsafe{set(edit.p,value_c.as_ptr(),&mut e)};
        let elapsed=start.elapsed().as_micros();api.error(e)?;ensure!(ok!=0,"text set failed");
        let read_start=Instant::now();
        if !oracle_only{
        e=null_mut();let raw=unsafe{read(text.p,0,-1,&mut e)};
        let result=api.error(e).and_then(|_|{
            ensure!(!raw.is_null(),"text verification missing");
            ensure!(unsafe{CStr::from_ptr(raw)}.to_str()?==value,"text readback mismatch");Ok(())
        });
        if !raw.is_null(){unsafe{(api.free)(raw.cast())}}result?;
        }
        // This only records dispatch, never verified success. Both modes must
        // pass the separate fixture application's full-state oracle below.
        println!("G2_TEXT_PHASE {}",serde_json::json!({"name":name,"resolve_us":resolve_us,"interface_us":interface_us,"revalidate_us":revalidate_us,"dispatch_us":elapsed,"readback_us":read_start.elapsed().as_micros(),"oracle_only":oracle_only}));
        Ok(elapsed)
    }
    #[test]
    #[ignore="real private GTK fixture required; explicitly invoked in CI"]
    fn native_multi_control_fixture(){
        use std::io::Write;
        let oracle_only=std::env::var("OPENDIVE_G2_ORACLE_ONLY").as_deref()==Ok("1");
        let prepared_mode=std::env::var("OPENDIVE_G2_PREPARED").as_deref()==Ok("1");
        assert!(!(oracle_only&&prepared_mode));
        let mut child=Fixture(Command::new("/usr/bin/python3").arg("tools/g2_multi_fixture.py")
            .stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap());
        let pid=child.0.id();let out=child.0.stdout.take().unwrap();let mut input=child.0.stdin.take().unwrap();
        let (tx,rx)=mpsc::channel();
        std::thread::spawn(move||{for line in BufReader::new(out).lines(){match line{Ok(s)=>{if tx.send(s).is_err(){break;}},Err(_)=>break}}});
        assert_eq!(rx.recv_timeout(Duration::from_secs(10)).unwrap(),"READY");
        let _guard=SESSION.lock().unwrap();let session=Session::start_with_timeout(1000,1000).unwrap();let api=&session.api;
        let started=Instant::now();
        let app=loop{
            match application(api,pid){Ok(a)=>break a,Err(e)=>{assert!(started.elapsed()<Duration::from_secs(8),"{e:#}");std::thread::sleep(Duration::from_millis(100));}}
        };
        let initial_frame_start=Instant::now();let f=frame(api,&app,pid,1).unwrap();
        let initial_frame_us=initial_frame_start.elapsed().as_micros();
        assert!(f.nodes.iter().any(|n|n.role=="frame"&&n.label.as_deref()==Some("OpenDive multi fixture")),"launch readiness missing");
        let choose=|name:&str|->Control{
            let m:Vec<_>=f.nodes.iter().filter(|n|n.label.as_deref()==Some(name)).collect();
            assert_eq!(m.len(),1,"ambiguous control {name}");m[0].clone()
        };
        let button=choose("Count action");
        let check=choose("Option");
        // Enumerate only the launched fixture's non-password text candidates.
        let text_candidates:Vec<_>=f.nodes.iter().filter(|n|matches!(n.role.as_str(),"text"|"entry")).collect();
        assert_eq!(text_candidates.len(),2,"expected two non-password text controls: {f:?}");
        let mut paths=std::collections::HashMap::new();
        for n in text_candidates{
            let mut p=None;
            for &i in &n.path{
                let parent=p.as_ref().map(|o:&Owned<'_>|o.p).unwrap_or(app.p);
                p=Some(api.child(parent,i as usize).unwrap());
            }
            let p=p.unwrap();
            paths.insert(api.string(p.p,api.name,512).unwrap(),n.path.clone());
        }
        let single=paths.get("Single line").expect("entry missing");
        let multi=paths.get("Multi line").expect("text area missing");
        // Record cold, read-only initialization of both text interfaces. This
        // must not be mistaken for free work or omitted from first-task cost.
        let prepare_start=Instant::now();
        for path in [single,multi]{
            let mut p=None;
            for &i in path.iter(){let parent=p.as_ref().map(|o:&Owned<'_>|o.p).unwrap_or(app.p);p=Some(api.child(parent,i as usize).unwrap());}
            let p=p.unwrap();
            type GetIface=unsafe extern "C" fn(Obj)->Obj;
            type GetText=unsafe extern "C" fn(Obj,c_int,c_int,*mut ErrPtr)->*mut c_char;
            let iface=unsafe{libc::dlsym(api._lib,c"atspi_accessible_get_text_iface".as_ptr())};
            let read=unsafe{libc::dlsym(api._lib,c"atspi_text_get_text".as_ptr())};
            assert!(!iface.is_null()&&!read.is_null());
            let iface:GetIface=unsafe{std::mem::transmute(iface)};let read:GetText=unsafe{std::mem::transmute(read)};
            let role=api.string(p.p,api.role,128).unwrap();assert!(matches!(role.as_str(),"text"|"entry")&&api.pid(p.p).unwrap()==pid);
            let raw=unsafe{iface(p.p)};assert!(!raw.is_null());let text=Owned{api,p:raw};let mut e=null_mut();
            let raw=unsafe{read(text.p,0,-1,&mut e)};api.error(e).unwrap();assert!(!raw.is_null());
            assert_eq!(unsafe{CStr::from_ptr(raw)}.to_bytes(),b"");unsafe{(api.free)(raw.cast());}
        }
        let prepared=if prepared_mode{Some((prepare_text(api,&app,pid,single,"Single line").unwrap(),prepare_text(api,&app,pid,multi,"Multi line").unwrap()))}else{None};
        let text_prepare_us=prepare_start.elapsed().as_micros();
        let edit_text=|path:&[u32],name:&str,value:&str|->Result<u128>{
            if let Some((a,b))=prepared.as_ref(){
                let retained=if path==single.as_slice(){a}else{ensure!(path==multi.as_slice(),"unapproved text path");b};
                fixture_text_prepared(api,&app,pid,path,name,value,retained)
            }else{fixture_text(api,&app,pid,path,name,value,oracle_only)}
        };
        println!("G2_COLD_PROFILE {}",serde_json::json!({"initial_frame_us":initial_frame_us,"read_only_text_prepare_us":text_prepare_us}));
        let mut expected=serde_json::json!({"count":0,"checked":false,"single":"","multi":"","password":"PRIVATE_MULTI_CANARY"});
        let mut times=Vec::new();let mut verified_us=Vec::new();let mut per_class=std::collections::BTreeMap::new();
        let state=|input:&mut std::process::ChildStdin|->serde_json::Value{
            input.write_all(b"STATE\n").unwrap();input.flush().unwrap();
            serde_json::from_str(&rx.recv_timeout(Duration::from_secs(3)).unwrap()).unwrap()
        };
        assert_eq!(state(&mut input),expected);
        for round in 0..30u32{
            for (kind,value) in [("button",String::new()),("check_on",String::new()),("single",format!("row-{round}-é")),("multi",format!("first {round}\nsecond λ")),("check_off",String::new())]{
                let start=Instant::now();let mut negative_us=0;
                let us=match kind{
                    "button"=>{
                        let negative_start=Instant::now();let mut stale=button.clone();stale.label=Some("not present".into());
                        assert!(invoke_fixture_button(api,&app,pid,&stale).is_err());
                        assert_eq!(state(&mut input),expected);negative_us=negative_start.elapsed().as_micros();
                        let t=invoke_fixture_button(api,&app,pid,&button).unwrap();
                        expected["count"]=serde_json::json!(round+1);t
                    }
                    "check_on"|"check_off"=>{
                        let t=invoke_fixture_button(api,&app,pid,&check).unwrap();
                        expected["checked"]=serde_json::json!(kind=="check_on");t
                    }
                    "single"=>{
                        let negative_start=Instant::now();assert!(edit_text(single,"wrong control",&value).is_err());
                        assert_eq!(state(&mut input),expected);negative_us=negative_start.elapsed().as_micros();
                        let t=edit_text(single,"Single line",&value).unwrap();
                        expected["single"]=serde_json::json!(value);t
                    }
                    "multi"=>{
                        let t=edit_text(multi,"Multi line",&value).unwrap();
                        expected["multi"]=serde_json::json!(value);t
                    }
                    _=>unreachable!()
                };
                let oracle_start=Instant::now();assert_eq!(state(&mut input),expected,"independent state mismatch in {kind}");let oracle_us=oracle_start.elapsed().as_micros();
                let total_us=start.elapsed().as_micros();times.push(us);verified_us.push(total_us);
                *per_class.entry(kind).or_insert(0u32)+=1;
                println!("G2_MULTI_TRIAL {}",serde_json::json!({"round":round,"class":kind,"dispatch_us":us,"verified_us":total_us,"negative_probe_us":negative_us,"oracle_us":oracle_us,"verified":true}));
            }
        }
        let mut sorted=times.clone();sorted.sort_unstable();
        assert_eq!(times.len(),150);
        println!("G2_MULTI_RESULT {}",serde_json::json!({"trials":150,"verified":150,"task_classes":5,
            "per_class":per_class,"oracle_only":oracle_only,"prepared":prepared_mode,"stale_selectors_rejected":60,"unexpected_state_changes":0,
            "session_initializations":1,"fixture_launch_verified":true,"initial_frame_us":initial_frame_us,"text_prepare_us":text_prepare_us,"dispatch_us":times,
            "dispatch_p95_us":sorted[142],"verified_us":verified_us,"scope":"single disposable GTK application; no production mutation or G2 qualification"}));
    }

}
