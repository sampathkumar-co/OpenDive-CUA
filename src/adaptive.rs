//! G7 initial bounded observe-act-verify controller. The authority is the
//! caller's explicit goal and approval, never an observation or model output.
//! Stages run through their existing scoped executors and stop on failure.
use crate::{approval::consent,engine::{Action,Cancel,Plan},policy::{Mode,Policy},
    skills::SkillSession,workspace::{validate_path,Workspace},worker};
pub(crate) mod goal_agent;
pub(crate) mod native_objective;
pub(crate) mod coordinator;
mod workspace_authorization;
use coordinator::{Confirmation,Coordinator,Criterion,Progress,Schedule,ScheduledStage,StageEvent,StageValue};
use anyhow::{ensure,Context,Result};
use serde::{Deserialize,Serialize};
use serde_json::{json,Value};
use sha2::{Digest,Sha256};
use std::{collections::BTreeSet,io::Read,path::Path,time::Instant};

const MAX_GOALS:usize=8;
const MAX_ALTERNATIVES:usize=3;
const MAX_RECOVERIES:usize=2;
const MAX_DISPATCH:usize=32;
#[derive(Clone,Copy,Debug,Serialize,Deserialize,PartialEq,Eq)]
#[serde(rename_all="snake_case")]
enum Op{List,Exists}
#[derive(Clone,Debug,Deserialize)]
#[serde(deny_unknown_fields)]
struct Goal{operation:Op,alternatives:Vec<String>}
impl Goal{
    fn validate(&self)->Result<()>{
        ensure!((1..=MAX_ALTERNATIVES).contains(&self.alternatives.len()),"invalid alternatives count");
        let mut seen=BTreeSet::new();
        for p in &self.alternatives{
            validate_path(p)?;
            ensure!(!p.contains('/')&&p.len()<=256,"only exact root names or root itself supported");
            ensure!(seen.insert(p),"duplicate alternatives");
        }
        Ok(())
    }
    fn action(&self,path:&str)->Action{
        match self.operation{Op::List=>Action::List{path:path.into()},Op::Exists=>Action::Exists{path:path.into()}}
    }
    fn select(&self,names:&[String],used:&BTreeSet<String>)->Option<String>{
        self.alternatives.iter().find(|p|!used.contains(*p)&&(p.as_str()=="."||names.contains(p))).cloned()
    }
}
#[derive(Deserialize)]
#[serde(tag="kind",rename_all="snake_case",deny_unknown_fields)]
enum Request{
    Structured{goals:Vec<Goal>,#[serde(default)] learn:bool,#[serde(default="yes")] use_skills:bool},
    Natural{intent:String,#[serde(default)] learn:bool,#[serde(default="yes")] use_skills:bool,
        #[serde(default)] model_recovery:bool,#[serde(default)] initial_plan:Option<Plan>},
}
/// Strict, bounded recovery proposal. A model may suggest a newly observed
/// name, not authorize it, change the operation, or extend the plan.
#[derive(Clone,Debug,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct RecoveryQuery{
    intent:String, failed:Action, before:Vec<String>, after:Vec<String>,
    tried:Vec<String>, completed:Vec<Action>, remaining:Vec<Action>,
}
impl RecoveryQuery{
    pub(crate) fn validate(&self)->Result<()>{
        ensure!(!self.intent.trim().is_empty()&&self.intent.len()<=4096&&!self.intent.chars().any(char::is_control),"invalid recovery intent");
        for names in [&self.before,&self.after]{
            ensure!(crate::planner::voice_inventory(names.to_vec())?==*names,"invalid recovery inventory");
        }
        let path=self.failed.path().context("missing failed path")?;
        ensure!(path!="."&&self.before.iter().any(|n|n==path)&&!self.after.iter().any(|n|n==path),"failed target not confirmed absent");
        ensure!((1..=MAX_RECOVERIES+1).contains(&self.tried.len())&&self.tried.iter().any(|s|s==path),"invalid recovery attempts");
        let mut seen=BTreeSet::new();
        for s in &self.tried{validate_path(s)?;ensure!(s!="."&&!s.contains('/')&&seen.insert(s),"invalid attempted target");}
        let steps=self.completed.iter().chain(std::iter::once(&self.failed)).chain(self.remaining.iter()).cloned().collect::<Vec<_>>();
        ensure!(steps.len()<=MAX_GOALS&&steps.iter().all(|a|matches!(a,Action::List{..}|Action::Exists{..})),"invalid recovery action scope");
        let plan=Plan{version:1,steps};plan.validate()?;
        ensure!(plan.steps.iter().all(|a|a.path().is_some_and(|s|!s.contains('/'))),"nested recovery paths unsupported");
        ensure!(serde_json::to_vec(self)?.len()<=32768,"recovery payload budget");
        Ok(())
    }
    fn candidates(&self)->Vec<&str>{
        self.after.iter().filter(|n|!self.before.contains(n)&&!self.tried.contains(n)
            &&!self.completed.iter().chain(&self.remaining).any(|a|a.path()==Some(n.as_str())))
            .map(String::as_str).collect()
    }
}
#[derive(Clone,Debug,Serialize,Deserialize)]
#[serde(tag="kind",rename_all="snake_case",deny_unknown_fields)]
pub(crate) enum RecoveryProposal{Replace{path:String},Abstain{}}
pub(crate) fn validate_recovery(q:&RecoveryQuery,p:&RecoveryProposal)->Result<Option<String>>{
    q.validate()?;
    match p{
        RecoveryProposal::Abstain{}=>Ok(None),
        RecoveryProposal::Replace{path}=>{
            ensure!(q.candidates().contains(&path.as_str()),"replacement not in newly observed eligible names");
            Ok(Some(path.clone()))
        }
    }
}

fn yes()->bool{true}
fn read_request(path:&Path)->Result<Request>{
    let mut b=Vec::new();std::fs::File::open(path)?.take(262145).read_to_end(&mut b)?;
    ensure!(b.len()<=262144,"request too large");Ok(serde_json::from_slice(&b)?)
}
fn hash(value:&Value)->Result<String>{Ok(format!("{:x}",Sha256::digest(serde_json::to_vec(value)?)))}
fn entries(value:Value)->Result<Vec<String>>{
    let mut names:Vec<String>=serde_json::from_value(value.get("entries").cloned().context("missing listing")?)?;
    ensure!(names.len()<=4096&&names.iter().all(|s|s.len()<=512),"listing verification budget");
    names.sort();
    ensure!(names.windows(2).all(|w|w[0]!=w[1]),"duplicate listing entries");
    Ok(names)
}
struct Run<'a>{
    w:&'a Workspace,policy:Policy,cancel:&'a Cancel,dispatches:usize,recoveries:usize,reviewed:bool,
}
impl Run<'_>{
    fn call(&mut self,a:&Action)->Result<Value>{
        self.cancel.check()?;
        ensure!(self.dispatches<MAX_DISPATCH,"adaptive dispatch budget exhausted");
        ensure!(matches!(a,Action::List{..}|Action::Exists{..})
            ||self.reviewed&&matches!(a,Action::Read{..}|Action::Mkdir{..}|Action::Create{..}),
            "unsupported adaptive action");
        self.policy.preflight(&Plan{version:1,steps:vec![a.clone()]})?;
        self.dispatches+=1;
        let result=worker::action(self.w,self.policy,a,self.cancel)?;
        self.cancel.check()?;Ok(result)
    }
    fn observe(&mut self,reason:&str)->Result<Vec<String>>{
        ensure!(consent(&format!("Inspect workspace root names locally ({reason})?"),self.cancel)?,"inventory denied");
        self.root_names()
    }
    fn root_names(&mut self)->Result<Vec<String>>{
        let names=entries(self.call(&Action::List{path:".".into()})?)?;
        // Root inventory is complete or rejected; no truncation.
        crate::planner::voice_inventory(names)
    }
    fn check(&mut self,a:&Action,first:Value,accept_negative:bool)->Result<Value>{
        // Independent readback request in another supervised worker. For
        // Exists, use a different operation (root listing). For List, compare
        // a second listing. This is fresh-state verification, not an
        // independently implemented OS oracle.
        match a{
            Action::List{path}=>{
                let expected=entries(first)?;
                let actual=entries(self.call(&Action::List{path:path.clone()})?)?;
                ensure!(actual==expected,"listing changed before verification");
                Ok(json!({"entries":actual}))
            }
            Action::Exists{path}=>{
                let exists=first["exists"].as_bool().context("missing existence result")?;
                ensure!(exists||accept_negative,"target absent");
                let names=entries(self.call(&Action::List{path:".".into()})?)?;
                ensure!(exists==(path=="."||names.contains(path)),"existence changed before fresh readback");
                Ok(json!({"exists":exists}))
            }
            Action::Read{path}=>{
                let fresh=self.call(&Action::Read{path:path.clone()})?;
                ensure!(fresh["text"].is_string()&&first==fresh,"file changed before fresh readback");
                Ok(fresh)
            }
            Action::Create{path,text}=>{
                let fresh=self.call(&Action::Read{path:path.clone()})?;
                ensure!(fresh["text"].as_str()==Some(text),"created file differs from approved content");
                Ok(json!({"created":path,"sha256":format!("{:x}",Sha256::digest(text.as_bytes()))}))
            }
            Action::Mkdir{path}=>{
                let listing=entries(self.call(&Action::List{path:path.clone()})?)?;
                ensure!(listing.is_empty(),"created directory is not empty");
                Ok(json!({"created":path,"empty":true}))
            }
            _=>anyhow::bail!("unsupported verification")
        }
    }
    fn try_action(&mut self,a:&Action,accept_negative:bool)->Result<Value>{
        let first=self.call(a)?;
        self.check(a,first,accept_negative)
    }
}
fn validate_goals(goals:&[Goal])->Result<()>{
    ensure!((1..=MAX_GOALS).contains(&goals.len()),"invalid goal count");
    for g in goals{g.validate()?;}Ok(())
}
fn plan_goals(goals:&[Goal],names:&[String])->Result<Plan>{
    validate_goals(goals)?;
    let mut steps=Vec::new();
    for g in goals{
        let p=g.select(names,&BTreeSet::new()).context("no observed permitted target")?;
        steps.push(g.action(&p));
    }
    let plan=Plan{version:1,steps};plan.validate()?;Ok(plan)
}
/// Model-facing observation contract for the selected local browser page.
/// This is an explicit route, not automatic cross-application route selection.
#[derive(Clone,Debug,Serialize,Deserialize)]
#[serde(rename_all="snake_case")]
enum ControlKind{Edit,Select,Checkbox,Text}
#[derive(Clone,Debug,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
struct BrowserControl{
    selector:String,kind:ControlKind,label:String,text:String,options:Vec<String>,checked:Option<bool>,
}
#[derive(Clone,Debug,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct BrowserQuery{
    intent:String,origin:String,controls:Vec<BrowserControl>,
}
impl BrowserQuery{
    pub(crate) fn validate(&self)->Result<()>{
        crate::browser::validate_origin(&self.origin)?;
        ensure!(!self.intent.trim().is_empty()&&self.intent.len()<=4096&&!self.intent.chars().any(char::is_control),"invalid browser intent");
        ensure!((1..=64).contains(&self.controls.len()),"browser observation budget");
        let mut seen=BTreeSet::new();
        for c in &self.controls{
            ensure!(crate::browser::id(&c.selector)&&seen.insert(&c.selector),"invalid or duplicate observed selector");
            ensure!(c.label.len()<=1024&&c.text.len()<=2048&&c.options.len()<=32&&c.options.iter().all(|s|s.len()<=1024),"observed metadata budget");
            match c.kind{
                ControlKind::Edit=>ensure!(c.text.is_empty()&&c.options.is_empty()&&c.checked.is_none(),"unexpected edit metadata"),
                ControlKind::Select=>ensure!(c.text.is_empty()&&c.checked.is_none(),"unexpected select metadata"),
                ControlKind::Checkbox=>ensure!(c.text.is_empty()&&c.options.is_empty()&&c.checked.is_some(),"unexpected checkbox metadata"),
                ControlKind::Text=>ensure!(c.options.is_empty()&&c.checked.is_none(),"unexpected text metadata"),
            }
        }
        ensure!(serde_json::to_vec(self)?.len()<=32768,"browser model payload budget");
        Ok(())
    }
}
#[derive(Clone,Debug,Serialize,Deserialize)]
#[serde(tag="kind",rename_all="snake_case",deny_unknown_fields)]
pub(crate) enum BrowserProposal{Actions{steps:Vec<crate::browser::Action>},Abstain{}}
pub(crate) fn validate_browser_proposal(q:&BrowserQuery,p:&BrowserProposal)->Result<Option<Vec<crate::browser::Action>>>{
    use crate::browser::Action as A;
    q.validate()?;
    let BrowserProposal::Actions{steps}=p else{return Ok(None)};
    ensure!((1..=8).contains(&steps.len()),"browser proposal step budget");
    crate::browser::Plan{version:1,steps:steps.clone()}.validate(&q.origin)?;
    let mut used=BTreeSet::new();
    for a in steps{
        let id=a.adaptive_selector().context("unsupported observed browser action")?;
        ensure!(used.insert(id),"repeated observed control; no speculative multi-mutation");
        let c=q.controls.iter().find(|c|c.selector==id).context("unobserved browser selector")?;
        match(a,&c.kind){
            (A::Read{expected,..},ControlKind::Text)=>ensure!(expected==&c.text,"read witness not observed"),
            (A::Fill{value,..},ControlKind::Edit)=>ensure!(value.len()<=4096,"input budget"),
            (A::Select{value,..},ControlKind::Select)=>ensure!(c.options.contains(value),"unobserved option"),
            (A::Check{..},ControlKind::Checkbox)=>ensure!(c.checked==Some(false),"checkbox already checked"),
            (A::Uncheck{..},ControlKind::Checkbox)=>ensure!(c.checked==Some(true),"checkbox already unchecked"),
            _=>anyhow::bail!("observed control capability mismatch"),
        }
    }
    Ok(Some(steps.clone()))
}
// An optional local fast path for explicitly quoted, bounded control requests.
// Exact labels or observed selectors only; unknown or ambiguous input never
// supplies permission, bypasses a capability check, or triggers a mutation.
fn quoted_literal(input:&str)->Option<(String,&str)>{
    let input=input.trim_start();
    if !input.starts_with('"'){return None;}
    let mut escaped=false;
    for (i,c) in input.char_indices().skip(1){
        if escaped{escaped=false;continue;}
        if c=='\\'{escaped=true;continue;}
        if c=='"'{
            let value: String=serde_json::from_str(&input[..=i]).ok()?;
            if value.is_empty()||value.chars().any(char::is_control){return None;}
            return Some((value,input[i+1..].trim_start()));
        }
    }
    None
}
// Split at literal semicolons outside JSON strings. No partial execution:
// every command must be grounded and validated before the batch is proposed.
fn literal_commands(intent:&str)->Option<Vec<&str>>{
    split_commands(intent,";")
}

fn split_commands<'a>(intent:&'a str,separator:&str)->Option<Vec<&'a str>>{
    let mut parts=Vec::new();let mut quoted=false;let mut escaped=false;let mut start=0;
    for (i,c) in intent.char_indices(){
        if quoted&&escaped{escaped=false;continue;}
        if quoted&&c=='\\'{escaped=true;continue;}
        if c=='"'{quoted=!quoted;continue;}
        if !quoted&&i>=start&&intent[i..].starts_with(separator){
            let part=intent[start..i].trim();
            if part.is_empty()||parts.len()>=7{return None;}
            parts.push(part);start=i+separator.len();
        }
    }
    let tail=intent[start..].trim();
    if quoted||escaped||tail.is_empty(){return None;}
    parts.push(tail);Some(parts)
}
fn literal_parts(intent:&str)->Option<(&str,String,Option<String>)>{
    let (verb,rest)=intent.trim().split_once(' ')?;
    if !matches!(verb,"fill"|"check"|"uncheck"|"select"|"read"){return None;}
    let (label,tail)=quoted_literal(rest)?;
    let value=match verb{
        "fill"|"select"=>{
            let (v,end)=quoted_literal(tail.strip_prefix(if verb=="fill"{"with "}else{"option "})?)?;
            if !end.is_empty(){return None;}Some(v)
        }
        _=>{if !tail.is_empty(){return None;}None}
    };
    Some((verb,label,value))
}
fn exact_control_request(intent:&str)->bool{
    literal_commands(intent).is_some_and(|parts|parts.iter().all(|part|literal_parts(part).is_some()))
}

