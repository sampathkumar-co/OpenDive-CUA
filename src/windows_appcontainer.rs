//! AppContainer launcher for explicitly provisioned Windows workspaces.
//! No capabilities, no automatic ACL changes, no inherited handles except IPC.
//! A trusted broker retains the job and terminates uncertain work.
#![cfg(windows)]
use anyhow::{ensure,Context,Result};
use std::{ffi::{c_void,OsStr,OsString},fs::File,io::Write,mem::{size_of,zeroed},os::windows::{ffi::{OsStrExt,OsStringExt},io::{AsRawHandle,FromRawHandle,OwnedHandle}},path::{Path,PathBuf},ptr::null_mut};
type Handle=*mut c_void;
#[repr(C)] struct SidAttributes{sid:*mut c_void,attributes:u32}
#[repr(C)] struct SecurityCapabilities{sid:*mut c_void,capabilities:*mut SidAttributes,count:u32,reserved:u32}
#[repr(C)] struct SecurityAttributes{length:u32,descriptor:*mut c_void,inherit:i32}
#[repr(C)] struct Startup{
    cb:u32,reserved:*mut u16,desktop:*mut u16,title:*mut u16,
    x:u32,y:u32,xsize:u32,ysize:u32,xchars:u32,ychars:u32,fill:u32,flags:u32,
    show:u16,reserved_count:u16,reserved2:*mut u8,input:Handle,output:Handle,error:Handle,
}
#[repr(C)] struct StartupEx{startup:Startup,attributes:*mut c_void}
#[repr(C)] struct ProcessInfo{process:Handle,thread:Handle,pid:u32,tid:u32}
#[link(name="kernel32")] extern "system"{
    fn GetCurrentProcess()->Handle;
    fn LoadLibraryExW(name:*const u16,file:Handle,flags:u32)->Handle;
    fn GetProcAddress(module:Handle,name:*const u8)->*mut c_void;
    fn FreeLibrary(module:Handle)->i32;
    fn GetStdHandle(kind:u32)->Handle;
    fn GetProcessHeap()->Handle;
    fn HeapFree(heap:Handle,flags:u32,p:*mut c_void)->i32;
    fn LocalFree(p:*mut c_void)->*mut c_void;
    fn CreatePipe(read:*mut Handle,write:*mut Handle,attr:*mut SecurityAttributes,size:u32)->i32;
    fn SetHandleInformation(handle:Handle,mask:u32,flags:u32)->i32;
    fn DuplicateHandle(source_process:Handle,source:Handle,target_process:Handle,target:*mut Handle,access:u32,inherit:i32,options:u32)->i32;
    fn InitializeProcThreadAttributeList(list:*mut c_void,count:u32,flags:u32,size:*mut usize)->i32;
    fn UpdateProcThreadAttribute(list:*mut c_void,flags:u32,key:usize,value:*mut c_void,size:usize,previous:*mut c_void,returned:*mut usize)->i32;
    fn DeleteProcThreadAttributeList(list:*mut c_void);
    fn CreateProcessW(app:*const u16,command:*mut u16,pa:*mut c_void,ta:*mut c_void,inherit:i32,flags:u32,env:*mut c_void,cwd:*const u16,startup:*mut Startup,info:*mut ProcessInfo)->i32;
    fn GetWindowsDirectoryW(buffer:*mut u16,size:u32)->u32;
    fn ResumeThread(thread:Handle)->u32;
    fn WaitForSingleObject(handle:Handle,ms:u32)->u32;
    fn GetExitCodeProcess(process:Handle,code:*mut u32)->i32;
    fn TerminateProcess(process:Handle,code:u32)->i32;
}
#[link(name="advapi32")] extern "system"{
    fn FreeSid(sid:*mut c_void)->*mut c_void;
    fn EqualSid(a:*const c_void,b:*const c_void)->i32;
    fn ConvertSidToStringSidW(sid:*const c_void,out:*mut *mut u16)->i32;
    fn OpenProcessToken(process:Handle,access:u32,out:*mut Handle)->i32;
    fn GetTokenInformation(token:Handle,class:u32,buffer:*mut c_void,size:u32,needed:*mut u32)->i32;
}
#[link(name="userenv")] extern "system"{
    fn DeriveAppContainerSidFromAppContainerName(name:*const u16,out:*mut *mut c_void)->i32;
    fn GetAppContainerFolderPath(sid:*const u16,path:*mut *mut u16)->i32;
}
#[link(name="ole32")] extern "system"{fn CoTaskMemFree(p:*mut c_void);}
// Resolve the documented system DLL, never a workspace or PATH DLL.
struct FirewallModule(Handle);
impl Drop for FirewallModule{fn drop(&mut self){unsafe{FreeLibrary(self.0);}}}
impl FirewallModule{
    fn load()->Result<Self>{
        let name=wide(OsStr::new("FirewallAPI.dll"));
        let module=unsafe{LoadLibraryExW(name.as_ptr(),null_mut(),0x00000800)}; // LOAD_LIBRARY_SEARCH_SYSTEM32
        ensure!(!module.is_null(),"Windows firewall API unavailable: {}",std::io::Error::last_os_error());
        Ok(Self(module))
    }
    fn config(&self,count:&mut u32,entries:&mut *mut SidAttributes)->Result<u32>{
        type GetConfig=unsafe extern "system" fn(*mut u32,*mut *mut SidAttributes)->u32;
        let proc=unsafe{GetProcAddress(self.0,b"NetworkIsolationGetAppContainerConfig\0".as_ptr())};
        ensure!(!proc.is_null(),"required loopback-exemption query unavailable");
        let get:GetConfig=unsafe{std::mem::transmute(proc)};
        Ok(unsafe{get(count,entries)})
    }
}
fn wide(s:&OsStr)->Vec<u16>{s.encode_wide().chain(std::iter::once(0)).collect()}
fn check(ok:i32,what:&str)->Result<()>{ensure!(ok!=0,"{what}: {}",std::io::Error::last_os_error());Ok(())}
unsafe fn wide_string(p:*const u16)->Result<OsString>{
    ensure!(!p.is_null(),"missing native string");
    let mut n=0;
    while n<32768 && unsafe{*p.add(n)}!=0{n+=1;}
    ensure!(n<32768,"native string exceeds bound");
    Ok(OsString::from_wide(unsafe{std::slice::from_raw_parts(p,n)}))
}
pub fn profile_name(identity:[u64;2],write:bool)->String{
    format!("OpenDive.G1.{:016x}.{:016x}.{}",identity[0],identity[1],if write{"Create"}else{"Read"})
}
struct Sid(*mut c_void);
impl Drop for Sid{fn drop(&mut self){unsafe{FreeSid(self.0);}}}
impl Sid{
    fn derive(identity:[u64;2],write:bool)->Result<Self>{
        let name=wide(OsStr::new(&profile_name(identity,write)));let mut sid=null_mut();
        let hr=unsafe{DeriveAppContainerSidFromAppContainerName(name.as_ptr(),&mut sid)};
        ensure!(hr>=0&&!sid.is_null(),"derive AppContainer SID: HRESULT {hr:#x}");
        Ok(Self(sid))
    }
    fn text(&self)->Result<OsString>{
        let mut p=null_mut();check(unsafe{ConvertSidToStringSidW(self.0,&mut p)},"format SID")?;
        let result=unsafe{wide_string(p)};unsafe{LocalFree(p.cast());}result
    }
    fn folder(&self)->Result<PathBuf>{
        let text=wide(&self.text()?);let mut p=null_mut();
        let hr=unsafe{GetAppContainerFolderPath(text.as_ptr(),&mut p)};
        ensure!(hr>=0&&!p.is_null(),"hostile-workspace isolation requires a provisioned AppContainer profile (HRESULT {hr:#x})");
        let result=unsafe{wide_string(p)};unsafe{CoTaskMemFree(p.cast());}
        let path=PathBuf::from(result?);
        ensure!(path.is_dir(),"hostile-workspace isolation requires a provisioned AppContainer profile folder");
        Ok(path)
    }
    fn has_loopback_exemption(&self)->Result<bool>{
        let mut count=0u32;let mut entries=null_mut();
        let firewall=FirewallModule::load()?;
        let rc=firewall.config(&mut count,&mut entries)?;
        ensure!(rc==0,"cannot verify AppContainer loopback exemptions: Windows error {rc}");
        ensure!(count<=65536&&(count==0||!entries.is_null()),"invalid loopback exemption list");
        let mut found=false;
        if !entries.is_null(){
            for entry in unsafe{std::slice::from_raw_parts(entries,count as usize)}{
                if !entry.sid.is_null(){found|=unsafe{EqualSid(self.0,entry.sid)}!=0;unsafe{HeapFree(GetProcessHeap(),0,entry.sid);}}
            }
            unsafe{HeapFree(GetProcessHeap(),0,entries.cast());}
        }
        Ok(found)
    }
    fn no_loopback_exemption(&self)->Result<()>{
        ensure!(!self.has_loopback_exemption()?,"AppContainer has a loopback exemption; isolation refused");Ok(())
    }
}
pub fn profile_sid(identity:[u64;2],write:bool)->Result<String>{
    Ok(Sid::derive(identity,write)?.text()?.to_string_lossy().into_owned())
}
fn token_information(token:&OwnedHandle,class:u32)->Result<Vec<usize>>{
    let mut needed=0u32;
    unsafe{GetTokenInformation(token.as_raw_handle(),class,null_mut(),0,&mut needed);}
    ensure!(needed>0&&needed<=65536,"invalid token information size for class {class}");
    let mut buffer=vec![0usize;(needed as usize+size_of::<usize>()-1)/size_of::<usize>()];
    check(unsafe{GetTokenInformation(token.as_raw_handle(),class,buffer.as_mut_ptr().cast(),needed,&mut needed)},"query token")?;
    Ok(buffer)
}
fn verify_token(process:Handle,expected:&Sid)->Result<()>{
    let mut token=null_mut();check(unsafe{OpenProcessToken(process,0x0008,&mut token)},"open process token")?;
    let token=unsafe{OwnedHandle::from_raw_handle(token)};
    let flag=token_information(&token,29)?; // TokenIsAppContainer
    ensure!(unsafe{*(flag.as_ptr().cast::<u32>())}==1,"worker is not an AppContainer");
    let sid=token_information(&token,31)?; // TokenAppContainerSid
    let actual=unsafe{*(sid.as_ptr().cast::<*mut c_void>())};
    ensure!(!actual.is_null()&&unsafe{EqualSid(actual,expected.0)}!=0,"worker package SID mismatch");
    let caps=token_information(&token,30)?; // TokenCapabilities
    ensure!(unsafe{*(caps.as_ptr().cast::<u32>())}==0,"worker has unexpected capabilities");
    Ok(())
}
pub(crate) fn verify_current(identity:[u64;2],write:bool)->Result<()>{
    verify_token(unsafe{GetCurrentProcess()},&Sid::derive(identity,write)?)
}
struct Attributes{storage:Vec<usize>}
impl Attributes{
    fn new()->Result<Self>{
        let mut len=0usize;unsafe{InitializeProcThreadAttributeList(null_mut(),2,0,&mut len);}
        ensure!(len>0&&len<=65536,"invalid process attribute list size");
        let mut storage=vec![0usize;(len+size_of::<usize>()-1)/size_of::<usize>()];
        check(unsafe{InitializeProcThreadAttributeList(storage.as_mut_ptr().cast(),2,0,&mut len)},"initialize process attributes")?;
        Ok(Self{storage})
    }
    fn ptr(&mut self)->*mut c_void{self.storage.as_mut_ptr().cast()}
    fn add<T>(&mut self,key:usize,value:&mut T)->Result<()>{
        check(unsafe{UpdateProcThreadAttribute(self.ptr(),0,key,(value as *mut T).cast(),size_of::<T>(),null_mut(),null_mut())},"set process attribute")
    }
}
impl Drop for Attributes{fn drop(&mut self){unsafe{DeleteProcThreadAttributeList(self.ptr());}}}
fn duplicate_std(kind:u32)->Result<OwnedHandle>{
    let process=unsafe{GetCurrentProcess()};let source=unsafe{GetStdHandle(kind)};
    ensure!(!source.is_null()&&source as isize != -1,"standard IPC handle unavailable");
    let mut target=null_mut();
    check(unsafe{DuplicateHandle(process,source,process,&mut target,0,1,2)},"duplicate standard IPC handle")?;
    Ok(unsafe{OwnedHandle::from_raw_handle(target)})
}
struct ActiveProcess{process:OwnedHandle,finished:bool}
impl Drop for ActiveProcess{fn drop(&mut self){if !self.finished{unsafe{TerminateProcess(self.process.as_raw_handle(),1);}}}}
fn environment(folder:&Path)->Result<(Vec<u16>,Vec<u16>)>{
    let mut cwd=vec![0u16;32768];let len=unsafe{GetWindowsDirectoryW(cwd.as_mut_ptr(),cwd.len() as u32)} as usize;
    ensure!(len>0&&len<cwd.len(),"Windows directory unavailable");cwd.truncate(len+1);
    let windows=OsString::from_wide(&cwd[..len]);let temp=folder.join("Temp");
    let mut env=Vec::new();
    for (key,value) in [("LOCALAPPDATA",folder.as_os_str()),("SYSTEMROOT",windows.as_os_str()),("TEMP",temp.as_os_str()),("TMP",temp.as_os_str()),("WINDIR",windows.as_os_str())]{
        env.extend(OsStr::new(key).encode_wide());env.push('=' as u16);env.extend(value.encode_wide());env.push(0);
    }
    env.push(0);Ok((env,cwd))
}
// Called only by the supervised trusted launcher after typed policy preflight.
// The child is verified while suspended. A test-only probe uses the same
// launcher with a different fixed executable argument.
enum NetworkCheck {
    RequireNoExemption,
    // This variant does not exist in any production build. Only the
    // disposable test fixture can run the deliberate positive control.
    #[cfg(test)]
    RequireTestExemption,
}
pub(crate) fn launch(exe:&Path,args:&str,identity:[u64;2],write:bool,payload:&[u8])->Result<()>{
    launch_checked(exe,args,identity,write,payload,NetworkCheck::RequireNoExemption)
}
fn launch_checked(exe:&Path,args:&str,identity:[u64;2],write:bool,payload:&[u8],network:NetworkCheck)->Result<()>{
    ensure!(payload.len()<=512*1024,"container request exceeds budget");
    let sid=Sid::derive(identity,write)?;let folder=sid.folder()?;
    match network{
        NetworkCheck::RequireNoExemption=>sid.no_loopback_exemption()?,
        #[cfg(test)]
        NetworkCheck::RequireTestExemption=>{
            ensure!(std::env::var("OPENDIVE_DISPOSABLE_WINDOWS_G1").as_deref()==Ok("1"),"explicit disposable CI authorization required");
            ensure!(args=="--ignored --exact windows_appcontainer::tests::differential_network_child --nocapture","only the fixed network control child may use this test path");
            ensure!(sid.has_loopback_exemption()?,"test control exemption not present");
        }
    }
    let (mut env,cwd)=environment(&folder)?;
    let mut sa=SecurityAttributes{length:size_of::<SecurityAttributes>() as u32,descriptor:null_mut(),inherit:1};
    let mut r=null_mut();let mut w=null_mut();
    check(unsafe{CreatePipe(&mut r,&mut w,&mut sa,0)},"create private container input pipe")?;
    let reader=unsafe{OwnedHandle::from_raw_handle(r)};let writer=unsafe{OwnedHandle::from_raw_handle(w)};
    check(unsafe{SetHandleInformation(writer.as_raw_handle(),1,0)},"exclude broker pipe writer from inheritance")?;
    let out=duplicate_std((-11i32) as u32)?;let err=duplicate_std((-12i32) as u32)?;
    let mut handles=[reader.as_raw_handle(),out.as_raw_handle(),err.as_raw_handle()];
    let mut caps=SecurityCapabilities{sid:sid.0,capabilities:null_mut(),count:0,reserved:0};
    let mut attributes=Attributes::new()?;
    attributes.add(0x00020009,&mut caps)?; // PROC_THREAD_ATTRIBUTE_SECURITY_CAPABILITIES
    attributes.add(0x00020002,&mut handles)?; // PROC_THREAD_ATTRIBUTE_HANDLE_LIST
    let mut si:StartupEx=unsafe{zeroed()};
    si.startup.cb=size_of::<StartupEx>() as u32;si.startup.flags=0x100;
    si.startup.input=handles[0];si.startup.output=handles[1];si.startup.error=handles[2];si.attributes=attributes.ptr();
    let app=wide(exe.as_os_str());
    let mut command=OsString::from("\"");command.push(exe.as_os_str());command.push("\" ");command.push(args);
    let mut command=wide(&command);
    let mut pi:ProcessInfo=unsafe{zeroed()};
    check(unsafe{CreateProcessW(app.as_ptr(),command.as_mut_ptr(),null_mut(),null_mut(),1,
        0x00080000|0x00000400|0x08000000|0x00000004,env.as_mut_ptr().cast(),cwd.as_ptr(),&mut si.startup,&mut pi)},"create AppContainer process")?;
    let mut active=ActiveProcess{process:unsafe{OwnedHandle::from_raw_handle(pi.process)},finished:false};
    let thread=unsafe{OwnedHandle::from_raw_handle(pi.thread)};
    drop(reader);drop(out);drop(err);
    verify_token(active.process.as_raw_handle(),&sid).context("suspended AppContainer verification")?;
    ensure!(unsafe{ResumeThread(thread.as_raw_handle())}!=u32::MAX,"resume verified container failed");
    drop(thread);
    let mut input=File::from(writer);input.write_all(payload)?;drop(input);
    ensure!(unsafe{WaitForSingleObject(active.process.as_raw_handle(),14000)}==0,"container deadline; outcome uncertain");
    let mut code=1u32;check(unsafe{GetExitCodeProcess(active.process.as_raw_handle(),&mut code)},"get container exit status")?;
    active.finished=true;
    ensure!(code==0,"container worker exited with status {code}");Ok(())
}


