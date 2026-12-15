//! One approved CLI action per supervised process. Cancellation is fail-stop,
//! not rollback. The internal IPC entry confers no additional privileges.
use anyhow::{bail,ensure,Context,Result};
use serde::{Deserialize,Serialize};
use serde_json::Value;
use std::{io::{Read,Write},path::PathBuf,process::{Child,Command,Stdio},sync::mpsc,time::{Duration,Instant}};
use crate::{desktop::NativeDesktop,engine::{Action,Cancel,Engine,Plan},policy::{Mode,Policy},workspace::Workspace};
const MAX_REQUEST:usize=512*1024;
const MAX_REPLY:usize=1024*1024;
const POLL:Duration=Duration::from_millis(10);
const REAP_GRACE:Duration=Duration::from_millis(100);
#[derive(Serialize,Deserialize)]
#[serde(tag="kind",rename_all="snake_case",deny_unknown_fields)]
enum Request{
    Action{root:PathBuf,identity:[u64;2],isolated:bool,desktop:bool,action:Action},
    Cloud{intent:String},
}
#[derive(Serialize,Deserialize)]
#[serde(tag="kind",rename_all="snake_case",deny_unknown_fields)]
enum Reply{Value{value:Value},Error{message:String}}
struct Running{
    child:Option<Child>,
    #[cfg(windows)] job:Option<crate::windows_job::Job>,
}
impl Drop for Running{
    fn drop(&mut self){
        #[cfg(windows)] {self.job.take();}
        if let Some(mut child)=self.child.take(){
            #[cfg(target_os="linux")]
            unsafe {libc::kill(-(child.id() as libc::pid_t),libc::SIGKILL);}
            let _=child.kill();
            let until=Instant::now()+REAP_GRACE;
            loop{
                match child.try_wait(){
                    Ok(Some(_))=>return,
                    Ok(None) if Instant::now()<until=>std::thread::sleep(Duration::from_millis(2)),
                    _=>break,
                }
            }
            // A kernel-blocked child may not reap immediately; don't block the controller.
            let _=std::thread::Builder::new().name("worker-reaper".into()).spawn(move||{let _=child.wait();});
        }
    }
}
fn receive<T>(rx:mpsc::Receiver<T>,start:Instant,deadline:Duration,cancel:&Cancel)->Result<T>{
    loop{
        cancel.check()?;
        let left=deadline.saturating_sub(start.elapsed());
        ensure!(!left.is_zero(),"worker deadline exceeded; outcome uncertain");
        match rx.recv_timeout(left.min(POLL)){
            Ok(v)=>{cancel.check()?;return Ok(v)},
            Err(mpsc::RecvTimeoutError::Timeout)=>{},
            Err(mpsc::RecvTimeoutError::Disconnected)=>bail!("worker pipe disconnected; outcome uncertain"),
        }
    }
}
fn supervise(mut command:Command,request:&[u8],cancel:&Cancel,deadline:Duration)->Result<Vec<u8>>{
    cancel.check()?;
    ensure!(request.len()<=MAX_REQUEST,"worker request exceeds limit");
    let start=Instant::now();
    #[cfg(target_os="linux")]
    {
        use std::os::unix::process::CommandExt;
        command.process_group(0);
        let parent=std::process::id() as libc::pid_t;
        // Async-signal-safe syscalls only between fork and exec. If the
        // broker disappears before prctl, the getppid check fails closed.
        unsafe {command.pre_exec(move||{
            if libc::prctl(libc::PR_SET_PDEATHSIG,libc::SIGKILL,0,0,0)!=0{return Err(std::io::Error::last_os_error());}
            if libc::getppid()!=parent{return Err(std::io::Error::from_raw_os_error(libc::ECHILD));}
            Ok(())
        });}
    }
    let child=command.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().context("spawn action worker")?;
    let mut running=Running{child:Some(child),#[cfg(windows)] job:None};
    // A real worker waits for EOF before dispatch. Attach the job before sending IPC.
    #[cfg(windows)] {running.job=Some(crate::windows_job::Job::attach(running.child.as_ref().unwrap())?);}
    cancel.check()?;
    let child=running.child.as_mut().unwrap();
    let mut input=child.stdin.take().context("missing worker input")?;
    let output=child.stdout.take().context("missing worker output")?;
    let bytes=request.to_vec();let (wtx,wrx)=mpsc::sync_channel(1);
    let writer=std::thread::Builder::new().name("worker-input".into()).spawn(move||{
        let result=input.write_all(&bytes);drop(input);let _=wtx.send(result);
    })?;
    let (rtx,rrx)=mpsc::sync_channel(1);
    let reader=std::thread::Builder::new().name("worker-output".into()).spawn(move||{
        let mut b=Vec::new();let result=output.take((MAX_REPLY+1) as u64).read_to_end(&mut b).map(|_|b);let _=rtx.send(result);
    })?;
    loop{
        cancel.check().context("active worker cancelled; outcome uncertain")?;
        ensure!(start.elapsed()<deadline,"worker deadline exceeded; outcome uncertain");
        if let Some(status)=running.child.as_mut().unwrap().try_wait()?{
            running.child.take();
            #[cfg(windows)] {running.job.take();}
            ensure!(status.success(),"worker exited unsuccessfully; outcome uncertain");
            break;
        }
        std::thread::sleep(POLL);
    }
    let write_result=receive(wrx,start,deadline,cancel)?;
    let read_result=receive(rrx,start,deadline,cancel)?;
    // Both I/O threads have finished their blocking I/O and sent results.
    // Join them before normal exit so tracing sees complete lifetimes.
    // Cancellation/timeout still returns without joining blocked I/O.
    writer.join().map_err(|_|anyhow::anyhow!("worker writer panicked"))?;
    reader.join().map_err(|_|anyhow::anyhow!("worker reader panicked"))?;
    write_result?;let bytes=read_result?;
    cancel.check()?;
    ensure!(bytes.len()<=MAX_REPLY,"worker response exceeds limit");
    Ok(bytes)
}
fn invoke(request:&Request,cancel:&Cancel,deadline:Duration)->Result<Value>{
    let mut command=Command::new(std::env::current_exe()?);
    #[cfg(windows)]
    if matches!(request,Request::Action{isolated:true,..}){command.arg("--internal-appcontainer-launcher");}else{command.arg("--internal-action-worker");}
    #[cfg(not(windows))] command.arg("--internal-action-worker");
    if matches!(request,Request::Action{isolated:true,..}){command.env_clear();}
    let bytes=supervise(command,&serde_json::to_vec(request)?,cancel,deadline)?;
    match serde_json::from_slice::<Reply>(&bytes)?{
        Reply::Value{value}=>Ok(value),
        Reply::Error{message}=>bail!("{message}"),
    }
}
pub fn action(workspace:&Workspace,policy:Policy,a:&Action,cancel:&Cancel)->Result<Value>{
    invoke(&Request::Action{root:workspace.root().to_owned(),identity:workspace.identity()?,isolated:policy.mode==Mode::Isolated,desktop:policy.desktop,action:a.clone()},cancel,Duration::from_secs(15))
}
pub fn cloud(intent:&str,cancel:&Cancel)->Result<Plan>{
    ensure!(intent.len()<=4096,"intent exceeds limit");
    Ok(serde_json::from_value(invoke(&Request::Cloud{intent:intent.into()},cancel,Duration::from_secs(35))?)?)
}
fn perform(req:Request)->Result<Value>{
    match req{
        Request::Cloud{intent}=>Ok(serde_json::to_value(crate::planner::cloud(&intent)?)?),
        Request::Action{root,identity,isolated,desktop,action}=>{
            let policy=Policy{mode:if isolated{Mode::Isolated}else{Mode::TrustedWorkspace},desktop,cloud:false,cache:false};
            let plan=Plan{version:1,steps:vec![action]};
            policy.preflight(&plan)?;
            #[cfg(windows)]
            let _reduced=if !isolated&&!plan.steps[0].desktop(){Some(crate::windows_token::ReducedToken::enter()?)}else{None};
            #[cfg(windows)]
            if isolated{crate::windows_appcontainer::verify_current(identity,plan.steps[0].writes())?;}
            #[cfg(target_os="linux")]
            if isolated{
                // No inherited descriptor beyond the IPC endpoints is needed.
                let rc=unsafe{libc::syscall(libc::SYS_close_range,3u32,u32::MAX,0u32)};
                if rc<0{return Err(std::io::Error::last_os_error()).context("close inherited descriptors");}
            }
            #[cfg(windows)]
            let workspace=if isolated{Workspace::open_container_root(&root,identity)?}else{Workspace::open(&root)?};
            #[cfg(not(windows))]
            let workspace=Workspace::open(&root)?;
            ensure!(workspace.identity()?==identity,"workspace identity changed before worker dispatch");
            #[cfg(target_os="linux")]
            if isolated{workspace.restrict_for_action(plan.steps[0].writes())?;}
            #[cfg(not(any(target_os="linux",windows)))]
            if isolated{workspace.restrict()?;}
            let mut engine=Engine{workspace,desktop:NativeDesktop,allow_desktop:desktop,cancel:Cancel::default()};
            let mut result=None;
            engine.run(&plan,|_|Ok(true),|e|{if e.ok{result=Some(e.observation);}})?;
            result.context("missing verified observation")
        }
    }
}
#[cfg(windows)]
pub fn windows_launcher_entry()->Result<()>{
    let mut b=Vec::new();std::io::stdin().take((MAX_REQUEST+1) as u64).read_to_end(&mut b)?;
    ensure!(b.len()<=MAX_REQUEST,"container request exceeds limit");
    let result=(||->Result<()>{
        let req:Request=serde_json::from_slice(&b)?;
        let Request::Action{root,identity,isolated:true,desktop:false,action}=req else{bail!("invalid isolated launcher request");};
        let plan=Plan{version:1,steps:vec![action]};
        Policy{mode:Mode::Isolated,desktop:false,cloud:false,cache:false}.preflight(&plan)?;
        let ws=Workspace::open(&root)?;
        ensure!(ws.identity()?==identity,"container root identity changed");
        crate::windows_appcontainer::launch(&std::env::current_exe()?,"--internal-action-worker",identity,plan.steps[0].writes(),&b)
    })();
    if let Err(e)=result{
        // If a child has already emitted a partial response, the broker's
        // typed parser will reject it rather than reporting a false success.
        let reply=serde_json::to_vec(&Reply::Error{message:format!("{e:#}")})?;
        std::io::stdout().write_all(&reply)?;
    }
    Ok(())
}
pub fn entry()->Result<()>{
    let mut b=Vec::new();
    std::io::stdin().take((MAX_REQUEST+1) as u64).read_to_end(&mut b)?;
    ensure!(b.len()<=MAX_REQUEST,"worker request exceeds limit");
    let reply=match serde_json::from_slice::<Request>(&b).map_err(anyhow::Error::from).and_then(perform){
        Ok(value)=>Reply::Value{value},
        Err(e)=>Reply::Error{message:e.to_string()},
    };
    let b=serde_json::to_vec(&reply)?;
    ensure!(b.len()<=MAX_REPLY,"worker response exceeds limit");
    std::io::stdout().write_all(&b)?;
    Ok(())
}
#[cfg(test)]
mod tests{
    use super::*;
    fn fixture()->Command{
        #[cfg(windows)] {let mut c=Command::new("powershell.exe");c.args(["-NoProfile","-NonInteractive","-Command","$null=[Console]::In.ReadToEnd(); Start-Sleep -Seconds 10"]);c}
        #[cfg(not(windows))] {let mut c=Command::new("/bin/sleep");c.arg("10");c}
    }
    #[test]
    fn active_worker_cancellation_and_deadline(){
        let mut samples=Vec::new();
        for _ in 0..20{
            let c=Cancel::default();let signal=c.clone();
            let t=std::thread::spawn(move||{std::thread::sleep(Duration::from_millis(80));let now=Instant::now();signal.stop();now});
            let result=supervise(fixture(),b"",&c,Duration::from_secs(5));
            let stopped=Instant::now();let signal_time=t.join().unwrap();
            assert!(format!("{:#}",result.unwrap_err()).contains("cancelled"),"fixture must reach active cancellation, not fail early");samples.push(stopped.saturating_duration_since(signal_time).as_micros());
        }
        samples.sort_unstable();
        println!("worker supervisor fixture cancellation: n=20 p50_us={} p95_us={} max_us={}",samples[10],samples[18],samples[19]);
        assert!(samples[18]<=250_000);
        let start=Instant::now();
        let err=supervise(fixture(),b"",&Cancel::default(),Duration::from_millis(100)).unwrap_err();
        assert!(format!("{err:#}").contains("deadline exceeded"));
        assert!(start.elapsed()<Duration::from_secs(2));
    }
    #[test]
    fn mismatched_root_identity_rejected(){
        let d=tempfile::tempdir().unwrap();
        let mut identity=Workspace::open(d.path()).unwrap().identity().unwrap();identity[1]^=1;
        let req=Request::Action{root:d.path().into(),identity,isolated:false,desktop:false,action:Action::Mkdir{path:"out".into()}};
        assert!(perform(req).is_err());assert!(!d.path().join("out").exists());
    }
}

#[cfg(all(test,target_os="linux"))]
mod linux_io_tests{
    use super::*;
    use std::{fs::{self,OpenOptions},path::Path,os::unix::ffi::OsStrExt};
    #[test]
    fn blocked_io_child(){
        let Ok(root)=std::env::var("OPENDIVE_BLOCKED_IO_TEST_ROOT") else{return;};
        let p=Path::new(&root);
        let mut f=fs::File::open(p.join("fifo")).unwrap();
        fs::write(p.join("ready"),std::process::id().to_string()).unwrap();
        let mut byte=[0u8];
        f.read_exact(&mut byte).unwrap();
        panic!("fixture unexpectedly unblocked");
    }
    #[test]
    fn cancel_confirmed_blocking_io(){
        let mut samples=Vec::new();
        for _ in 0..30{
            let d=tempfile::tempdir().unwrap();
            let fifo=std::ffi::CString::new(d.path().join("fifo").as_os_str().as_bytes()).unwrap();
            assert_eq!(unsafe{libc::mkfifo(fifo.as_ptr(),0o600)},0);
            // Keep both FIFO ends open, but send no bytes: a real blocking read.
            let _keeper=OpenOptions::new().read(true).write(true).open(d.path().join("fifo")).unwrap();
            let mut cmd=Command::new(std::env::current_exe().unwrap());
            cmd.args(["--exact","worker::linux_io_tests::blocked_io_child","--nocapture"]).env("OPENDIVE_BLOCKED_IO_TEST_ROOT",d.path());
            let cancel=Cancel::default();let signal=cancel.clone();let ready=d.path().join("ready");
            let t=std::thread::spawn(move||{
                let start=Instant::now();
                loop{
                    if let Ok(s)=fs::read_to_string(&ready){
                        if let Ok(pid)=s.parse::<libc::pid_t>(){
                            let sent=Instant::now();signal.stop();return Some((pid,sent));
                        }
                    }
                    if start.elapsed()>Duration::from_secs(3){signal.stop();return None;}
                    std::thread::sleep(Duration::from_millis(1));
                }
            });
            let result=supervise(cmd,b"",&cancel,Duration::from_secs(5));
            let stopped=Instant::now();
            let (pid,sent)=t.join().unwrap().expect("blocked I/O readiness absent");
            assert!(format!("{:#}",result.unwrap_err()).contains("cancelled"));
            assert_eq!(unsafe{libc::kill(pid,0)},-1,"worker still exists after cancellation");
            assert_eq!(std::io::Error::last_os_error().raw_os_error(),Some(libc::ESRCH));
            samples.push(stopped.saturating_duration_since(sent).as_micros());
        }
        samples.sort_unstable();
        println!("LINUX_BLOCKED_IO_CANCEL samples_us={samples:?} p95_us={}",samples[28]);
        assert!(samples[28]<=250_000);
    }
}