fn local_browser_proposal(q:&BrowserQuery)->Result<Option<Vec<crate::browser::Action>>>{
    use crate::browser::Action as A;
    q.validate()?;
    let Some(parts)=literal_commands(&q.intent) else{return Ok(None)};
    let mut steps=Vec::new();
    for part in parts{
        let Some((verb,label,value))=literal_parts(part) else{return Ok(None)};
        let mut hits=q.controls.iter().filter(|c|c.selector==label||c.label==label);
        let Some(c)=hits.next() else{return Ok(None)};
        if hits.next().is_some(){return Ok(None);}
        let id=c.selector.clone();
        let a=match(verb,&c.kind){
            ("fill",ControlKind::Edit)=>A::Fill{id,value:value.unwrap()},
            ("select",ControlKind::Select)=>A::Select{id,value:value.unwrap()},
            ("check",ControlKind::Checkbox)=>A::Check{id},
            ("uncheck",ControlKind::Checkbox)=>A::Uncheck{id},
            ("read",ControlKind::Text)=>A::Read{id,expected:c.text.clone()},
            _=>return Ok(None),
        };
        steps.push(a);
    }
    // The shared validator rejects repeated controls, ambiguous targets and
    // unsupported state changes. Local syntax never supplies authorization.
    Ok(validate_browser_proposal(q,&BrowserProposal::Actions{steps}).ok().flatten())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct BrowserNaturalRequest{
    intent:String,url:String,expected_title:String,#[serde(default)] learn:bool,
}
#[cfg(any(target_os="linux",windows))]
fn browser_natural_cli(a:&[std::ffi::OsString])->Result<()>{
    ensure!(a.len()==7&&a[6]=="--cloud"&&cfg!(feature="model"),"explicit model-enabled browser cloud consent required");
    let origin=a[4].to_str().context("invalid origin")?;
    crate::browser::validate_origin(origin)?;
    let python=Path::new(&a[5]);
    ensure!(python.is_absolute()&&python.is_file(),"explicit absolute interpreter required");
    let mut bytes=Vec::new();std::fs::File::open(Path::new(&a[3]))?.take(262145).read_to_end(&mut bytes)?;
    ensure!(bytes.len()<=262144,"browser request budget");
    let r:BrowserNaturalRequest=serde_json::from_slice(&bytes)?;
    let cancel=Cancel::default();crate::engine::install_cli_signal_handler(&cancel)?;
    run_browser_natural(Path::new(&a[1]),Path::new(&a[2]),r,origin,python,&cancel,0,true,true,None).map(|_| ())
}
#[cfg(any(target_os="linux",windows))]
fn run_browser_natural(workspace:&Path,cache:&Path,r:BrowserNaturalRequest,origin:&str,python:&Path,cancel:&Cancel,routing_calls:usize,cloud:bool,use_skills:bool,
    objective:Option<&Coordinator<'_>>)->Result<usize>{
    ensure!(!r.intent.trim().is_empty()&&r.intent.len()<=4096&&!r.intent.chars().any(char::is_control),"invalid browser intent");
    let start=Instant::now();
    let navigation=crate::browser::Action::Navigate{url:r.url,expected_title:r.expected_title};
    if let Some(parts)=split_commands(&r.intent," then ").filter(|parts|parts.len()>1||file_fill(parts[0]).is_some()){
        return run_browser_continuation(parts,navigation,python,origin,workspace,cancel,cloud,routing_calls,objective);
    }
    let w=Workspace::open(workspace)?;
    ensure!(consent("Open dedicated trusted browser skill cache?",cancel)?,"cache denied");
    let mut session=SkillSession::open_browser(cache,&w,origin)?;
    let mut model_calls=0usize;
    let mut reused=false;
    let verified=crate::browser::run_observed_guarded(python,origin,navigation.clone(),|controls|{
        let q=BrowserQuery{intent:r.intent.clone(),origin:origin.to_owned(),controls:serde_json::from_value(controls)?};
        if let Some(state)=objective{
            state.observe();
            if q.controls.is_empty(){state.unsupported();}
        }
        q.validate()?;
        if let Some(steps)=local_browser_proposal(&q)?{
            let plan=crate::browser::Plan{version:1,steps:std::iter::once(navigation.clone()).chain(steps.iter().cloned()).collect()};
            if use_skills{
                if let Some(stored)=session.reuse_exact_browser(&plan,origin)?{
                    reused=true;
                    return Ok(stored.steps.into_iter().skip(1).collect());
                }
            }
            println!("{}",json!({"event":"local_grounded_browser_plan","steps":steps}));
            return Ok(steps);
        }
        ensure!(cloud&&!exact_control_request(&q.intent),"browser instruction did not resolve to unique supported live controls");
        ensure!(consent(&format!("Send exact browser intent and observed control metadata to {}? {}",crate::planner::planning_destination()?,crate::approval::display_json(&q)?),&cancel)?,"browser model consent denied");
        cancel.check()?;
        println!("{}",json!({"event":"model_call_attempt","phase":"browser_grounded_plan"}));
        model_calls+=1;
        let proposal=worker::browser_cloud(&q,&cancel)?;
        let steps=validate_browser_proposal(&q,&proposal)?.context("model abstained from browser planning")?;
        println!("{}",json!({"event":"observed_browser_plan","steps":steps}));
        Ok(steps)
    },|action|{
        if let Some(state)=objective{
            // A subsequent dispatch is reached only after the prior broker action verified.
            state.verify_mutation();
            state.progress(Progress::TargetIdentified);
            state.progress(Progress::ActionApproved);
            if action.can_mutate(){
                state.dispatch_mutation()?;
            }
        }
        Ok(())
    },cancel)?;
    if let Some(state)=objective{state.verify_mutation();}
    cancel.check()?;
    let mut learned=false;
    if r.learn&&(objective.is_none()||model_calls==0)&&consent("Store only verified browser workflow structure?",&cancel)?{
        cancel.check()?;learned=session.learn_verified_browser(&verified,origin)?;
    }
    cancel.check()?;
    if let Some(objective)=objective{
        for step in verified.steps.iter().skip(1){
            if let crate::browser::Action::Read{id,expected}=step{
                objective.read(json!({"selector":id,"text":expected}));
                objective.verify(objective.require(Criterion::Answer));
            }else{
                objective.verify(objective.require(Criterion::ObservedOutcome));
            }
        }
        if model_calls==0{objective.accept_original();}
    }
    println!("{}",json!({"event":"adaptive_browser_completed","source":if reused{"grounded_local_reuse"}else if model_calls==0{"local_grounded_browser_plan"}else{"model_observed_browser_plan"},"verified":true,
        "plan":verified,"model_calls":model_calls+routing_calls,"routing_model_calls":routing_calls,"learned":learned,"elapsed_us":start.elapsed().as_micros()}));
    Ok(model_calls)
}

fn file_fill(intent:&str)->Option<(String,String)>{
    let (label,remaining)=quoted_literal(intent.trim().strip_prefix("fill ")?)?;
    let (path,tail)=quoted_literal(remaining.strip_prefix("with the contents of ")?)?;
    tail.is_empty().then_some((label,path))
}

#[cfg(any(target_os="linux",windows))]
fn run_browser_continuation(
    parts:Vec<&str>,navigation:crate::browser::Action,python:&Path,origin:&str,workspace:&Path,
    cancel:&Cancel,cloud:bool,routing_calls:usize,objective:Option<&Coordinator<'_>>,
)->Result<usize>{
    use crate::browser::Action as BrowserAction;
    ensure!(parts.iter().all(|part|cloud||literal_parts(part).is_some()||file_fill(part).is_some()),
        "ordered local browser steps require explicit supported controls");
    let file_policy=Policy{mode:Mode::TrustedWorkspace,desktop:false,cloud:false,cache:false};
    let start=Instant::now();
    let mut completed=0;
    let mut model_calls=0;
    let mut identities=BTreeSet::new();
    let authorize=|action:&BrowserAction|{
        cancel.check()?;
        ensure!(consent(&format!("Approve exact browser action at {origin}? {}",crate::approval::display_json(action)?),cancel)?,
            "browser action declined");
        cancel.check()
    };
    let attempt=crate::browser::workflow_session(python,origin,cancel,&mut |dispatch|{
        authorize(&navigation)?;
        dispatch(&navigation)?;
        ensure!(consent(&format!("Inspect live control metadata within this isolated browser session? {}",
            crate::approval::display_json(&json!({"origin":origin,"maximum_observations":parts.len()}))?),cancel)?,
            "browser inspection denied");
        for part in &parts{
            cancel.check()?;
            let observed=dispatch(&BrowserAction::InspectControls{})?;
            let query=BrowserQuery{intent:(*part).into(),origin:origin.into(),controls:serde_json::from_value(observed["controls"].clone())?};
            let mut source_to_verify=None;
            let local=if let Some((label,path))=file_fill(part){
                let mut matches=query.controls.iter().filter(|control|control.label==label||control.selector==label);
                let control=matches.next().context("file transfer destination is absent")?;
                ensure!(matches.next().is_none()&&matches!(control.kind,ControlKind::Edit),
                    "file transfer destination is ambiguous or cannot be filled");
                let read=Action::Read{path};
                file_policy.preflight(&Plan{version:1,steps:vec![read.clone()]})?;
                let scoped=Workspace::open(workspace)?;
                ensure!(consent(&format!("Read exact workspace file for this browser field? {}",
                    crate::approval::display_json(&read)?),cancel)?,"source file read declined");
                let content=worker::action(&scoped,file_policy,&read,cancel)?;
                let value=content["text"].as_str().context("missing transfer text")?;
                transfer_value(value)?;
                let proposed=BrowserProposal::Actions{steps:vec![BrowserAction::Fill{id:control.selector.clone(),value:value.into()}]};
                source_to_verify=Some((scoped,read,value.to_owned()));
                validate_browser_proposal(&query,&proposed)?
            }else{
                local_browser_proposal(&query)?
            };
            let actions=if let Some(actions)=local{actions}else{
                ensure!(cloud&&!exact_control_request(part),"ordered step did not resolve to a unique supported live control");
                ensure!(consent(&format!("Send exact browser step and observed control metadata to {}? {}",
                    crate::planner::planning_destination()?,crate::approval::display_json(&query)?),cancel)?,
                    "browser model consent denied");
                cancel.check()?;
                println!("{}",json!({"event":"model_call_attempt","phase":"browser_continuation"}));
                model_calls+=1;
                let proposal=worker::browser_cloud(&query,cancel)?;
                validate_browser_proposal(&query,&proposal)?.context("model abstained from ordered step")?
            };
            let [action]=actions.as_slice() else{anyhow::bail!("an ordered step must resolve to one verified action")};
            let identity=action.adaptive_selector().context("ordered browser operation unavailable")?;
            ensure!(identities.insert(identity.to_owned()),"ordered browser step repeats a control");
            authorize(action)?;
            if let Some((scoped,read,value))=source_to_verify{
                let fresh=worker::action(&scoped,file_policy,&read,cancel)?;
                ensure!(fresh["text"].as_str()==Some(value.as_str()),"source changed before browser fill");
            }
            let requirement=objective.map(|state|state.require(Criterion::ObservedOutcome));
            let mutation=action.can_mutate();
            if let Some(state)=objective.filter(|_|mutation){state.dispatch_mutation()?;}
            dispatch(action)?;
            if let Some((state,slot))=objective.zip(requirement){
                if mutation{state.verify_mutation();}else if let BrowserAction::Read{id,expected}=action{
                    state.read(json!({"selector":id,"text":expected}));
                }
                state.verify(slot);
            }
            completed+=1;
            println!("{}",json!({"event":"browser_ordered_step_verified","step":completed,
                "elapsed_us":start.elapsed().as_micros()}));
        }
        Ok(())
    });
    if let Err(error)=attempt{
        println!("{}",json!({"event":"browser_ordered_task_stopped","verified_steps":completed,
            "task_completed":false,"model_calls":model_calls+routing_calls}));
        return Err(error.context("ordered browser task stopped; any previously approved effects may persist"));
    }
    cancel.check()?;
    // Verified individual effects cannot establish that a model correctly
    // interpreted the entire instruction.
    let event=if model_calls==0{"adaptive_browser_completed"}else{"browser_ordered_outcome_review"};
    if let Some(state)=objective.filter(|_|model_calls==0&&completed==parts.len()){state.accept_original();}
    println!("{}",json!({"event":event,"source":"ordered_fresh_browser_observations",
        "verified":model_calls==0,"verified_steps":completed,"model_calls":model_calls+routing_calls,
        "learned":false,"elapsed_us":start.elapsed().as_micros()}));
    Ok(model_calls)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct BrowserGoal{
    action:crate::browser::Action,
    #[serde(default)] alternatives:Vec<String>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct BrowserRequest{
    version:u8,steps:Vec<BrowserGoal>,#[serde(default)] learn:bool,#[serde(default="yes")] use_skills:bool,
}
#[cfg(any(target_os="linux",windows))]
fn browser_cli(a:&[std::ffi::OsString])->Result<()>{
    ensure!(a.len()==6,"usage: opendive adaptive --trusted-local-browser WORKSPACE CACHE REQUEST ORIGIN PYTHON");
    let origin=a[4].to_str().context("invalid origin")?;
    let python=Path::new(&a[5]);
    ensure!(python.is_absolute()&&python.is_file(),"explicit absolute interpreter required");
    let mut bytes=Vec::new();std::fs::File::open(Path::new(&a[3]))?.take(262145).read_to_end(&mut bytes)?;
    ensure!(bytes.len()<=262144,"browser adaptive request budget");
    let request:BrowserRequest=serde_json::from_slice(&bytes)?;
    let alternatives=request.steps.iter().map(|s|s.alternatives.clone()).collect::<Vec<_>>();
    let plan=crate::browser::Plan{version:request.version,steps:request.steps.into_iter().map(|s|s.action).collect()};
    crate::browser::validate_adaptive(&plan,&alternatives,origin)?;
    let start=Instant::now();
    let w=Workspace::open(Path::new(&a[1]))?;
    let cancel=Cancel::default();crate::engine::install_cli_signal_handler(&cancel)?;
    ensure!(consent("Open dedicated trusted browser skill cache?",&cancel)?,"cache denied");
    cancel.check()?;
    let mut session=SkillSession::open_browser(Path::new(&a[2]),&w,origin)?;
    let (p,source)=if request.use_skills{
        match session.reuse_exact_browser(&plan,origin)?{Some(p)=>(p,"typed_browser_skill"),None=>(plan,"typed_browser_plan")}
    }else{(plan,"typed_browser_plan")};
    println!("{}",json!({"event":"adaptive_browser_planned","source":source,"plan":p,"model_calls":0}));
    let verified=crate::browser::run_adaptive(python,origin,&p,&alternatives,&cancel)?;
    cancel.check()?;
    let mut learned=false;
    if request.learn&&consent("Store only verified browser workflow structure?",&cancel)?{
        cancel.check()?;learned=session.learn_verified_browser(&verified,origin)?;
    }
    cancel.check()?;
    println!("{}",json!({"event":"adaptive_browser_completed","verified":true,"plan":verified,"source":source,"learned":learned,"model_calls":0,"elapsed_us":start.elapsed().as_micros()}));
    Ok(())
}

/// Metadata only. Existing editable values are retained in the local
/// observation, never copied into the outbound query.
#[derive(Clone,Debug,Serialize,Deserialize)]
#[serde(rename_all="snake_case")]
enum DesktopCapability{Edit,Toggle}
#[derive(Clone,Debug,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
struct DesktopControl{
    id:u32,selector:crate::skills::DesktopSelector,capability:DesktopCapability,checked:Option<bool>,
}
#[derive(Clone,Debug,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct DesktopQuery{intent:String,controls:Vec<DesktopControl>}
impl DesktopQuery{
    pub(crate) fn validate(&self)->Result<()>{
        ensure!(!self.intent.trim().is_empty()&&self.intent.len()<=4096&&!self.intent.chars().any(char::is_control),"invalid desktop intent");
        ensure!((1..=64).contains(&self.controls.len()),"desktop inventory budget");
        let mut ids=BTreeSet::new();
        for (i,c) in self.controls.iter().enumerate(){
            ensure!(c.id==i as u32+1&&ids.insert(c.id),"invalid observed ID");
            let s=&c.selector;
            ensure!(!s.automation_id.is_empty()&&[&s.automation_id,&s.name].iter().all(|v|v.encode_utf16().count()<=256&&!v.chars().any(char::is_control)),"invalid observed selector");
            ensure!(self.controls.iter().filter(|x|x.selector==c.selector).count()==1,"ambiguous observed control");
            match c.capability{
                DesktopCapability::Edit=>ensure!(s.role==50004&&c.checked.is_none(),"invalid edit capability"),
                DesktopCapability::Toggle=>ensure!(s.role==50002&&c.checked.is_some(),"invalid toggle capability"),
            }
        }
        ensure!(serde_json::to_vec(self)?.len()<=32768,"desktop model payload budget");Ok(())
    }
}
#[derive(Clone,Debug,Serialize,Deserialize)]
#[serde(tag="type",rename_all="snake_case",deny_unknown_fields)]
pub(crate) enum DesktopModelAction{SetValue{id:u32,value:String},Toggle{id:u32,value:bool}}
#[derive(Clone,Debug,Serialize,Deserialize)]
#[serde(tag="kind",rename_all="snake_case",deny_unknown_fields)]
pub(crate) enum DesktopProposal{Actions{steps:Vec<DesktopModelAction>},Abstain{}}
pub(crate) fn validate_desktop_proposal(q:&DesktopQuery,p:&DesktopProposal)->Result<()>{
    q.validate()?;
    let DesktopProposal::Actions{steps}=p else{return Ok(())};
    ensure!((1..=8).contains(&steps.len()),"desktop proposal budget");
    let mut used=BTreeSet::new();
    for a in steps{
        let id=match a{DesktopModelAction::SetValue{id,..}|DesktopModelAction::Toggle{id,..}=>*id};
        ensure!(used.insert(id),"repeated desktop target");
        let c=q.controls.iter().find(|c|c.id==id).context("unobserved desktop target")?;
        match(a,&c.capability){
            (DesktopModelAction::SetValue{value,..},DesktopCapability::Edit)=>ensure!(value.encode_utf16().count()<=2048&&!value.contains('\0'),"invalid edit value"),
            (DesktopModelAction::Toggle{value,..},DesktopCapability::Toggle)=>ensure!(c.checked==Some(!*value),"toggle state already satisfied"),
            _=>anyhow::bail!("desktop capability mismatch"),
        }
    }
    Ok(())
}
/// Build a sanitized inventory and a separate local precondition map.
fn desktop_inventory(intent:String,observation:&Value)->Result<(DesktopQuery,Vec<String>)>{
    ensure!(observation["verified"]==true,"unverified observation");
    let controls=observation["controls"].as_array().context("missing UIA controls")?;
    ensure!(controls.len()<=64,"UIA inventory budget");
    let mut metadata=Vec::new();let mut before=Vec::new();
    let targets=controls.iter().map(|c|serde_json::from_value::<crate::semantic::UiaTarget>(c["target"].clone())).collect::<std::result::Result<Vec<_>,_>>()?;
    for (c,t) in controls.iter().zip(&targets){
        t.validate()?;
        if t.automation_id.is_empty()||[&t.automation_id,&t.name].iter().any(|s|s.chars().any(char::is_control)){continue;}
        if targets.iter().filter(|x|x.role==t.role&&x.automation_id==t.automation_id&&x.name==t.name).count()!=1{continue;}
        let Some(value)=c["value"].as_str() else{continue};
        let (capability,checked)=if t.role==50004&&c["set_value"]==true{
            if value.encode_utf16().count()>2048||value.contains('\0'){continue;}
            (DesktopCapability::Edit,None)
        }else if t.role==50002&&c["toggle"]==true{
            let checked=match value{"0"=>false,"1"=>true,_=>continue};
            (DesktopCapability::Toggle,Some(checked))
        }else{continue};
        metadata.push(DesktopControl{id:metadata.len() as u32+1,
            selector:crate::skills::DesktopSelector{role:t.role,automation_id:t.automation_id.clone(),name:t.name.clone()},capability,checked});
        before.push(value.to_owned());
    }
    let q=DesktopQuery{intent,controls:metadata};q.validate()?;Ok((q,before))
}
fn local_desktop_proposal(q:&DesktopQuery)->Result<Option<DesktopProposal>>{
    q.validate()?;
    let Some(parts)=literal_commands(&q.intent) else{return Ok(None)};
    let mut steps=Vec::new();
    for part in parts{
        let Some((verb,label,value))=literal_parts(part) else{return Ok(None)};
        let mut hits=q.controls.iter().filter(|c|c.selector.name==label||c.selector.automation_id==label);
        let Some(c)=hits.next() else{return Ok(None)};
        if hits.next().is_some(){return Ok(None);}
        let action=match(verb,&c.capability){
            ("fill",DesktopCapability::Edit)=>DesktopModelAction::SetValue{id:c.id,value:value.unwrap()},
            ("check",DesktopCapability::Toggle)=>DesktopModelAction::Toggle{id:c.id,value:true},
            ("uncheck",DesktopCapability::Toggle)=>DesktopModelAction::Toggle{id:c.id,value:false},
            _=>return Ok(None),
        };
        steps.push(action);
    }
    let p=DesktopProposal::Actions{steps};
    Ok(validate_desktop_proposal(q,&p).is_ok().then_some(p))
}

fn materialize_desktop(q:&DesktopQuery,before:&[String],p:&DesktopProposal)->Result<Vec<crate::skills::DesktopRequest>>{
    use crate::skills::DesktopRequest as R;
    validate_desktop_proposal(q,p)?;
    ensure!(before.len()==q.controls.len(),"local state mismatch");
    let DesktopProposal::Actions{steps}=p else{anyhow::bail!("model abstained from desktop planning")};
    let mut result=Vec::new();
    for a in steps{
        let id=match a{DesktopModelAction::SetValue{id,..}|DesktopModelAction::Toggle{id,..}=>*id};
        let i=id as usize-1;let c=&q.controls[i];
        let r=match a{
            DesktopModelAction::SetValue{value,..}=>R::SetValue{selector:c.selector.clone(),expected:before[i].clone(),value:value.clone()},
            DesktopModelAction::Toggle{value,..}=>R::Toggle{selector:c.selector.clone(),expected:c.checked.context("missing toggle state")?,value:*value},
        };
        result.push(r);
    }
    crate::skills::validate_desktop_adaptive(&result,&vec![vec![];result.len()])?;
    Ok(result)
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct DesktopNaturalRequest{
    intent:String,window:crate::skills::DesktopWindow,#[serde(default)] learn:bool,
}
#[cfg(windows)]
fn desktop_natural_cli(a:&[std::ffi::OsString])->Result<()>{
    ensure!(a.len()==5&&a[4]=="--cloud"&&cfg!(feature="model"),"explicit model-enabled desktop cloud consent required");
    let mut bytes=Vec::new();std::fs::File::open(Path::new(&a[3]))?.take(262145).read_to_end(&mut bytes)?;
    ensure!(bytes.len()<=262144,"desktop request budget");
    let r:DesktopNaturalRequest=serde_json::from_slice(&bytes)?;
    let cancel=Cancel::default();crate::engine::install_cli_signal_handler(&cancel)?;
    run_desktop_natural(Path::new(&a[1]),Path::new(&a[2]),r,&cancel,0,true,true,None).map(|_| ())
}
#[cfg(windows)]
fn run_desktop_natural(workspace:&Path,cache:&Path,r:DesktopNaturalRequest,cancel:&Cancel,routing_calls:usize,cloud:bool,use_skills:bool,
    objective:Option<&Coordinator<'_>>)->Result<usize>{
    r.window.validate()?;
    ensure!(!r.intent.trim().is_empty()&&r.intent.len()<=4096&&!r.intent.chars().any(char::is_control),"invalid desktop intent");
    if let Some((label,tail))=r.intent.trim().strip_prefix("select ").and_then(quoted_literal){
        if tail.is_empty(){
            let result=run_desktop_named_selection(&r.window,&label,cancel,routing_calls,objective);
            if result.is_ok(){if let Some(objective)=objective{
                objective.verify(objective.require(Criterion::ObservedOutcome));
                objective.accept_original();
            }}
            return result;
        }
    }
    let start=Instant::now();let w=Workspace::open(workspace)?;
    ensure!(consent("Open dedicated trusted desktop skill cache?",cancel)?,"cache denied");
    let mut session=SkillSession::open_desktop(cache,&w,&r.window)?;
    let mut model_calls=0usize;
    let mut reused=false;
    let verified=crate::skills::execute_desktop_observed(&r.window,|obs|{
        let (q,before)=desktop_inventory(r.intent.clone(),obs)?;
        if let Some(p)=local_desktop_proposal(&q)?{
            let actions=materialize_desktop(&q,&before,&p)?;
            println!("{}",json!({"event":"local_grounded_desktop_plan","steps":actions.len()}));
            if use_skills{
                if let Some(stored)=session.reuse_exact_desktop(&actions)?{
                    reused=true;
                    return Ok(stored);
                }
            }
            return Ok(actions);
        }
        ensure!(cloud&&!exact_control_request(&q.intent),"desktop instruction did not resolve to unique supported live controls");
        ensure!(consent(&format!("Send exact desktop intent and observed control metadata to {}? {}",crate::planner::planning_destination()?,crate::approval::display_json(&q)?),&cancel)?,"desktop model consent denied");
        cancel.check()?;
        println!("{}",json!({"event":"model_call_attempt","phase":"desktop_grounded_plan"}));
        model_calls+=1;
        let proposal=worker::desktop_cloud(&q,&cancel)?;
        let actions=materialize_desktop(&q,&before,&proposal)?;
        // Reuse G6 only when the typed proposal exactly matches its recipe.
        // The cloud call already happened; no inference saving is claimed.
        if use_skills{Ok(session.reuse_exact_desktop(&actions)?.unwrap_or(actions))}else{Ok(actions)}
    },|verified|{
        if let Some(state)=objective{
            if verified{state.verify_mutation();}else{state.dispatch_mutation()?;}
        }
        Ok(())
    },cancel)?;
    cancel.check()?;
    let mut learned=false;
    if r.learn&&(objective.is_none()||model_calls==0)&&consent("Store only verified desktop workflow structure?",&cancel)?{
        cancel.check()?;learned=session.learn_verified_desktop(&verified)?;
    }
    cancel.check()?;
    if let Some(objective)=objective{
        objective.observe();
        if !verified.is_empty(){objective.verify(objective.require(Criterion::ObservedOutcome));}
        if model_calls==0{objective.accept_original();}
    }
    println!("{}",json!({"event":"adaptive_desktop_completed","source":if reused{"grounded_local_reuse"}else if model_calls==0{"local_grounded_desktop_plan"}else{"model_observed_desktop_plan"},"verified":true,
        "steps":verified.len(),"model_calls":model_calls+routing_calls,"routing_model_calls":routing_calls,"learned":learned,"elapsed_us":start.elapsed().as_micros()}));
    Ok(model_calls)
}

#[cfg(windows)]
fn run_desktop_named_selection(
    scope:&crate::skills::DesktopWindow,label:&str,cancel:&Cancel,routing_calls:usize,objective:Option<&Coordinator<'_>>,
)->Result<usize>{
    let start=Instant::now();
    let policy=Policy{mode:Mode::TrustedWorkspace,desktop:true,cloud:false,cache:false};
    let mut worker=crate::worker::PersistentDesktop::start(policy,cancel)?;
    let approve=|action:&Action|{
        cancel.check()?;
        ensure!(consent(&format!("Approve exact native operation? {}",crate::approval::display_json(action)?),cancel)?,
            "native operation declined");
        cancel.check()
    };
    approve(&Action::DesktopInspect)?;
    let observed=worker.action(&Action::DesktopInspect,policy,cancel)?;
    ensure!(observed["observation_complete"]==true,"incomplete window inventory");
    let snapshot:crate::semantic::Snapshot=serde_json::from_value(
        json!({"windows":observed["windows"],"truncated":observed["truncated"]}))?;
    snapshot.validate()?;
    ensure!(!snapshot.truncated,"incomplete window inventory");
    let mut roots=snapshot.windows.into_iter().filter(|w|w.pid==scope.pid&&w.class==scope.class&&w.name==scope.name);
    let root=roots.next().context("selected application window is absent")?;
    ensure!(roots.next().is_none(),"selected application window is ambiguous");
    let discover=Action::DesktopSelectionObserve{window:root.clone(),role:0,name:label.into()};
    Plan{version:1,steps:vec![discover.clone()]}.validate()?;
    approve(&discover)?;
    let proposed=worker.action(&discover,policy,cancel)?;
    ensure!(proposed["verified"]==true&&proposed["authorization"]=="proposal_only"&&proposed["input_dispatched"]==false,
        "invalid native selection proposal");
    let action:Action=serde_json::from_value(proposed["action"].clone())?;
    let native=match &action{
        Action::DesktopUiaSelect{target}=>target.root==root&&target.name==label,
        Action::DesktopLegacySelect{target}=>target.root==root&&target.name==label,
        _=>false,
    };
    ensure!(native,"native selection proposal escaped its authorized window or label");
    Plan{version:1,steps:vec![action.clone()]}.validate()?;
    approve(&action)?;
    Coordinator::verified_mutation(objective,||{
        let result=worker.action(&action,policy,cancel)?;
        ensure!(result["verified"]==true&&(result["selected"]==true||result["value"]=="1"),
            "native selection outcome uncertain");
        Ok(())
    })?;
    cancel.check()?;
    println!("{}",json!({"event":"adaptive_desktop_completed","source":"negotiated_native_selection",
        "verified":true,"steps":1,"model_calls":routing_calls,"learned":false,"elapsed_us":start.elapsed().as_micros()}));
    Ok(0)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct DesktopGoal{
    action:crate::skills::DesktopRequest,
    #[serde(default)] alternatives:Vec<crate::skills::DesktopSelector>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct DesktopAdaptiveRequest{
    window:crate::skills::DesktopWindow,steps:Vec<DesktopGoal>,
    #[serde(default)] learn:bool,#[serde(default="yes")] use_skills:bool,
}
#[cfg(windows)]
fn desktop_cli(a:&[std::ffi::OsString])->Result<()>{
    ensure!(a.len()==4,"usage: opendive adaptive --trusted-desktop WORKSPACE CACHE REQUEST");
    let mut bytes=Vec::new();std::fs::File::open(Path::new(&a[3]))?.take(262145).read_to_end(&mut bytes)?;
    ensure!(bytes.len()<=262144,"desktop adaptive request budget");
    let r:DesktopAdaptiveRequest=serde_json::from_slice(&bytes)?;
    let alternatives=r.steps.iter().map(|s|s.alternatives.clone()).collect::<Vec<_>>();
    let requested=r.steps.into_iter().map(|s|s.action).collect::<Vec<_>>();
    crate::skills::validate_desktop_adaptive(&requested,&alternatives)?;
    let start=Instant::now();
    let w=Workspace::open(Path::new(&a[1]))?;
    let cancel=Cancel::default();crate::engine::install_cli_signal_handler(&cancel)?;
    ensure!(consent("Open dedicated trusted desktop skill cache?",&cancel)?,"cache denied");
    cancel.check()?;
    let mut session=SkillSession::open_desktop(Path::new(&a[2]),&w,&r.window)?;
    let (actions,source)=if r.use_skills{
        match session.reuse_exact_desktop(&requested)?{Some(s)=>(s,"typed_desktop_skill"),None=>(requested,"typed_desktop_plan")}
    }else{(requested,"typed_desktop_plan")};
    println!("{}",json!({"event":"adaptive_desktop_planned","source":source,"requests":actions,"model_calls":0}));
    let verified=crate::skills::execute_desktop_adaptive(&actions,&r.window,&alternatives,&cancel)?;
    cancel.check()?;
    let mut learned=false;
    if r.learn&&consent("Store only verified desktop workflow structure?",&cancel)?{
        cancel.check()?;learned=session.learn_verified_desktop(&verified)?;
    }
    cancel.check()?;
    println!("{}",json!({"event":"adaptive_desktop_completed","source":source,"verified":true,"requests":verified,
        "learned":learned,"model_calls":0,"elapsed_us":start.elapsed().as_micros()}));
    Ok(())
}

/// Route selection is distinct from action planning. Only caller-offered
/// scopes can be selected, and route selection is never action approval.
#[derive(Clone,Copy,Debug,Serialize,Deserialize,PartialEq,Eq,PartialOrd,Ord)]
#[serde(rename_all="snake_case")]
pub(crate) enum Route{Filesystem,Browser,Desktop}
#[derive(Clone,Debug,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
struct RouteOffer{route:Route,label:String}
#[derive(Clone,Debug,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct RouteQuery{intent:String,offers:Vec<RouteOffer>}
impl RouteQuery{
    pub(crate) fn validate(&self)->Result<()>{
        ensure!(!self.intent.trim().is_empty()&&self.intent.len()<=4096&&!self.intent.chars().any(char::is_control),"invalid routing intent");
        ensure!((1..=3).contains(&self.offers.len()),"invalid route count");
        let mut routes=BTreeSet::new();
        for offer in &self.offers{
            ensure!(routes.insert(offer.route)&&!offer.label.trim().is_empty()&&offer.label.len()<=512&&!offer.label.chars().any(char::is_control),"invalid route offer");
        }
        Ok(())
    }
    fn local_route(&self)->Result<Option<Route>>{
        self.validate()?;
        Ok(if self.offers.len()==1{Some(self.offers[0].route)}else{None})
    }
}
#[derive(Clone,Debug,Serialize,Deserialize)]
#[serde(tag="kind",rename_all="snake_case",deny_unknown_fields)]
pub(crate) enum RouteProposal{Select{route:Route},Abstain{}}
pub(crate) fn validate_route_proposal(q:&RouteQuery,p:&RouteProposal)->Result<Option<Route>>{
    q.validate()?;
    match p{
        RouteProposal::Select{route}=>{
            ensure!(q.offers.iter().any(|o|o.route==*route),"model selected unoffered route");
            Ok(Some(*route))
        }
        RouteProposal::Abstain{}=>Ok(None),
    }
}
#[derive(Clone,Deserialize)]
#[serde(deny_unknown_fields)]
struct FilesystemOffer{label:String,#[serde(default)] model_recovery:bool}
#[derive(Clone,Deserialize)]
#[serde(deny_unknown_fields)]
struct BrowserOffer{label:String,origin:String,url:String,expected_title:String,python:std::path::PathBuf}
#[derive(Clone,Deserialize)]
#[serde(deny_unknown_fields)]
struct DesktopOffer{label:String,window:crate::skills::DesktopWindow}
#[derive(Clone,Deserialize)]
#[serde(deny_unknown_fields)]
struct RoutedRequest{
    intent:String,#[serde(default)] learn:bool,#[serde(default="yes")] use_skills:bool,
    #[serde(default)] filesystem:Option<FilesystemOffer>,
    #[serde(default)] browser:Option<BrowserOffer>,
    #[serde(default)] desktop:Option<DesktopOffer>,
    #[serde(default)] desktop_source:Option<DesktopOffer>,
    #[serde(default)] stages:Option<Vec<LocalStage>>,
    #[serde(default)] graph:Option<Vec<GraphNode>>,
}
impl RoutedRequest{
    fn query(&self)->Result<RouteQuery>{
        let mut offers=Vec::new();
        if let Some(f)=&self.filesystem{offers.push(RouteOffer{route:Route::Filesystem,label:f.label.clone()});}
        if let Some(b)=&self.browser{
            ensure!(cfg!(any(target_os="linux",windows)),"browser route unsupported on this platform");
            crate::browser::validate_origin(&b.origin)?;
            ensure!(b.python.is_absolute()&&b.python.is_file(),"explicit absolute browser interpreter required");
            crate::browser::Plan{version:1,steps:vec![crate::browser::Action::Navigate{url:b.url.clone(),expected_title:b.expected_title.clone()}]}.validate(&b.origin)?;
            offers.push(RouteOffer{route:Route::Browser,label:b.label.clone()});
        }
        if let Some(d)=&self.desktop{
            ensure!(cfg!(windows),"native desktop route unsupported on this platform");
            d.window.validate()?;
            offers.push(RouteOffer{route:Route::Desktop,label:d.label.clone()});
        }
        if let Some(source)=&self.desktop_source{
            ensure!(self.desktop.is_some()&&self.browser.is_none()&&self.filesystem.is_none()&&
                self.stages.is_none()&&self.graph.is_none(),"a Windows source requires one Windows destination");
            source.window.validate()?;
            ensure!(!source.label.trim().is_empty()&&source.label.len()<=512&&
                !source.label.chars().any(char::is_control),"invalid Windows source label");
        }
        let q=RouteQuery{intent:self.intent.clone(),offers};q.validate()?;Ok(q)
    }
}
fn routed_cli(a:&[std::ffi::OsString])->Result<()>{
    ensure!(a.len()==5&&a[4]=="--cloud"&&cfg!(feature="model"),"usage: opendive adaptive --route WORKSPACE CACHE REQUEST --cloud (model feature required)");
    let mut bytes=Vec::new();std::fs::File::open(Path::new(&a[3]))?.take(262145).read_to_end(&mut bytes)?;
    ensure!(bytes.len()<=262144,"routing request budget");
    let r:RoutedRequest=serde_json::from_slice(&bytes)?;
    ensure!(r.stages.is_none()&&r.graph.is_none()&&r.desktop_source.is_none(),"use the matching workflow or objective entry point");
    let q=r.query()?;
    let workspace=Path::new(&a[1]);let cache=Path::new(&a[2]);
    let cancel=Cancel::default();crate::engine::install_cli_signal_handler(&cancel)?;
    let start=Instant::now();
    let (route,calls)=if let Some(route)=q.local_route()?{(route,0)}else{
        ensure!(consent(&format!("Send exact instruction and offered route labels to {} for route selection? {}",crate::planner::planning_destination()?,crate::approval::display_json(&q)?),&cancel)?,"routing model consent denied");
        cancel.check()?;
        println!("{}",json!({"event":"model_call_attempt","phase":"route_selection"}));
        let p=worker::route_cloud(&q,&cancel)?;
        (validate_route_proposal(&q,&p)?.context("model abstained from routing")?,1)
    };
    let model_calls=calls+execute_route(workspace,cache,r,route,&cancel,calls,true,None)?;
    cancel.check()?;
    println!("{}",json!({"event":"routed_execution_finished","route":route,"routing_model_calls":calls,"model_calls":model_calls,"elapsed_us":start.elapsed().as_micros()}));
    Ok(())
}
fn execute_route(workspace:&Path,cache:&Path,r:RoutedRequest,route:Route,cancel:&Cancel,calls:usize,cloud:bool,
    objective:Option<&Coordinator<'_>>)->Result<usize>{
    // Confirm the actual selected scope locally, not only a model-visible
    // label. Never execute another route if the selected one fails.
    let scope=match route{
        Route::Filesystem=>json!({"workspace":workspace}),
        Route::Browser=>{
            let b=r.browser.as_ref().context("browser scope missing")?;
            json!({"origin":b.origin,"url":b.url,"expected_title":b.expected_title,"python":b.python})
        }
        Route::Desktop=>json!({"window":r.desktop.as_ref().context("desktop scope missing")?.window}),
    };
    ensure!(consent(&format!("Use selected route {} with this exact local scope? {}",crate::approval::display_json(&route)?,crate::approval::display_json(&scope)?),&cancel)?,"selected route declined");
    cancel.check()?;
    println!("{}",json!({"event":"route_selected","route":route,"routing_model_calls":calls}));
    let model_calls=match route{
        Route::Filesystem=>{
            let f=r.filesystem.context("filesystem scope missing")?;
            run_workspace(workspace,cache,Request::Natural{intent:r.intent,learn:r.learn,use_skills:r.use_skills,model_recovery:f.model_recovery,initial_plan:None},cloud,&cancel,calls,objective)?
        }
        Route::Browser=>{
            #[cfg(any(target_os="linux",windows))]
            {
                let b=r.browser.context("browser scope missing")?;
                run_browser_natural(workspace,cache,BrowserNaturalRequest{intent:r.intent,url:b.url,expected_title:b.expected_title,learn:r.learn},&b.origin,&b.python,&cancel,calls,cloud,r.use_skills,objective)?
            }
            #[cfg(not(any(target_os="linux",windows)))]
            anyhow::bail!("browser route unavailable");
        }
        Route::Desktop=>{
            #[cfg(windows)]
            {
                let d=r.desktop.context("desktop scope missing")?;
                run_desktop_natural(workspace,cache,DesktopNaturalRequest{intent:r.intent,window:d.window,learn:r.learn},&cancel,calls,cloud,r.use_skills,objective)?
            }
            #[cfg(not(windows))]
            anyhow::bail!("desktop route unavailable");
        }
    };
    cancel.check()?;
    Ok(model_calls)
}
/// Initial ordered multi-scope orchestration. Only independently expressible
/// stages are supported: no implicit sharing of observations or credentials.
#[derive(Clone,Debug,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct WorkflowStage{route:Route,intent:String}
#[derive(Clone,Debug,Serialize,Deserialize)]
#[serde(tag="kind",rename_all="snake_case",deny_unknown_fields)]
pub(crate) enum WorkflowProposal{Stages{stages:Vec<WorkflowStage>},BrowserWorkspaceTransfer{},Abstain{}}
pub(crate) fn validate_workflow(q:&RouteQuery,p:&WorkflowProposal)->Result<Option<Vec<WorkflowStage>>>{
    q.validate()?;
    match p{
        WorkflowProposal::Abstain{}=>Ok(None),
        WorkflowProposal::BrowserWorkspaceTransfer{}=>{
            ensure!(q.offers.len()==2&&[Route::Filesystem,Route::Browser].iter()
                .all(|route|q.offers.iter().any(|offer|offer.route==*route)),
                "transfer requires exactly an offered workspace and browser");
            Ok(None)
        }
        WorkflowProposal::Stages{stages}=>{
            ensure!((2..=3).contains(&stages.len()),"workflow stage budget");
            let mut routes=BTreeSet::new();
            for stage in stages{
                ensure!(q.offers.iter().any(|o|o.route==stage.route)&&routes.insert(stage.route),"unoffered or repeated workflow scope");
                ensure!(!stage.intent.trim().is_empty()&&stage.intent.len()<=2048&&!stage.intent.chars().any(char::is_control),"invalid workflow stage intent");
            }
            ensure!(serde_json::to_vec(p)?.len()<=16384,"workflow proposal budget");
            Ok(Some(stages.clone()))
        }
    }
}
#[derive(Clone,Debug,Serialize,Deserialize)]
#[serde(tag="kind",rename_all="snake_case",deny_unknown_fields)]
enum LocalStage {
    Intent {route:Route,intent:String},
    Transfer {source:String,selector:String},
    Locate {query:String},
}

fn transfer_stage(r:&RoutedRequest,source:&str,selector:&str)->Result<TransferRequest>{
    ensure!(r.filesystem.is_some(),"transfer requires a workspace scope");
    let b=r.browser.as_ref().context("transfer requires a browser scope")?;
    let transfer=TransferRequest{source:source.into(),destination:TransferBrowser{
        origin:b.origin.clone(),url:b.url.clone(),expected_title:b.expected_title.clone(),selector:selector.into(),
    }};
    transfer.validate()?;
    Ok(transfer)
}

fn validate_stage(r:&RoutedRequest,q:&RouteQuery,stage:&LocalStage)->Result<()>{
        match stage{
            LocalStage::Intent{route,intent}=>{
                ensure!(q.offers.iter().any(|offer|offer.route==*route),"unoffered workflow scope");
                ensure!(!intent.trim().is_empty()&&intent.len()<=2048&&!intent.chars().any(char::is_control),"invalid workflow stage intent");
            }
            LocalStage::Transfer{source,selector}=>{transfer_stage(r,source,selector)?;}
            LocalStage::Locate{query}=>{
                ensure!(r.desktop.is_some()&&cfg!(all(windows,feature="visual-ocr")),"locate requires Windows visual support and a selected desktop scope");
                validate_locate_query(query)?;
            }
        }
    Ok(())
}

fn workflow_cli(a:&[std::ffi::OsString],coordinated:bool)->Result<()>{
    ensure!(a.len()>=4,"usage: opendive adaptive --workflow WORKSPACE CACHE REQUEST [--cloud] [--pause-before NODE CHECKPOINT | --resume CHECKPOINT]");
    let (cloud,checkpoint)=crate::workflow_checkpoint::parse(&a[4..])?;
    ensure!(!cloud||cfg!(feature="model"),"model feature disabled");
    let mut bytes=Vec::new();std::fs::File::open(Path::new(&a[3]))?.take(262145).read_to_end(&mut bytes)?;
    ensure!(bytes.len()<=262144,"workflow request budget");
    let r:RoutedRequest=serde_json::from_slice(&bytes)?;
    let cancel=if coordinated{coordinator::objective_cancel()?}else{Cancel::default()};
    crate::engine::install_cli_signal_handler(&cancel)?;
    let (workspace,cache)=(Path::new(&a[1]),Path::new(&a[2]));
    let digest=crate::workflow_checkpoint::workflow_digest(&bytes);
    if coordinated{
        let objective=Coordinator::new(r.intent.clone(),vec!["approved_workflow"],&cancel)?;
        return objective.finish(run_workflow_request(workspace,cache,r,cloud,&cancel,checkpoint,&digest,Some(&objective)));
    }
    run_workflow_request(workspace,cache,r,cloud,&cancel,checkpoint,&digest,None)
}

fn run_workflow_request(workspace:&Path,cache:&Path,mut r:RoutedRequest,cloud:bool,cancel:&Cancel,
    checkpoint:Option<crate::workflow_checkpoint::Mode>,digest:&str,objective:Option<&Coordinator<'_>>)->Result<()>{
    ensure!(r.desktop_source.is_none(),"a Windows source requires an objective");
    let q=r.query()?;
    ensure!(r.filesystem.as_ref().is_none_or(|f|!f.model_recovery),"workflow model recovery disabled");
    let start=Instant::now();
    if let Some(graph)=r.graph.take(){
        ensure!(r.stages.is_none(),"choose graph or ordered stages");
        return run_graph(workspace,cache,&r,&q,&graph,cancel,cloud,checkpoint,digest,objective,None);
    }
    ensure!(checkpoint.is_none(),"checkpointing requires an explicit dependency graph");
    let (stages,decomposition_calls,completes_intent)=if let Some(stages)=r.stages.take(){
        (stages,0,false)
    }else if let Some(stages)=objective.and_then(|_|explicit_objective_stages(&q)){
        (stages,0,true)
    }else{
        ensure!(cloud&&q.offers.len()>=2,"supply local stages or explicitly allow model decomposition with multiple scopes");
        ensure!(consent(&format!("Send instruction and offered scope labels to {} for an ordered workflow proposal? {}",crate::planner::planning_destination()?,crate::approval::display_json(&q)?),&cancel)?,"workflow model consent denied");
        cancel.check()?;
        println!("{}",json!({"event":"model_call_attempt","phase":"workflow_decomposition"}));
        let proposal=worker::workflow_cloud(&q,&cancel)?;
        if matches!(proposal,WorkflowProposal::BrowserWorkspaceTransfer{}){
            ensure!(objective.is_some(),"typed transfer requires a Workbench objective");
            let node=GraphNode{id:"browser-transfer".into(),depends_on:Vec::new(),when:None,
                step:GraphStep::BrowserWorkspaceObjective};
            return run_graph(workspace,cache,&r,&q,&[node],cancel,cloud,None,digest,objective,
                Some(OrderedWorkflow{decomposition_calls:1,completes_intent:true,start}));
        }
        let stages=validate_workflow(&q,&proposal)?.context("model abstained from workflow planning")?;
        let reviewed=objective.is_some();
        if reviewed{bind_ordered_intents(&q.intent,&stages)?;}
        (stages.into_iter().map(|stage|LocalStage::Intent{route:stage.route,intent:stage.intent}).collect(),1,reviewed)
    };
    ensure!((2..=4).contains(&stages.len()),"local workflow stage budget");
    for stage in &stages{validate_stage(&r,&q,stage)?;}
    ensure!(consent(&format!("Approve this proposed stage order? Each exact scope and action will still need separate approval. Earlier effects may persist if later stages fail. {}",crate::approval::display_json(&stages)?),&cancel)?,"workflow proposal denied");
    let mut nodes=Vec::with_capacity(stages.len());
    for (index,stage) in stages.into_iter().enumerate(){
        nodes.push(GraphNode{
            id:(index+1).to_string(),
            depends_on:if index==0{vec![]}else{vec![index.to_string()]},
            when:None,
            step:GraphStep::Stage{stage},
        });
    }
    run_graph(workspace,cache,&r,&q,&nodes,cancel,cloud,None,digest,objective,
        Some(OrderedWorkflow{decomposition_calls,completes_intent,start}))
}

fn bind_ordered_intents(intent:&str,stages:&[WorkflowStage])->Result<()>{
    // Ordered stages do not authorize branches. Preserve every instruction
    // clause and permit only syntactic separators between the approved stages.
    for stage in stages{
        // "Check if X exists" is an observation. Its Boolean result does not
        // control execution of another stage without a declared graph edge.
        if stage.route==Route::Filesystem&&exact_workspace_question(&stage.intent).is_some(){continue;}
        let conditional=stage.intent.split(|c:char|!c.is_alphabetic()).any(|word|
            matches!(word.to_ascii_lowercase().as_str(),"if"|"unless"|"until"|"before"|"after"|"when"|"while"|"otherwise"|"either"));
        ensure!(!conditional,"conditional intent requires a typed dependency graph");
    }
    let mut remaining=intent.trim();
    for (index,stage) in stages.iter().enumerate(){
        if index!=0{
            remaining=remaining.trim_start_matches([',',';','.',' ']).trim_start();
            for separator in ["and then ","then ","and "]{
                if let Some(tail)=remaining.strip_prefix(separator){remaining=tail.trim_start();break;}
            }
        }
        remaining=remaining.strip_prefix(stage.intent.as_str()).context("workflow stage must match the original instruction")?;
        ensure!(remaining.is_empty()||remaining.starts_with([',',';','.',' ','?','!']),
            "workflow stage must end at an original clause boundary");
    }
    ensure!(remaining.trim_matches(['.','?','!',' ']).is_empty(),"workflow is missing part of the original instruction");
    Ok(())
}

fn explicit_objective_stages(query:&RouteQuery)->Option<Vec<LocalStage>>{
    let parts=split_commands(&query.intent," then ")?;
    if !(2..=4).contains(&parts.len()){return None;}
    let offers=|route|query.offers.iter().any(|offer|offer.route==route);
    let mut stages=Vec::new();
    for part in parts{
        let route=if exact_workspace_question(part).is_some()&&offers(Route::Filesystem){
            Route::Filesystem
        }else if file_fill(part).is_some()&&offers(Route::Browser)&&offers(Route::Filesystem){
            Route::Browser
        }else{return None;};
        stages.push(LocalStage::Intent{route,intent:part.to_owned()});
    }
    Some(stages)
}

fn execute_stage(workspace:&Path,cache:&Path,r:&RoutedRequest,stage:&LocalStage,cancel:&Cancel,cloud:bool,objective:Option<&Coordinator<'_>>)->Result<usize>{
    match stage{
        LocalStage::Intent{route,intent}=>{
            let mut local=r.clone();
            local.intent=intent.clone();
            execute_route(workspace,cache,local,*route,cancel,0,cloud,objective)
        }
        LocalStage::Transfer{source,selector}=>{
            #[cfg(any(target_os="linux",windows))]
            {
                let request=transfer_stage(r,source,selector)?;
                let browser=r.browser.as_ref().context("missing browser scope")?;
                run_transfer(workspace,&browser.python,request,cancel,objective)?;
                if let Some(state)=objective{state.accept_original();}
                Ok(0)
            }
            #[cfg(not(any(target_os="linux",windows)))]
            anyhow::bail!("local transfer unavailable");
        }
        LocalStage::Locate{query}=>{
            #[cfg(windows)]
            {
                let window=r.desktop.as_ref().context("missing desktop scope")?.window.clone();
                let request=LocateRequest{window,query:query.clone(),visual_fallback:true,vision_region:None,auto_region:false,inventory_review:false,vision_invoke:None};
                ensure!(run_locate(request,false,cancel)?,"no unique local observation");
                Ok(0)
            }
            #[cfg(not(windows))]
            anyhow::bail!("visual locate unavailable");
        }
    }
}

#[derive(Clone,Debug,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
struct GraphNode{
    id:String,
    #[serde(default)]
    depends_on:Vec<String>,
    when:Option<GraphCondition>,
    step:GraphStep,
}

#[derive(Clone,Debug,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
struct GraphCondition{probe:String,equals:bool}

#[derive(Clone,Debug,Serialize,Deserialize)]
#[serde(tag="kind",rename_all="snake_case",deny_unknown_fields)]
enum GraphStep{
    Stage{stage:LocalStage},
    Browser{action:crate::browser::Action},
    FileToBrowser{source:String,selector:String},
    WorkspaceRead{path:String},
    BrowserFillFromRead{read:String,selector:String},
    BrowserRead{selector:String},
    WorkspaceCreateFromBrowser{read:String,path:String},
    #[serde(skip)]
    BrowserWorkspaceObjective,
    VisualClick{query:String,witness:String,provider:VisualProvider,#[serde(default)] require_skill:bool,
        #[serde(default,skip_serializing_if="Option::is_none")] row_label:Option<String>},
}

#[derive(Clone,Copy,Debug,Serialize,Deserialize,PartialEq,Eq)]
#[serde(rename_all="snake_case")]
enum VisualProvider{Local,Remote,Hybrid}

fn validate_graph(r:&RoutedRequest,q:&RouteQuery,nodes:&[GraphNode])->Result<(Vec<usize>,bool)>{
    use crate::browser::Action as B;
    use std::collections::BTreeMap;
    ensure!((1..=8).contains(&nodes.len()),"workflow graph node budget");
    let mut ids=BTreeMap::new();
    let mut browser=false;
    for (i,node) in nodes.iter().enumerate(){
        ensure!(!node.id.is_empty()&&node.id.len()<=32&&
            node.id.bytes().all(|b|b.is_ascii_alphanumeric()||b==b'_'||b==b'-')&&
            ids.insert(node.id.as_str(),i).is_none(),"invalid or duplicate graph node ID");
        match &node.step{
            GraphStep::Stage{stage}=>validate_stage(r,q,stage)?,
            GraphStep::Browser{action}=>{
                let b=r.browser.as_ref().context("graph browser scope missing")?;
                ensure!(!matches!(action,B::Finish|B::PublicPost{..}|B::PublicPopup{..}|B::InspectControls{}|
                    B::InspectSelectors{..}|B::InspectRoute{..}),"action unavailable in graph browser session");
                crate::browser::Plan{version:1,steps:vec![action.clone()]}.validate(&b.origin)?;
                browser=true;
            }
            GraphStep::FileToBrowser{source,selector}=>{transfer_stage(r,source,selector)?;browser=true;}
            GraphStep::WorkspaceRead{path}=>{
                ensure!(r.filesystem.is_some()&&path!="."&&!path.contains('/'),"workspace read requires an offered root file");
                validate_path(path)?;
            }
            GraphStep::BrowserFillFromRead{selector,..}=>{
                let b=r.browser.as_ref().context("graph browser scope missing")?;
                crate::browser::Plan{version:1,steps:vec![B::Fill{id:selector.clone(),value:"validation".into()}]}.validate(&b.origin)?;
                browser=true;
            }
            GraphStep::BrowserRead{selector}=>{
                let b=r.browser.as_ref().context("graph browser scope missing")?;
                crate::browser::Plan{version:1,steps:vec![B::Read{id:selector.clone(),expected:String::new()}]}.validate(&b.origin)?;
                browser=true;
            }
            GraphStep::WorkspaceCreateFromBrowser{path,..}=>{
                ensure!(r.filesystem.is_some()&&r.browser.is_some(),"workspace delivery requires offered browser and workspace scopes");
                goal_agent::validate_output_name(path)?;
                ensure!(goal_agent::names_output(&r.intent,path),"output file is not explicitly named in the objective");
                browser=true;
            }
            GraphStep::BrowserWorkspaceObjective=>{
                ensure!(r.filesystem.is_some()&&r.browser.is_some(),"browser transfer requires offered browser and workspace scopes");
            }
            GraphStep::VisualClick{query,witness,provider,row_label,..}=>{
                ensure!(r.desktop.is_some()&&cfg!(all(windows,feature="visual-ocr")),"visual click requires selected Windows scope and visual support");
                crate::visual_model::validate_query(query)?;
                validate_locate_query(witness)?;
                ensure!(query!=witness,"visual outcome witness must differ from target query");
                if *provider==VisualProvider::Hybrid{validate_locate_query(query)?;}
                if let Some(label)=row_label{
                    ensure!(*provider==VisualProvider::Hybrid&&label!=query&&label!=witness,
                        "row label requires a distinct local hybrid anchor");
                    validate_locate_query(label)?;
                }
            }
        }
    }
    for node in nodes{
        let dependencies=node.depends_on.iter().collect::<BTreeSet<_>>();
        ensure!(node.depends_on.len()<=4&&dependencies.len()==node.depends_on.len()&&
            dependencies.iter().all(|dep|dep.as_str()!=node.id&&ids.contains_key(dep.as_str())),"invalid graph dependencies");
        if let GraphStep::BrowserFillFromRead{read,..}=&node.step{
            ensure!(dependencies.contains(read)&&matches!(nodes[ids[read.as_str()]].step,GraphStep::WorkspaceRead{..}),
                "browser fill requires a declared workspace text dependency");
        }
        if let GraphStep::WorkspaceCreateFromBrowser{read,..}=&node.step{
            ensure!(dependencies.contains(read)&&matches!(nodes[ids[read.as_str()]].step,GraphStep::BrowserRead{..}),
                "workspace delivery requires a declared browser text dependency");
        }
        if let Some(condition)=&node.when{
            ensure!(dependencies.contains(&condition.probe),"condition must depend on its probe");
            let probe=&nodes[ids[condition.probe.as_str()]];
            ensure!(probe.when.is_none()&&matches!(probe.step,GraphStep::Browser{action:B::ProbeText{..}}),
                "condition requires an unconditional browser probe");
        }
    }
    let mut order=Vec::with_capacity(nodes.len());
    let mut scheduled=BTreeSet::new();
    while order.len()<nodes.len(){
        let (i,node)=nodes.iter().enumerate().find(|(_,node)|!scheduled.contains(node.id.as_str())&&
            node.depends_on.iter().all(|dep|scheduled.contains(dep.as_str()))).context("workflow graph cycle")?;
        scheduled.insert(node.id.as_str());
        order.push(i);
    }
    Ok((order,browser))
}

fn checkpoint_prefix(nodes:&[GraphNode],order:&[usize],boundary:&str)->Result<usize>{
    let index=order.iter().position(|i|nodes[*i].id==boundary).context("unknown workflow checkpoint boundary")?;
    ensure!(index>0,"checkpoint requires a verified read-only prefix");
    for i in &order[..index]{
        let node=&nodes[*i];
        ensure!(node.when.is_none()&&matches!(node.step,GraphStep::WorkspaceRead{..}|
            GraphStep::Stage{stage:LocalStage::Intent{route:Route::Filesystem,..}}),
            "checkpoint prefix must use unconditional read-only workspace stages");
    }
    Ok(index)
}

struct OrderedWorkflow{
    decomposition_calls:usize,
    completes_intent:bool,
    start:Instant,
}

fn run_graph(workspace:&Path,cache:&Path,r:&RoutedRequest,q:&RouteQuery,nodes:&[GraphNode],cancel:&Cancel,cloud:bool,
    control:Option<crate::workflow_checkpoint::Mode>,digest:&str,objective:Option<&Coordinator<'_>>,
    ordered:Option<OrderedWorkflow>)->Result<()>{
    use crate::workflow_checkpoint::{self,Checkpoint,Mode};
    let (order,browser)=validate_graph(r,q,nodes)?;
    let mut pause=None;
    let mut resume=None;
    if let Some(control)=control{
        let scope=Checkpoint::for_scope(digest,workspace,cache)?;
        match control{
            Mode::PauseBefore{node,path}=>{
                let end=checkpoint_prefix(nodes,&order,&node)?;
                pause=Some((end,node,path,scope));
            }
            Mode::Resume{path}=>{
                let saved=Checkpoint::read(&path,&scope)?;
                let boundary=coordinator::GraphBoundary::from_checkpoint(saved.boundary())?;
                let end=checkpoint_prefix(nodes,&order,boundary.node())?;
                boundary.validate_prefix(end)?;
                resume=Some((end,path));
            }
        }
    }
    ensure!(cloud||!nodes.iter().any(|node|matches!(node.step,GraphStep::VisualClick{provider:VisualProvider::Remote,..})),
        "remote visual graph step requires explicit --cloud");
    if ordered.is_none(){
        ensure!(consent(&format!("Approve this dependency graph? Each effect needs separate approval. Earlier effects may persist. {}",
            crate::approval::display_json(nodes)?),cancel)?,"workflow graph denied");
    }
    if let Some((_,ref path))=resume{
        ensure!(consent(&format!("Consume this checkpoint and revalidate its read-only prefix? {}",crate::approval::display_json(path)?),cancel)?,
            "workflow resume denied");
        workflow_checkpoint::claim(path,cancel)?;
    }
    let prefix_len=pause.as_ref().map(|(end,..)|*end).or_else(||resume.as_ref().map(|(end,_)|*end)).unwrap_or(0);
    let mut read_only=r.clone();
    read_only.learn=false;
    let stop_at=pause.as_ref().map_or(order.len(),|(index,..)|*index);
    let scheduled:Vec<_>=order[..stop_at].iter().map(|&index|{
        let node=&nodes[index];
        ScheduledStage{id:&node.id,dependencies:&node.depends_on,
            condition:node.when.as_ref().map(|when|(when.probe.as_str(),when.equals)),
            exact_effect:ordered.is_none()&&!matches!(node.step,GraphStep::Stage{stage:LocalStage::Intent{..}})}
    }).collect();
    let schedule=Schedule::new(objective,scheduled.len());
    let run=|dispatch:&mut dyn FnMut(&crate::browser::Action)->Result<Value>|{
        schedule.run(&scheduled,cancel,|offset,_,resolve|{
            let node=&nodes[order[offset]];
            let (request,allow_cloud)=if offset<prefix_len{(&read_only,false)}else{(r,cloud)};
            // Preserve the established checkpoint prefix predicate. A fresh
            // negative answer is valid for Workbench, but cannot pass a
            // previously positive prefix precondition.
            let state=if offset<prefix_len{None}else{objective};
            let result=match (&node.step,ordered.as_ref()){
                (GraphStep::Stage{stage:LocalStage::Intent{route,intent}},Some(ordered))
                    if ordered.completes_intent&&ordered.decomposition_calls>0=>{
                    let mut scoped=request.clone();
                    scoped.intent=intent.clone();
                    scoped.filesystem=scoped.filesystem.filter(|_|*route==Route::Filesystem);
                    scoped.browser=scoped.browser.filter(|_|*route==Route::Browser);
                    scoped.desktop=scoped.desktop.filter(|_|*route==Route::Desktop);
                    let before=cancel.planning_attempts();
                    run_scoped_goal(workspace,cache,scoped,allow_cloud,cancel,state)?;
                    (usize::from(cancel.planning_attempts().saturating_sub(before)),None)
                }
                _=>execute_graph_step(workspace,cache,request,&node.step,dispatch,cancel,allow_cloud,state,resolve)?,
            };
            if offset<prefix_len&&matches!(node.step,GraphStep::Stage{..}){
                if let Some(objective)=objective{objective.accept_original();}
            }
            Ok(result)
        },|offset,completed,event|{
            let id=&nodes[order[offset]].id;
            if ordered.is_some(){
                let stage=offset+1;
                match event{
                    StageEvent::Started=>println!("{}",json!({"event":"workflow_stage_start","stage":stage,"completed_stages":completed})),
                    StageEvent::Observed{used,verified,..}=>println!("{}",json!({"event":if verified{"workflow_stage_verified"}else{"workflow_stage_observed"},
                        "stage":stage,"model_calls":used,"verified":verified})),
                    StageEvent::Stopped=>println!("{}",json!({"event":"workflow_stopped","stage":stage,"completed_stages":completed,
                        "verified":false,"task_completed":false,"automatic_replay":false,"cancelled":cancel.check().is_err()})),
                    StageEvent::Skipped=>{}
                }
                return;
            }
            match event{
                StageEvent::Skipped=>println!("{}",json!({"event":"graph_node_skipped","node":id})),
                StageEvent::Started=>println!("{}",json!({"event":"graph_node_started","node":id,"completed_nodes":completed})),
                StageEvent::Observed{used,probe,verified}=>println!("{}",json!({
                    "event":if verified{"graph_node_verified"}else{"graph_node_observed"},
                    "node":id,"probe":probe,"model_calls":used,"verified":verified})),
                StageEvent::Stopped=>println!("{}",json!({"event":"graph_stopped","node":id,"completed_nodes":completed,
                    "task_completed":false,"automatic_replay":false,"cancelled":cancel.check().is_err()})),
            }
        }).context("graph stopped; prior effects may persist")
    };
    if let Some((_,node,path,checkpoint))=pause.take(){
        let (verified,skipped,calls)=run(&mut |_|anyhow::bail!("browser is unavailable before checkpoint"))?;
        ensure!(schedule.verified_stages(verified)==prefix_len&&skipped==0&&calls==0,
            "checkpoint prefix did not revalidate read-only");
        let boundary=if objective.is_some(){coordinator::GraphBoundary::read_only(&node,verified)?}else{node.clone()};
        checkpoint.write(&path,&boundary,cancel)?;
        if let Some(state)=objective{state.checkpointed();}
        println!("{}",json!({"event":"workflow_graph_paused","before":node,"verified_read_nodes":verified,
            "task_completed":false,"effects_pending":false}));
        return Ok(());
    }
    let (verified,skipped,model_calls)=if browser{
        #[cfg(any(target_os="linux",windows))]
        {
            let b=r.browser.as_ref().context("missing graph browser offer")?;
            ensure!(consent(&format!("Open a disposable browser session for this workflow at {}?",b.origin),cancel)?,"browser session denied");
            let mut result=None;
            crate::browser::workflow_session(&b.python,&b.origin,cancel,&mut |dispatch|{result=Some(run(dispatch)?);Ok(())})?;
            result.context("missing graph outcome")?
        }
        #[cfg(not(any(target_os="linux",windows)))]
        anyhow::bail!("graph browser session unavailable");
    }else{
        run(&mut |_|anyhow::bail!("graph browser session unavailable"))?
    };
    let verified=schedule.verified_stages(verified);
    if let Some(ordered)=ordered{
        let complete=skipped==0&&verified==nodes.len();
        if let Some(state)=objective.filter(|_|ordered.completes_intent&&complete){state.accept_original();}
        println!("{}",json!({"event":"workflow_stages_finished","verified_stages":verified,"planned_stages":nodes.len(),
            "stage_execution_verified":complete,"task_completed":false,"goal_verified":false,
            "model_calls":ordered.decomposition_calls+model_calls,"decomposition_model_calls":ordered.decomposition_calls,
            "elapsed_us":ordered.start.elapsed().as_micros()}));
    }else{
        println!("{}",json!({"event":"workflow_graph_finished","verified_nodes":verified,"skipped_nodes":skipped,
            "task_completed":false,"goal_verified":false,"model_calls":model_calls}));
    }
    Ok(())
}

fn execute_graph_step(workspace:&Path,cache:&Path,r:&RoutedRequest,step:&GraphStep,
    dispatch:&mut dyn FnMut(&crate::browser::Action)->Result<Value>,cancel:&Cancel,cloud:bool,
    objective:Option<&Coordinator<'_>>,resolve:&dyn Fn(&str)->Option<StageValue>)->Result<(usize,Option<StageValue>)>{
    use crate::browser::Action as B;
    match step{
        GraphStep::Stage{stage}=>Ok((execute_stage(workspace,cache,r,stage,cancel,cloud,objective)?,None)),
        GraphStep::Browser{action}=>{
            ensure!(consent(&format!("Approve exact browser workflow action? {}",crate::approval::display_json(action)?),cancel)?,"graph browser action denied");
            let mutation=action.can_mutate();
            let reply=Coordinator::verified_mutation(objective.filter(|_|mutation),||dispatch(action))?;
            let probe=if matches!(action,B::ProbeText{..}) {Some(reply["matched"].as_bool().context("missing independently observed probe result")?)}else{None};
            Ok((0,probe.map(StageValue::Predicate)))
        }
        GraphStep::WorkspaceRead{path}=>{
            let (text,identity)=read_graph_source(workspace,path,cancel)?;
            Ok((0,Some(StageValue::WorkspaceText{path:path.clone(),text,identity})))
        }
        GraphStep::BrowserFillFromRead{read,selector}=>{
            let StageValue::WorkspaceText{path,text,identity}=resolve(read).context("missing verified workspace text")? else{
                anyhow::bail!("wrong graph input type");
            };
            fill_graph_text(workspace,r,&path,&text,identity,selector,dispatch,cancel,objective)?;
            Ok((0,None))
        }
        GraphStep::BrowserRead{selector}=>{
            let b=r.browser.as_ref().context("graph browser scope missing")?;
            ensure!(consent(&format!("Read this exact visible browser selector for the workflow? {}",
                crate::approval::display_json(&json!({"url":b.url,"selector":selector}))?),cancel)?,
                "graph browser read denied");
            let text=read_graph_browser(b,selector,dispatch)?;
            Ok((0,Some(StageValue::BrowserText{selector:selector.clone(),text})))
        }
        GraphStep::WorkspaceCreateFromBrowser{read,path}=>{
            let StageValue::BrowserText{selector,text}=resolve(read).context("missing verified browser text")? else{
                anyhow::bail!("wrong graph input type");
            };
            let b=r.browser.as_ref().context("graph browser scope missing")?;
            let standalone;
            let task=if let Some(state)=objective{state.session()}else{
                standalone=goal_agent::ObjectiveSession::start(cancel)?;
                &standalone
            };
            goal_agent::save_verified_output(workspace,task,&r.intent,path,&text,objective,
                ||read_graph_browser(b,&selector,dispatch))?;
            Ok((0,None))
        }
        GraphStep::BrowserWorkspaceObjective=>{
            #[cfg(any(target_os="linux",windows))]
            {
                let before=cancel.planning_attempts();
                goal_agent::run(workspace,r.clone(),cancel,objective)?;
                Ok((usize::from(cancel.planning_attempts().saturating_sub(before)),None))
            }
            #[cfg(not(any(windows,target_os="linux")))]
            anyhow::bail!("local browser objective unavailable on this platform");
        }
        GraphStep::VisualClick{query,witness,provider,require_skill,row_label}=>{
            #[cfg(windows)]
            return run_visual_click(workspace,cache,r,query,witness,*provider,*require_skill,row_label.as_deref(),None,cancel,objective).map(|calls|(calls,None));
            #[cfg(not(windows))]
            anyhow::bail!("visual input unavailable on this platform");
        }
        GraphStep::FileToBrowser{source,selector}=>{
            let (value,identity)=read_graph_source(workspace,source,cancel)?;
            fill_graph_text(workspace,r,source,&value,identity,selector,dispatch,cancel,objective)?;
            Ok((0,None))
        }
    }
}

fn read_graph_browser(
    browser:&BrowserOffer,selector:&str,dispatch:&mut dyn FnMut(&crate::browser::Action)->Result<Value>,
)->Result<String>{
    use crate::browser::Action as B;
    let check_document=|dispatch:&mut dyn FnMut(&B)->Result<Value>|->Result<()>{
        let document=dispatch(&B::Observe)?;
        ensure!(document["url"].as_str()==Some(&browser.url)&&document["title"].as_str()==Some(&browser.expected_title),
            "graph browser read left its selected document");
        Ok(())
    };
    check_document(dispatch)?;
    let q=BrowserQuery{intent:"Read approved browser text literally".into(),origin:browser.origin.clone(),
        controls:serde_json::from_value(dispatch(&B::InspectControls{})?["controls"].clone())?};
    let expected=q.controls.iter().find(|control|control.selector==selector)
        .context("graph browser read selector is not live")?.text.clone();
    let read=B::Read{id:selector.into(),expected:expected.clone()};
    validate_browser_proposal(&q,&BrowserProposal::Actions{steps:vec![read.clone()]})?
        .context("graph browser read refused")?;
    dispatch(&read)?;
    check_document(dispatch)?;
    Ok(expected)
}

fn read_graph_source(workspace:&Path,path:&str,cancel:&Cancel)->Result<(String,[u64;2])>{
    let scope=Workspace::open(workspace)?;
    let policy=Policy{mode:Mode::TrustedWorkspace,desktop:false,cloud:false,cache:false};
    let read=Action::Read{path:path.into()};
    ensure!(consent(&format!("Read exact workspace file for typed browser input? {}",crate::approval::display_json(&read)?),cancel)?,"graph file read denied");
    let first=worker::action(&scope,policy,&read,cancel)?;
    let text=first["text"].as_str().context("missing transfer text")?;
    transfer_value(text)?;
    ensure!(worker::action(&scope,policy,&read,cancel)?["text"].as_str()==Some(text),"graph transfer source changed during observation");
    Ok((text.to_owned(),scope.identity()?))
}

fn fill_graph_text(workspace:&Path,r:&RoutedRequest,path:&str,value:&str,identity:[u64;2],selector:&str,
    dispatch:&mut dyn FnMut(&crate::browser::Action)->Result<Value>,cancel:&Cancel,
    objective:Option<&Coordinator<'_>>)->Result<()>{
    use crate::browser::Action as B;
    let transfer=transfer_stage(r,path,selector)?;
    let scope=Workspace::open(workspace)?;
    ensure!(scope.identity()?==identity,"graph transfer workspace identity changed");
    let policy=Policy{mode:Mode::TrustedWorkspace,desktop:false,cloud:false,cache:false};
    let read=Action::Read{path:transfer.source};
    ensure!(consent("Inspect live controls in the selected browser document?",cancel)?,"graph browser inspection denied");
    let observation=dispatch(&B::InspectControls{})?;
    let q=BrowserQuery{intent:"Transfer approved local text literally".into(),origin:transfer.destination.origin,
        controls:serde_json::from_value(observation["controls"].clone())?};
    let fill=B::Fill{id:transfer.destination.selector,value:value.into()};
    validate_browser_proposal(&q,&BrowserProposal::Actions{steps:vec![fill.clone()]})?.context("missing graph destination")?;
    ensure!(consent(&format!("Approve exact browser fill in the pinned document? {}",crate::approval::display_json(&fill)?),cancel)?,"graph transfer denied");
    ensure!(worker::action(&scope,policy,&read,cancel)?["text"].as_str()==Some(value),"graph transfer source changed");
    Coordinator::verified_mutation(objective,||dispatch(&fill))?;
    Ok(())
}

#[cfg(windows)]
fn run_visual_click(workspace:&Path,cache:&Path,r:&RoutedRequest,query:&str,witness:&str,
    provider:VisualProvider,require_skill:bool,row_label:Option<&str>,bound:Option<(&crate::semantic::Window,u64)>,cancel:&Cancel,
    objective:Option<&Coordinator<'_>>)->Result<usize>{
    use crate::visual_model::{GroundRequest,ImageRequest,PerceptionFrame,PendingVisionClick,VisionAcceptance};
    let selected=&r.desktop.as_ref().context("missing visual scope")?.window;
    let policy=Policy{mode:Mode::TrustedWorkspace,desktop:true,cloud:provider==VisualProvider::Remote,cache:false};
    let mut session=if r.learn||r.use_skills||require_skill{
        ensure!(consent("Open the selected window's trusted visual skill cache?",cancel)?,"visual skill cache denied");
        Some(SkillSession::open_visual(cache,&Workspace::open(workspace)?,selected)?)
    }else{None};
    let handle=session.as_ref().map(SkillSession::visual_handle).transpose()?.flatten();
    ensure!(!require_skill||handle.is_some(),"no verified visual recipe in the selected scope");
    if r.use_skills||require_skill{
        println!("{}",json!({"event":"visual_skill_resolved","handle":handle,"authorization":"proposal_only"}));
    }
    ensure!(consent(&format!("Discover the exact selected visual window? {}",crate::approval::display_json(selected)?),cancel)?,"visual scope denied");
    let mut worker=crate::worker::PersistentDesktop::start(policy,cancel)?;
    let initial=worker.action(&Action::DesktopInspect,policy,cancel)?;
    let inventory:crate::semantic::Snapshot=serde_json::from_value(json!({"windows":initial["windows"],"truncated":initial["truncated"]}))?;
    inventory.validate()?;
    ensure!(initial["observation_complete"]==true,"incomplete window inventory");
    let window=if let Some((expected,_))=bound{
        ensure!(inventory.windows.iter().any(|window|window==expected),"the approved visual window disappeared");
        expected.clone()
    }else{
        crate::skills::exact_window(&inventory,selected)?
    };
    let mut execute=|action:&Action|->Result<Value>{
        ensure!(consent(&format!("Approve exact scoped visual operation? {}",crate::approval::display_json(action)?),cancel)?,"visual operation denied");
        cancel.check()?;
        let click=matches!(action,Action::DesktopVisualClick{..});
        Coordinator::verified_mutation(objective.filter(|_|click),||{
            let result=worker.action(action,policy,cancel)?;
            ensure!(!click||result["verified"]==true,"visual input effect was not verified");
            Ok(result)
        })
    };
    let identity=execute(&Action::DesktopWindowIdentity{window:window.clone()})?;
    let created=identity["root_process_created"].as_u64().filter(|n|*n>0).context("missing visual process identity")?;
    ensure!(identity["verified"]==true&&identity["window"]==json!(window),"visual identity mismatch");
    if let Some((expected,stamp))=bound{ensure!(window==*expected&&created==stamp,"visual fallback scope changed");}
    let request=GroundRequest{capture:ImageRequest{window,process_created:created,region:None},query:query.into()};
    request.validate()?;
    let frame=PerceptionFrame::from_capture(&request.capture,execute(&Action::DesktopVisualModelImage{request:request.capture.clone()})?)?;
    let perception_start=Instant::now();
    let (mut review,calls)=match provider{
        VisualProvider::Hybrid=>(crate::visual_controls::review_spatial_label(&frame,query,row_label,&mut execute)?,0),
        VisualProvider::Local=>{
            let mut local=crate::visual_local::Session::configured()?;
            let raw=local.ground(&request,frame.source,frame.region,&frame.image,None,cancel)?;
            (frame.review(raw,"local")?,1)
        }
        VisualProvider::Remote=>{
            let settings=crate::perception_provider::Settings::configured()?;
            let review=crate::perception_provider::review_remote(&settings,&frame,query,policy,cancel,|details,image|{
                ensure!(crate::approval::consent_image(&format!("Upload this exact approved window image for a proposal? {}",crate::approval::display_json(&details)?),image,cancel)?,
                    "visual upload denied");Ok(())
            })?;
            let calls=review["inference_calls"].as_u64().context("missing perception call count")? as usize;
            (review,calls)
        }
    };
    let perception_us=perception_start.elapsed().as_micros();
    let pending=if provider==VisualProvider::Hybrid{
        PendingVisionClick::from_hybrid(&frame,&mut review,Instant::now())?
    }else{
        PendingVisionClick::from_review(&frame,&mut review,provider==VisualProvider::Local,Instant::now())?
    }.context("no eligible visual review candidate")?;
    let mut acceptance=review["acceptance_candidate"].clone();
    let proposal=json!({"query":query,"proposal":review["proposal"],"candidate":acceptance,"witness":witness});
    println!("{}",json!({"event":"visual_workflow_review","model_calls":calls,"perception_us":perception_us,"review":review}));
    ensure!(consent(&format!("Accept this reviewed target and outcome witness? {}",crate::approval::display_json(&proposal)?),cancel)?,
        "visual proposal declined");
    acceptance.as_object_mut().context("missing acceptance candidate")?.retain(|key,_|matches!(key.as_str(),"review_id"|"frame_sha256_base64"|"target"));
    acceptance["witness"]=json!(witness);
    let approval:VisionAcceptance=serde_json::from_value(acceptance)?;
    let (result,proof)=crate::visual_model::execute_review_click(pending,approval,&mut execute)?;
    cancel.check()?;
    let mut learned=false;
    if r.learn&&consent("Store the verified visual click recipe with parameter slots only?",cancel)?{
        cancel.check()?;
        learned=session.as_mut().context("visual skill cache missing")?.learn_verified_visual(proof)?;
    }
    println!("{}",json!({"event":"visual_workflow_verified","result":result,"model_calls":calls,"learned":learned}));
    Ok(calls)
}

/// Semantic-first locate request. No mutation is supported here. A visual
/// match cannot authorize a click, assert persistence, or teach a skill.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct LocateRequest{
    window:crate::skills::DesktopWindow,query:String,#[serde(default)] visual_fallback:bool,
    #[serde(default)] vision_region:Option<crate::visual_grounding::RegionInput>,
    #[serde(default)] auto_region:bool,
    #[serde(default)] inventory_review:bool,
    #[serde(default)] vision_invoke:Option<LocateInvoke>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct LocateInvoke{#[serde(default)] witness_name:Option<String>,expected:String,value:String,#[serde(default)] custom_surface:bool}
// The user defines the transition. Match only a currently observed readable
// precondition; never guess a witness or ask a model to assert completion.
fn witness_matches(g:&LocateInvoke,t:&crate::semantic::UiaTarget,observed:&Value)->bool{
    matches!(t.role,50004|50020)&&observed.as_str()==Some(g.expected.as_str())&&
        g.witness_name.as_ref().is_none_or(|name|name==&t.name)
}
fn validate_locate_query(query:&str)->Result<()>{
    ensure!(!query.trim().is_empty()&&query.len()<=256&&!query.chars().any(char::is_control)&&(1..=8).contains(&query.split_whitespace().count()),"invalid locate query");
    Ok(())
}
#[cfg(windows)]
fn read_locate_request(path:&Path)->Result<LocateRequest>{
    let mut bytes=Vec::new();
    std::fs::File::open(path)?.take(65537).read_to_end(&mut bytes)?;
    ensure!(bytes.len()<=65536,"locate request budget");
    Ok(serde_json::from_slice(&bytes)?)
}

#[cfg(windows)]
fn locate_cli(a:&[std::ffi::OsString])->Result<()>{
    ensure!(a.len()==2||a.len()==3&&a[2]=="--cloud","usage: opendive adaptive --visual-locate REQUEST [--cloud]");
    let request=read_locate_request(Path::new(&a[1]))?;
    let cancel=Cancel::default();
    crate::engine::install_cli_signal_handler(&cancel)?;
    run_locate(request,a.len()==3,&cancel).map(|_| ())
}

#[cfg(windows)]
fn locate_batch_cli(paths:&[std::ffi::OsString])->Result<()>{
    ensure!((2..=8).contains(&paths.len()),"visual locate batch requires two to eight requests");
    let requests=paths.iter().map(|path|read_locate_request(Path::new(path))).collect::<Result<Vec<_>>>()?;
    for request in &requests {
        ensure!(request.inventory_review&&request.visual_fallback&&!request.auto_region
            &&request.vision_region.is_none()&&request.vision_invoke.is_none(),
            "visual locate batch accepts only local inventory reviews");
        validate_locate_query(&request.query)?;
        request.window.validate()?;
    }
    let cancel=Cancel::default();
    crate::engine::install_cli_signal_handler(&cancel)?;
    // Each request resolves the identity, obtains consent and captures again.
    // The worker retains graphics and recognition resources, never prior evidence.
    let mut worker=None;
    for request in requests {
        run_locate_in_worker(request,false,&cancel,&mut worker)?;
    }
    Ok(())
}

#[cfg(windows)]
fn run_locate(r:LocateRequest,vision:bool,cancel:&Cancel)->Result<bool>{
    run_locate_in_worker(r,vision,cancel,&mut None)
}

#[cfg(windows)]
fn run_locate_in_worker(r:LocateRequest,vision:bool,cancel:&Cancel,
    worker:&mut Option<crate::worker::PersistentDesktop>)->Result<bool>{
    use crate::semantic::{Snapshot,UiaTarget};
    validate_locate_query(&r.query)?;r.window.validate()?;
    ensure!(!(r.auto_region&&r.vision_region.is_some())&&vision==(r.auto_region||r.vision_region.is_some()),"vision requires explicit cloud flag and exactly one region mode");
    ensure!(r.vision_invoke.is_none(),"use the foreground-checked desktop-session visual input broker for mutations");
    ensure!(!r.inventory_review || (r.visual_fallback && !vision),
        "inventory review is an explicit local-only visual fallback");
    if let Some(region)=r.vision_region{region.validate(4096,4096)?;}
    if vision{ensure!(r.visual_fallback&&cfg!(feature="model")&&cfg!(feature="visual-ocr"),"vision features and visual fallback required");}
    let policy=Policy{mode:Mode::TrustedWorkspace,desktop:true,cloud:false,cache:false};
    let start=Instant::now();
    ensure!(consent(&format!("Inspect desktop for selected window? {}",crate::approval::display_json(&r.window)?),cancel)?,"window discovery denied");
    if worker.is_none(){
        *worker=Some(crate::worker::PersistentDesktop::start(policy,cancel)?);
    }
    let worker=worker.as_mut().context("desktop worker unavailable")?;
    let initial=worker.action(&Action::DesktopInspect,policy,cancel)?;
    let snap:Snapshot=serde_json::from_value(json!({"windows":initial["windows"],"truncated":initial["truncated"]}))?;
    snap.validate()?;ensure!(initial["observation_complete"]==true,"incomplete window inventory");
    let candidates=snap.windows.iter().filter(|w|w.pid==r.window.pid&&w.class==r.window.class&&w.name==r.window.name).collect::<Vec<_>>();
    ensure!(candidates.len()==1,"selected window absent or ambiguous");
    let window=candidates[0].clone();
    let observe=Action::DesktopUiaObserve{window:window.clone()};
    ensure!(consent(&format!("Inspect exact selected window controls? {}",crate::approval::display_json(&observe)?),&cancel)?,"semantic observation denied");
    let result=worker.action(&observe,policy,&cancel)?;
    ensure!(result["verified"]==true,"unverified native observation");
    let created=result["process_created"].as_u64().filter(|n|*n>0).context("missing observed process identity")?;
    let controls=result["controls"].as_array().context("missing native controls")?;
    let mut exact=Vec::new();let mut witnesses=Vec::new();
    for c in controls{
        let t:UiaTarget=serde_json::from_value(c["target"].clone())?;
        t.validate()?;
        ensure!(t.root==window&&t.process_created==created,"foreign native observation");
        if r.vision_invoke.as_ref().is_some_and(|g|witness_matches(g,&t,&c["value"])){witnesses.push(t.clone());}
        if t.name==r.query{exact.push(json!({"name":t.name,"automation_id":t.automation_id,"role":t.role}));}
    }
    if !exact.is_empty(){
        ensure!(r.vision_invoke.is_none(),"vision invocation not applicable: semantic target found; use native planning");
        println!("{}",json!({"event":"locate_observation","route":"semantic","status":if exact.len()==1{"unique_proposal_requires_review"}else{"ambiguous"},
            "candidates":exact,"input_dispatched":false,"executable_target":false,"task_completed":false,"model_calls":0,"elapsed_us":start.elapsed().as_micros()}));
        return Ok(exact.len()==1);
    }
    println!("{}",json!({"event":"semantic_miss","scope":"supported observed UIA control subset","input_dispatched":false}));
    ensure!(r.visual_fallback,"visual fallback not enabled");
    ensure!(cfg!(feature="visual-ocr"),"local visual OCR feature unavailable");
    if r.inventory_review {
        let capture=crate::visual_model::ImageRequest{window,process_created:created,region:None};
        let action=Action::DesktopVisualModelImage{request:capture.clone()};
        ensure!(consent(&format!("Capture selected window for local candidate inventory? {}",
            crate::approval::display_json(&action)?),cancel)?,"local inventory observation denied");
        let captured=worker.action(&action,policy,cancel)?;
        cancel.check()?;
        let capture_us=captured["capture_us"].clone();
        let encode_us=captured["encode_us"].clone();
        let capture_profile=captured["capture_profile"].clone();
        let frame=crate::visual_model::PerceptionFrame::from_capture(&capture,captured)?;
        let inventory=crate::visual_inventory::review_query(&frame.image,Some(&r.query))?;
        let mut review=frame.review(inventory,"expanded_inventory")?;
        review["event"]=json!("locate_observation");
        review["route"]=json!("visual_inventory");
        review["capture_us"]=capture_us;
        review["encode_us"]=encode_us;
        review["capture_profile"]=capture_profile;
        review["model_calls"]=json!(0);
        review["task_completed"]=json!(false);
        review["elapsed_us"]=json!(start.elapsed().as_micros());
        println!("{review}");
        return Ok(false);
    }
    let request=crate::visual_grounding::VisualGroundRequest{native_target:None,window:window.clone(),process_created:created,query:r.query.clone(),region:None};
    let action=Action::DesktopVisualGround{request};
    ensure!(consent(&format!("Capture selected window locally for OCR proposal only? {}",crate::approval::display_json(&action)?),&cancel)?,"visual observation denied");
    cancel.check()?;
    let observed=worker.action(&action,policy,&cancel)?;
    cancel.check()?;
    ensure!(observed["verified"]==true&&observed["authorization"]=="proposal_only"&&observed["input_dispatched"]==false&&observed["executable_target"]==false&&observed["transcript_returned"]==false,"invalid visual observation contract");
    if vision&&observed["status"]=="not_found_in_observed_text"{
        let source:crate::visual_model::FrameSource=serde_json::from_value(observed["source"].clone())?;
        let region=if r.auto_region{ensure!(observed["whole_frame_examined"]==true,"automatic region requires whole-frame observation");source.full_region()?}else{r.vision_region.context("missing explicit region")?};
        if r.vision_invoke.is_some(){ensure!(witnesses.len()==1,"independent native witness absent or ambiguous");}
        // Region mode is explicitly selected; automatic means full selected
        // window, never desktop. No automatic redaction or transmission.
        let capture=crate::visual_model::ImageRequest{window,process_created:created,region:Some(region)};
        if let Some(goal)=&r.vision_invoke{println!("{}",json!({"event":"vision_witness_selected","mode":if goal.witness_name.is_some(){"explicit"}else{"unique_precondition"},"target":witnesses[0],"input_dispatched":false}));}
        ensure!(consent(&format!("Capture {} locally for visual model proposal? {}",if r.auto_region{"entire selected window"}else{"selected crop"},crate::approval::display_json(&capture)?),&cancel)?,"vision capture denied");
        cancel.check()?;
        let local=worker.action(&Action::DesktopVisualModelImage{request:capture.clone()},policy,&cancel)?;
        ensure!(local["verified"]==true&&local["authorization"]=="local_observation_only"&&local["input_dispatched"]==false&&local["raw_frame_files_retained"]==0,"invalid local capture contract");
        let actual:crate::visual_grounding::RegionInput=serde_json::from_value(local["observed_region"].clone())?;
        ensure!(actual==region,"vision crop changed");
        if r.auto_region{let actual_source:crate::visual_model::FrameSource=serde_json::from_value(local["source"].clone())?;ensure!(actual_source==source,"automatic region source changed");}
        let capture_us=local["capture_us"].clone();
        let frame=crate::visual_model::PerceptionFrame::from_capture(&capture,local)?;
        let settings=crate::perception_provider::Settings::configured()?;
        let calls=std::cell::Cell::new(0);
        let mut result=crate::perception_provider::review_remote(&settings,&frame,&r.query,
            Policy{cloud:true,..policy},&cancel,|approval,image|{
                ensure!(crate::approval::consent_image(&format!("Approve this visual upload for review only? {}",crate::approval::display_json(&approval)?),image,&cancel)?,
                    "vision transmission denied");
                calls.set(calls.get()+1);
                println!("{}",json!({"event":"model_call_attempt","phase":"vision_grounding"}));
                Ok(())
            })?;
        result["event"]=json!("locate_observation");
        result["route"]=json!("visual_model");
        result["candidate"]=result["candidate_frame_box"].clone();
        result["observed_region"]=json!(actual);
        result["coordinate_space"]=json!("frame_pixels");
        result["capture_us"]=capture_us;
        result["task_completed"]=json!(false);
        result["model_calls"]=json!(calls.get());
        result["elapsed_us"]=json!(start.elapsed().as_micros());
        println!("{result}");
        return Ok(false);
    }
    ensure!(r.vision_invoke.is_none(),"vision invocation not applicable: OCR candidate exists; use native visual planning");
    println!("{}",json!({"event":"locate_observation","route":"visual_ocr","observation":observed,
        "input_dispatched":false,"executable_target":false,"task_completed":false,"model_calls":0,"elapsed_us":start.elapsed().as_micros()}));
    Ok(observed["status"]=="unique_proposal_requires_review")
}


 // Explicit data-flow primitive: values are never interpreted as instructions.
 // No cloud, cache, arbitrary destination, submit, or automatic replay.
 #[derive(Deserialize)]
 #[serde(deny_unknown_fields)]
 struct TransferRequest{source:String,destination:TransferBrowser}
 #[derive(Deserialize)]
 #[serde(deny_unknown_fields)]
 struct TransferBrowser{origin:String,url:String,expected_title:String,selector:String}
 impl TransferRequest{
    fn validate(&self)->Result<()>{
        crate::workspace::validate_path(&self.source)?;
        ensure!(self.source!=".","transfer source must be a file");
        let d=&self.destination;crate::browser::validate_origin(&d.origin)?;
        ensure!(crate::browser::id(&d.selector),"invalid destination selector");
        crate::browser::Plan{version:1,steps:vec![crate::browser::Action::Navigate{url:d.url.clone(),expected_title:d.expected_title.clone()}]}.validate(&d.origin)?;
        Ok(())
    }
 }
 fn transfer_value(value:&str)->Result<()>{
    ensure!(!value.is_empty()&&value.len()<=1024&&!value.chars().any(char::is_control),"transfer requires bounded single-line UTF-8 text");Ok(())
 }
 #[cfg(any(target_os="linux",windows))]
 fn transfer_cli(a:&[std::ffi::OsString])->Result<()>{
    ensure!(a.len()==4,"usage: opendive adaptive --transfer-local WORKSPACE REQUEST PYTHON");
    let workspace=Path::new(&a[1]);let python=Path::new(&a[3]);
    ensure!(python.is_absolute()&&python.is_file(),"explicit trusted interpreter required");
    let mut bytes=Vec::new();std::fs::File::open(Path::new(&a[2]))?.take(65537).read_to_end(&mut bytes)?;
    ensure!(bytes.len()<=65536,"transfer request budget");
    let r:TransferRequest=serde_json::from_slice(&bytes)?;r.validate()?;
    let cancel=Cancel::default();crate::engine::install_cli_signal_handler(&cancel)?;
    run_transfer(workspace,python,r,&cancel,None)
 }
 #[cfg(any(target_os="linux",windows))]
 fn run_transfer(workspace:&Path,python:&Path,r:TransferRequest,cancel:&Cancel,
    objective:Option<&Coordinator<'_>>)->Result<()>{
    let start=Instant::now();let w=Workspace::open(workspace)?;
    let policy=Policy{mode:Mode::TrustedWorkspace,desktop:false,cloud:false,cache:false};
    let read=Action::Read{path:r.source.clone()};
    policy.preflight(&Plan{version:1,steps:vec![read.clone()]})?;
    ensure!(consent(&format!("Read exact source file twice for a local transfer? {}",json!({"workspace":workspace,"source":r.source})),&cancel)?,"source consent denied");
    cancel.check()?;
    let first=worker::action(&w,policy,&read,&cancel)?;
    let value=first["text"].as_str().context("missing source text")?.to_owned();transfer_value(&value)?;
    let second=worker::action(&w,policy,&read,&cancel)?;
    ensure!(second["text"].as_str()==Some(value.as_str()),"source changed before verification");
    cancel.check()?;
    let digest=hash(&json!(value))?;
    println!("{}",json!({"event":"transfer_source_verified","source":r.source,"value_sha256":digest,"bytes":value.len()}));
    let d=r.destination;
    let nav=crate::browser::Action::Navigate{url:d.url.clone(),expected_title:d.expected_title.clone()};
    let fill=crate::browser::Action::Fill{id:d.selector.clone(),value:value.clone()};
    let performed=crate::browser::run_observed_guarded(python,&d.origin,nav,|controls|{
        let q=BrowserQuery{intent:"Transfer approved local text as literal data".into(),origin:d.origin.clone(),controls:serde_json::from_value(controls)?};
        let steps=validate_browser_proposal(&q,&BrowserProposal::Actions{steps:vec![fill.clone()]})?.context("destination unavailable")?;
        // Browser executor separately approves the exact fill and verifies its
        // readback within the same selected context. No model sees the bytes.
        ensure!(consent(&format!("Transfer the verified source value to this exact local destination? {}",json!({"origin":d.origin,"url":d.url,"selector":d.selector,"value_sha256":digest,"bytes":value.len()})),&cancel)?,"transfer consent denied");
        cancel.check()?;
        Ok(steps)
    },|action|{
        ensure!(action==&fill,"unexpected transfer action");
        let fresh=worker::action(&w,policy,&read,cancel)?;
        ensure!(fresh["text"].as_str()==Some(value.as_str()),"source changed before transfer; no write");
        if let Some(state)=objective{state.dispatch_mutation()?;}
        Ok(())
    },cancel)?;
    cancel.check()?;
    ensure!(performed.steps.last()==Some(&fill),"verified destination action mismatch");
    if let Some(state)=objective{state.verify_mutation();}
    println!("{}",json!({"event":"transfer_verified","source":r.source,"destination":d.selector,"value_sha256":digest,"source_reads":3,"model_calls":0,"field_readback_verified":true,"browser_context_disposable":true,"persisted":false,"task_completed":false,"automatic_replay":false,"elapsed_us":start.elapsed().as_micros()}));
    Ok(())
 }
 #[test]
 fn transfer_bounds(){
    assert!(transfer_value("literal data").is_ok());
    assert!(transfer_value("").is_err());assert!(transfer_value("a\nb").is_err());assert!(transfer_value(&"x".repeat(1025)).is_err());
    let mut r:TransferRequest=serde_json::from_value(json!({"source":"note.txt","destination":{"origin":"http://127.0.0.1:1234","url":"http://127.0.0.1:1234/form","expected_title":"Form","selector":"name:field"}})).unwrap();
    assert!(r.validate().is_ok());r.source="../secret".into();assert!(r.validate().is_err());
 }

#[cfg(windows)]
fn operator_live_frame(cancel: &Cancel) -> Result<()> {
    use crate::visual_model::{ImageRequest, PerceptionFrame};
    use std::io::BufRead;

    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Request {
        window: crate::skills::DesktopWindow,
        previous_digest: Option<String>,
        wait_for_change: bool,
        model: String,
        pinned: Option<crate::visual_model::ImageRequest>,
    }

    ensure!(cfg!(feature = "visual-ocr")
        && matches!(std::env::var("OPENDIVE_OPERATOR_PROTOCOL").as_deref(),Ok("1"|"2"))
        && std::env::var_os("OPENDIVE_BLOCK_VISUAL_UPLOAD").is_none(),
        "explicit operator visual sharing is required");
    let mut raw = Vec::new();
    std::io::stdin().lock().take(8193).read_until(b'\n', &mut raw)?;
    ensure!(raw.len() <= 8192 && raw.last() == Some(&b'\n'), "invalid live frame request");
    let request: Request = serde_json::from_slice(&raw)?;
    request.window.validate()?;
    ensure!(matches!(request.model.as_str(), "gemini-4-live" | "gemini-3.8-live" |
        "gemini-live-1" | "gemini-3.1-flash-live-preview"), "unsupported Live screen model");
    ensure!(request.previous_digest.as_ref().is_none_or(|digest|
        digest.len() == 64 && digest.bytes().all(|b| b.is_ascii_hexdigit())), "invalid previous digest");

    ensure!(consent(&format!("Discover the exact selected visual window? {}",
        crate::approval::display_json(&request.window)?), cancel)?, "visual scope denied");
    let policy = Policy { mode: Mode::TrustedWorkspace, desktop: true, cloud: false, cache: false };
    let mut worker = crate::worker::PersistentDesktop::start(policy, cancel)?;
    let inventory = worker.action(&Action::DesktopInspect, policy, cancel)?;
    let snapshot: crate::semantic::Snapshot = serde_json::from_value(json!({
        "windows":inventory["windows"], "truncated":inventory["truncated"]
    }))?;
    snapshot.validate()?;
    ensure!(inventory["observation_complete"]==true, "incomplete window inventory");
    let mut matches = snapshot.windows.into_iter().filter(|window|
        window.pid == request.window.pid && window.class == request.window.class && window.name == request.window.name);
    let window = matches.next().context("selected window is absent")?;
    ensure!(matches.next().is_none(), "selected window is ambiguous");
    let identity_op = Action::DesktopWindowIdentity { window: window.clone() };
    let identity = worker.action(&identity_op, policy, cancel)?;
    ensure!(identity["verified"] == true && identity["window"] == json!(window), "visual identity mismatch");
    let process_created = identity["root_process_created"].as_u64().filter(|n| *n > 0)
        .context("missing visual process identity")?;
    let capture = ImageRequest { window: window.clone(), process_created, region: None };
    if let Some(pinned)=&request.pinned {
        ensure!(std::env::var("OPENDIVE_OPERATOR_PROTOCOL").as_deref()==Ok("2")&&pinned==&capture,
            "live sharing window identity changed");
    }
    let consent_visual = |action: &Action| -> Result<()> {
        ensure!(consent(&format!("Approve exact scoped visual operation? {}",
            crate::approval::display_json(action)?), cancel)?, "visual operation denied");
        cancel.check()
    };
    if request.wait_for_change {
        let watch = Action::DesktopVisualWatch { request: crate::visual_delta::VisualWatchRequest {
            window, process_created, duration_ms: 3000, state_events: true,
        }};
        consent_visual(&watch)?;
        let delta = worker.action(&watch, policy, cancel)?;
        ensure!(delta["verified"] == true && delta["input_dispatched"] == false, "unverified visual watch");
        let transitions = delta["changed_transitions"].as_u64().context("missing visual transition count")?;
        let hint = delta["state_refresh_required"].as_bool().context("missing window state hint")?;
        if transitions == 0 && !hint {
            println!("{}", json!({"event":"live_frame_skipped","reason":"no_change_observed"}));
            return Ok(());
        }
    }
    let action = Action::DesktopVisualModelImage { request: capture.clone() };
    consent_visual(&action)?;
    let frame = PerceptionFrame::from_capture(&capture, worker.action(&action, policy, cancel)?)?;
    let captured_at = Instant::now();
    if request.previous_digest.as_deref() == Some(frame.digest.as_str()) {
        println!("{}", json!({"event":"live_frame_skipped","reason":"same_image"}));
        return Ok(());
    }
    let description = json!({"destination":"Google Gemini Live","model":request.model,"window":frame.window,"crop":frame.region,"process_created":frame.process_created,
        "image_sha256_base64":frame.digest,"transfer":"once","authority":"review_only"});
    ensure!(crate::approval::consent_image(&format!("Share this exact captured window image with the active Gemini Live session? {}",
        crate::approval::display_json(&description)?), &frame.image, cancel)?, "live image sharing denied");
    cancel.check()?;
    ensure!(captured_at.elapsed() < std::time::Duration::from_secs(20), "approved Live image expired");
    let current = worker.action(&identity_op, policy, cancel)?;
    ensure!(current["verified"] == true && current["window"] == json!(frame.window)
        && current["root_process_created"].as_u64() == Some(process_created), "live window identity changed");
    cancel.check()?;
    println!("{}", json!({"event":"live_frame_ready","image":frame.image,"digest":frame.digest,"source":frame.source,
        "capture":capture,"model":request.model,"crop":frame.region,
        "remaining_ms":20000u128.saturating_sub(captured_at.elapsed().as_millis()),
        "authority":"review_only","input_dispatched":false,"raw_frame_files_retained":0}));
    Ok(())
}

pub fn cli()->Result<()>{
    let a:Vec<_>=std::env::args_os().skip(2).collect();
    if (a.len() == 1 || a.len() == 2 && a[1] == "--stream")
        && (a[0] == "--local-visual-candidates" || a[0] == "--review-visual-candidates")
    {
        use std::io::{BufRead, Write};
        let mut input=std::io::stdin().lock();
        let mut output=std::io::stdout().lock();
        loop {
            let mut raw=Vec::new();
            let read=input.by_ref().take(438_001).read_until(b'\n',&mut raw)?;
            if read==0 && a.len()==2 {break;}
            ensure!(raw.len()<=438_000 && raw.last()==Some(&b'\n'),"invalid candidate image request");
            let image:crate::visual_model::Image=serde_json::from_slice(&raw)?;
            let inventory=if a[0]=="--review-visual-candidates" {
                crate::visual_inventory::review(&image)?
            } else {
                crate::visual_controls::candidate_inventory(&image)?
            };
            writeln!(output,"{inventory}")?;
            output.flush()?;
            if a.len()==1 {break;}
        }
        return Ok(());
    }
    if a.len() == 1 && a[0] == "--operator-live-frame" {
        let cancel = Cancel::default();
        crate::engine::install_cli_signal_handler(&cancel)?;
        #[cfg(windows)]
        return operator_live_frame(&cancel);
        #[cfg(not(windows))]
        anyhow::bail!("Live window sharing requires Windows");
    }
    if a.len()==1&&a[0]=="--operator-windows"{
        #[cfg(windows)]
        {
            let cancel=Cancel::default();
            crate::engine::install_cli_signal_handler(&cancel)?;
            ensure!(consent("List open Windows application titles and classes locally?",&cancel)?,"window discovery denied");
            let policy=Policy{mode:Mode::TrustedWorkspace,desktop:true,cloud:false,cache:false};
            let mut worker=crate::worker::PersistentDesktop::start(policy,&cancel)?;
            let observation=worker.action(&Action::DesktopInspect,policy,&cancel)?;
            ensure!(observation["observation_complete"]==true,"incomplete window inventory");
            let snapshot:crate::semantic::Snapshot=serde_json::from_value(
                json!({"windows":observation["windows"],"truncated":observation["truncated"]}))?;
            snapshot.validate()?;
            ensure!(!snapshot.truncated,"incomplete window inventory");
            cancel.check()?;
            println!("{}",json!({"event":"operator_windows","windows":snapshot.windows,"input_dispatched":false}));
            return Ok(());
        }
        #[cfg(not(windows))]
        anyhow::bail!("window discovery requires Windows");
    }
    if a.first().is_some_and(|x|matches!(x.to_str(),Some("--operator-route"|"--operator-goal"|"--operator-objective"))){
        ensure!(a.len()==3||a.len()==4&&a[3]=="--cloud","usage: adaptive --operator-objective WORKSPACE CACHE [--cloud]");
        let cancel=if a[0]=="--operator-objective"{coordinator::objective_cancel()?}else{Cancel::default()};
        crate::engine::install_cli_signal_handler(&cancel)?;
        let raw=crate::approval::read_frame(16384,&cancel).context("invalid operator task frame")?;
        let workspace=Path::new(&a[1]);
        let cache=Path::new(&a[2]);
        let cloud=a.len()==4;
        let mut request:Value=serde_json::from_slice(&raw)?;
        if a[0]=="--operator-objective"{
            let object=request.as_object_mut().context("objective request must be an object")?;
            let mode=object.remove("mode").context("objective mode is required")?;
            let confirmation=match object.remove("confirmation").as_ref().map(Value::as_str){
                None|Some(Some("strict"))=>Confirmation::Strict,
                Some(Some("workspace_plan"))=>{
                    ensure!(mode.as_str()==Some("task"),"workspace plan review requires a workspace task");
                    Confirmation::WorkspacePlan
                }
                Some(Some("browser_plan"))=>{
                    ensure!(mode.as_str()==Some("goal")&&object.contains_key("browser")
                        &&["filesystem","desktop","desktop_source","public_research","launch_app","discover_app"]
                            .iter().all(|scope|!object.contains_key(*scope)),
                        "browser plan review requires one selected browser document");
                    Confirmation::BrowserPlan
                }
                Some(Some("native_plan"))=>{
                    ensure!(mode.as_str()==Some("goal")&&object.contains_key("desktop")
                        &&["filesystem","browser","desktop_source","public_research","launch_app","discover_app"]
                            .iter().all(|scope|!object.contains_key(*scope)),
                        "native plan review requires one selected Windows application");
                    Confirmation::NativePlan
                }
                _=>anyhow::bail!("invalid objective confirmation policy"),
            };
            ensure!(confirmation==Confirmation::Strict||std::env::var("OPENDIVE_OPERATOR_PROTOCOL").as_deref()==Ok("2"),
                "scoped plan review requires the session-bound Workbench protocol");
            let intent=object.get("intent").and_then(Value::as_str).context("objective intent missing")?.to_owned();
            let scopes=["filesystem","browser","desktop","desktop_source","public_research","launch_app","discover_app"]
                .into_iter().filter(|key|object.contains_key(*key)).collect::<Vec<_>>();
            let scopes=if mode.as_str()==Some("discover")&&cfg!(windows){vec!["workspace","installed_application_discovery"]}
                else if scopes.is_empty(){vec!["workspace"]}else{scopes};
            let objective=Coordinator::new(intent,scopes,&cancel)?.with_confirmation(confirmation);
            let result=mode.as_str().context("invalid Workbench mode").and_then(|mode|
                run_operator_objective(mode,workspace,cache,request,cloud,&cancel,Some(&objective)));
            return objective.finish(result);
        }
        let mode=if a[0]=="--operator-goal"{"goal"}else{"route"};
        return run_operator_objective(mode,workspace,cache,request,cloud,&cancel,None);
    }
    if a.first().is_some_and(|x|x=="--visual-locate"){
        #[cfg(windows)]
        return locate_cli(&a);
        #[cfg(not(windows))]
        anyhow::bail!("visual locate currently Windows-only");
    }
    if a.first().is_some_and(|x|x=="--visual-locate-batch"){
        #[cfg(windows)]
        return locate_batch_cli(&a[1..]);
        #[cfg(not(windows))]
        anyhow::bail!("visual locate batch currently Windows-only");
    }
    if a.first().is_some_and(|x|x=="--transfer-local"){
        #[cfg(any(target_os="linux",windows))]
        return transfer_cli(&a);
        #[cfg(not(any(target_os="linux",windows)))]
        anyhow::bail!("local transfer unavailable");
    }
    if a.first().is_some_and(|x|x=="--workflow"||x=="--operator-workflow"){
        return workflow_cli(&a,a[0]=="--operator-workflow");
    }
    if a.first().is_some_and(|x|x=="--route"){return routed_cli(&a);}
    if a.first().is_some_and(|x|x=="--trusted-observed-desktop"){
        #[cfg(windows)]
        return desktop_natural_cli(&a);
        #[cfg(not(windows))]
        anyhow::bail!("observed desktop unavailable");
    }
    if a.first().is_some_and(|x|x=="--trusted-desktop"){
        #[cfg(windows)]
        return desktop_cli(&a);
        #[cfg(not(windows))]
        anyhow::bail!("adaptive desktop mutation currently Windows-only");
    }
    if a.first().is_some_and(|x|x=="--trusted-observed-browser"){
        #[cfg(any(target_os="linux",windows))]
        return browser_natural_cli(&a);
        #[cfg(not(any(target_os="linux",windows)))]
        anyhow::bail!("observed browser unavailable");
    }
    if a.first().is_some_and(|x|x=="--trusted-local-browser"){
        #[cfg(any(target_os="linux",windows))]
        return browser_cli(&a);
        #[cfg(not(any(target_os="linux",windows)))]
        anyhow::bail!("adaptive browser unavailable");
    }
    ensure!((a.len()==4||a.len()==5&&a[4]=="--cloud")&&a[0]=="--trusted-workspace",
        "usage: opendive adaptive --trusted-workspace WORKSPACE CACHE REQUEST [--cloud]");
    let cloud=a.len()==5;
    let request=read_request(Path::new(&a[3]))?;
    let cancel=if cloud{coordinator::objective_cancel()?}else{Cancel::default()};
    crate::engine::install_cli_signal_handler(&cancel)?;
    run_workspace(Path::new(&a[1]),Path::new(&a[2]),request,cloud,&cancel,0,None).map(|_| ())
}
fn run_operator_objective(mode:&str,workspace:&Path,cache:&Path,raw:Value,cloud:bool,cancel:&Cancel,
    objective:Option<&Coordinator<'_>>)->Result<()>{
    match mode{
        "discover"=>{
            ensure!(cloud&&cfg!(feature="model"),"automatic discovery requires explicit --cloud");
            #[derive(Deserialize)]
            #[serde(deny_unknown_fields)]
            struct Input{intent:String,#[serde(default)] learn:bool,#[serde(default)] checkpoint:Option<coordinator::DiscoveryCheckpoint>}
            let input:Input=serde_json::from_value(raw)?;
            let state=objective.context("automatic discovery requires the Workbench coordinator")?;
            ensure!(state.intent()==input.intent,"objective intent changed");
            coordinator::discover(workspace,cache,input.learn,input.checkpoint,state)
        }
        "goal"=>{
            ensure!(cloud&&cfg!(feature="model"),"objective planning requires explicit --cloud");
            #[cfg(any(windows,target_os="linux"))]
            if raw.get("public_research").is_some(){
                return goal_agent::research(workspace,cache,&serde_json::to_vec(&raw)?,cancel,objective);
            }
            #[cfg(windows)]
            if raw.get("launch_app").is_some()||raw.get("discover_app").is_some(){
                return native_objective::launch(workspace,cache,&serde_json::to_vec(&raw)?,cancel,objective);
            }
            run_scoped_goal(workspace,cache,serde_json::from_value(raw)?,cloud,cancel,objective)
        }
        "route"=>{
            let request:RoutedRequest=serde_json::from_value(raw)?;
            ensure!(request.stages.is_none()&&request.graph.is_none()&&request.desktop_source.is_none()
                &&request.filesystem.as_ref().is_none_or(|f|!f.model_recovery),"operator route requires one bounded intent");
            let query=request.query()?;
            if objective.is_some()&&query.offers.len()>1&&explicit_objective_stages(&query).is_some(){
                return run_workflow_request(workspace,cache,request,cloud,cancel,None,"",objective);
            }
            let route=query.local_route()?.context("operator route requires one selected scope")?;
            ensure!(!cloud||cfg!(feature="model"),"model feature disabled");
            execute_route(workspace,cache,request,route,cancel,0,cloud,objective).map(|_|())
        }
        "task"=>{
            let request:Request=serde_json::from_value(raw)?;
            ensure!(matches!(request,Request::Natural{initial_plan:None,model_recovery:false,..}),
                "operator task requires a natural intent");
            run_workspace(workspace,cache,request,cloud,cancel,0,objective).map(|_|())
        }
        _=>anyhow::bail!("unsupported Workbench objective mode"),
    }
}

fn run_scoped_goal(workspace:&Path,cache:&Path,request:RoutedRequest,cloud:bool,cancel:&Cancel,
    objective:Option<&Coordinator<'_>>)->Result<()>{
    ensure!(cloud&&cfg!(feature="model"),"objective planning requires explicit --cloud");
    ensure!(request.stages.is_none()&&request.graph.is_none(),
        "use the workflow entry point for an explicit graph");
    let scope=request.query()?;
    if request.filesystem.is_some(){
        if scope.offers.len()==1{
            return execute_route(workspace,cache,request,Route::Filesystem,cancel,0,cloud,objective).map(|_|());
        }
        ensure!(objective.is_some(),"choose an approved Windows or local browser scope for objective planning");
        return run_workflow_request(workspace,cache,request,cloud,cancel,None,"",objective);
    }
    ensure!(request.desktop.is_some()||request.browser.is_some(),"objective has no authorized execution scope");
    if request.desktop.is_none()&&request.browser.is_some()&&exact_control_request(&request.intent){
        return execute_route(workspace,cache,request,Route::Browser,cancel,0,cloud,objective).map(|_|());
    }
    #[cfg(windows)]
    if objective.is_some()&&request.desktop.is_some()&&request.browser.is_none()&&request.desktop_source.is_none()
        &&literal_commands(&request.intent).is_some_and(|parts|parts.iter().all(|part|
            literal_parts(part).is_some_and(|(verb,..)|matches!(verb,"fill"|"check"|"uncheck")))
            ||parts.len()==1&&literal_parts(parts[0]).is_some_and(|(verb,..)|verb=="select")){
        return execute_route(workspace,cache,request,Route::Desktop,cancel,0,cloud,objective).map(|_|());
    }
    #[cfg(windows)]
    if request.desktop.is_some(){
        return native_objective::run(workspace,cache,&request,cancel,objective);
    }
    #[cfg(any(windows,target_os="linux"))]
    return goal_agent::run(workspace,request,cancel,objective);
    #[cfg(not(any(windows,target_os="linux")))]
    anyhow::bail!("local browser objective unavailable on this platform");
}

fn exact_workspace_question(intent:&str)->Option<Plan>{
    let text=intent.trim().trim_end_matches(['?','.','!']);
    let tail=text.strip_prefix("Check if ").or_else(||text.strip_prefix("check if "))
        .and_then(|raw|raw.strip_suffix(" exists")).or_else(||
            text.strip_prefix("Does ").or_else(||text.strip_prefix("does ")).and_then(|raw|raw.strip_suffix(" exist")))?;
    let path=if let Some((quoted,rest))=quoted_literal(tail){
        if !rest.is_empty(){return None;}
        quoted
    }else{
        if tail.chars().any(char::is_whitespace){return None;}
        tail.to_owned()
    };
    if path=="."||path.contains(['/','\\'])||validate_path(&path).is_err(){return None;}
    Some(Plan{version:1,steps:vec![Action::Exists{path}]})
}

pub(crate) mod workspace_targets;

pub(crate) fn validate_workspace_plan(query:&crate::skills::SkillQuery,plan:&Plan)->Result<()>{
    use coordinator::AcceptanceKind;
    plan.validate()?;
    ensure!(plan.steps.len()==query.workspace_requirements.len(),"workspace plan does not cover every reviewed requirement");
    let mut destinations=BTreeSet::new();
    for (action,requirement) in plan.steps.iter().zip(&query.workspace_requirements){
        let path=action.path().context("workspace plan cannot dispatch a desktop action")?;
        let source=&requirement.excerpt;
        ensure!(!path.contains('/')&&path.len()<=256,"workspace plan requires an exact root target");
        let listed=query.root_names.iter().any(|name|name==path);
        let unique_reference=matches!(action,Action::Read{..}|Action::Exists{..}|Action::List{..});
        ensure!(path=="."&&matches!(action,Action::List{..})||
            workspace_targets::binds(source,path,&query.root_names,unique_reference),
            "workspace target is absent or ambiguous in its original requirement");
        match action{
            Action::List{..}=>ensure!((listed||path==".")&&requirement.kind==AcceptanceKind::Answer,
                "directory listing does not match the reviewed requirement"),
            Action::Exists{..}=>ensure!(path!="."&&requirement.kind==AcceptanceKind::Answer,
                "existence check does not match the reviewed requirement"),
            Action::Read{..}=>ensure!(listed&&matches!(requirement.kind,AcceptanceKind::Answer|AcceptanceKind::Quotation),
                "file read does not match the reviewed requirement"),
            Action::Create{text,..}=>{
                ensure!(!listed&&path!="."&&destinations.insert(path),"create destination must be a new exact root name");
                ensure!(match requirement.kind{
                    AcceptanceKind::WorkspaceDelivery=>requirement.destination.as_deref()==Some(path),
                    AcceptanceKind::Other=>true,
                    _=>false,
                },"file creation does not match the reviewed requirement");
                ensure!(text.is_empty()||source.contains(text),"file contents are absent from the original requirement");
            }
            Action::Mkdir{..}=>ensure!(!listed&&path!="."&&destinations.insert(path)&&requirement.kind==AcceptanceKind::Other,
                "directory creation does not match the reviewed requirement"),
            _=>anyhow::bail!("unsupported workspace action"),
        }
    }
    Ok(())
}

fn workspace_planning<T>(cancel:&Cancel,phase:&str,calls:&mut usize,
    mut request:impl FnMut(bool)->Result<T>,before_retry:impl FnOnce()->Result<()>,
)->Result<T>{
    let mut attempt=|repair|{
        cancel.check()?;
        *calls+=1;
        println!("{}",json!({"event":"model_call_attempt","phase":phase,"repair":repair}));
        request(repair)
    };
    match attempt(false){
        Err(error) if cancel.planning_retry_available()=>{
            let Some(delay)=goal_agent::planning_retry_delay(&error) else{return Err(error);};
            let repair=crate::planner::repairable_reply(&error);
            let destination=crate::planner::planning_destination()?;
            ensure!(consent(&format!("Request one corrected workspace proposal from {destination} using the same approved metadata?"),cancel)?,
                "workspace planning retry denied");
            goal_agent::wait_for_planning_retry(cancel,delay)?;
            ensure!(crate::planner::planning_destination()?==destination,"workspace planning destination changed");
            before_retry()?;
            attempt(repair)
        }
        result=>result,
    }
}

fn run_workspace(workspace:&Path,cache:&Path,request:Request,cloud:bool,cancel:&Cancel,routing_calls:usize,
    objective:Option<&Coordinator<'_>>)->Result<usize>{
    ensure!(!cloud||matches!(&request,Request::Natural{..}),"structured mode is offline");
    ensure!(!cloud||cfg!(feature="model"),"model feature disabled");
    match &request{
        Request::Structured{goals,..}=>validate_goals(goals)?,
        Request::Natural{intent,..}=>ensure!(!intent.trim().is_empty()&&intent.len()<=4096&&!intent.chars().any(char::is_control),"invalid model request"),
    }
    let start=Instant::now();
    let w=Workspace::open(workspace)?;
    let policy=Policy{mode:Mode::TrustedWorkspace,desktop:false,cloud,cache:true};
    policy.validate()?;
    let authority=objective.filter(|state|state.workspace_review())
        .map(|state|workspace_authorization::WorkspaceAuthorization::review(state,&w,cache,cloud,cancel)).transpose()?;
    if authority.is_none(){ensure!(consent("Open dedicated trusted skill cache?",cancel)?,"cache denied");}
    cancel.check()?;
    let mut session=SkillSession::open(cache,&w)?;
    let mut run=Run{w:&w,policy,cancel,dispatches:0,recoveries:0,reviewed:false};
    let names=if let Some(authority)=&authority{authority.check()?;run.root_names()?}
        else{run.observe("initial grounding")?};
    if let Some(objective)=objective{objective.observe();}
    let mut recovery_intent=None;
    let mut reviewed_contract=None;
    let (plan,goals,learn,source,mut model_calls)=match request{
        Request::Structured{goals,learn,use_skills}=>{
            let p=plan_goals(&goals,&names)?;
            let (p,source)=if use_skills{
                match session.reuse_exact_structure(&p)?{Some(s)=>(s,"typed_skill"),None=>(p,"typed_plan")}
            }else{(p,"typed_plan")};
            (p,goals,learn,source,0)
        }
        Request::Natural{intent,learn,use_skills,model_recovery,initial_plan}=>{
            ensure!(!model_recovery||cloud,"model recovery requires explicit cloud permission");
            if model_recovery{recovery_intent=Some(intent.clone());}
            let (p,source,calls)=if let Some(p)=initial_plan{
                // Explicit caller-supplied plan; not claimed as model inference.
                crate::planner::validate_voice_context_plan(&p,Some(&names))?;
                ensure!(p.steps.iter().all(|a|matches!(a,Action::List{..}|Action::Exists{..})),"unsupported supplied action");
                (p,"supplied_plan",0)
            }else if let Some(p)=crate::skills::grounded_local_sequence(&intent,&names)?
                .or_else(||objective.and_then(|_|exact_workspace_question(&intent)))
                .filter(|plan|!plan.steps.iter().filter_map(Action::path)
                    .any(|path|workspace_targets::competing_reference(&intent,path,&names))){
                let stored=if use_skills{session.reuse_exact_structure(&p)?}else{None};
                match stored{
                    Some(stored)=>(stored,"grounded_local_reuse",0),
                    None=>(p,"grounded_local_plan",0),
                }
            }else{
                ensure!(cloud,"workspace instruction did not resolve to supported live names");
                let mut q=session.query(intent.clone(),names.clone(),use_skills)?;
                if let Some(state)=objective.filter(|_|!model_recovery){
                    let contract=if let Some(authority)=&authority{
                        state.semantic_workspace_contract(&intent,authority)?
                    }else{
                        state.semantic_contract(&intent,coordinator::AcceptanceSurface::Workspace)?
                    };
                    q.workspace_requirements=contract.requirements().to_vec();
                    reviewed_contract=Some(contract);
                }
                if let Some((authority,state))=authority.as_ref().zip(objective){
                    authority.check_disclosure(state,&intent)?;
                }else{
                ensure!(consent(&format!("Send this instruction, exact root names and structural skills to {}? {}",crate::planner::planning_destination()?,crate::approval::display_json(&q)?),&cancel)?,"model consent denied");
                }
                let mut calls=0;
                let proposal=workspace_planning(cancel,"initial",&mut calls,
                    |repair|worker::skill_cloud(&q,cancel,repair),||{
                        if let Some((authority,state))=authority.as_ref().zip(objective){
                            authority.check_disclosure(state,&intent)?;
                        }
                        Ok(())
                    })?;
                let p=session.materialize(&q,&proposal)?.context("model abstained; no action")?;
                let source=if matches!(proposal,crate::skills::SkillProposal::Reuse{..}){"model_skill"}else{"model_plan"};
                (p,source,calls)
            };
            ensure!(p.steps.len()<=MAX_GOALS,"adaptive goal budget");
            if let Some((state,contract))=objective.zip(reviewed_contract.as_ref()){
                policy.preflight(&p)?;
                if authority.is_none(){
                    let bindings=contract.requirements().iter().zip(&p.steps).collect::<Vec<_>>();
                    state.session().approve(&format!(
                        "Approve exact workspace requirement bindings before dispatch? Review that each action covers its full requirement. Writes still need separate approval. {}",
                        crate::approval::display_json(&bindings)?))?;
                }
                run.reviewed=true;
            }
            let goals=if reviewed_contract.is_some(){vec![]}else{
                p.steps.iter().map(|a|match a{
                    Action::List{path}=>Goal{operation:Op::List,alternatives:vec![path.clone()]},
                    Action::Exists{path}=>Goal{operation:Op::Exists,alternatives:vec![path.clone()]},
                    _=>unreachable!("validated read-only proposal")
                }).collect()
            };
            (p,goals,learn,source,calls)
        }
    };
    if reviewed_contract.is_none(){validate_goals(&goals)?;}
    policy.preflight(&plan)?;
    let scoped_plan=authority.as_ref().map(|authority|
        authority.authorize_plan(&plan,reviewed_contract.as_ref().map(|contract|contract.requirements()))).transpose()?;
    println!("{}",json!({"event":"planned","source":source,"plan":plan,"model_calls":model_calls}));
    let allow_negative=objective.is_some()&&matches!(source,"grounded_local_reuse"|"grounded_local_plan");
    let requirements:Vec<_>=if let Some(objective)=objective{
        plan.steps.iter().map(|action|objective.require(if action.writes(){Criterion::ObservedOutcome}else{Criterion::Answer})).collect()
    }else{vec![]};
    let mut completed=Vec::new();
    for (i,planned) in plan.steps.iter().enumerate(){
        let goal=goals.get(i);
        let mut current=planned.path().context("missing planned path")?.to_owned();
        let mut tried=BTreeSet::new();
        let mut prior_names=names.clone();
        let mut approved_model_target=None::<String>;
        loop{
            cancel.check()?;
            ensure!((goal.is_none_or(|g|g.alternatives.contains(&current))||approved_model_target.as_ref()==Some(&current))&&tried.insert(current.clone()),"invalid or repeated recovery target");
            let action=goal.map_or_else(||planned.clone(),|g|g.action(&current));
            if let Some(state)=objective{
                state.progress(Progress::TargetIdentified);
                state.progress(Progress::ActionProposed);
            }
            // This consent describes both the primary read and verification.
            // Exists readback lists root names, explicitly covered here.
            if let Some(plan)=&scoped_plan{
                plan.consume(&action)?;
            }else if action.writes(){
                ensure!(consent(&format!("Approve exact workspace action and fresh local readback? {}",
                    crate::approval::display_json(&action)?),cancel)?,"workspace write denied");
            }else if reviewed_contract.is_none(){
                ensure!(consent(&format!("Approve exact adaptive action and fresh readback (existence rechecked by root listing)? {}",crate::approval::display_json(&action)?),cancel)?,"action denied");
            }
            if let Some(state)=objective{
                state.progress(Progress::ActionApproved);
                if action.writes(){state.dispatch_mutation()?;}
            }
            cancel.check()?;
            let attempt=run.try_action(&action,allow_negative||reviewed_contract.is_some());
            cancel.check()?; // Cancelled/denied operations never recover.
            match attempt{
                Ok(value)=>{
                    println!("{}",json!({"event":"verified_step","step":i+1,"action":action,
                        "observation_sha256":hash(&value)?,"attempt":tried.len()}));
                    if let Some(objective)=objective{
                        if action.writes(){objective.verify_mutation();}
                        if let Some(contract)=reviewed_contract.as_ref(){
                            objective.accept_evidence(contract,&[u8::try_from(i+1)?])?;
                        }
                        objective.verify(requirements[i]);
                        objective.observe();
                        objective.read(json!({"action":action,"result":value}));
                    }
                    completed.push(action);
                    break;
                }
                Err(_)=>{
                    // Preserve failure event, but do not log raw observations.
                    println!("{}",json!({"event":"attempt_failed","step":i+1,"action":action,"attempt":tried.len()}));
                    let g=goal.context("reviewed workspace action failed; no automatic replay")?;
                    ensure!(current!="."&&(g.alternatives.iter().any(|p|!tried.contains(p))||recovery_intent.is_some())&&run.recoveries<MAX_RECOVERIES,
                        "adaptive attempt failed; no permitted recovery");
                    let fresh=run.observe("confirm failed target absent before recovery")?;
                    ensure!(!fresh.contains(&current),"failed target still present; outcome uncertain");
                    let (next,reason)=if let Some(next)=g.select(&fresh,&tried){
                        (next,"confirmed_absent")
                    }else if let Some(intent)=&recovery_intent{
                        let q=RecoveryQuery{intent:intent.clone(),failed:action.clone(),before:prior_names.clone(),after:fresh.clone(),
                            tried:tried.iter().cloned().collect(),completed:completed.clone(),remaining:plan.steps[i+1..].to_vec()};
                        q.validate()?;
                        ensure!(!q.candidates().is_empty(),"no newly observed eligible replacement");
                        ensure!(consent(&format!("Send exact recovery request and before/after root names to {}? {}",crate::planner::planning_destination()?,crate::approval::display_json(&q)?),&cancel)?,"recovery model consent denied");
                        let proposal=workspace_planning(cancel,"recovery",&mut model_calls,
                            |repair|worker::recovery_cloud(&q,cancel,repair),||Ok(()))?;
                        cancel.check()?;
                        let next=validate_recovery(&q,&proposal)?.context("model abstained from recovery")?;
                        ensure!(consent(&format!("Model proposes changing target from {} to {}. Confirm this is the intended replacement, not just a similar name?",
                            crate::approval::display_json(&current)?,crate::approval::display_json(&next)?),&cancel)?,"model replacement declined");
                        cancel.check()?;
                        approved_model_target=Some(next.clone());
                        (next,"model_confirmed_replacement")
                    }else{anyhow::bail!("no observed permitted recovery target")};
                    prior_names=fresh;
                    run.recoveries+=1;
                    println!("{}",json!({"event":"recovery","step":i+1,"from":current,"to":next,"reason":reason}));
                    current=next;
                }
            }
        }
    }
    cancel.check()?;
    let verified=Plan{version:1,steps:completed};
    verified.validate()?;
    let mut learned=false;
    if learn&&(objective.is_none()||allow_negative)&&consent("Store the verified parameterized workflow (no raw observations)?",&cancel)?{
        cancel.check()?;learned=session.learn_verified(&verified)?;
    }
    cancel.check()?;
    if let Some(objective)=objective.filter(|_|allow_negative){objective.accept_original();}
    println!("{}",json!({"event":"completed","verified":true,"plan":verified,"source":source,
        "model_calls":model_calls+routing_calls,"routing_model_calls":routing_calls,"recoveries":run.recoveries,"dispatches":run.dispatches,
        "learned":learned,"elapsed_us":start.elapsed().as_micros()}));
    Ok(model_calls)
}
#[cfg(test)]
mod tests{
    #[test]fn workflow_proposal_scope_budget_and_abstention(){
        let q=RouteQuery{intent:"Inspect files and form".into(),offers:vec![RouteOffer{route:Route::Filesystem,label:"Files".into()},RouteOffer{route:Route::Browser,label:"Form".into()}]};
        let p:WorkflowProposal=serde_json::from_value(json!({"kind":"stages","stages":[{"route":"filesystem","intent":"list files"},{"route":"browser","intent":"read visible form text"}]})).unwrap();
        assert_eq!(validate_workflow(&q,&p).unwrap().unwrap().len(),2);
        let WorkflowProposal::Stages{mut stages}=p else{panic!("expected stages")};
        stages[1].route=Route::Desktop;assert!(validate_workflow(&q,&WorkflowProposal::Stages{stages:stages.clone()}).is_err());
        stages[1].route=Route::Filesystem;assert!(validate_workflow(&q,&WorkflowProposal::Stages{stages}).is_err());
        assert!(validate_workflow(&q,&WorkflowProposal::Abstain{}).unwrap().is_none());
        assert!(serde_json::from_value::<WorkflowProposal>(json!({"kind":"abstain","approve":true})).is_err());
    }
    #[test]fn visual_auto_witness_matches_observed_precondition_only(){
        let mut g=LocateInvoke{witness_name:None,expected:"Before".into(),value:"After".into(),custom_surface:false};
        let mut t=crate::semantic::UiaTarget{hosted:None,tree_path:None,native_handle:None,selection_container_handle:None,root:crate::semantic::Window{handle:1,pid:2,class:"fixture".into(),name:"fixture".into()},process_created:3,runtime:vec![1],role:50020,name:"Status".into(),automation_id:"status".into()};
        assert!(witness_matches(&g,&t,&json!("Before")));assert!(!witness_matches(&g,&t,&json!("Other")));assert!(!witness_matches(&g,&t,&Value::Null));
        t.role=50000;assert!(!witness_matches(&g,&t,&json!("Before")));t.role=50004;
        g.witness_name=Some("Other".into());assert!(!witness_matches(&g,&t,&json!("Before")));g.witness_name=Some("Status".into());assert!(witness_matches(&g,&t,&json!("Before")));
    }
    use super::*;
    #[test]
    fn visual_locate_query_budget(){
        assert!(validate_locate_query("Export PDF").is_ok());
        for bad in ["","a\nb","one two three four five six seven eight nine"]{assert!(validate_locate_query(bad).is_err());}
    }
    #[test]
    fn routing_is_scope_bound_and_abstains(){
        let q=RouteQuery{intent:"Inspect the current report".into(),offers:vec![RouteOffer{route:Route::Filesystem,label:"Report files".into()}]};
        assert_eq!(q.local_route().unwrap(),Some(Route::Filesystem));
        assert_eq!(validate_route_proposal(&q,&RouteProposal::Select{route:Route::Filesystem}).unwrap(),Some(Route::Filesystem));
        assert!(validate_route_proposal(&q,&RouteProposal::Select{route:Route::Desktop}).is_err());
        assert!(validate_route_proposal(&q,&RouteProposal::Abstain{}).unwrap().is_none());
        let mut multi=q.clone();multi.offers.push(RouteOffer{route:Route::Browser,label:"Report form".into()});
        assert!(multi.local_route().unwrap().is_none());
        multi.offers.push(multi.offers[0].clone());assert!(multi.validate().is_err());
        for bad in [r#"{"kind":"abstain","approve":true}"#,r#"{"kind":"select","route":"browser","url":"http://outside/"}"#,r#"{"kind":"select","route":"shell"}"#]{
            assert!(serde_json::from_str::<RouteProposal>(bad).is_err());
        }
    }
    #[test]
    fn desktop_proposals_bind_local_state_and_reject_ungrounded_actions(){
        let q:DesktopQuery=serde_json::from_value(json!({"intent":"Set title and enable option","controls":[
            {"id":1,"selector":{"role":50004,"automation_id":"title","name":"Title"},"capability":"edit","checked":null},
            {"id":2,"selector":{"role":50002,"automation_id":"option","name":"Option"},"capability":"toggle","checked":false}
        ]})).unwrap();
        let old=vec!["PRIVATE_CURRENT_TEXT".into(),"0".into()];
        let p=DesktopProposal::Actions{steps:vec![DesktopModelAction::SetValue{id:1,value:"New".into()},DesktopModelAction::Toggle{id:2,value:true}]};
        let r=materialize_desktop(&q,&old,&p).unwrap();
        assert!(!serde_json::to_string(&q).unwrap().contains("PRIVATE_CURRENT_TEXT"));
        assert!(serde_json::to_string(&r).unwrap().contains("PRIVATE_CURRENT_TEXT"));
        for bad in [DesktopModelAction::SetValue{id:3,value:"X".into()},DesktopModelAction::SetValue{id:2,value:"X".into()},
            DesktopModelAction::Toggle{id:2,value:false},DesktopModelAction::Toggle{id:1,value:true}]{
            assert!(validate_desktop_proposal(&q,&DesktopProposal::Actions{steps:vec![bad]}).is_err());
        }
        assert!(materialize_desktop(&q,&old,&DesktopProposal::Abstain{}).is_err());
        assert!(serde_json::from_str::<DesktopProposal>(r#"{"kind":"abstain","approve":true}"#).is_err());
    }
    #[test]
    fn browser_proposals_require_observed_capabilities(){
        use crate::browser::Action as A;
        let q:BrowserQuery=serde_json::from_value(json!({"intent":"Fill the title, select blue","origin":"http://127.0.0.1:8080","controls":[
            {"selector":"dom_id:title","kind":"edit","label":"Title","text":"","options":[],"checked":null},
            {"selector":"dom_id:color","kind":"select","label":"Color","text":"","options":["blue","red"],"checked":null},
            {"selector":"dom_id:status","kind":"text","label":"","text":"Ready","options":[],"checked":null}
        ]})).unwrap();
        let good=BrowserProposal::Actions{steps:vec![A::Fill{id:"dom_id:title".into(),value:"New".into()},A::Select{id:"dom_id:color".into(),value:"blue".into()}]};
        assert!(validate_browser_proposal(&q,&good).unwrap().is_some());
        for bad in [A::Fill{id:"dom_id:password".into(),value:"New".into()},A::Fill{id:"dom_id:status".into(),value:"New".into()},
            A::Select{id:"dom_id:color".into(),value:"invented".into()},A::Read{id:"dom_id:status".into(),expected:"invented".into()},
            A::Activate{id:"dom_id:title".into(),verify_id:"dom_id:status".into(),expected:"Ready".into()}]{
            assert!(validate_browser_proposal(&q,&BrowserProposal::Actions{steps:vec![bad]}).is_err());
        }
        assert!(validate_browser_proposal(&q,&BrowserProposal::Abstain{}).unwrap().is_none());
        assert!(serde_json::from_str::<BrowserProposal>(r#"{"kind":"abstain","approve":true}"#).is_err());
    }
    #[test]
    fn explicit_local_intents_are_grounded_or_abstain(){
        use crate::browser::Action as A;
        let mut q:BrowserQuery=serde_json::from_value(json!({"intent":"fill \"Title\" with \"New\"","origin":"http://127.0.0.1:8080","controls":[
            {"selector":"dom_id:title","kind":"edit","label":"Title","text":"","options":[],"checked":null},
            {"selector":"dom_id:color","kind":"select","label":"Color","text":"","options":["blue","red"],"checked":null}
        ]})).unwrap();
        assert_eq!(local_browser_proposal(&q).unwrap(),Some(vec![A::Fill{id:"dom_id:title".into(),value:"New".into()}]));
        for intent in [r#"fill "Missing" with "New""#,r#"fill "Title" with "New" then click"#,r#"select "Color" option "green""#,r#"fill "Color" with "blue""#]{
            q.intent=intent.into();assert!(local_browser_proposal(&q).unwrap().is_none());
        }
        q.intent=r#"fill "Title" with "one; two"; select "Color" option "blue""#.into();
        let result=local_browser_proposal(&q).unwrap().unwrap();
        assert_eq!(result.len(),2);
        assert_eq!(result[0],A::Fill{id:"dom_id:title".into(),value:"one; two".into()});
        for intent in [r#"fill "Title" with "New"; select "Color" option "green""#,
            r#"fill "Title" with "New"; fill "Title" with "Another""#,
            r#"fill "Title" with "New";"#,r#"fill "Title" with "New"; unknown"#]{
            q.intent=intent.into();assert!(local_browser_proposal(&q).unwrap().is_none());
        }
        assert!(literal_commands(&vec!["read \"X\"";9].join("; ")).is_none());
        q.intent=r#"fill "Title" with "New""#.into();
        q.controls[1].label="Title".into();
        assert!(local_browser_proposal(&q).unwrap().is_none());
        let mut d:DesktopQuery=serde_json::from_value(json!({"intent":"check \"Option\"","controls":[
            {"id":1,"selector":{"role":50002,"automation_id":"option","name":"Option"},"capability":"toggle","checked":false}
        ]})).unwrap();
        assert!(matches!(local_desktop_proposal(&d).unwrap(),Some(DesktopProposal::Actions{..})));
        d.controls[0].checked=Some(true);
        assert!(local_desktop_proposal(&d).unwrap().is_none());
    }
    #[test]
    fn recovery_proposals_are_strict_and_grounded(){
        let q=RecoveryQuery{intent:"List the current reports directory".into(),
            failed:Action::List{path:"old".into()},before:vec!["old".into(),"stable".into()],
            after:vec!["new".into(),"stable".into(),"used".into()],tried:vec!["old".into()],
            completed:vec![],remaining:vec![Action::Exists{path:"used".into()}]};
        assert_eq!(validate_recovery(&q,&RecoveryProposal::Replace{path:"new".into()}).unwrap(),Some("new".into()));
        assert!(validate_recovery(&q,&RecoveryProposal::Abstain{}).unwrap().is_none());
        for bad in ["old","stable","used",".","../outside","invented","New"]{
            assert!(validate_recovery(&q,&RecoveryProposal::Replace{path:bad.into()}).is_err());
        }
        for invalid in [r#"{"kind":"abstain","approve":true}"#,r#"{"kind":"replace","path":"new","operation":"mkdir"}"#,
            r#"{"kind":"replace","path":"new","path":"old"}"#]{
            assert!(serde_json::from_str::<RecoveryProposal>(invalid).is_err());
        }
        let mut still_present=q.clone();still_present.after=vec!["new".into(),"old".into(),"stable".into()];
        assert!(still_present.validate().is_err());
        let mut wrong=q.clone();wrong.failed=Action::Mkdir{path:"old".into()};
        assert!(wrong.validate().is_err());
    }
    #[test]
    fn planning_respects_order_exact_names_and_alternatives(){
        let goals=vec![Goal{operation:Op::List,alternatives:vec!["missing".into(),"Reports".into()]},
            Goal{operation:Op::Exists,alternatives:vec!["index".into()]}];
        let names=vec!["Reports".into(),"index".into()];
        let p=plan_goals(&goals,&names).unwrap();
        assert_eq!(p.steps,vec![Action::List{path:"Reports".into()},Action::Exists{path:"index".into()}]);
        assert!(plan_goals(&goals,&["reports".into(),"index".into()]).is_err());
        assert!(goals[0].select(&names,&["Reports".into()].into_iter().collect()).is_none());
        for p in ["../outside","nested/name","CON.txt"]{
            assert!(Goal{operation:Op::List,alternatives:vec![p.into()]}.validate().is_err());
        }
        assert!(Goal{operation:Op::Exists,alternatives:vec!["x".into(),"x".into()]}.validate().is_err());
        assert!(validate_goals(&[]).is_err());
    }
}
