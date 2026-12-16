//! Opt-in loopback-only browser CLI. Separate trusted deployment mode; not
//! available to model plans, isolated workspace actions or external origins.
use anyhow::{ensure,bail,Result,Context};
use serde::{Deserialize,Serialize};
use serde_json::Value;
use std::{path::PathBuf,io::Read};
use crate::engine::Cancel;
const MAX_PLAN:usize=65536;
const MAX_STEPS:usize=32;
#[derive(Clone,Debug,Deserialize,Serialize,PartialEq)]
#[serde(tag="type",rename_all="snake_case",deny_unknown_fields)]
pub(crate) enum Action{
    Navigate{url:String,expected_title:String},
    Read{id:String,expected:String},
    Fill{id:String,value:String},
    Click{id:String,verify_id:String,expected:String},
    Activate{id:String,verify_id:String,expected:String},
    Check{id:String},Uncheck{id:String},CheckKey{id:String},UncheckKey{id:String},
    Select{id:String,value:String},ApiGet{url:String,expected:Value},
    InspectSelectors{ids:Vec<String>},
    InspectControls{},
}
#[derive(Clone,Debug,Deserialize,Serialize,PartialEq)]
#[serde(deny_unknown_fields)]
pub(crate) struct Plan{pub(crate) version:u8,pub(crate) steps:Vec<Action>}
pub(crate) fn validate_origin(s:&str)->Result<()>{validate_origin_mode(s,false)}
fn validate_origin_mode(s:&str,network_fixture:bool)->Result<()>{
    let prefix=if network_fixture{"http://192.0.2.1:"}else{"http://127.0.0.1:"};
    let port=s.strip_prefix(prefix).context("origin outside selected deployment scope")?;
    let p=port.parse::<u16>()?;
    ensure!(p>=1024&&port==p.to_string(),"invalid explicit port");Ok(())
}
pub(crate) fn id(s:&str)->bool{
    let name=s.strip_prefix("dom_id:").or_else(||s.strip_prefix("name:")).unwrap_or(s);
    !name.is_empty()&&name.len()<=64&&name.bytes().all(|b|b.is_ascii_alphanumeric()||b==b'-'||b==b'_')
}
fn validate_url(s:&str,origin:&str)->Result<()>{
    let rest=s.strip_prefix(origin).context("origin denied")?;
    ensure!(rest.starts_with('/')&&!rest.starts_with("//")&&!rest.contains('\\')&&!rest.contains('#')&&s.len()<=2048&&s.bytes().all(|b|(33..=126).contains(&b)),"invalid local URL");
    Ok(())
}
impl Plan{
    pub(crate) fn validate(&self,origin:&str)->Result<()>{
        ensure!(self.version==1&&(1..=MAX_STEPS).contains(&self.steps.len()),"invalid browser plan version or size");
        for a in &self.steps{
            match a{
                Action::Navigate{url,expected_title}=>{validate_url(url,origin)?;ensure!(expected_title.len()<=4096,"title budget");},
                Action::ApiGet{url,expected}=>{validate_url(url,origin)?;ensure!(serde_json::to_vec(expected)?.len()<=4096,"API expectation budget");},
                Action::Read{id:s,expected}=>{ensure!(id(s)&&expected.len()<=4096,"read field budget");},
                Action::Fill{id:s,value}|Action::Select{id:s,value}=>{ensure!(id(s)&&value.len()<=4096,"control field budget");},
                Action::Click{id:s,verify_id,expected}|Action::Activate{id:s,verify_id,expected}=>{ensure!(id(s)&&id(verify_id)&&expected.len()<=4096,"activation field budget");},
                Action::Check{id:s}|Action::Uncheck{id:s}|Action::CheckKey{id:s}|Action::UncheckKey{id:s}=>{ensure!(id(s),"invalid checkbox ID");},
                Action::InspectControls{}=>{},
                Action::InspectSelectors{ids}=>{
                    ensure!((1..=3).contains(&ids.len())&&ids.iter().all(|s|id(s))&&ids.iter().collect::<std::collections::BTreeSet<_>>().len()==ids.len(),"invalid selector inspection");
                },
            }
            ensure!(serde_json::to_vec(a)?.len()<=8192,"action byte budget");
        }Ok(())
    }
}
impl Action{
    pub(crate) fn adaptive_selector(&self)->Option<&str>{
        match self{
            Self::Read{id,..}|Self::Fill{id,..}|Self::Select{id,..}|Self::Check{id}|Self::Uncheck{id}|Self::CheckKey{id}|Self::UncheckKey{id}=>Some(id),
            _=>None
        }
    }
    fn replace_selector(&mut self,selector:String)->Result<()>{
        match self{
            Self::Read{id,..}|Self::Fill{id,..}|Self::Select{id,..}|Self::Check{id}|Self::Uncheck{id}|Self::CheckKey{id}|Self::UncheckKey{id}=>*id=selector,
            _=>bail!("unsupported adaptive selector action")
        }
        Ok(())
    }
}
pub(crate) fn validate_adaptive(plan:&Plan,alternatives:&[Vec<String>],origin:&str)->Result<()>{
    validate_origin(origin)?;plan.validate(origin)?;
    ensure!(plan.steps.len()==alternatives.len()&&plan.steps.len()<=16,"adaptive browser step budget");
    ensure!(matches!(plan.steps.first(),Some(Action::Navigate{..})),"adaptive browser starts with navigation");
    let mut probes=0;
    for(a,alt)in plan.steps.iter().zip(alternatives){
        ensure!(!matches!(a,Action::InspectSelectors{..}|Action::InspectControls{}|Action::Click{..}),"unsupported adaptive action");
        if let Action::Activate{id,verify_id,..}=a{ensure!(id!=verify_id,"activation requires distinct witness");}
        if alt.is_empty(){continue;}
        let primary=a.adaptive_selector().context("alternative not supported for this action")?;
        ensure!(alt.len()<=2&&alt.iter().all(|s|id(s)&&s!=primary)&&alt.iter().collect::<std::collections::BTreeSet<_>>().len()==alt.len(),"invalid selector alternatives");
        probes+=1;
    }
    ensure!(plan.steps.len()+probes<=MAX_STEPS,"adaptive browser dispatch budget");
    Ok(())
}
fn choose_selector(ids:&[String],counts:&Value)->Result<String>{
    let counts=counts.as_array().context("missing selector counts")?;
    ensure!(ids.len()==counts.len(),"selector inspection length mismatch");
    let values=counts.iter().map(|v|v.as_u64().filter(|n|*n<=2).context("invalid selector count")).collect::<Result<Vec<_>>>()?;
    for(id,count)in ids.iter().zip(values){
        if count==0{continue;}
        ensure!(count==1,"ambiguous selector; no fallback");
        return Ok(id.clone());
    }
    bail!("no permitted selector present")
}

