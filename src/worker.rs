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
    VoiceCloud{intent:String,#[serde(default)] context:Option<Vec<String>>},
    SkillCloud{query:crate::skills::SkillQuery},
    RecoveryCloud{query:crate::adaptive::RecoveryQuery},
    BrowserCloud{query:crate::adaptive::BrowserQuery},
    DesktopCloud{query:crate::adaptive::DesktopQuery},
    RouteCloud{query:crate::adaptive::RouteQuery},
    WorkflowCloud{query:crate::adaptive::RouteQuery},
    VisualCapture{capture:crate::visual_model::ImageRequest},
    VisionCloud{model:String,query:String,image:crate::visual_model::Image},
    VisionBind{evidence:crate::visual_model::VisionEvidence},
    VisionInvoke{request:crate::visual_model::VisionInvoke},
    SurfaceInvoke{request:crate::visual_model::SurfaceInvoke},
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
pub fn voice_cloud(intent:&str,cancel:&Cancel)->Result<Plan>{
    voice_cloud_with_context(intent,None,cancel)
}
pub fn voice_cloud_with_context(intent:&str,context:Option<&[String]>,cancel:&Cancel)->Result<Plan>{
    ensure!(intent.len()<=120,"voice transcript exceeds limit");
    if let Some(names)=context{ensure!(crate::planner::voice_inventory(names.to_vec())?==names,"invalid context inventory");}
    let plan:Plan=serde_json::from_value(invoke(&Request::VoiceCloud{intent:intent.into(),context:context.map(|n|n.to_vec())},cancel,Duration::from_secs(35))?)?;
    crate::planner::validate_voice_context_plan(&plan,context)?;
    Ok(plan)
}
pub(crate) fn skill_cloud(query:&crate::skills::SkillQuery,cancel:&Cancel)->Result<crate::skills::SkillProposal>{
    query.validate()?;
    let proposal=serde_json::from_value(invoke(&Request::SkillCloud{query:query.clone()},cancel,Duration::from_secs(35))?)?;
    crate::skills::validate_skill_proposal(query,&proposal)?;
    Ok(proposal)
}
pub(crate) fn recovery_cloud(query:&crate::adaptive::RecoveryQuery,cancel:&Cancel)->Result<crate::adaptive::RecoveryProposal>{
    query.validate()?;
    let proposal=serde_json::from_value(invoke(&Request::RecoveryCloud{query:query.clone()},cancel,Duration::from_secs(35))?)?;
    crate::adaptive::validate_recovery(query,&proposal)?;
    Ok(proposal)
}
pub(crate) fn browser_cloud(query:&crate::adaptive::BrowserQuery,cancel:&Cancel)->Result<crate::adaptive::BrowserProposal>{
    query.validate()?;
    let proposal=serde_json::from_value(invoke(&Request::BrowserCloud{query:query.clone()},cancel,Duration::from_secs(35))?)?;
    crate::adaptive::validate_browser_proposal(query,&proposal)?;
    Ok(proposal)
}
pub(crate) fn desktop_cloud(query:&crate::adaptive::DesktopQuery,cancel:&Cancel)->Result<crate::adaptive::DesktopProposal>{
    query.validate()?;
    let proposal=serde_json::from_value(invoke(&Request::DesktopCloud{query:query.clone()},cancel,Duration::from_secs(35))?)?;
    crate::adaptive::validate_desktop_proposal(query,&proposal)?;
    Ok(proposal)
}
pub(crate) fn route_cloud(query:&crate::adaptive::RouteQuery,cancel:&Cancel)->Result<crate::adaptive::RouteProposal>{
    query.validate()?;
    let proposal=serde_json::from_value(invoke(&Request::RouteCloud{query:query.clone()},cancel,Duration::from_secs(35))?)?;
    crate::adaptive::validate_route_proposal(query,&proposal)?;
    Ok(proposal)
}
pub(crate) fn workflow_cloud(query:&crate::adaptive::RouteQuery,cancel:&Cancel)->Result<crate::adaptive::WorkflowProposal>{
    query.validate()?;
    let proposal=serde_json::from_value(invoke(&Request::WorkflowCloud{query:query.clone()},cancel,Duration::from_secs(35))?)?;
    crate::adaptive::validate_workflow(query,&proposal)?;Ok(proposal)
}
#[cfg(windows)]
pub(crate) fn capture_visual(capture:&crate::visual_model::ImageRequest,cancel:&Cancel)->Result<Value>{
    capture.validate()?;
    invoke(&Request::VisualCapture{capture:capture.clone()},cancel,Duration::from_secs(15))
}
#[cfg(windows)]
pub(crate) fn vision_cloud(model:&str,query:&str,image:&crate::visual_model::Image,cancel:&Cancel)->Result<Value>{
    crate::visual_model::validate_model_name(model)?;image.validate()?;
    let result=invoke(&Request::VisionCloud{model:model.into(),query:query.into(),image:image.clone()},cancel,Duration::from_secs(35))?;
    let p:crate::visual_model::Proposal=serde_json::from_value(result["proposal"].clone())?;p.validate()?;
    ensure!(result["model"]==model,"vision worker model mismatch");
    Ok(result)
}
#[cfg(windows)]
pub(crate) fn bind_vision(e:&crate::visual_model::VisionEvidence,cancel:&Cancel)->Result<Value>{
    e.point()?;invoke(&Request::VisionBind{evidence:e.clone()},cancel,Duration::from_secs(15))
}
#[cfg(windows)]
pub(crate) fn invoke_vision(r:&crate::visual_model::VisionInvoke,cancel:&Cancel)->Result<Value>{
    r.validate()?;invoke(&Request::VisionInvoke{request:r.clone()},cancel,Duration::from_secs(15))
}
#[cfg(windows)]
pub(crate) fn invoke_surface(r:&crate::visual_model::SurfaceInvoke,cancel:&Cancel)->Result<Value>{
    r.validate()?;invoke(&Request::SurfaceInvoke{request:r.clone()},cancel,Duration::from_secs(15))
}
fn perform(req:Request)->Result<Value>{
    match req{
        Request::Cloud{intent}=>Ok(serde_json::to_value(crate::planner::cloud(&intent)?)?),
        Request::SkillCloud{query}=>Ok(serde_json::to_value(crate::planner::skill_cloud(&query)?)?),
        Request::RecoveryCloud{query}=>Ok(serde_json::to_value(crate::planner::recovery_cloud(&query)?)?),
        Request::BrowserCloud{query}=>Ok(serde_json::to_value(crate::planner::browser_cloud(&query)?)?),
        Request::DesktopCloud{query}=>Ok(serde_json::to_value(crate::planner::desktop_cloud(&query)?)?),
        Request::RouteCloud{query}=>Ok(serde_json::to_value(crate::planner::route_cloud(&query)?)?),
        Request::WorkflowCloud{query}=>Ok(serde_json::to_value(crate::planner::workflow_cloud(&query)?)?),
        Request::VisualCapture{capture}=>{
            #[cfg(windows)] {crate::windows_uia::visual_model_image(&capture)}
            #[cfg(not(windows))] {let _=capture;bail!("visual capture is Windows-only")}
        },
        Request::VisionCloud{model,query,image}=>crate::visual_model::infer(&model,&query,&image),
        Request::VisionBind{evidence}=>{
            #[cfg(windows)] {crate::windows_uia::bind_vision(&evidence)}
            #[cfg(not(windows))] {let _=evidence;bail!("vision binding is Windows-only")}
        },
        Request::VisionInvoke{request}=>{
            #[cfg(windows)] {crate::windows_uia::invoke_vision(&request)}
            #[cfg(not(windows))] {let _=request;bail!("vision invocation is Windows-only")}
        },
        Request::SurfaceInvoke{request}=>{
            #[cfg(windows)] {crate::windows_uia::invoke_surface(&request)}
            #[cfg(not(windows))] {let _=request;bail!("surface invocation is Windows-only")}
        },
        Request::VoiceCloud{intent,context}=>Ok(serde_json::to_value(crate::planner::voice_cloud_with_context(&intent,context.as_deref())?)?),
        Request::Action{root,identity,isolated,desktop,action}=>{
            let policy=Policy{mode:if isolated{Mode::Isolated}else{Mode::TrustedWorkspace},desktop,cloud:false,cache:false};
            let plan=Plan{version:1,steps:vec![action]};
            policy.preflight(&plan)?;
            #[cfg(windows)]
            let _reduced=if !isolated&&!plan.steps[0].desktop(){Some(crate::windows_token::ReducedToken::enter().context("enter reduced worker token")?)}else{None};
            #[cfg(windows)]
            if isolated{crate::windows_appcontainer::verify_current(identity,plan.steps[0].writes())?;}
            #[cfg(target_os="linux")]
            if isolated{
                // No inherited descriptor beyond the IPC endpoints is needed.
                let rc=unsafe{libc::syscall(libc::SYS_close_range,3u32,u32::MAX,0u32)};
                if rc<0{return Err(std::io::Error::last_os_error()).context("close inherited descriptors");}
            }
            #[cfg(windows)]
            let workspace=if isolated{Workspace::open_container_root(&root,identity).context("open isolated worker workspace")?}else{Workspace::open(&root).context("open trusted worker workspace")?};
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
        Err(e)=>Reply::Error{message:format!("{e:#}")},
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

// A dedicated read-only desktop worker. No filesystem, cloud, mutation, or
// general command requests can enter this endpoint. Broker remains the consent
// boundary; this is not a separate OS identity or an arbitrary code sandbox.
#[cfg(any(target_os="linux",windows))]
pub struct PersistentDesktop {
    running:Running,
    requests:mpsc::SyncSender<Vec<u8>>,
    replies:mpsc::Receiver<Result<Vec<u8>>>,
    count:u32,
    failed:bool,
}
#[cfg(any(target_os="linux",windows))]
impl PersistentDesktop {
    pub fn start(policy:Policy,cancel:&Cancel)->Result<Self>{
        #[cfg(target_os="linux")]
        use std::os::unix::process::CommandExt;
        use std::io::{BufRead,BufReader};
        policy.validate()?;
        ensure!(policy.mode==Mode::TrustedWorkspace&&policy.desktop,"persistent desktop permission missing");
        cancel.check()?;
        let mut cmd=Command::new(std::env::current_exe()?);
        cmd.arg("--internal-desktop-worker");
        #[cfg(target_os="linux")] {
        cmd.process_group(0);
        let parent=std::process::id() as libc::pid_t;
        unsafe{cmd.pre_exec(move||{
            if libc::prctl(libc::PR_SET_PDEATHSIG,libc::SIGKILL,0,0,0)!=0{return Err(std::io::Error::last_os_error());}
            if libc::getppid()!=parent{return Err(std::io::Error::from_raw_os_error(libc::ECHILD));}
            Ok(())
        });}
        }
        let child=cmd.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn()?;
        let mut running=Running{child:Some(child),#[cfg(windows)] job:None};
        #[cfg(windows)] {running.job=Some(crate::windows_job::Job::attach(running.child.as_ref().unwrap())?);}
        cancel.check()?;
        let child=running.child.as_mut().unwrap();
        let mut input=child.stdin.take().context("missing desktop input")?;
        let output=child.stdout.take().context("missing desktop output")?;
        let (tx,rx)=mpsc::sync_channel::<Vec<u8>>(1);
        std::thread::Builder::new().name("desktop-input".into()).spawn(move||{
            while let Ok(b)=rx.recv(){if input.write_all(&b).and_then(|_|input.flush()).is_err(){break;}}
        })?;
        let (rtx,rrx)=mpsc::sync_channel(1);
        std::thread::Builder::new().name("desktop-output".into()).spawn(move||{
            let mut reader=BufReader::new(output);
            loop{
                let mut b=Vec::new();
                let r=reader.by_ref().take((MAX_REPLY+1) as u64).read_until(b'\n',&mut b);
                let result=(||->Result<Vec<u8>>{
                    ensure!(r?>0,"desktop worker closed");
                    ensure!(b.len()<=MAX_REPLY&&b.last()==Some(&b'\n'),"invalid desktop reply frame");
                    Ok(b)
                })();
                let bad=result.is_err();
                if rtx.send(result).is_err()||bad{break;}
            }
        })?;
        Ok(Self{running,requests:tx,replies:rrx,count:0,failed:false})
    }
    pub fn action(&mut self,a:&Action,policy:Policy,cancel:&Cancel)->Result<Value>{
        ensure!(!self.failed,"persistent desktop worker is poisoned; no replay");
        let result=self.action_inner(a,policy,cancel);
        if result.is_err(){
            self.failed=true;
            // Kill the process group immediately; don't leave an outstanding action.
            let dead=Running{child:None,#[cfg(windows)] job:None};
            drop(std::mem::replace(&mut self.running,dead));
        }
        result
    }
    fn action_inner(&mut self,a:&Action,policy:Policy,cancel:&Cancel)->Result<Value>{
        policy.preflight(&Plan{version:1,steps:vec![a.clone()]})?;
        ensure!(policy.mode==Mode::TrustedWorkspace&&policy.desktop,"desktop permission missing");
        ensure!(matches!(a,Action::DesktopInspect|Action::DesktopObserve{..}) || cfg!(windows)&&matches!(a,Action::DesktopEditControls{..}|Action::DesktopSetText{..}|Action::DesktopUiaObserve{..}|Action::DesktopVisualGround{..}|Action::DesktopVisualInvoke{..}|Action::DesktopUiaSetValue{..}|Action::DesktopUiaToggle{..}|Action::DesktopUiaInvoke{..}|Action::DesktopUiaSelect{..}|Action::DesktopLaunchScoped{..}),"unsupported persistent action");
        ensure!(self.count<crate::engine::MAX_STEPS as u32,"desktop session limit reached");
        cancel.check()?;
        let mut b=serde_json::to_vec(a)?;b.push(b'\n');
        ensure!(b.len()<=MAX_REQUEST,"desktop request too large");
        self.requests.try_send(b).map_err(|_|anyhow::anyhow!("desktop request channel unavailable"))?;
        let start=Instant::now();
        let bytes=loop{
            cancel.check().context("persistent desktop cancelled")?;
            let left=Duration::from_secs(15).saturating_sub(start.elapsed());
            ensure!(!left.is_zero(),"desktop worker deadline exceeded");
            match self.replies.recv_timeout(left.min(POLL)){
                Ok(v)=>{cancel.check()?;break v?;},
                Err(mpsc::RecvTimeoutError::Timeout)=>{},
                Err(mpsc::RecvTimeoutError::Disconnected)=>bail!("desktop reply disconnected"),
            }
        };
        let value=match serde_json::from_slice::<Reply>(&bytes)?{
            Reply::Value{value}=>value,
            Reply::Error{message}=>bail!("{message}"),
        };
        self.count+=1;
        let expected_pid=self.running.child.as_ref().context("missing desktop worker")?.id();
        ensure!(value["verified"].as_bool()==Some(true)&&value["worker_pid"].as_u64()==Some(expected_pid as u64)&&value["session_action_index"].as_u64()==Some(self.count as u64),"desktop response identity mismatch");
        Ok(value)
    }
}
#[cfg(any(target_os="linux",windows))]
pub fn desktop_entry()->Result<()>{
    use std::io::{BufRead,BufReader};
    let input=std::io::stdin();let mut reader=BufReader::new(input.lock());
    let stdout=std::io::stdout();let mut out=stdout.lock();
    #[cfg(target_os="linux")]
    let mut session=None;
    #[cfg(windows)]
    let mut desktop=NativeDesktop;
    let policy=Policy{mode:Mode::TrustedWorkspace,desktop:true,cloud:false,cache:false};
    for sequence in 1..=crate::engine::MAX_STEPS{
        let mut b=Vec::new();
        let n=reader.by_ref().take((MAX_REQUEST+1) as u64).read_until(b'\n',&mut b)?;
        if n==0{return Ok(());}
        ensure!(b.len()<=MAX_REQUEST&&b.last()==Some(&b'\n'),"invalid desktop request frame");
        let result=(||->Result<Value>{
            let a=serde_json::from_slice::<Action>(&b)?;
            policy.preflight(&Plan{version:1,steps:vec![a.clone()]})?;
            ensure!(matches!(a,Action::DesktopInspect|Action::DesktopObserve{..}) || cfg!(windows)&&matches!(a,Action::DesktopEditControls{..}|Action::DesktopSetText{..}|Action::DesktopUiaObserve{..}|Action::DesktopVisualGround{..}|Action::DesktopVisualInvoke{..}|Action::DesktopUiaSetValue{..}|Action::DesktopUiaToggle{..}|Action::DesktopUiaInvoke{..}|Action::DesktopUiaSelect{..}|Action::DesktopLaunchScoped{..}),"unsupported desktop worker action");
            #[cfg(target_os="linux")]
            let mut v={
                if session.is_none(){session=Some(crate::linux_atspi::ReadSession::start()?);}
                let s=session.as_ref().unwrap();
                match a{
                    Action::DesktopInspect=>s.inventory()?,
                    Action::DesktopObserve{pid,samples}=>s.observe(pid,samples)?,
                    _=>unreachable!()
                }
            };
            #[cfg(windows)]
            let mut v={use crate::engine::Desktop; desktop.execute(&a)?};
            v["worker_pid"]=serde_json::json!(std::process::id());
            v["session_action_index"]=serde_json::json!(sequence);
            Ok(v)
        })();
        let failed=result.is_err();
        let reply=match result{Ok(value)=>Reply::Value{value},Err(e)=>Reply::Error{message:e.to_string()}};
        let mut data=serde_json::to_vec(&reply)?;data.push(b'\n');
        ensure!(data.len()<=MAX_REPLY,"desktop reply too large");out.write_all(&data)?;out.flush()?;
        if failed{return Ok(());}
    }
    Ok(())
}

#[cfg(all(test,windows))]
#[path="../tests/support/windows_profile.rs"]
mod cancel_profiles;
#[cfg(all(test,windows))]
mod windows_container_cancel{
    use super::*;
    use std::{fs,ffi::c_void,os::windows::io::{OwnedHandle,FromRawHandle,AsRawHandle}};
    #[link(name="kernel32")] extern "system"{
        fn OpenProcess(access:u32,inherit:i32,pid:u32)->*mut c_void;
        fn WaitForSingleObject(h:*mut c_void,ms:u32)->u32;
    }
    fn read_payload()->Vec<u8>{
        let mut b=Vec::new();std::io::stdin().take(65537).read_to_end(&mut b).unwrap();assert!(b.len()<=65536);b
    }
    #[test]
    #[ignore="internal test-only launcher"]
    fn launcher(){
        let b=read_payload();let v:Value=serde_json::from_slice(&b).unwrap();
        let identity:[u64;2]=serde_json::from_value(v["identity"].clone()).unwrap();
        crate::windows_appcontainer::launch(&std::env::current_exe().unwrap(),"--ignored --exact worker::windows_container_cancel::child --nocapture",identity,true,&b).unwrap();
    }
    #[test]
    #[ignore="internal test-only AppContainer child"]
    fn child(){
        let b=read_payload();let v:Value=serde_json::from_slice(&b).unwrap();
        let identity:[u64;2]=serde_json::from_value(v["identity"].clone()).unwrap();
        crate::windows_appcontainer::verify_current(identity,true).unwrap();
        let root=PathBuf::from(v["root"].as_str().unwrap());
        let ws=Workspace::open_container_root(&root,identity).unwrap();
        assert_eq!(ws.identity().unwrap(),identity);
        let ready=v["ready"].as_str().unwrap();
        ws.create(ready,&std::process::id().to_string()).unwrap();
        // No network or personal files. The delayed write must never execute.
        std::thread::sleep(Duration::from_secs(10));
        ws.create(v["late"].as_str().unwrap(),"unexpected").unwrap();
        panic!("cancel fixture was not terminated");
    }
    #[test]
    #[ignore="disposable profile, explicit Windows G1 CI"]
    fn active_appcontainer_cancellation(){run_active(20,false);}
    #[test]
    #[ignore="bounded CPU contention, disposable profile; explicit G1 evidence"]
    fn active_appcontainer_cancellation_under_load(){run_active(40,true);}
    struct Load{stop:std::sync::Arc<std::sync::atomic::AtomicBool>,threads:Vec<std::thread::JoinHandle<()>>}
    impl Load{
        fn start(enabled:bool)->Self{
            use std::sync::{Arc,atomic::{AtomicBool,Ordering}};
            let stop=Arc::new(AtomicBool::new(false));let mut threads=Vec::new();
            let count=if enabled{(std::thread::available_parallelism().map(|n|n.get()).unwrap_or(2)/2).clamp(1,4)}else{0};
            for _ in 0..count{let flag=stop.clone();threads.push(std::thread::spawn(move||{
                let mut x=1u64;
                while !flag.load(Ordering::Relaxed){for _ in 0..2048{x=std::hint::black_box(x.wrapping_mul(6364136223846793005).wrapping_add(1));}}
            }));}
            Self{stop,threads}
        }
    }
    impl Drop for Load{fn drop(&mut self){self.stop.store(true,std::sync::atomic::Ordering::Relaxed);for t in self.threads.drain(..){let _=t.join();}}}
    fn run_active(trials:usize,loaded:bool){ campaign(trials,loaded,false); }
    #[test]
    #[ignore="G5 protocol only, explicit disposable Windows CI"]
    fn voice_stop_active_container(){
        campaign(50,false,true);
        campaign(50,true,true);
    }
    fn campaign(trials:usize,loaded:bool,voice:bool){
        let load=Load::start(loaded);
        let d=tempfile::tempdir().unwrap();let root=d.path().join("root");fs::create_dir(&root).unwrap();
        let identity=Workspace::open(&root).unwrap().identity().unwrap();
        let exe=super::cancel_profiles::copy_executable(d.path(),&std::env::current_exe().unwrap());
        let mut profiles=super::cancel_profiles::Profiles::new();
        profiles.add(&crate::windows_appcontainer::profile_name(identity,true));
        let sid=crate::windows_appcontainer::profile_sid(identity,true).unwrap();
        super::cancel_profiles::grant_executable(d.path(),&exe,&sid);
        super::cancel_profiles::grant(&root,&sid,"(OI)(CI)M");
        super::cancel_profiles::low_integrity(&root);
        let mut both=Vec::new();let mut broker=Vec::new();let mut kernel=Vec::new();
        for i in 0..trials{
            let ready=format!("ready-{i}");let late=format!("late-{i}");
            let payload=serde_json::to_vec(&serde_json::json!({"root":root,"identity":identity,"ready":ready,"late":late})).unwrap();
            let mut cmd=Command::new(&exe);cmd.args(["--ignored","--exact","worker::windows_container_cancel::launcher","--nocapture"]);
            let cancel=Cancel::default();let signal=cancel.clone();let ready_path=root.join(&ready);
            let t=std::thread::spawn(move||{
                let start=Instant::now();
                while start.elapsed()<Duration::from_secs(5){
                    if let Ok(s)=fs::read_to_string(&ready_path){
                        if let Ok(pid)=s.parse::<u32>(){
                            let h=unsafe{OpenProcess(0x00100000,0,pid)};
                            if !h.is_null(){
                                let h=unsafe{OwnedHandle::from_raw_handle(h)};
                                if unsafe{WaitForSingleObject(h.as_raw_handle(),0)}==258{
                                    let sent=Instant::now();
                                    if voice { crate::voice::inject_stop(signal.clone()); } else { signal.stop(); }
                                    let status=unsafe{WaitForSingleObject(h.as_raw_handle(),1000)};
                                    return Some((sent,sent.elapsed().as_micros(),status));
                                }
                            }
                        }
                    }
                    std::thread::sleep(Duration::from_millis(1));
                }
                signal.stop();None
            });
            let result=supervise(cmd,&payload,&cancel,Duration::from_secs(8));let stopped=Instant::now();
            let (sent,dead_us,status)=t.join().unwrap().expect("container readiness and live process not confirmed");
            assert!(format!("{:#}",result.unwrap_err()).contains("cancelled"));
            assert_eq!(status,0,"actual AppContainer process still alive");
            assert!(!root.join(&late).exists(),"late write after cancellation");
            let broker_us=stopped.saturating_duration_since(sent).as_micros();
            broker.push(broker_us);kernel.push(dead_us);
            if voice {
                let elapsed=broker_us.max(dead_us);
                both.push(elapsed);
                println!("G5_PROTOCOL_ACTIVE_TRIAL {}",serde_json::json!({"trial":i,"loaded":loaded,"broker_us":broker_us,"container_exit_us":dead_us,"both_us":elapsed,"late_write":false}));
            } else {
            println!("G1_ACTIVE_CONTAINER_CANCEL_TRIAL {}",serde_json::json!({"trial":i,"broker_us":broker_us,"container_exit_us":dead_us,"late_write":false}));
            }
        }
        broker.sort_unstable();kernel.sort_unstable();
        let p95=(trials*95).div_ceil(100)-1;
        if voice {
            both.sort_unstable();
            println!("G5_PROTOCOL_ACTIVE_RESULT {}",serde_json::json!({"trials":trials,"loaded":loaded,"load_threads":load.threads.len(),"both_p95_us":both[p95],"both_max_us":both[trials-1],"late_writes":0,"speech_measured":false}));
            assert!(both[p95]<=250_000);
        } else {
        println!("G1_ACTIVE_CONTAINER_CANCEL_RESULT {}",serde_json::json!({"trials":trials,"loaded":loaded,"load_threads":load.threads.len(),"broker_p95_us":broker[p95],"container_exit_p95_us":kernel[p95],"broker_max_us":broker[trials-1],"container_exit_max_us":kernel[trials-1],"late_writes":0}));
        }
        assert!(broker[p95]<=250_000&&kernel[p95]<=250_000);
        drop(profiles);
    }
}