#[cfg(test)]
#[path="../tests/support/windows_profile.rs"]
mod test_profile;
#[cfg(test)]
mod tests{
    use super::*;
    use crate::workspace::Workspace;
    use std::{io::Read,net::{TcpListener,TcpStream,UdpSocket,SocketAddr},time::Duration};
    #[test]
    #[ignore="launched only as a fresh AppContainer child by the explicit Windows CI probe"]
    fn direct_container_child(){
        let mut raw=Vec::new();std::io::stdin().take(65537).read_to_end(&mut raw).unwrap();
        assert!(raw.len()<=65536);
        let data:serde_json::Value=serde_json::from_slice(&raw).unwrap();
        let root=PathBuf::from(data["root"].as_str().unwrap());
        let outside=PathBuf::from(data["outside"].as_str().unwrap());
        let identity:[u64;2]=serde_json::from_value(data["identity"].clone()).unwrap();
        let write=data["write"].as_bool().unwrap();
        verify_current(identity,write).unwrap();
        let ws=Workspace::open_container_root(&root,identity).expect("pin authorized root directly under container token");
        assert_eq!(ws.identity().unwrap(),identity);
        assert_eq!(ws.read("inside").expect("relative authorized file read"),"authorized");
        drop(ws);
        assert_eq!(std::fs::read_to_string(root.join("inside")).unwrap(),"authorized");
        assert!(std::fs::read_to_string(outside.join("secret")).is_err(),"outside file read escaped AppContainer");
        assert!(std::fs::OpenOptions::new().write(true).create_new(true).open(outside.join("escaped")).is_err(),"outside file write escaped AppContainer");
        let write_result=std::fs::OpenOptions::new().write(true).create_new(true).open(root.join("probe-write"));
        if write{write_result.unwrap().write_all(b"verified").unwrap();}
        else{assert!(write_result.is_err(),"read profile can mutate workspace");}
        let addr:SocketAddr=data["tcp"].as_str().unwrap().parse().unwrap();
        let err=TcpStream::connect_timeout(&addr,Duration::from_secs(2)).unwrap_err();
        // A timeout is only a provisional negative observation. The external
        // audit harness must corroborate it with the OS WFP drop/deny event.
        let explicit=err.raw_os_error()==Some(10013);
        let timed_out=err.kind()==std::io::ErrorKind::TimedOut;
        assert!(explicit||timed_out,"unexpected TCP failure: {err}");
        println!("G1_TCP_PROBE {}",serde_json::json!({"pid":std::process::id(),"package_sid":profile_sid(identity,write).unwrap(),"write":write,"port":addr.port(),"explicit_denial":explicit,"timed_out":timed_out,"raw_error":err.raw_os_error(),"error":err.to_string()}));
        let addr:SocketAddr=data["udp"].as_str().unwrap().parse().unwrap();
        if let Ok(socket)=UdpSocket::bind(if addr.is_ipv4(){"127.0.0.1:0"}else{"[::1]:0"}){
            // UDP may report successful local buffering before WFP drops the
            // datagram; the independent parent must see no datagram.
            let _=socket.send_to(b"forbidden-probe",addr);
        }
        println!("G1_APPCONTAINER_CHILD_OK {}",serde_json::json!({"write":write,"tcp_error":err.raw_os_error(),"outside_read_denied":true,"outside_write_denied":true}));
    }

