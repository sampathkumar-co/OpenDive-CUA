//! Local fixture and separately authorized public HTTPS sessions.
mod public;
use anyhow::{ensure,bail,Result,Context};
use serde::{Deserialize,Serialize};
use serde_json::Value;
use std::{path::PathBuf,io::Read};
use crate::{engine::Cancel,permissions::PinMode};
#[cfg(windows)] mod batch;

// Browser execution is not a model-inference task. Remove the configured
// model secret before starting its trusted interpreter or descendants.
fn configure_browser_env(command:&mut std::process::Command){
    crate::perception_provider::redact_credentials(command);
    command.env_remove("OPENDIVE_OPERATOR_SESSION");
}
const MAX_PLAN:usize=65536;
const MAX_STEPS:usize=32;
/// Observations and actions one supervised objective may make in its session.
const SESSION_STEPS:usize=256;
/// Live looks again after every step and may stay open for many instructions.
const LIVE_SESSION_STEPS:usize=20_000;
#[derive(Clone,Debug,Deserialize,Serialize,PartialEq)]
#[serde(tag="type",rename_all="snake_case",deny_unknown_fields)]
pub(crate) enum Action{
    PublicPopup{id:String,url:String,expected_title:String},
    PublicResearchText{terms:Vec<String>},
    OpenPublicResearchTab{tab:String,from:String,url:String},
    PublicPost{url:String,form:bool,fields:std::collections::BTreeMap<String,String>,verify_url:String,before:Value,expected:Value},
    Observe,Open{url:String},Finish,ScrollIntoView{id:String},
    OpenTab{tab:String,from:String,url:String,expected_title:String},
    OpenPopup{tab:String,from:String,id:String,url:String,expected_title:String},
    SwitchTab{tab:String,from:String,expected_url:String},
    CloseTab{tab:String,from:String,return_tab:String,return_url:String},
    SpaTransition{id:String,verify_id:String,before:String,expected:String,url:String},
    Navigate{url:String,expected_title:String},
    Read{id:String,expected:String},
    ProbeText{id:String,expected:String},
    ProbeValue{id:String,expected:String},
    ReadFrameText{page_url:String,frames:Vec<FrameScope>,id:String,expected:String},
    ClickFrameButton{page_url:String,frames:Vec<FrameScope>,id:String,verify_id:String,before:String,expected:String},
    DragTransition{id:String,destination:String,verify_id:String,before:String,expected:String},
    Fill{id:String,value:String},
    Click{id:String,verify_id:String,expected:String},
    Activate{id:String,verify_id:String,expected:String},
    ClickTransition{id:String,verify_id:String,before:String,expected:String},
    Check{id:String},Uncheck{id:String},CheckKey{id:String},UncheckKey{id:String},
    Select{id:String,value:String},ApiGet{url:String,expected:Value},
    InspectSelectors{ids:Vec<String>},
    InspectRoute{ids:Vec<String>,capability:RouteCapability},
    /// Controls and text, most relevant to these instruction words first.
    InspectControls{#[serde(default,skip_serializing_if="Vec::is_empty")] terms:Vec<String>,
        /// Include what fields hold. Only Live asks, after its session review.
        #[serde(default,skip_serializing_if="std::ops::Not::not")] values:bool},
    /// Press one button or link. The reply says what visibly changed.
    Press{id:String},
    /// Wait for short timers and requests the page already started.
    Settle,
}
#[derive(Clone,Debug,Deserialize,Serialize,PartialEq)]
#[serde(deny_unknown_fields)]
pub(crate) struct FrameScope {
    id: String,
    url: String,
}

#[derive(Clone,Copy,Debug,Deserialize,Serialize,PartialEq,Eq)]
#[serde(rename_all="snake_case")]
pub(crate) enum RouteCapability{Fill,Check,Activate,Drag,Select}
impl RouteCapability{
    fn count(self)->usize{match self{Self::Fill|Self::Check|Self::Select=>1,Self::Activate=>2,Self::Drag=>3}}
}
#[derive(Clone,Debug,Deserialize,Serialize,PartialEq)]
#[serde(deny_unknown_fields)]
pub(crate) struct Plan{pub(crate) version:u8,pub(crate) steps:Vec<Action>}
pub(crate) fn validate_origin(s:&str)->Result<()>{validate_origin_mode(s,false)}
pub(crate) fn public_site(origin:&str)->bool{origin.starts_with("https://")}
/// Where an objective may work: a page on this computer, or one public site.
pub(crate) fn validate_objective_origin(origin:&str)->Result<()>{
    if public_site(origin){
        let host=&origin[8..];
        ensure!(public::origin_of(&format!("{origin}/"))?==origin&&!host.rsplit('.').next().unwrap_or_default().bytes().all(|b|b.is_ascii_digit()),
            "a public site needs a plain https:// name");
        return Ok(());
    }
    validate_origin(origin)
}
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
pub(crate) fn id(s:&str)->bool{
    // An exact place in the document, through its own frames and shadow roots.
    if let Some(path)=s.strip_prefix("path:"){
        return s.len()<=400&&path.split('/').all(|step|matches!(step,"f"|"s")||!step.is_empty()&&step.len()<=5&&step.bytes().all(|b|b.is_ascii_digit()));
    }
    if let Some(name)=s.strip_prefix("label:"){return semantic_name(name);}
    if let Some(role)=s.strip_prefix("unique_role:"){return semantic_role(role);}
    if let Some(rest)=s.strip_prefix("role:"){return rest.split_once(':').is_some_and(|(role,name)|semantic_role(role)&&semantic_name(name));}
    let name=s.strip_prefix("dom_id:").or_else(||s.strip_prefix("name:")).unwrap_or(s);
    !name.is_empty()&&name.len()<=64&&name.bytes().all(|b|b.is_ascii_alphanumeric()||b==b'-'||b==b'_')
}
fn tab_id(s:&str)->bool{
    !s.is_empty()&&s.len()<=32&&s.bytes().all(|b|b.is_ascii_alphanumeric()||matches!(b,b'-'|b'_'))
}
fn validate_url(s:&str,origin:&str)->Result<()>{
    let rest=s.strip_prefix(origin).context("origin denied")?;
    ensure!(rest.starts_with('/')&&!rest.starts_with("//")&&!rest.contains('\\')&&!rest.contains('#')&&s.len()<=2048&&s.bytes().all(|b|(33..=126).contains(&b)),"invalid local URL");
    Ok(())
}
fn validate_frame_scope(origin:&str,page_url:&str,frames:&[FrameScope],target:&str)->Result<()>{
    validate_origin(origin)?;
    validate_url(page_url,origin)?;
    ensure!((1..=3).contains(&frames.len())&&id(target)&&!target.contains(':'),"invalid nested frame scope");
    for frame in frames{
        ensure!(id(&frame.id)&&!frame.id.contains(':'),"invalid iframe ID");
        validate_url(&frame.url,origin)?;
    }
    Ok(())
}
impl Plan{
    pub(crate) fn validate(&self,origin:&str)->Result<()>{
        ensure!(self.version==1&&(1..=MAX_STEPS).contains(&self.steps.len()),"invalid browser plan version or size");
        for a in &self.steps{
            match a{
                Action::Observe|Action::Finish=>{},
                Action::PublicResearchText{..}|Action::OpenPublicResearchTab{..}=>bail!("public research requires its read-only objective session"),
                Action::PublicPopup{id:s,url,expected_title}=>{
                    ensure!(origin.starts_with("https://")&&id(s)&&!expected_title.is_empty()&&expected_title.len()<=4096,"invalid public popup");
                    validate_url(url,origin)?;
                },
                Action::PublicPost{url,verify_url,before,expected,fields,..}=>{
                    ensure!(origin.starts_with("https://") && !fields.is_empty() && fields.len()<=32 && before!=expected,"invalid public mutation");
                    validate_url(url,origin)?;validate_url(verify_url,origin)?;
                },
                Action::OpenTab{tab,from,url,expected_title}=>{
                    validate_origin(origin)?;
                    ensure!(tab_id(tab)&&tab!="main"&&expected_title.len()<=4096,"invalid new tab");
                    validate_url(from,origin)?;
                    validate_url(url,origin)?;
                },
                Action::OpenPopup{tab,from,id:selector,url,expected_title}=>{
                    validate_origin(origin)?;
                    ensure!(tab_id(tab)&&tab!="main"&&id(selector)&&expected_title.len()<=4096,"invalid new popup");
                    validate_url(from,origin)?;
                    validate_url(url,origin)?;
                },
                Action::SwitchTab{tab,from,expected_url}=>{
                    validate_origin(origin)?;
                    ensure!(tab_id(tab),"invalid tab ID");
                    validate_url(from,origin)?;
                    validate_url(expected_url,origin)?;
                },
                Action::CloseTab{tab,from,return_tab,return_url}=>{
                    validate_origin(origin)?;
                    ensure!(tab_id(tab)&&tab!="main"&&tab_id(return_tab)&&tab!=return_tab,"invalid tab close");
                    validate_url(from,origin)?;
                    validate_url(return_url,origin)?;
                },
                Action::Open{url}=>validate_url(url,origin)?,
                Action::Navigate{url,expected_title}=>{validate_url(url,origin)?;ensure!(expected_title.len()<=4096,"title budget");},
                Action::ApiGet{url,expected}=>{validate_url(url,origin)?;ensure!(serde_json::to_vec(expected)?.len()<=4096,"API expectation budget");},
                Action::DragTransition{id:s,destination,verify_id,before,expected}=>{
                    ensure!(id(s)&&id(destination)&&id(verify_id)&&s!=destination&&s!=verify_id&&destination!=verify_id
                        &&before!=expected&&before.len()<=4096&&expected.len()<=4096,"invalid drag contract");
                },
                Action::Read{id:s,expected}|Action::ProbeText{id:s,expected}|Action::ProbeValue{id:s,expected}=>{ensure!(id(s)&&expected.len()<=4096,"read field budget");},
                Action::ReadFrameText{page_url,frames,id:target,expected}=>{
                    validate_frame_scope(origin,page_url,frames,target)?;
                    ensure!(expected.len()<=4096,"invalid nested frame read");
                },
                Action::ClickFrameButton{page_url,frames,id:target,verify_id,before,expected}=>{
                    validate_frame_scope(origin,page_url,frames,target)?;
                    ensure!(id(verify_id)&&!verify_id.contains(':')&&target!=verify_id
                        &&before!=expected&&before.len()<=4096&&expected.len()<=4096,
                        "invalid nested frame button witness");
                },
                Action::Fill{id:s,value}|Action::Select{id:s,value}=>{ensure!(id(s)&&value.len()<=4096,"control field budget");},
                Action::Click{id:s,verify_id,expected}|Action::Activate{id:s,verify_id,expected}=>{ensure!(id(s)&&id(verify_id)&&expected.len()<=4096,"activation field budget");},
                Action::SpaTransition{id:s,verify_id,before,expected,url}=>{
                    validate_url(url,origin)?;
                    ensure!(s!=verify_id&&id(s)&&id(verify_id)&&before!=expected&&before.len()<=4096&&expected.len()<=4096,"invalid SPA transition");
                },
                Action::ClickTransition{id:s,verify_id,before,expected}=>{ensure!(id(s)&&id(verify_id)&&before!=expected&&before.len()<=4096&&expected.len()<=4096,"transition field budget or unchanged state");},
                Action::ScrollIntoView{id:s}|Action::Check{id:s}|Action::Uncheck{id:s}|Action::CheckKey{id:s}|Action::UncheckKey{id:s}=>{ensure!(id(s),"invalid control ID");},
                Action::Settle=>{},
                Action::InspectControls{terms,..}=>ensure!(terms.len()<=64&&terms.iter().all(|term|!term.is_empty()&&term.chars().count()<=64),"invalid inventory terms"),
                Action::Press{id:s}=>ensure!(id(s),"invalid control ID"),
                Action::InspectRoute{ids,capability}=>{
                    ensure!(ids.len()==capability.count()&&ids.iter().all(|s|id(s))&&ids.iter().collect::<std::collections::BTreeSet<_>>().len()==ids.len(),"invalid route capability inspection");
                },
                Action::InspectSelectors{ids}=>{
                    ensure!((1..=3).contains(&ids.len())&&ids.iter().all(|s|id(s))&&ids.iter().collect::<std::collections::BTreeSet<_>>().len()==ids.len(),"invalid selector inspection");
                },
            }
            ensure!(serde_json::to_vec(a)?.len()<=8192,"action byte budget");
        }Ok(())
    }
}
impl Action{
    pub(crate) fn can_mutate(&self)->bool{
        match self{
            Self::PublicPopup{..}|Self::PublicPost{..}|Self::OpenPopup{..}|Self::ScrollIntoView{..}|
            Self::SpaTransition{..}|Self::ClickFrameButton{..}|Self::DragTransition{..}|Self::Fill{..}|
            Self::Click{..}|Self::Activate{..}|Self::ClickTransition{..}|Self::Check{..}|Self::Uncheck{..}|
            Self::CheckKey{..}|Self::UncheckKey{..}|Self::Select{..}|Self::Press{..}=>true,
            Self::PublicResearchText{..}|Self::OpenPublicResearchTab{..}|Self::Observe|Self::Open{..}|
            Self::Finish|Self::OpenTab{..}|Self::SwitchTab{..}|Self::CloseTab{..}|Self::Navigate{..}|
            Self::Read{..}|Self::ProbeText{..}|Self::ProbeValue{..}|Self::ReadFrameText{..}|Self::ApiGet{..}|
            Self::InspectSelectors{..}|Self::InspectRoute{..}|Self::InspectControls{..}|Self::Settle=>false,
        }
    }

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
        ensure!(matches!(a,Action::Navigate{..}|Action::Read{..}|Action::Fill{..}|Action::Activate{..}
            |Action::Check{..}|Action::Uncheck{..}|Action::CheckKey{..}|Action::UncheckKey{..}
            |Action::Select{..}|Action::ApiGet{..}|Action::ClickTransition{..}|Action::DragTransition{..}),"unsupported adaptive action");
        if let Action::Activate{id,verify_id,..}|Action::ClickTransition{id,verify_id,..}=a{ensure!(id!=verify_id,"activation requires distinct witness");}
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
    let mut public=public::Grant::default();
    let mut headed=false;let mut unified=false;let mut visual_batch=false;
    let mut permissions=false;
    let mut origin=None;let mut python=None;let mut plans=Vec::new();let mut execute=false;let mut trusted=false;let mut transport="playwright".to_owned();let mut network_fixture=false;let mut interactive=false;
    while let Some(a)=args.next(){match a.as_str(){
        "--trusted-public-https"=>{ensure!(!public.enabled,"duplicate public flag");public.enabled=true;},
        "--allow-url"=>public.urls.push(args.next().context("missing permitted URL")?),
        "--allow-script"=>public.scripts.push(args.next().context("missing permitted script")?),
        "--allow-redirect"=>public.redirects.push([args.next().context("missing redirect source")?,args.next().context("missing redirect destination")?]),
        "--allow-post"=>public.posts.push(args.next().context("missing POST endpoint")?),
        "--origin"=>{ensure!(origin.is_none(),"duplicate origin");origin=Some(args.next().context("missing origin")?);},
        "--python"=>{ensure!(python.is_none(),"duplicate python");python=Some(PathBuf::from(args.next().context("missing python")?));},
        "--plan"=>{ensure!(plans.len()<32,"maximum 32 workflows per browser lifetime");plans.push(PathBuf::from(args.next().context("missing plan")?));},
        "--foreground-browser"=>{ensure!(!headed,"duplicate foreground flag");headed=true;},
        "--trusted-desktop-batch"=>{ensure!(!unified,"duplicate batch flag");unified=true;},
        "--trusted-visual-batch"=>{ensure!(!visual_batch,"duplicate visual batch flag");visual_batch=true;},
        "--session-permissions"=>{ensure!(!permissions,"duplicate permission flag");permissions=true;},
        "--session"=>{ensure!(!interactive,"duplicate session flag");interactive=true;},
        "--execute"=>execute=true,"--trusted-local-browser"=>trusted=true,
        "--trusted-network-fixture"=>network_fixture=true,
        "--transport"=>transport=args.next().context("missing transport")?,
        _=>bail!("unknown browser option: {a}")
    }}
    let origin=origin.context("browser requires --origin")?;if public.enabled {
        ensure!(execute&&interactive&&!trusted&&!network_fixture&&!headed&&transport=="playwright","public HTTPS requires a separate headless session");
        public.validate(&origin,unified)?;
        trusted=true;
    }else{
        ensure!(public.urls.is_empty()&&public.scripts.is_empty()&&public.posts.is_empty()&&public.redirects.is_empty(),"public grant outside HTTPS session");
        validate_origin_mode(&origin,network_fixture)?;
    }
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
    ensure!(!headed||(trusted&&execute&&interactive&&!network_fixture&&transport=="local_http"),"foreground browser requires trusted interactive local_http");
    ensure!(!unified||(cfg!(windows)&&interactive&&trusted&&!network_fixture),"batch requires a trusted local Windows browser session");
    ensure!(!visual_batch||(unified&&cfg!(feature="visual-ocr")),"visual batch requires explicit trusted Windows desktop batch and local visual feature");
    ensure!(!permissions||(interactive&&trusted&&!network_fixture),"browser grants require a trusted local session");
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
    #[cfg(any(target_os="linux",windows))] {run_inner(&python,&origin,&transport,&batch,None,None,None,&cancel,interactive,permissions,unified,if headed{"headed"}else{"headless"},visual_batch,public.enabled.then_some(&public)).map(|_|())}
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
fn browser_scope(action:&Action,origin:&str)->Option<crate::permissions::Scope>{
    use crate::permissions::Scope;
    let control=||Some(Scope::BrowserControl{origin:origin.into(),contract:serde_json::to_value(action).ok()?});
    match action{
        Action::Check{id}|Action::Uncheck{id} if id.starts_with("dom_id:")=>control(),
        Action::Fill{id,value} if id.starts_with("dom_id:")&&!value.is_empty()&&value.len()<=256&&!value.chars().any(char::is_control)=>control(),
        Action::DragTransition{id,destination,verify_id,..} if [id,destination,verify_id].iter().all(|s|s.starts_with("dom_id:"))=>control(),
        Action::Observe|Action::Read{..}|Action::ProbeText{..}=>Some(Scope::BrowserRead{origin:origin.to_owned()}),
        Action::Open{..}|Action::Navigate{..}=>Some(Scope::BrowserNavigation{origin:origin.to_owned()}),
        _=>None,
    }
}
#[cfg(any(target_os="linux",windows))]
pub(crate) fn run(python:&std::path::Path,origin:&str,transport:&str,batch:&[Plan],cancel:&Cancel)->Result<()>{
    run_inner(python,origin,transport,batch,None,None,None,cancel,false,false,false,"headless",false,None).map(|_|())
}
#[cfg(any(target_os="linux",windows))]
pub(crate) fn run_adaptive(python:&std::path::Path,origin:&str,plan:&Plan,alternatives:&[Vec<String>],cancel:&Cancel)->Result<Plan>{
    validate_adaptive(plan,alternatives,origin)?;
    let mut done=run_inner(python,origin,"local_http",std::slice::from_ref(plan),Some(alternatives),None,None,cancel,false,false,false,"headless",false,None)?;
    ensure!(done.len()==1,"adaptive browser completion mismatch");
    Ok(done.remove(0))
}
#[cfg(any(target_os="linux",windows))]
pub(crate) fn run_observed<F>(python:&std::path::Path,origin:&str,navigation:Action,propose:F,cancel:&Cancel)->Result<Plan>
where F:FnMut(Value)->Result<Vec<Action>>{
    run_observed_guarded(python,origin,navigation,propose,|_|Ok(()),cancel)
}

#[cfg(any(target_os="linux",windows))]
pub(crate) fn run_observed_guarded<F,G>(
    python:&std::path::Path,origin:&str,navigation:Action,mut propose:F,mut before_dispatch:G,cancel:&Cancel,
)->Result<Plan>
where F:FnMut(Value)->Result<Vec<Action>>,G:FnMut(&Action)->Result<()>{

    validate_origin(origin)?;
    ensure!(matches!(navigation,Action::Navigate{..}),"explicit navigation required");
    let plan=Plan{version:1,steps:vec![navigation,Action::InspectControls{terms:vec![],values:false}]};
    plan.validate(origin)?;
    let mut done=run_inner(python,origin,"local_http",&[plan],None,Some(ObservedCallbacks{propose:Some(&mut propose),before_dispatch:&mut before_dispatch}),
        None,cancel,false,false,false,"headless",false,None)?;
    ensure!(done.len()==1,"observed browser completion mismatch");
    Ok(done.remove(0))
}
#[cfg(any(target_os="linux",windows))]
struct ObservedCallbacks<'a>{
    propose:Option<&'a mut dyn FnMut(Value)->Result<Vec<Action>>>,
    before_dispatch:&'a mut dyn FnMut(&Action)->Result<()>,
}

#[cfg(any(target_os="linux",windows))]
type WorkflowDriver<'a> = dyn FnMut(&mut dyn FnMut(&Action)->Result<Value>)->Result<()> + 'a;

#[cfg(any(target_os="linux",windows))]
pub(crate) fn workflow_session(python:&std::path::Path,origin:&str,cancel:&Cancel,driver:&mut WorkflowDriver<'_>)->Result<()>{
    validate_objective_origin(origin)?;
    run_inner(python,origin,"playwright",&[],None,None,Some(driver),cancel,false,false,false,"headless",false,None).map(|_|())
}

/// The page session of Live. It is visible when the person wants to watch.
pub(crate) fn live_session(python:&std::path::Path,origin:&str,visible:bool,cancel:&Cancel,driver:&mut WorkflowDriver<'_>)->Result<()>{
    validate_objective_origin(origin)?;
    run_inner(python,origin,"playwright",&[],None,None,Some(driver),cancel,false,false,false,if visible{"live"}else{"live_hidden"},false,None).map(|_|())
}

pub(crate) fn public_research_origin(url:&str)->Result<&str>{
    public::origin_of(url)
}

#[cfg(any(target_os="linux",windows))]
pub(crate) fn public_json_get(python:&std::path::Path,url:&str,cancel:&Cancel)->Result<Value>{
    let origin=public_research_origin(url)?;
    let mut command=std::process::Command::new(python);
    configure_browser_env(&mut command);
    const SOURCE:&str=concat!(include_str!("../tools/g3_https_origin.py"),r#"
import sys
url,origin=json.load(sys.stdin)
response=fetch(url,origin,lambda _:True)
if response["media"]!="application/json":
    raise ValueError("Public API returned an unexpected media type")
json.dump(json.loads(response["body"]),sys.stdout)
"#);
    // Use a non-main entry when loading the embedded transport; its test runner
    // is intentionally not part of this operation.
    let bootstrap=format!("exec({},{{'__name__':'opendive_public_json'}})",serde_json::to_string(SOURCE)?);
    command.args(["-I","-B","-c",&bootstrap]);
    let response=crate::worker::supervise(command,&serde_json::to_vec(&(url,origin))?,cancel,
        std::time::Duration::from_secs(12))?;
    Ok(serde_json::from_slice(&response)?)
}

#[cfg(any(target_os="linux",windows))]
pub(crate) fn public_research_session(
    python:&std::path::Path,urls:&[String],cancel:&Cancel,driver:&mut WorkflowDriver<'_>,
)->Result<()>{
    ensure!((1..=3).contains(&urls.len()),"public research requires one to three exact addresses");
    let origin=public_research_origin(&urls[0])?;
    let grant=public::Grant{enabled:true,research_only:true,urls:urls.to_vec(),..Default::default()};
    grant.validate(origin,false)?;
    ensure!(crate::approval::consent(&format!(
        "Read these exact public HTTPS pages in a fresh anonymous browser session? {}",
        crate::approval::display_json(&grant.urls)?),cancel)?,"public research scope declined");
    run_inner(python,origin,"playwright",&[],None,None,Some(driver),cancel,false,false,false,"headless",false,Some(&grant)).map(|_|())
}

#[cfg(any(target_os="linux",windows))]
fn run_inner(python:&std::path::Path,origin:&str,transport:&str,batch:&[Plan],alternatives:Option<&[Vec<String>]>,mut observed:Option<ObservedCallbacks<'_>>,driver:Option<&mut WorkflowDriver<'_>>,cancel:&Cancel,interactive:bool,permissions:bool,unified:bool,display:&str,visual_batch:bool,public:Option<&public::Grant>)->Result<Vec<Plan>>{
    if let Some(grant)=public.filter(|_|driver.is_none()){grant.approve(cancel)?;}
    let source_url=std::cell::RefCell::new(String::from("about:blank"));
    let mut grants=crate::permissions::Session::default();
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
    let mut dispatch=|a:&Action,task_index:usize,index:usize,last:bool,pin:PinMode|->Result<Value>{
        cancel.check()?;
        if let Some(g)=public {g.action(a,origin)?;}
        if worker.is_none(){
            // Embedded audited source, not a script resolved from the workspace.
            let embedded;
            let source=if public.is_some(){
                embedded=public::source()?;
                &embedded
            }else{concat!(include_str!("../tools/g3_browser.py"),"\n",include_str!("../tools/g3_site_session.py"),"\n",include_str!("../tools/g3_embedded_worker.py"))};
            let mut command=Command::new(python);
            configure_browser_env(&mut command);
            // Fixed short bootstrap; only the compiled-in source is sent over
            // the private pipe. This avoids the Windows 32767 UTF-16
            // command-line limit without creating a writable script file.
            const BOOTSTRAP:&str=r#"import sys
header=sys.stdin.buffer.readline(16)
if not header.endswith(b'\n') or not header[:-1].isdigit(): raise SystemExit(2)
n=int(header)
if not 1<=n<=196608: raise SystemExit(2)
source=sys.stdin.buffer.read(n)
if len(source)!=n: raise SystemExit(2)
exec(compile(source,'<opendive-embedded-browser>','exec'),globals())
"#;
            ensure!(!source.is_empty()&&source.len()<=196608,"embedded browser source exceeds bootstrap budget");
            command.args(["-I","-c",BOOTSTRAP,origin,transport,display]).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null());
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
            if let Some(g)=public{bootstrap.extend_from_slice(&serde_json::to_vec(g)?);bootstrap.push(b'\n');}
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
        let (child,tx,rx,worker_pid)=worker.as_mut().unwrap();let mut frame=serde_json::json!({"task":task_index+1,"sequence":index+1,"last":last,"action":a,"pin":pin});
        if public.is_some(){frame["source_url"]=serde_json::json!(*source_url.borrow());}
        let mut payload=serde_json::to_vec(&frame)?;payload.push(b'\n');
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
        ensure!(reply["worker_pid"].as_u64()==Some(*worker_pid as u64)&&reply["task"].as_u64()==Some(task_index as u64+1)&&reply["sequence"].as_u64()==Some(index as u64+1)&&reply["context_closed"].as_bool()==Some(last)&&(reply["observation"]["verified"].as_bool()==Some(true)||display.starts_with("live")&&["refused","uncertain"].iter().any(|kind|reply["observation"][kind].is_string())),"worker identity or verification mismatch");
        if let Some(g)=public{
            let current=reply["observation"]["current_url"].as_str().context("missing public URL")?;
            ensure!(current=="about:blank"||g.urls.iter().any(|u|u==current),"unapproved public URL");
            if let Action::Open{url}|Action::Navigate{url,..}=a {
                let destination=g.redirects.iter().find(|p|p[0]==*url).map_or(url.as_str(),|p|p[1].as_str());
                ensure!(current==destination,"unexpected public navigation destination");
            }
            if let Action::PublicPopup{url,..}=a{
                ensure!(current==url,"unexpected popup destination");
            }
            if let Action::OpenPublicResearchTab{url,..}|Action::SwitchTab{expected_url:url,..}=a{
                ensure!(current==url,"unexpected research tab document");
            }
            *source_url.borrow_mut()=current.into();
        }
        println!("{}",serde_json::json!({"task":task_index+1,"step":index+1,"route":"browser","ok":true,"broker_us":start.elapsed().as_micros(),"observation":reply["observation"],"worker_pid":reply["worker_pid"],"browser_start_us":reply["browser_start_us"],"context_start_us":reply["context_start_us"],"context_close_us":reply["context_close_us"],"context_closed":reply["context_closed"]}));
        std::io::stdout().flush()?;
        Ok(reply["observation"].clone())
    };
    if let Some(driver)=driver{
        let mut sequence=0;
        let mut terminal=false;
        let mut run=|action:&Action|->Result<Value>{
            ensure!(!terminal&&sequence+1<if display.starts_with("live"){LIVE_SESSION_STEPS}else{SESSION_STEPS},"browser workflow session ended or exhausted");
            ensure!(!matches!(action,Action::Finish),"workflow driver owns session close");
            if let Some(grant)=public{
                grant.research_action(action,&source_url.borrow())?;
            }else{
                Plan{version:1,steps:vec![action.clone()]}.validate(origin)?;
            }
            terminal=true;
            let reply=dispatch(action,0,sequence,false,PinMode::Exact)?;
            sequence+=1;
            terminal=false;
            Ok(reply)
        };
        driver(&mut run)?;
        cancel.check()?;
        ensure!(!terminal,"uncertain browser outcome");
        if sequence>0{dispatch(&Action::Finish,0,sequence,true,PinMode::Exact)?;}
        return Ok(vec![]);
    }
    #[cfg(windows)]
    if unified{return batch::execute(origin,cancel,permissions,visual_batch,public.map(|g|(g,&source_url)),&mut dispatch).map(|_|vec![]);}
    if !interactive {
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
        ensure!(crate::approval::consent(&format!("Approve exact browser action at {origin}? {}",crate::approval::display_json(a)?),cancel)?,"browser action declined");
        cancel.check()?;
        let inventory=matches!(a,Action::InspectControls{..})&&observed.is_some();
        if let Some(callbacks)=&mut observed{
            if callbacks.propose.is_none(){
                (callbacks.before_dispatch)(a)?;
                cancel.check()?;
            }
        }
        let last=index+1==pending.len()&&!probing&&!inventory;
        ensure!(sequence<MAX_STEPS,"browser dispatch budget");
        let obs=dispatch(a,task_index,sequence,last,PinMode::Exact)?;
        sequence+=1;
        if inventory{
            let callback=observed.as_mut().and_then(|callbacks|callbacks.propose.take())
                .context("missing observation callback")?;
            let steps=callback(obs["controls"].clone())?;
            cancel.check()?;
            ensure!((1..=8).contains(&steps.len()),"observed plan budget");
            ensure!(steps.iter().all(|a|matches!(a,Action::Read{..}|Action::Fill{..}|Action::Select{..}|Action::Check{..}|Action::Uncheck{..})),"observed route action denied");
            Plan{version:1,steps:steps.clone()}.validate(origin)?;
            pending.extend(steps);
            continue;
        }
        if probing{
            let Action::InspectSelectors{ids}=a else{unreachable!()};
            let selected=choose_selector(ids,&obs["counts"])?;
            let changed=selected!=ids[0];
            println!("{}",serde_json::json!({"event":"browser_selector_resolution","step":index+1,"selected":selected,"fallback":changed,"counts":obs["counts"]}));
            chosen.replace_selector(selected)?;
            continue;
        }
        performed.push(a.clone());
        }
        index+=1;
      }
      completed.push(Plan{version:1,steps:performed});
      println!("{}",serde_json::json!({"route":"browser_task","task":task_index+1,"task_us":task_start.elapsed().as_micros(),"verified":true}));
    }return Ok(completed);

    }
    if interactive{
        println!("{}",serde_json::json!({"ready":true,"origin":origin,"max_actions":MAX_STEPS,"session_only":true,"task_outcome_verified":false}));
        std::io::stdout().flush()?;
    }
    for (task_index,plan) in batch.iter().enumerate(){
      let task_start=Instant::now();
      for index in 0..MAX_STEPS{
        cancel.check()?;
        let owned;
        let mut pin=PinMode::Exact;
        let a=if interactive{
            let mut raw=read_session_frame(8192,cancel)?;
            if permissions && matches!(raw.as_slice(),b"revoke\n"|b"revoke\r\n"){
                grants.revoke();
                println!("{}",serde_json::json!({"permissions_revoked":true}));
                std::io::stdout().flush()?;
                // Control frames never consume a worker sequence number.
                raw=read_session_frame(8192,cancel)?;
            }
            owned=serde_json::from_slice::<Action>(&raw)?;
            let action_origin=if let Some(g)=public {g.action(&owned,origin)?}else{origin};
            Plan{version:1,steps:vec![owned.clone()]}.validate(action_origin)?;
            ensure!(index+1<MAX_STEPS||matches!(owned,Action::Finish),"session action budget requires finish");
            let scope=if permissions{
                let bound=if public.is_some() && !matches!(owned,Action::Open{..}|Action::Navigate{..}){source_url.borrow().clone()}else{action_origin.to_owned()};
                browser_scope(&owned,&bound)
            }else{None};
            pin=grants.authorize(scope,index+1,&owned,cancel,|mut v|{
                if public.is_some(){v["source_url"]=serde_json::json!(*source_url.borrow());}
                println!("{}",v);std::io::stdout().flush()?;Ok(())
            },||read_session_frame(128,cancel)).context("browser action declined or approval unavailable")?;
            &owned
        }else{
            let Some(a)=plan.steps.get(index) else{break};
            ensure!(crate::approval::consent(&format!("Approve exact browser action at {origin}? {}",crate::approval::display_json(a)?),cancel)?,"browser action declined");
            a
        };
        let last=if interactive{matches!(a,Action::Finish)}else{index+1==plan.steps.len()};
        dispatch(a,task_index,index,last,pin)?;
        if interactive{std::io::stdout().flush()?;if last{
            println!("{}",serde_json::json!({"session_closed":true,"context_closed":true,"task_outcome_verified":false,"actions":index+1}));
            std::io::stdout().flush()?;return Ok(vec![]);
        }}
      }
      ensure!(!interactive,"browser session exhausted without finish");
      println!("{}",serde_json::json!({"route":"browser_task","task":task_index+1,"task_us":task_start.elapsed().as_micros(),"verified":true}));
    }Ok(vec![])
}
#[cfg(test)]
mod tests{
    use super::*;
    #[test]
    fn browser_permissions_separate_navigation_read_and_submission(){
        let local="http://127.0.0.1:8000";
        let open=Action::Open{url:format!("{local}/")};
        assert_ne!(browser_scope(&open,local),browser_scope(&Action::Observe,local));
        assert_ne!(browser_scope(&open,local),browser_scope(&open,"http://127.0.0.1:8001"));
        for a in [Action::Finish,Action::Fill{id:"t".into(),value:"v".into()},
            Action::Click{id:"submit".into(),verify_id:"done".into(),expected:"ok".into()},
            Action::ApiGet{url:format!("{local}/"),expected:Value::Null}] {
            assert!(browser_scope(&a,local).is_none());
        }
    }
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