pub fn cli()->Result<()>{
    let mut args=std::env::args().skip(2);
    let mut origin=None;let mut python=None;let mut plans=Vec::new();let mut execute=false;let mut trusted=false;let mut transport="playwright".to_owned();let mut network_fixture=false;
    while let Some(a)=args.next(){match a.as_str(){
        "--origin"=>{ensure!(origin.is_none(),"duplicate origin");origin=Some(args.next().context("missing origin")?);},
        "--python"=>{ensure!(python.is_none(),"duplicate python");python=Some(PathBuf::from(args.next().context("missing python")?));},
        "--plan"=>{ensure!(plans.len()<32,"maximum 32 workflows per browser lifetime");plans.push(PathBuf::from(args.next().context("missing plan")?));},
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
    ensure!(!plans.is_empty(),"browser requires --plan");
    let mut batch=Vec::new();let mut total=0usize;
    for path in plans{
        let mut data=Vec::new();std::fs::File::open(path)?.take((MAX_PLAN+1) as u64).read_to_end(&mut data)?;
        total+=data.len();ensure!(data.len()<=MAX_PLAN&&total<=1048576,"browser plan exceeds budget");
        let plan:Plan=serde_json::from_slice(&data)?;plan.validate(&origin)?;batch.push(plan);
    }
    ensure!(!execute||trusted||network_fixture,"execution requires explicit trusted browser scope");
    println!("{}",serde_json::json!({"execute":execute,"origin":origin,"transport":transport,"plans":batch}));
    if !execute{return Ok(());}
    let python=python.context("explicit trusted --python interpreter path required")?;
    ensure!(python.is_absolute()&&python.is_file(),"python must be absolute executable file");
    let cancel=Cancel::default();let signal=cancel.clone();ctrlc::set_handler(move||signal.stop())?;
    #[cfg(any(target_os="linux",windows))] {run(&python,&origin,&transport,&batch,&cancel)}
    #[cfg(not(any(target_os="linux",windows)))] {let _=(python,origin,transport,batch,cancel);bail!("browser CLI unavailable on this platform")}
}
#[cfg(any(target_os="linux",windows))]
pub(crate) fn run(python:&std::path::Path,origin:&str,transport:&str,batch:&[Plan],cancel:&Cancel)->Result<()>{
    run_inner(python,origin,transport,batch,None,None,cancel).map(|_|())
}
#[cfg(any(target_os="linux",windows))]
pub(crate) fn run_adaptive(python:&std::path::Path,origin:&str,plan:&Plan,alternatives:&[Vec<String>],cancel:&Cancel)->Result<Plan>{
    validate_adaptive(plan,alternatives,origin)?;
    let mut done=run_inner(python,origin,"local_http",std::slice::from_ref(plan),Some(alternatives),None,cancel)?;
    ensure!(done.len()==1,"adaptive browser completion mismatch");
    Ok(done.remove(0))
}
#[cfg(any(target_os="linux",windows))]
pub(crate) fn run_observed<F>(python:&std::path::Path,origin:&str,navigation:Action,mut propose:F,cancel:&Cancel)->Result<Plan>
where F:FnMut(Value)->Result<Vec<Action>>{
    validate_origin(origin)?;
    ensure!(matches!(navigation,Action::Navigate{..}),"explicit navigation required");
    let plan=Plan{version:1,steps:vec![navigation,Action::InspectControls{}]};
    plan.validate(origin)?;
    let mut done=run_inner(python,origin,"local_http",&[plan],None,Some(&mut propose),cancel)?;
    ensure!(done.len()==1,"observed browser completion mismatch");
    Ok(done.remove(0))
}
#[cfg(any(target_os="linux",windows))]
fn run_inner(python:&std::path::Path,origin:&str,transport:&str,batch:&[Plan],alternatives:Option<&[Vec<String>]>,mut propose:Option<&mut dyn FnMut(Value)->Result<Vec<Action>>>,cancel:&Cancel)->Result<Vec<Plan>>{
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
    let mut completed=Vec::new();
    for (task_index,plan) in batch.iter().enumerate(){
      let task_start=Instant::now();
      let mut sequence=0usize;
      let mut performed=Vec::new();
      let mut pending=plan.steps.clone();
      let mut index=0usize;
      while index<pending.len(){
        let original=pending[index].clone();
        let mut chosen=original.clone();
        let alt=alternatives.map(|a|a[index].as_slice()).unwrap_or(&[]);
        let probe=if alt.is_empty(){None}else{
            let mut ids=vec![original.adaptive_selector().context("missing primary selector")?.to_owned()];
            ids.extend_from_slice(alt);Some(Action::InspectSelectors{ids})
        };
        for phase in 0..if probe.is_some(){2}else{1}{
        let probing=phase==0&&probe.is_some();
        let a=if probing{probe.as_ref().unwrap()}else{&chosen};
        cancel.check()?;
        ensure!(crate::approval::consent(&format!("Approve exact browser action at {origin}? {}",serde_json::to_string(a)?),cancel)?,"browser action declined");
        cancel.check()?;
        if worker.is_none(){
            // Embedded audited source, not a script resolved from the workspace.
            let source=concat!(include_str!("../tools/g3_browser.py"),"\n",include_str!("../tools/g3_embedded_worker.py"));
            let mut command=Command::new(python);
            command.args(["-I","-c",source,origin,transport]).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null());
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
            input.write_all(b"OPENDIVE_BROWSER_START_V1\n")?;input.flush()?;
            // At startup only, GO and the first approved action may both be queued.
            // Every subsequent action still waits for its previous reply.
            let (tx,rx)=mpsc::sync_channel::<Vec<u8>>(2);
            std::thread::spawn(move||{while let Ok(bytes)=rx.recv(){if input.write_all(&bytes).and_then(|_|input.flush()).is_err(){break;}}});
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
        let (child,tx,rx,worker_pid)=worker.as_mut().unwrap();
        sequence+=1;ensure!(sequence<=MAX_STEPS,"browser dispatch budget");
        let inventory=matches!(a,Action::InspectControls{})&&propose.is_some();
        let last=index+1==pending.len()&&!probing&&!inventory;
        let mut payload=serde_json::to_vec(&serde_json::json!({"task":task_index+1,"sequence":sequence,"last":last,"action":a}))?;payload.push(b'\n');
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
        ensure!(reply["worker_pid"].as_u64()==Some(*worker_pid as u64)&&reply["task"].as_u64()==Some(task_index as u64+1)&&reply["sequence"].as_u64()==Some(sequence as u64)&&reply["context_closed"].as_bool()==Some(last)&&reply["observation"]["verified"].as_bool()==Some(true),"worker identity or verification mismatch");
        if inventory{
            let callback=propose.take().context("missing observation callback")?;
            let steps=callback(reply["observation"]["controls"].clone())?;
            cancel.check()?;
            ensure!((1..=8).contains(&steps.len()),"observed plan budget");
            ensure!(steps.iter().all(|a|matches!(a,Action::Read{..}|Action::Fill{..}|Action::Select{..}|Action::Check{..}|Action::Uncheck{..})),"observed route action denied");
            Plan{version:1,steps:steps.clone()}.validate(origin)?;
            pending.extend(steps);
            continue;
        }
        if probing{
            let Action::InspectSelectors{ids}=a else{unreachable!()};
            let selected=choose_selector(ids,&reply["observation"]["counts"])?;
            let changed=selected!=ids[0];
            println!("{}",serde_json::json!({"event":"browser_selector_resolution","step":index+1,"selected":selected,"fallback":changed,"counts":reply["observation"]["counts"]}));
            chosen.replace_selector(selected)?;
            continue;
        }
        println!("{}",serde_json::json!({"task":task_index+1,"step":index+1,"route":"browser","ok":true,"broker_us":start.elapsed().as_micros(),"observation":reply["observation"],"worker_pid":reply["worker_pid"],"browser_start_us":reply["browser_start_us"],"context_start_us":reply["context_start_us"],"context_close_us":reply["context_close_us"],"context_closed":reply["context_closed"]}));
        performed.push(a.clone());
        }
        index+=1;
      }
      completed.push(Plan{version:1,steps:performed});
      println!("{}",serde_json::json!({"route":"browser_task","task":task_index+1,"task_us":task_start.elapsed().as_micros(),"verified":true}));
    }Ok(completed)
}
#[cfg(test)]
mod tests{
    use super::*;
    #[test] fn exact_attribute_selectors(){
        for good in ["editor","dom_id:editor","name:field_1"]{assert!(id(good));}
        for bad in ["dom_id:","name:x\\\"","css:input","name:foo bar","dom_id:a:b","[id=x]"]{assert!(!id(bad));}
    }
    #[test] fn adaptive_selector_bounds_and_ambiguity(){
        let ids=vec!["name:old".into(),"dom_id:new".into(),"other".into()];
        assert_eq!(choose_selector(&ids,&serde_json::json!([0,1,1])).unwrap(),"dom_id:new");
        assert!(choose_selector(&ids,&serde_json::json!([2,1,0])).is_err());
        assert!(choose_selector(&ids,&serde_json::json!([0,0,0])).is_err());
        assert!(choose_selector(&ids,&serde_json::json!([0,1,9])).is_err());
        let p=Plan{version:1,steps:vec![Action::Navigate{url:"http://127.0.0.1:8080/a".into(),expected_title:"A".into()},Action::Fill{id:"name:old".into(),value:"new".into()}]};
        assert!(validate_adaptive(&p,&[vec![],vec!["dom_id:new".into()]],"http://127.0.0.1:8080").is_ok());
        assert!(validate_adaptive(&p,&[vec!["bad".into()],vec![]],"http://127.0.0.1:8080").is_err());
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