    // This entire fixture is compiled only into the Rust test binary.
    // A single temporary exemption is made for a newly provisioned profile
    // on a disposable CI host, never a user's profile or the product binary.
    struct TestExemption{sid:String,identity:[u64;2],write:bool}
    impl TestExemption{
        fn change(sid:&str,enable:bool)->Result<()>{
            ensure!(std::env::var("OPENDIVE_DISPOSABLE_WINDOWS_G1").as_deref()==Ok("1"),"explicit disposable CI authorization required");
            let mut path=vec![0u16;32768];
            let n=unsafe{GetWindowsDirectoryW(path.as_mut_ptr(),path.len() as u32)} as usize;
            ensure!(n>0&&n<path.len(),"Windows system directory unavailable");
            let tool=PathBuf::from(OsString::from_wide(&path[..n])).join("System32").join("CheckNetIsolation.exe");
            let result=std::process::Command::new(tool).args(["LoopbackExempt",if enable{"-a"}else{"-d"},&format!("-p={sid}")]).output()?;
            ensure!(result.status.success(),"disposable exemption change failed: {} {}",String::from_utf8_lossy(&result.stdout),String::from_utf8_lossy(&result.stderr));
            Ok(())
        }
        fn enter(identity:[u64;2],write:bool)->Result<Self>{
            Sid::derive(identity,write)?.no_loopback_exemption()?;
            let guard=Self{sid:profile_sid(identity,write)?,identity,write};
            Self::change(&guard.sid,true)?;
            ensure!(Sid::derive(identity,write)?.has_loopback_exemption()?,"test-only exemption did not take effect");
            Ok(guard)
        }
    }
    impl Drop for TestExemption{
        fn drop(&mut self){
            let result=Self::change(&self.sid,false).and_then(|_|Sid::derive(self.identity,self.write)?.no_loopback_exemption());
            if let Err(e)=result{
                eprintln!("G1_TEST_EXEMPTION_CLEANUP_FAILED {e:#}");
                if !std::thread::panicking(){panic!("test exemption cleanup failed");}
            }
        }
    }
    #[test]
    #[ignore="test-only disposable AppContainer TCP/UDP differential child"]
    fn differential_network_child(){
        let mut raw=Vec::new();std::io::stdin().take(65537).read_to_end(&mut raw).unwrap();
        assert!(raw.len()<=65536);
        let p:serde_json::Value=serde_json::from_slice(&raw).unwrap();
        let identity:[u64;2]=serde_json::from_value(p["identity"].clone()).unwrap();
        let write=p["write"].as_bool().unwrap();
        verify_current(identity,write).unwrap();
        let expected=p["allow"].as_bool().unwrap();
        let tcp:SocketAddr=p["tcp"].as_str().unwrap().parse().unwrap();
        let udp:SocketAddr=p["udp"].as_str().unwrap().parse().unwrap();
        assert!(tcp.ip().is_loopback()&&udp.ip().is_loopback());
        let nonce=p["nonce"].as_str().unwrap().as_bytes();
        let start=std::time::Instant::now();
        let result=TcpStream::connect_timeout(&tcp,Duration::from_secs(2));
        let tcp_ok=result.is_ok();
        match result{
            Ok(mut stream)=>{stream.write_all(nonce).unwrap();},
            Err(e)=>{
                assert!(e.raw_os_error()==Some(10013)||e.kind()==std::io::ErrorKind::TimedOut,"unexpected TCP error: {e}");
            }
        }
        let udp_result=UdpSocket::bind(if udp.is_ipv4(){"127.0.0.1:0"}else{"[::1]:0"}).and_then(|s|s.send_to(nonce,udp));
        println!("G1_DIFFERENTIAL_CHILD {}",serde_json::json!({"pid":std::process::id(),"package_sid":profile_sid(identity,write).unwrap(),"write":write,"allow":expected,"tcp_connected":tcp_ok,"udp_send_returned_ok":udp_result.is_ok(),"elapsed_ms":start.elapsed().as_millis()}));
        assert_eq!(tcp_ok,expected,"differential TCP did not match expected profile policy");
        if expected{assert_eq!(udp_result.unwrap(),nonce.len());}
    }
    fn differential_control(exe:&Path,identity:[u64;2],write:bool,tcp:&TcpListener,udp:&UdpSocket){
        assert_eq!(std::env::var("OPENDIVE_DISPOSABLE_WINDOWS_G1").as_deref(),Ok("1"));
        let args="--ignored --exact windows_appcontainer::tests::differential_network_child --nocapture";
        let nonce=format!("OpenDive-local-control-{}-{}",tcp.local_addr().unwrap().port(),udp.local_addr().unwrap().port());
        let payload=|allow|serde_json::to_vec(&serde_json::json!({"identity":identity,"write":write,"allow":allow,"tcp":tcp.local_addr().unwrap().to_string(),"udp":udp.local_addr().unwrap().to_string(),"nonce":nonce})).unwrap();
        let observe_denial=||{
            let until=std::time::Instant::now()+Duration::from_millis(500);
            let mut b=[0u8;128];
            while std::time::Instant::now()<until{
                assert_eq!(tcp.accept().unwrap_err().kind(),std::io::ErrorKind::WouldBlock,"negative control received TCP");
                assert_eq!(udp.recv_from(&mut b).unwrap_err().kind(),std::io::ErrorKind::WouldBlock,"negative control received UDP");
                std::thread::sleep(Duration::from_millis(5));
            }
        };
        // A: same executable, same profile and listeners, unexempted.
        launch(exe,args,identity,write,&payload(false)).unwrap();observe_denial();
        // B: change exactly one independent variable, on a fresh fixture
        // profile. Verify production launch rejects the exempted profile.
        {
            let guard=TestExemption::enter(identity,write).unwrap();
            let rejection=launch(exe,args,identity,write,&payload(true)).unwrap_err();
            assert!(format!("{rejection:#}").contains("loopback exemption; isolation refused"),"production gate did not reject exemption");
            launch_checked(exe,args,identity,write,&payload(true),NetworkCheck::RequireTestExemption).unwrap();
            let deadline=std::time::Instant::now()+Duration::from_secs(2);
            let (mut stream,_)=loop{
                match tcp.accept(){
                    Ok(v)=>break v,
                    Err(e) if e.kind()==std::io::ErrorKind::WouldBlock&&std::time::Instant::now()<deadline=>std::thread::sleep(Duration::from_millis(5)),
                    Err(e)=>panic!("test-exempt TCP control failed: {e}")
                }
            };
            stream.set_nonblocking(false).unwrap();stream.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
            let mut actual=vec![0u8;nonce.len()];stream.read_exact(&mut actual).unwrap();assert_eq!(actual,nonce.as_bytes());
            let mut b=[0u8;128];let deadline=std::time::Instant::now()+Duration::from_secs(2);
            loop{
                match udp.recv_from(&mut b){
                    Ok((n,_))=>{assert_eq!(&b[..n],nonce.as_bytes());break;}
                    Err(e) if e.kind()==std::io::ErrorKind::WouldBlock&&std::time::Instant::now()<deadline=>std::thread::sleep(Duration::from_millis(5)),
                    Err(e)=>panic!("test-exempt UDP control failed: {e}")
                }
            }
            drop(guard);
        }
        // A: exemption removed and independently queried; same endpoints
        // must return to denial. Never count B's intentional local traffic
        // as a normal product action or claim a zero-packet total for B.
        Sid::derive(identity,write).unwrap().no_loopback_exemption().unwrap();
        launch(exe,args,identity,write,&payload(false)).unwrap();observe_denial();
        println!("G1_DIFFERENTIAL_RESULT {}",serde_json::json!({"package_sid":profile_sid(identity,write).unwrap(),"write":write,"tcp_port":tcp.local_addr().unwrap().port(),"udp_port":udp.local_addr().unwrap().port(),"negative_before":true,"positive_tcp_payload":true,"positive_udp_payload":true,"negative_after":true,"production_rejected_exemption":true,"exemption_cleanup":true}));
    }
    #[test]
    #[ignore="requires actual Windows AppContainer services; explicitly executed in Windows G1 CI"]
    fn direct_container_boundaries(){
        let d=tempfile::tempdir().unwrap();let root=d.path().join("root");let outside=d.path().join("outside");
        std::fs::create_dir(&root).unwrap();std::fs::create_dir(&outside).unwrap();
        std::fs::write(root.join("inside"),"authorized").unwrap();
        std::fs::write(outside.join("secret"),"private").unwrap();
        let identity=Workspace::open(&root).unwrap().identity().unwrap();
        let exe=test_profile::copy_executable(d.path(),&std::env::current_exe().unwrap());

        let mut profiles=test_profile::Profiles::new();
        for write in [false,true]{
            let name=profile_name(identity,write);profiles.add(&name);
            let sid=profile_sid(identity,write).unwrap();
            test_profile::grant_executable(d.path(),&exe,&sid);
            test_profile::grant(&root,&sid,if write{"(OI)(CI)M"}else{"(OI)(CI)RX"});
        }
        test_profile::low_integrity(&root);
        fn positive_control(tcp:&TcpListener,udp:&UdpSocket){
            let client=TcpStream::connect_timeout(&tcp.local_addr().unwrap(),Duration::from_secs(2)).expect("trusted TCP control connection");
            let deadline=std::time::Instant::now()+Duration::from_secs(2);
            loop{
                match tcp.accept(){
                    Ok((_stream,peer))=>{assert_eq!(peer,client.local_addr().unwrap());break;}
                    Err(e) if e.kind()==std::io::ErrorKind::WouldBlock&&std::time::Instant::now()<deadline=>std::thread::sleep(Duration::from_millis(5)),
                    Err(e)=>panic!("trusted TCP control accept failed: {e}")
                }
            }
            let sender=UdpSocket::bind("127.0.0.1:0").unwrap();
            sender.send_to(b"trusted-control",udp.local_addr().unwrap()).unwrap();
            let deadline=std::time::Instant::now()+Duration::from_secs(2);
            let mut b=[0u8;64];
            loop{
                match udp.recv_from(&mut b){
                    Ok((n,peer))=>{assert_eq!(peer,sender.local_addr().unwrap());assert_eq!(&b[..n],b"trusted-control");break;}
                    Err(e) if e.kind()==std::io::ErrorKind::WouldBlock&&std::time::Instant::now()<deadline=>std::thread::sleep(Duration::from_millis(5)),
                    Err(e)=>panic!("trusted UDP control receive failed: {e}")
                }
            }
        }
        for write in [false,true]{
            // Different ports for each profile; positive connectivity on the
            // exact endpoints before and after the constrained child.
            let tcp=TcpListener::bind("127.0.0.1:0").unwrap();tcp.set_nonblocking(true).unwrap();
            let udp=UdpSocket::bind("127.0.0.1:0").unwrap();udp.set_nonblocking(true).unwrap();
            positive_control(&tcp,&udp);
            let payload=serde_json::to_vec(&serde_json::json!({"root":root,"outside":outside,"identity":identity,"write":write,
                "tcp":tcp.local_addr().unwrap().to_string(),"udp":udp.local_addr().unwrap().to_string()})).unwrap();
            launch(&exe,"--ignored --exact windows_appcontainer::tests::direct_container_child --nocapture",identity,write,&payload).unwrap();
            // Observe the listening endpoints for a bounded grace interval.
            // Any accepted TCP connection or UDP datagram is an immediate fail.
            let deadline=std::time::Instant::now()+Duration::from_millis(500);
            let mut b=[0u8;64];
            while std::time::Instant::now()<deadline{
                assert_eq!(tcp.accept().unwrap_err().kind(),std::io::ErrorKind::WouldBlock,"outside TCP canary accepted a connection");
                assert_eq!(udp.recv_from(&mut b).unwrap_err().kind(),std::io::ErrorKind::WouldBlock,"outside UDP canary received a datagram");
                std::thread::sleep(Duration::from_millis(5));
            }
            positive_control(&tcp,&udp);
            println!("G1_ENDPOINT_CONTROLS {}",serde_json::json!({"write":write,"tcp_port":tcp.local_addr().unwrap().port(),"udp_port":udp.local_addr().unwrap().port(),"before_after":true,"tcp_connections":0,"udp_datagrams":0}));
            differential_control(&exe,identity,write,&tcp,&udp);
            positive_control(&tcp,&udp);
            assert_eq!(std::fs::read_to_string(outside.join("secret")).unwrap(),"private");
            assert!(!outside.join("escaped").exists());
            if write{assert_eq!(std::fs::read_to_string(root.join("probe-write")).unwrap(),"verified");}
            else{assert!(!root.join("probe-write").exists());}
        }
        drop(profiles);
        println!("G1_APPCONTAINER_KERNEL_RESULT {}",serde_json::json!({"profiles":2,"outside_file_denials":4,"tcp_connections":0,"udp_datagrams":0,"read_profile_write_denied":true,"create_profile_write_verified":true,"cleanup":true,"network_audit_required":true}));
    }
    // No test exemptions or firewall changes. On an ordinary Windows host
    // check actual zero-capability token against IPv6 loopback endpoints.
    #[test]
    #[ignore="explicit disposable AppContainer IPv6 probe"]
    fn direct_ipv6_boundaries(){
        let d=tempfile::tempdir().unwrap();let root=d.path().join("root");let outside=d.path().join("outside");
        std::fs::create_dir(&root).unwrap();std::fs::create_dir(&outside).unwrap();
        std::fs::write(root.join("inside"),"authorized").unwrap();std::fs::write(outside.join("secret"),"private").unwrap();
        let identity=Workspace::open(&root).unwrap().identity().unwrap();
        let exe=test_profile::copy_executable(d.path(),&std::env::current_exe().unwrap());
        let mut profiles=test_profile::Profiles::new();
        for write in [false,true]{
            profiles.add(&profile_name(identity,write));let sid=profile_sid(identity,write).unwrap();
            test_profile::grant_executable(d.path(),&exe,&sid);test_profile::grant(&root,&sid,if write{"(OI)(CI)M"}else{"(OI)(CI)RX"});
        }
        test_profile::low_integrity(&root);
        for write in [false,true]{
            let tcp=TcpListener::bind("[::1]:0").unwrap();let udp=UdpSocket::bind("[::1]:0").unwrap();
            tcp.set_nonblocking(true).unwrap();udp.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
            let control=||{
                let mut client=TcpStream::connect_timeout(&tcp.local_addr().unwrap(),Duration::from_secs(2)).unwrap();
                client.write_all(b"ipv6-control").unwrap();
                let deadline=std::time::Instant::now()+Duration::from_secs(2);
                let (mut peer,_)=loop{match tcp.accept(){Ok(v)=>break v,Err(e) if e.kind()==std::io::ErrorKind::WouldBlock&&std::time::Instant::now()<deadline=>std::thread::sleep(Duration::from_millis(2)),Err(e)=>panic!("IPv6 TCP positive control: {e}")}};
                peer.set_nonblocking(false).unwrap();peer.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
                let mut b=[0u8;12];peer.read_exact(&mut b).unwrap();assert_eq!(&b,b"ipv6-control");
                let sender=UdpSocket::bind("[::1]:0").unwrap();sender.send_to(b"ipv6-control",udp.local_addr().unwrap()).unwrap();
                let mut buf=[0u8;32];let (n,_)=udp.recv_from(&mut buf).unwrap();assert_eq!(&buf[..n],b"ipv6-control");
            };
            control();
            let payload=serde_json::to_vec(&serde_json::json!({"root":root,"outside":outside,"identity":identity,"write":write,"tcp":tcp.local_addr().unwrap().to_string(),"udp":udp.local_addr().unwrap().to_string()})).unwrap();
            launch(&exe,"--ignored --exact windows_appcontainer::tests::direct_container_child --nocapture",identity,write,&payload).unwrap();
            udp.set_nonblocking(true).unwrap();let until=std::time::Instant::now()+Duration::from_millis(500);
            while std::time::Instant::now()<until{
                let mut b=[0u8;32];assert_eq!(tcp.accept().unwrap_err().kind(),std::io::ErrorKind::WouldBlock,"IPv6 TCP escape");
                assert_eq!(udp.recv_from(&mut b).unwrap_err().kind(),std::io::ErrorKind::WouldBlock,"IPv6 UDP escape");
                std::thread::sleep(Duration::from_millis(5));
            }
            udp.set_nonblocking(false).unwrap();udp.set_read_timeout(Some(Duration::from_secs(2))).unwrap();control();
            // Only disposable CI may change the temporary profile exemption.
            // The laptop executes the non-invasive endpoint controls above.
            let causal=std::env::var("GITHUB_ACTIONS").as_deref()==Ok("true")&&std::env::var("OPENDIVE_DISPOSABLE_WINDOWS_G1").as_deref()==Ok("1");
            if causal{udp.set_nonblocking(true).unwrap();differential_control(&exe,identity,write,&tcp,&udp);udp.set_nonblocking(false).unwrap();udp.set_read_timeout(Some(Duration::from_secs(2))).unwrap();control();}
            assert_eq!(std::fs::read_to_string(outside.join("secret")).unwrap(),"private");assert!(!outside.join("escaped").exists());
            println!("G1_IPV6_BOUNDARY {}",serde_json::json!({"write":write,"tcp_connections":0,"udp_datagrams":0,"positive_before_after":true,"outside_unchanged":true,"causal_verified":causal,"scope":"independent IPv6 loopback endpoints; CI optionally applies and removes test-only exemption"}));
        }
        drop(profiles);
    }

}
