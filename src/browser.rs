//! Opt-in loopback-only browser CLI. Separate trusted deployment mode; not
//! available to model plans, isolated workspace actions or external origins.
use anyhow::{ensure,bail,Result,Context};
use serde::{Deserialize,Serialize};
use serde_json::Value;
use std::{path::PathBuf,io::Read};
use crate::engine::Cancel;

// Browser execution is not a model-inference task. Remove the configured
// model secret before starting its trusted interpreter or descendants.
fn configure_browser_env(command:&mut std::process::Command){
    command.env_remove("OPENDIVE_API_KEY");
}
const MAX_PLAN:usize=65536;
const MAX_STEPS:usize=32;
#[derive(Clone,Debug,Deserialize,Serialize)]
#[serde(tag="type",rename_all="snake_case",deny_unknown_fields)]
enum Action{
    Observe,Open{url:String},Finish,
    Navigate{url:String,expected_title:String},
    Read{id:String,expected:String},
    Fill{id:String,value:String},
    Click{id:String,verify_id:String,expected:String},
    Activate{id:String,verify_id:String,expected:String},
    ClickTransition{id:String,verify_id:String,before:String,expected:String},
    Check{id:String},Uncheck{id:String},CheckKey{id:String},UncheckKey{id:String},
    Select{id:String,value:String},ApiGet{url:String,expected:Value},
}
#[derive(Debug,Deserialize,Serialize)]
#[serde(deny_unknown_fields)]
struct Plan{version:u8,steps:Vec<Action>}
fn validate_origin(s:&str)->Result<()>{validate_origin_mode(s,false)}
fn validate_origin_mode(s:&str,network_fixture:bool)->Result<()>{
    let prefix=if network_fixture{"http://192.0.2.1:"}else{"http://127.0.0.1:"};
    let port=s.strip_prefix(prefix).context("origin outside selected deployment scope")?;
    let p=port.parse::<u16>()?;
    ensure!(p>=1024&&port==p.to_string(),"invalid explicit port");Ok(())
}
fn semantic_name(s:&str)->bool{
    !s.is_empty()&&s.len()<=512&&s.chars().count()<=160&&s.trim()==s&&!s.chars().any(char::is_control)
}
fn semantic_role(s:&str)->bool{
    matches!(s,"button"|"link"|"checkbox"|"radio"|"textbox"|"combobox"|"listbox"|"heading"|"status"|"spinbutton")
}
fn id(s:&str)->bool{
    if let Some(name)=s.strip_prefix("label:"){return semantic_name(name);}
    if let Some(role)=s.strip_prefix("unique_role:"){return semantic_role(role);}
    if let Some(rest)=s.strip_prefix("role:"){return rest.split_once(':').is_some_and(|(role,name)|semantic_role(role)&&semantic_name(name));}
    let name=s.strip_prefix("dom_id:").or_else(||s.strip_prefix("name:")).unwrap_or(s);
    !name.is_empty()&&name.len()<=64&&name.bytes().all(|b|b.is_ascii_alphanumeric()||b==b'-'||b==b'_')
}
fn validate_url(s:&str,origin:&str)->Result<()>{
    let rest=s.strip_prefix(origin).context("origin denied")?;
    ensure!(rest.starts_with('/')&&!rest.starts_with("//")&&!rest.contains('\\')&&!rest.contains('#')&&s.len()<=2048&&s.bytes().all(|b|(33..=126).contains(&b)),"invalid local URL");
    Ok(())
}
impl Plan{
    fn validate(&self,origin:&str)->Result<()>{
        ensure!(self.version==1&&(1..=MAX_STEPS).contains(&self.steps.len()),"invalid browser plan version or size");
        for a in &self.steps{
            match a{
                Action::Observe|Action::Finish=>{},
                Action::Open{url}=>validate_url(url,origin)?,
                Action::Navigate{url,expected_title}=>{validate_url(url,origin)?;ensure!(expected_title.len()<=4096,"title budget");},
                Action::ApiGet{url,expected}=>{validate_url(url,origin)?;ensure!(serde_json::to_vec(expected)?.len()<=4096,"API expectation budget");},
                Action::Read{id:s,expected}=>{ensure!(id(s)&&expected.len()<=4096,"read field budget");},
                Action::Fill{id:s,value}|Action::Select{id:s,value}=>{ensure!(id(s)&&value.len()<=4096,"control field budget");},
                Action::Click{id:s,verify_id,expected}|Action::Activate{id:s,verify_id,expected}=>{ensure!(id(s)&&id(verify_id)&&expected.len()<=4096,"activation field budget");},
                Action::ClickTransition{id:s,verify_id,before,expected}=>{ensure!(id(s)&&id(verify_id)&&before!=expected&&before.len()<=4096&&expected.len()<=4096,"transition field budget or unchanged state");},
                Action::Check{id:s}|Action::Uncheck{id:s}|Action::CheckKey{id:s}|Action::UncheckKey{id:s}=>{ensure!(id(s),"invalid checkbox ID");},
            }
            ensure!(serde_json::to_vec(a)?.len()<=8192,"action byte budget");
        }Ok(())
    }
}
pub fn cli()->Result<()>{
    let mut args=std::env::args().skip(2);
    let mut origin=None;let mut python=None;let mut plans=Vec::new();let mut execute=false;let mut trusted=false;let mut transport="playwright".to_owned();let mut network_fixture=false;let mut interactive=false;
    while let Some(a)=args.next(){match a.as_str(){
        "--origin"=>{ensure!(origin.is_none(),"duplicate origin");origin=Some(args.next().context("missing origin")?);},
        "--python"=>{ensure!(python.is_none(),"duplicate python");python=Some(PathBuf::from(args.next().context("missing python")?));},
        "--plan"=>{ensure!(plans.len()<32,"maximum 32 workflows per browser lifetime");plans.push(PathBuf::from(args.next().context("missing plan")?));},
        "--session"=>{ensure!(!interactive,"duplicate session flag");interactive=true;},
        "--execute"=>execute=true,"--trusted-local-browser"=>trusted=true,
        "--trusted-network-fixture"=>network_fixture=true,
        "--transport"=>transport=args.next().context("missing transport")?,
        _=>bail!("unknown browser option: {a}")
    }}
    let origin=origin.context("browser requires --origin")?;validate_origin_mode(&origin,network_fixture)?;
    if network_fixture{
        ensure!(cfg!(target_os="linux")&&!trusted&&transport=="local_http","network fixture requires Linux, local_http, and separate opt-in");
        #[cfg(target_os="linux")] {
            // PID 1 namespace symlinks can be unreadable to an unprivileged
            // runner. Require no network interface except loopback instead.
            let dev=std::fs::read_to_string("/proc/net/dev")?;
            let names:Vec<_>=dev.lines().skip(2).filter_map(|line|line.split_once(':').map(|(n,_)|n.trim())).collect();
            ensure!(names==["lo"],"network fixture requires loopback-only namespace");
            let routes=std::fs::read_to_string("/proc/net/route")?;
            ensure!(routes.lines().skip(1).all(|l|l.split_whitespace().next()==Some("lo")),"non-loopback route denied");
        }
    }
    ensure!(matches!(transport.as_str(),"playwright"|"local_http"|"proxy_http"|"proxy_direct"),"unknown transport");
    ensure!(interactive==plans.is_empty(),"choose exactly one of --session or --plan");
    ensure!(!interactive||execute,"browser session requires --execute");
    let mut batch=Vec::new();let mut total=0usize;
    for path in plans{
        let mut data=Vec::new();std::fs::File::open(path)?.take((MAX_PLAN+1) as u64).read_to_end(&mut data)?;
        total+=data.len();ensure!(data.len()<=MAX_PLAN&&total<=1048576,"browser plan exceeds budget");
        let plan:Plan=serde_json::from_slice(&data)?;plan.validate(&origin)?;ensure!(!plan.steps.iter().any(|a|matches!(a,Action::Finish)),"finish is session-only");batch.push(plan);
    }
    ensure!(!execute||trusted||network_fixture,"execution requires explicit trusted browser scope");
    if interactive{batch.push(Plan{version:1,steps:vec![]});}
    else{println!("{}",serde_json::json!({"execute":execute,"origin":origin,"transport":transport,"plans":batch}));}
    if !execute{return Ok(());}
    let python=python.context("explicit trusted --python interpreter path required")?;
    ensure!(python.is_absolute()&&python.is_file(),"python must be absolute executable file");
    let cancel=Cancel::default();let signal=cancel.clone();ctrlc::set_handler(move||signal.stop())?;
    #[cfg(any(target_os="linux",windows))] {run(&python,&origin,&transport,&batch,&cancel,interactive)}
    #[cfg(not(any(target_os="linux",windows)))] {let _=(python,origin,transport,batch,cancel);bail!("browser CLI unavailable on this platform")}
}
// One bounded, cancellation-aware input frame. Only one reader at a
// time; timeout/EOF/denial is terminal and drops the supervised worker.
#[cfg(any(target_os="linux",windows))]
fn read_session_frame(limit:usize,cancel:&Cancel)->Result<Vec<u8>>{
    use std::{io::{self,BufRead,Read},sync::mpsc,time::{Instant,Duration}};
    let (tx,rx)=mpsc::sync_channel(1);
    let reader=std::thread::Builder::new().name("browser-session-input".into()).spawn(move||{
        let result=(||->Result<Vec<u8>>{
            let stdin=io::stdin();let mut input=stdin.lock().take((limit+1) as u64);
            let mut bytes=Vec::new();input.read_until(b'\n',&mut bytes)?;
            ensure!(bytes.len()<=limit&&bytes.last()==Some(&b'\n'),"invalid or closed browser session frame");
            Ok(bytes)
        })();
        let _=tx.send(result);
    })?;
    let start=Instant::now();
    loop{
        cancel.check()?;
        let left=Duration::from_secs(120).saturating_sub(start.elapsed());
        ensure!(!left.is_zero(),"browser session input deadline");
        match rx.recv_timeout(left.min(Duration::from_millis(20))){
            Ok(v)=>{reader.join().map_err(|_|anyhow::anyhow!("browser input reader panicked"))?;cancel.check()?;return v},
            Err(mpsc::RecvTimeoutError::Timeout)=>{},
            Err(mpsc::RecvTimeoutError::Disconnected)=>bail!("browser input disconnected"),
        }
    }
}
#[cfg(any(target_os="linux",windows))]
fn run(python:&std::path::Path,origin:&str,transport:&str,batch:&[Plan],cancel:&Cancel,interactive:bool)->Result<()>{
    use std::{io::{BufRead,BufReader,Write},process::{Child,Command,Stdio},sync::mpsc,time::{Instant,Duration}};
    #[cfg(target_os="linux")]
    use std::os::unix::process::CommandExt;
    #[cfg(windows)] use std::os::windows::process::CommandExt;
    struct Running(Child, #[cfg(windows)] Option<crate::windows_job::Job>);
    impl Drop for Running{fn drop(&mut self){
        #[cfg(windows)] {self.1.take();}
        #[cfg(target_os="linux")]
        unsafe{libc::kill(-(self.0.id() as libc::pid_t),libc::SIGKILL);}
        let _=self.0.kill();
        let deadline=Instant::now()+Duration::from_millis(100);
        while Instant::now()<deadline{if matches!(self.0.try_wait(),Ok(Some(_))){return;}std::thread::sleep(Duration::from_millis(2));}
    }}
    let mut worker=None;
    if interactive{
        println!("{}",serde_json::json!({"ready":true,"origin":origin,"max_actions":MAX_STEPS,"session_only":true,"task_outcome_verified":false}));
        std::io::stdout().flush()?;
    }
    for (task_index,plan) in batch.iter().enumerate(){
      let task_start=Instant::now();
      for index in 0..MAX_STEPS{
        cancel.check()?;
        let owned;
        let a=if interactive{
            owned=serde_json::from_slice::<Action>(&read_session_frame(8192,cancel)?)?;
            Plan{version:1,steps:vec![owned.clone()]}.validate(origin)?;
            ensure!(index+1<MAX_STEPS||matches!(owned,Action::Finish),"session action budget requires finish");
            println!("{}",serde_json::json!({"approval_required":true,"step":index+1,"action":owned}));
            std::io::stdout().flush()?;
            ensure!(std::str::from_utf8(&read_session_frame(128,cancel)?)?.trim()=="y","browser action declined");
            &owned
        }else{
            let Some(a)=plan.steps.get(index) else{break};
            ensure!(crate::approval::consent(&format!("Approve exact browser action at {origin}? {}",crate::approval::display_json(a)?),cancel)?,"browser action declined");
            a
        };
        cancel.check()?;
        if worker.is_none(){
            // Embedded audited source, not a script resolved from the workspace.
            let source=concat!(include_str!("../tools/g3_browser.py"),"\n",include_str!("../tools/g3_embedded_worker.py"));
            let mut command=Command::new(python);
            configure_browser_env(&mut command);
            // Fixed short bootstrap; only the compiled-in source is sent over
            // the private pipe. This avoids the Windows 32767 UTF-16
            // command-line limit without creating a writable script file.
            const BOOTSTRAP:&str=r#"import sys
header=sys.stdin.buffer.readline(16)
if not header.endswith(b'\n') or not header[:-1].isdigit(): raise SystemExit(2)
n=int(header)
if not 1<=n<=131072: raise SystemExit(2)
source=sys.stdin.buffer.read(n)
if len(source)!=n: raise SystemExit(2)
exec(compile(source,'<opendive-embedded-browser>','exec'),globals())
"#;
            ensure!(!source.is_empty()&&source.len()<=131072,"embedded browser source exceeds bootstrap budget");
            command.args(["-I","-c",BOOTSTRAP,origin,transport]).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null());
            // Trusted interpreter/environment is required; -I ignores PYTHONPATH.
            #[cfg(target_os="linux")] {
            command.process_group(0);
            let parent=std::process::id() as libc::pid_t;
            unsafe{command.pre_exec(move||{
                if libc::prctl(libc::PR_SET_PDEATHSIG,libc::SIGKILL,0,0,0)!=0{return Err(std::io::Error::last_os_error());}
                if libc::getppid()!=parent{return Err(std::io::Error::from_raw_os_error(libc::ECHILD));}
                Ok(())
            });}
            }
            #[cfg(windows)] command.creation_flags(0x00000004); // CREATE_SUSPENDED
            let mut child=Running(command.spawn()?, #[cfg(windows)] None);
            #[cfg(windows)] {
                child.1=Some(crate::windows_job::Job::attach(&child.0)?);
                crate::windows_job::Job::resume_suspended(&child.0)?;
            }
            cancel.check()?;
            let mut input=child.0.stdin.take().context("worker stdin")?;
            let output=child.0.stdout.take().context("worker stdout")?;
            // The embedded worker cannot start Chromium before job attachment.
            // Send the immutable embedded bytes only after containment.
            // The writer thread prevents a blocked pipe from bypassing the
            // existing cancellation-aware startup deadline.
            let mut bootstrap=format!("{}\n",source.len()).into_bytes();
            bootstrap.extend_from_slice(source.as_bytes());
            bootstrap.extend_from_slice(b"OPENDIVE_BROWSER_START_V1\n");
            // At startup only, GO and the first approved action may both be queued.
            // Every subsequent action still waits for its previous reply.
            let (tx,rx)=mpsc::sync_channel::<Vec<u8>>(2);
            std::thread::spawn(move||{
                if input.write_all(&bootstrap).and_then(|_|input.flush()).is_err(){return;}
                while let Ok(bytes)=rx.recv(){if input.write_all(&bytes).and_then(|_|input.flush()).is_err(){break;}}
            });
            let (reply_tx,reply_rx)=mpsc::sync_channel::<Result<Vec<u8>>>(1);
            std::thread::spawn(move||{
                let mut reader=BufReader::new(output);
                loop{
                    let mut b=Vec::new();let r=(||->Result<Vec<u8>>{
                        let n=reader.by_ref().take(65537).read_until(b'\n',&mut b)?;
                        ensure!(n>0&&n<=65536&&b.last()==Some(&b'\n'),"invalid browser response frame");Ok(b)
                    })();
                    let bad=r.is_err();if reply_tx.send(r).is_err()||bad{break;}
                }
            });
            // Before any browser starts, authenticate the actual interpreter.
            // Windows venv launchers may spawn a different interpreter PID, but
            // every descendant must be inside the job created before resume.
            let start=Instant::now();
            let ready=loop{
                cancel.check()?;
                let left=Duration::from_secs(15).saturating_sub(start.elapsed());
                ensure!(!left.is_zero(),"browser worker startup deadline");
                match reply_rx.recv_timeout(left.min(Duration::from_millis(10))){
                    Ok(v)=>break v?,Err(mpsc::RecvTimeoutError::Timeout)=>{},
                    Err(mpsc::RecvTimeoutError::Disconnected)=>bail!("browser worker startup disconnected"),
                }
            };
            let ready:Value=serde_json::from_slice(&ready)?;
            ensure!(ready["ready"].as_bool()==Some(true),"browser startup handshake invalid");
            let pid=ready["worker_pid"].as_u64().and_then(|p|u32::try_from(p).ok()).context("invalid browser interpreter PID")?;
            #[cfg(windows)] ensure!(child.1.as_ref().context("missing browser job")?.contains_pid(pid)?,"browser interpreter outside supervised job");
            #[cfg(target_os="linux")] ensure!(pid==child.0.id(),"browser interpreter PID mismatch");
            cancel.check()?;
            tx.try_send(b"OPENDIVE_BROWSER_GO_V1\n".to_vec()).map_err(|_|anyhow::anyhow!("browser startup channel unavailable"))?;
            worker=Some((child,tx,reply_rx,pid));
        }
        let (child,tx,rx,worker_pid)=worker.as_mut().unwrap();let last=if interactive{matches!(a,Action::Finish)}else{index+1==plan.steps.len()};let mut payload=serde_json::to_vec(&serde_json::json!({"task":task_index+1,"sequence":index+1,"last":last,"action":a}))?;payload.push(b'\n');
        cancel.check()?;tx.try_send(payload).map_err(|_|anyhow::anyhow!("browser worker channel unavailable"))?;
        let start=Instant::now();
        let bytes=loop{
            cancel.check().context("browser cancelled; active outcome uncertain")?;
            let remaining=Duration::from_secs(15).saturating_sub(start.elapsed());
            ensure!(!remaining.is_zero(),"browser deadline; outcome uncertain");
            match rx.recv_timeout(remaining.min(Duration::from_millis(10))){
                Ok(v)=>{cancel.check()?;break v?;},
                Err(mpsc::RecvTimeoutError::Timeout)=>{},
                Err(mpsc::RecvTimeoutError::Disconnected)=>bail!("browser worker disconnected; outcome uncertain"),
            }
        };
        let reply:Value=serde_json::from_slice(&bytes)?;
        ensure!(reply["ok"].as_bool()==Some(true),"browser action failed; no replay: {}",reply["error"]);
        #[cfg(windows)] ensure!(child.1.as_ref().context("missing browser job")?.contains_pid(*worker_pid)?,"browser worker left supervised job");
        #[cfg(target_os="linux")] ensure!(child.0.id()==*worker_pid,"browser worker identity mismatch");
        ensure!(reply["worker_pid"].as_u64()==Some(*worker_pid as u64)&&reply["task"].as_u64()==Some(task_index as u64+1)&&reply["sequence"].as_u64()==Some(index as u64+1)&&reply["context_closed"].as_bool()==Some(last)&&reply["observation"]["verified"].as_bool()==Some(true),"worker identity or verification mismatch");
        println!("{}",serde_json::json!({"task":task_index+1,"step":index+1,"route":"browser","ok":true,"broker_us":start.elapsed().as_micros(),"observation":reply["observation"],"worker_pid":reply["worker_pid"],"browser_start_us":reply["browser_start_us"],"context_start_us":reply["context_start_us"],"context_close_us":reply["context_close_us"],"context_closed":reply["context_closed"]}));
        if interactive{std::io::stdout().flush()?;if last{
            println!("{}",serde_json::json!({"session_closed":true,"context_closed":true,"task_outcome_verified":false,"actions":index+1}));
            std::io::stdout().flush()?;return Ok(());
        }}
      }
      ensure!(!interactive,"browser session exhausted without finish");
      println!("{}",serde_json::json!({"route":"browser_task","task":task_index+1,"task_us":task_start.elapsed().as_micros(),"verified":true}));
    }Ok(())
}
#[cfg(test)]
mod tests{
    use super::*;
    #[test] fn browser_does_not_inherit_model_api_key(){
        let mut cmd=std::process::Command::new("unused-fixture");
        cmd.env("OPENDIVE_API_KEY","synthetic-not-a-real-key");
        configure_browser_env(&mut cmd);
        assert!(cmd.get_envs().any(|(name,value)|name==std::ffi::OsStr::new("OPENDIVE_API_KEY")&&value.is_none()));
    }
    #[test] fn exact_attribute_selectors(){
        for good in ["editor","dom_id:editor","name:field_1"]{assert!(id(good));}
        for bad in ["dom_id:","name:x\\\"","css:input","name:foo bar","dom_id:a:b","[id=x]"]{assert!(!id(bad));}
    }
    #[test] fn bounded_semantic_selectors(){
        for good in ["label:Project name","role:button:Apply changes","role:link:Details: overview","unique_role:status","label:名前"]{assert!(id(good));}
        for bad in ["label:","label: leading","role:script:Run","role:button:","role:button:bad\nname","unique_role:button:extra","role:button: trailing ","css:button"]{assert!(!id(bad));}
        assert!(!id(&format!("label:{}","a".repeat(161))));
    }
    #[test] fn strict_origin_and_plan(){
        let o="http://127.0.0.1:8080";
        assert!(validate_origin(o).is_ok());
        for bad in ["http://localhost:8080","http://127.0.0.1:08080","http://127.0.0.1:8080/","https://127.0.0.1:8080"]{assert!(validate_origin(bad).is_err());}
        for bad in ["http://127.0.0.1:80801/x","http://127.0.0.1:8080@evil/x","http://127.0.0.1:8080//evil","http://127.0.0.1:8080/a#b"]{assert!(validate_url(bad,o).is_err());}
        let p:Plan=serde_json::from_str(r#"{"version":1,"steps":[{"type":"check_key","id":"option"}]}"#).unwrap();assert!(p.validate(o).is_ok());
        assert!(serde_json::from_str::<Plan>(r#"{"version":1,"steps":[{"type":"activate","id":"x","verify_id":"y","expected":"z","script":"bad"}]}"#).is_err());
    }
}
