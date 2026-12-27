//! G7 initial bounded observe-act-verify controller. The authority is the
//! caller's explicit goal and approval, never an observation or model output.
//! Stages run through their existing scoped executors and stop on failure.
use crate::{approval::consent,engine::{Action,Cancel,Plan},policy::{Mode,Policy},
    skills::SkillSession,workspace::{validate_path,Workspace},worker};
pub(crate) mod goal_agent;
pub(crate) mod native_objective;
pub(crate) mod coordinator;
mod workspace_authorization;
mod planning;
mod plan_memory;
mod damage;
mod risk;
mod wording;
mod journal;
mod app_access;
mod picture;
pub(crate) mod live;
pub(crate) mod read_review;
pub(crate) mod workflow;
pub(crate) use plan_memory::{remove as remove_objective_plan,stored as stored_objective_plans};
use coordinator::{Confirmation,Coordinator,Criterion,Permission,Progress,Schedule,ScheduledStage,StageEvent,StageValue};
use goal_agent::Page;
use planning::{Exchange,Planning};
use workflow::{execution_order,validate_workflow,StageCheck,WorkflowProposal};
use anyhow::{ensure,Context,Result};
use serde::{Deserialize,Serialize};
use serde_json::{json,Value};
use sha2::{Digest,Sha256};
use std::{collections::{BTreeMap,BTreeSet},io::Read,path::Path,time::Instant};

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
enum ControlKind{Edit,Select,Checkbox,Button,Text}
#[derive(Clone,Debug,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
struct BrowserControl{
    selector:String,kind:ControlKind,label:String,text:String,options:Vec<String>,checked:Option<bool>,
    /// What the page shows for each option, where that differs from its value.
    #[serde(default,skip_serializing_if="Vec::is_empty")] option_labels:Vec<String>,
    /// The section, dialog or fieldset this control belongs to.
    #[serde(default,skip_serializing_if="String::is_empty")] group:String,
    /// How many controls of this kind share the name, on the whole page.
    #[serde(default,skip_serializing_if="Option::is_none")] twins:Option<u8>,
    #[serde(default,skip_serializing_if="Option::is_none")] more_options:Option<usize>,
    #[serde(default,skip_serializing_if="Option::is_none")] value:Option<String>,
    /// The input type, where a page accepts only one written form.
    #[serde(default,skip_serializing_if="String::is_empty")] format:String,
    /// Which element it was and what stood around it, for Live only.
    #[serde(default,skip_serializing_if="String::is_empty")] mark:String,
}
impl BrowserControl{
    /// The value to send for an option named by its value or by its shown text.
    fn option_value<'c>(&'c self,given:&str)->Option<&'c str>{
        let mut found=self.options.iter().enumerate().filter(|(index,value)|value.as_str()==given
            ||self.option_labels.get(*index).is_some_and(|shown|shown.eq_ignore_ascii_case(given)));
        let (_,value)=found.next()?;
        found.next().is_none().then_some(value.as_str())
    }
    /// How the instruction would name this option.
    fn option_text<'c>(&'c self,value:&str)->Option<&'c str>{
        let at=self.options.iter().position(|option|option==value)?;
        self.option_labels.get(at).map(String::as_str)
    }
}
#[derive(Clone,Debug,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct BrowserQuery{
    intent:String,origin:String,controls:Vec<BrowserControl>,
}
impl BrowserQuery{
    pub(crate) fn validate(&self)->Result<()>{
        crate::browser::validate_objective_origin(&self.origin)?;
        ensure!(!self.intent.trim().is_empty()&&self.intent.len()<=4096&&!self.intent.chars().any(char::is_control),"invalid browser intent");
        ensure!(self.controls.len()<=96,"browser observation budget");
        let mut seen=BTreeSet::new();
        for c in &self.controls{
            ensure!(crate::browser::id(&c.selector)&&seen.insert(&c.selector),"invalid or duplicate observed selector");
            ensure!(c.label.len()<=1024&&c.text.len()<=2048&&c.group.len()<=640&&c.options.len()<=32&&c.options.iter().chain(&c.option_labels).all(|s|s.len()<=1024)
                &&(c.option_labels.is_empty()||c.option_labels.len()==c.options.len()),"observed metadata budget");
            match c.kind{
                ControlKind::Edit=>ensure!(c.text.is_empty()&&c.options.is_empty()&&c.checked.is_none(),"unexpected edit metadata"),
                ControlKind::Select=>ensure!(c.text.is_empty()&&c.checked.is_none(),"unexpected select metadata"),
                ControlKind::Checkbox=>ensure!(c.text.is_empty()&&c.options.is_empty()&&c.checked.is_some(),"unexpected checkbox metadata"),
                ControlKind::Text=>ensure!(c.options.is_empty()&&c.checked.is_none(),"unexpected text metadata"),
                ControlKind::Button=>ensure!(c.text.is_empty()&&c.options.is_empty()&&c.checked.is_none(),"unexpected button metadata"),
            }
        }
        ensure!(serde_json::to_vec(self)?.len()<=32768,"browser model payload budget");
        Ok(())
    }
}
fn validate_browser_steps(q:&BrowserQuery,steps:&[crate::browser::Action])->Result<()>{
    use crate::browser::Action as A;
    q.validate()?;
    ensure!((1..=8).contains(&steps.len()),"browser proposal step budget");
    crate::browser::Plan{version:1,steps:steps.to_vec()}.validate(&q.origin)?;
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
    Ok(())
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
        let mut hits=q.controls.iter().filter(|c|!matches!(c.kind,ControlKind::Button)&&(c.selector==label||same_label(&c.label,&label)));
        let Some(c)=hits.next() else{return Ok(None)};
        if hits.next().is_some(){return Ok(None);}
        let id=c.selector.clone();
        let a=match(verb,&c.kind){
            ("fill",ControlKind::Edit)=>A::Fill{id,value:value.unwrap()},
            ("select",ControlKind::Select)=>{
                let given=value.unwrap();
                A::Select{id,value:c.option_value(&given).map_or(given.clone(),str::to_owned)}
            }
            ("check",ControlKind::Checkbox)=>A::Check{id},
            ("uncheck",ControlKind::Checkbox)=>A::Uncheck{id},
            ("read",ControlKind::Text)=>A::Read{id,expected:c.text.clone()},
            _=>return Ok(None),
        };
        steps.push(a);
    }
    // The shared validator rejects repeated controls, ambiguous targets and
    // unsupported state changes. Local syntax never supplies authorization.
    Ok(validate_browser_steps(q,&steps).is_ok().then_some(steps))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct BrowserNaturalRequest{
    intent:String,url:String,expected_title:String,#[serde(default)] learn:bool,
}
/// Literal control commands, resolved locally. Anything else is an objective.
#[cfg(any(target_os="linux",windows))]
fn run_browser_literal(workspace:&Path,cache:&Path,r:BrowserNaturalRequest,origin:&str,python:&Path,cancel:&Cancel,use_skills:bool,
    objective:&Coordinator<'_>,page:Option<&mut Page<'_>>)->Result<()>{
    let start=Instant::now();
    let navigation=crate::browser::Action::Navigate{url:r.url,expected_title:r.expected_title};
    let ordered=split_commands(&r.intent," then ").filter(|parts|parts.len()>1||file_fill(parts[0]).is_some());
    if ordered.is_some()||page.is_some(){
        let parts=ordered.or_else(||literal_commands(&r.intent)).context("ordered local browser steps require explicit supported controls")?;
        return run_browser_continuation(parts,navigation,python,origin,workspace,cancel,objective,page);
    }
    let w=Workspace::open(workspace)?;
    ensure!(consent("Open dedicated trusted browser skill cache?",cancel)?,"cache denied");
    let mut session=SkillSession::open_browser(cache,&w,origin)?;
    let mut reused=false;
    let verified=crate::browser::run_observed_guarded(python,origin,navigation.clone(),|controls|{
        let q=BrowserQuery{intent:r.intent.clone(),origin:origin.to_owned(),controls:serde_json::from_value(controls)?};
        objective.observe();
        if q.controls.is_empty(){objective.unsupported();}
        q.validate()?;
        let steps=local_browser_proposal(&q)?.context("browser instruction did not resolve to unique supported live controls")?;
        let plan=crate::browser::Plan{version:1,steps:std::iter::once(navigation.clone()).chain(steps.iter().cloned()).collect()};
        if use_skills{
            if let Some(stored)=session.reuse_exact_browser(&plan,origin)?{
                reused=true;
                return Ok(stored.steps.into_iter().skip(1).collect());
            }
        }
        println!("{}",json!({"event":"local_grounded_browser_plan","steps":steps}));
        Ok(steps)
    },|action|{
        // A subsequent dispatch is reached only after the prior broker action verified.
        objective.verify_mutation();
        objective.progress(Progress::TargetIdentified);
        objective.progress(Progress::ActionApproved);
        if action.can_mutate(){objective.recheck(None)?;objective.dispatch_mutation()?;}
        Ok(())
    },cancel)?;
    objective.verify_mutation();
    cancel.check()?;
    let mut learned=false;
    if r.learn&&consent("Store only verified browser workflow structure?",cancel)?{
        cancel.check()?;learned=session.learn_verified_browser(&verified,origin)?;
    }
    cancel.check()?;
    for step in verified.steps.iter().skip(1){
        if let crate::browser::Action::Read{id,expected}=step{
            objective.read(json!({"selector":id,"text":expected}));
            objective.verify(objective.require(Criterion::Answer));
        }else{
            objective.verify(objective.require(Criterion::ObservedOutcome));
        }
    }
    objective.accept_original();
    println!("{}",json!({"event":"adaptive_browser_completed","source":if reused{"grounded_local_reuse"}else{"local_grounded_browser_plan"},"verified":true,
        "plan":verified,"model_calls":0,"learned":learned,"elapsed_us":start.elapsed().as_micros()}));
    Ok(())
}

fn file_fill(intent:&str)->Option<(String,String)>{
    let (label,remaining)=quoted_literal(intent.trim().strip_prefix("fill ")?)?;
    let (path,tail)=quoted_literal(remaining.strip_prefix("with the contents of ")?)?;
    tail.is_empty().then_some((label,path))
}

#[cfg(any(target_os="linux",windows))]
fn run_browser_continuation(
    parts:Vec<&str>,navigation:crate::browser::Action,python:&Path,origin:&str,workspace:&Path,
    cancel:&Cancel,objective:&Coordinator<'_>,page:Option<&mut Page<'_>>,
)->Result<()>{
    use crate::browser::Action as BrowserAction;
    ensure!(parts.iter().all(|part|literal_parts(part).is_some()||file_fill(part).is_some()),
        "ordered local browser steps require explicit supported controls");
    let file_policy=Policy{mode:Mode::TrustedWorkspace,desktop:false,cloud:false,cache:false};
    let start=Instant::now();
    let mut completed=0;
    let mut identities=BTreeSet::new();
    let authorize=|action:&BrowserAction|{
        cancel.check()?;
        ensure!(consent(&format!("Approve exact browser action at {origin}? {}",crate::approval::display_json(action)?),cancel)?,
            "browser action declined");
        cancel.check()
    };
    let attempt=goal_agent::with_page(python,origin,cancel,page,&mut |page|{
        if !page.opened{
            authorize(&navigation)?;
            (page.dispatch)(&navigation)?;
            page.opened=true;
        }
        ensure!(consent(&format!("Inspect live control metadata within this isolated browser session? {}",
            crate::approval::display_json(&json!({"origin":origin,"maximum_observations":parts.len()}))?),cancel)?,
            "browser inspection denied");
        for part in &parts{
            cancel.check()?;
            let observed=(page.dispatch)(&BrowserAction::InspectControls{terms:vec![],values:false})?;
            let query=BrowserQuery{intent:(*part).into(),origin:origin.into(),controls:serde_json::from_value(observed["controls"].clone())?};
            let mut source_to_verify=None;
            let actions=if let Some((label,path))=file_fill(part){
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
                let steps=vec![BrowserAction::Fill{id:control.selector.clone(),value:value.into()}];
                validate_browser_steps(&query,&steps)?;
                source_to_verify=Some((scoped,read,value.to_owned()));
                steps
            }else{
                local_browser_proposal(&query)?.context("ordered step did not resolve to a unique supported live control")?
            };
            let [action]=actions.as_slice() else{anyhow::bail!("an ordered step must resolve to one verified action")};
            let identity=action.adaptive_selector().context("ordered browser operation unavailable")?;
            ensure!(identities.insert(identity.to_owned()),"ordered browser step repeats a control");
            authorize(action)?;
            if let Some((scoped,read,value))=source_to_verify{
                let fresh=worker::action(&scoped,file_policy,&read,cancel)?;
                ensure!(fresh["text"].as_str()==Some(value.as_str()),"source changed before browser fill");
            }
            let requirement=objective.require(Criterion::ObservedOutcome);
            if action.can_mutate(){objective.recheck(Some(&mut *page.dispatch))?;}
            Coordinator::verified_mutation(Some(objective).filter(|_|action.can_mutate()),||(page.dispatch)(action))?;
            if let BrowserAction::Read{id,expected}=action{objective.read(json!({"selector":id,"text":expected}));}
            objective.verify(requirement);
            completed+=1;
            println!("{}",json!({"event":"browser_ordered_step_verified","step":completed,
                "elapsed_us":start.elapsed().as_micros()}));
        }
        Ok(())
    });
    if let Err(error)=attempt{
        println!("{}",json!({"event":"browser_ordered_task_stopped","verified_steps":completed,
            "task_completed":false,"model_calls":0}));
        return Err(error.context("ordered browser task stopped; any previously approved effects may persist"));
    }
    cancel.check()?;
    if completed==parts.len(){objective.accept_original();}
    println!("{}",json!({"event":"adaptive_browser_completed","source":"ordered_fresh_browser_observations",
        "verified":true,"verified_steps":completed,"model_calls":0,"learned":false,"elapsed_us":start.elapsed().as_micros()}));
    Ok(())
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

/// Existing editable values stay in the local precondition map.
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
#[derive(Clone,Debug)]
enum DesktopStep{SetValue{id:u32,value:String},Toggle{id:u32,value:bool}}
fn validate_desktop_steps(q:&DesktopQuery,steps:&[DesktopStep])->Result<()>{
    q.validate()?;
    ensure!((1..=8).contains(&steps.len()),"desktop proposal budget");
    let mut used=BTreeSet::new();
    for a in steps{
        let id=match a{DesktopStep::SetValue{id,..}|DesktopStep::Toggle{id,..}=>*id};
        ensure!(used.insert(id),"repeated desktop target");
        let c=q.controls.iter().find(|c|c.id==id).context("unobserved desktop target")?;
        match(a,&c.capability){
            (DesktopStep::SetValue{value,..},DesktopCapability::Edit)=>ensure!(value.encode_utf16().count()<=2048&&!value.contains('\0'),"invalid edit value"),
            (DesktopStep::Toggle{value,..},DesktopCapability::Toggle)=>ensure!(c.checked==Some(!*value),"toggle state already satisfied"),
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
fn local_desktop_proposal(q:&DesktopQuery)->Result<Option<Vec<DesktopStep>>>{
    q.validate()?;
    let Some(parts)=literal_commands(&q.intent) else{return Ok(None)};
    let mut steps=Vec::new();
    for part in parts{
        let Some((verb,label,value))=literal_parts(part) else{return Ok(None)};
        let mut hits=q.controls.iter().filter(|c|c.selector.name==label||c.selector.automation_id==label);
        let Some(c)=hits.next() else{return Ok(None)};
        if hits.next().is_some(){return Ok(None);}
        let action=match(verb,&c.capability){
            ("fill",DesktopCapability::Edit)=>DesktopStep::SetValue{id:c.id,value:value.unwrap()},
            ("check",DesktopCapability::Toggle)=>DesktopStep::Toggle{id:c.id,value:true},
            ("uncheck",DesktopCapability::Toggle)=>DesktopStep::Toggle{id:c.id,value:false},
            _=>return Ok(None),
        };
        steps.push(action);
    }
    Ok(validate_desktop_steps(q,&steps).is_ok().then_some(steps))
}

fn materialize_desktop(q:&DesktopQuery,before:&[String],steps:&[DesktopStep])->Result<Vec<crate::skills::DesktopRequest>>{
    use crate::skills::DesktopRequest as R;
    validate_desktop_steps(q,steps)?;
    ensure!(before.len()==q.controls.len(),"local state mismatch");
    let mut result=Vec::new();
    for a in steps{
        let id=match a{DesktopStep::SetValue{id,..}|DesktopStep::Toggle{id,..}=>*id};
        let i=id as usize-1;let c=&q.controls[i];
        let r=match a{
            DesktopStep::SetValue{value,..}=>R::SetValue{selector:c.selector.clone(),expected:before[i].clone(),value:value.clone()},
            DesktopStep::Toggle{value,..}=>R::Toggle{selector:c.selector.clone(),expected:c.checked.context("missing toggle state")?,value:*value},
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
/// Literal control commands, resolved locally. Anything else is an objective.
#[cfg(windows)]
fn run_desktop_literal(workspace:&Path,cache:&Path,r:DesktopNaturalRequest,cancel:&Cancel,use_skills:bool,
    objective:&Coordinator<'_>)->Result<()>{
    r.window.validate()?;
    if let Some((label,tail))=r.intent.trim().strip_prefix("select ").and_then(quoted_literal){
        if tail.is_empty(){
            run_desktop_named_selection(&r.window,&label,cancel,objective)?;
            objective.verify(objective.require(Criterion::ObservedOutcome));
            objective.accept_original();
            return Ok(());
        }
    }
    let start=Instant::now();let w=Workspace::open(workspace)?;
    ensure!(consent("Open dedicated trusted desktop skill cache?",cancel)?,"cache denied");
    let mut session=SkillSession::open_desktop(cache,&w,&r.window)?;
    let mut reused=false;
    let verified=crate::skills::execute_desktop_observed(&r.window,|obs|{
        let (q,before)=desktop_inventory(r.intent.clone(),obs)?;
        let steps=local_desktop_proposal(&q)?.context("desktop instruction did not resolve to unique supported live controls")?;
        let actions=materialize_desktop(&q,&before,&steps)?;
        println!("{}",json!({"event":"local_grounded_desktop_plan","steps":actions.len()}));
        if use_skills{
            if let Some(stored)=session.reuse_exact_desktop(&actions)?{
                reused=true;
                return Ok(stored);
            }
        }
        Ok(actions)
    },|verified|{
        if verified{objective.verify_mutation();}else{objective.recheck(None)?;objective.dispatch_mutation()?;}
        Ok(())
    },cancel)?;
    cancel.check()?;
    let mut learned=false;
    if r.learn&&consent("Store only verified desktop workflow structure?",cancel)?{
        cancel.check()?;learned=session.learn_verified_desktop(&verified)?;
    }
    cancel.check()?;
    objective.observe();
    if !verified.is_empty(){objective.verify(objective.require(Criterion::ObservedOutcome));}
    objective.accept_original();
    println!("{}",json!({"event":"adaptive_desktop_completed","source":if reused{"grounded_local_reuse"}else{"local_grounded_desktop_plan"},"verified":true,
        "steps":verified.len(),"model_calls":0,"learned":learned,"elapsed_us":start.elapsed().as_micros()}));
    Ok(())
}

#[cfg(windows)]
fn run_desktop_named_selection(
    scope:&crate::skills::DesktopWindow,label:&str,cancel:&Cancel,objective:&Coordinator<'_>,
)->Result<()>{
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
    objective.recheck(None)?;
    Coordinator::verified_mutation(Some(objective),||{
        let result=worker.action(&action,policy,cancel)?;
        ensure!(result["verified"]==true&&(result["selected"]==true||result["value"]=="1"),
            "native selection outcome uncertain");
        Ok(())
    })?;
    cancel.check()?;
    println!("{}",json!({"event":"adaptive_desktop_completed","source":"negotiated_native_selection",
        "verified":true,"steps":1,"model_calls":0,"learned":false,"elapsed_us":start.elapsed().as_micros()}));
    Ok(())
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
            crate::browser::validate_objective_origin(&b.origin)?;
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
fn literal_control_request(route:Route,intent:&str)->bool{
    match route{
        Route::Filesystem=>false,
        Route::Browser=>exact_control_request(intent)||split_commands(intent," then ").is_some_and(|parts|
            parts.iter().all(|part|literal_parts(part).is_some()||file_fill(part).is_some())),
        Route::Desktop=>literal_commands(intent).is_some_and(|parts|parts.iter().all(|part|
            literal_parts(part).is_some_and(|(verb,..)|matches!(verb,"fill"|"check"|"uncheck"))))
            ||intent.trim().strip_prefix("select ").and_then(quoted_literal).is_some_and(|(_,tail)|tail.is_empty()),
    }
}

/// Run one operation in one scope, or carrying a value from one declared
/// source. Literal commands stay local. A failed scope is never replaced.
fn run_goal(workspace:&Path,cache:&Path,mut r:RoutedRequest,route:Route,source:Option<Route>,cancel:&Cancel,cloud:bool,
    objective:&Coordinator<'_>,page:Option<&mut Page<'_>>)->Result<()>{
    let used=|scope:Route|scope==route||source==Some(scope);
    r.filesystem=r.filesystem.filter(|_|used(Route::Filesystem));
    r.browser=r.browser.filter(|_|used(Route::Browser));
    r.desktop=r.desktop.filter(|_|used(Route::Desktop));
    let literal=source.is_none()&&(route==Route::Filesystem||literal_control_request(route,&r.intent));
    if !literal{
        ensure!(cloud&&cfg!(feature="model"),"objective planning requires explicit --cloud");
        if r.desktop.is_some(){
            #[cfg(windows)]
            return native_objective::run(workspace,cache,&r,cancel,objective,page);
            #[cfg(not(windows))]
            anyhow::bail!("desktop route unavailable");
        }
        #[cfg(any(windows,target_os="linux"))]
        return goal_agent::run(workspace,r,cancel,objective,page);
        #[cfg(not(any(windows,target_os="linux")))]
        anyhow::bail!("browser route unavailable");
    }
    // Confirm the actual selected scope, not only its label.
    let scope=match route{
        Route::Filesystem=>json!({"workspace":workspace}),
        Route::Browser=>{
            let b=r.browser.as_ref().context("browser scope missing")?;
            json!({"origin":b.origin,"url":b.url,"expected_title":b.expected_title,"python":b.python})
        }
        Route::Desktop=>json!({"window":r.desktop.as_ref().context("desktop scope missing")?.window}),
    };
    objective.review(Permission::Observe,&format!("Use selected route {} with this exact local scope? {}",
        crate::approval::display_json(&route)?,crate::approval::display_json(&scope)?))?;
    cancel.check()?;
    println!("{}",json!({"event":"route_selected","route":route}));
    match route{
        Route::Filesystem=>{
            let f=r.filesystem.context("filesystem scope missing")?;
            run_workspace(workspace,cache,Request::Natural{intent:r.intent,learn:r.learn,use_skills:r.use_skills,
                model_recovery:f.model_recovery,initial_plan:None},cloud,cancel,Some(objective),page)?;
        }
        Route::Browser=>{
            #[cfg(any(target_os="linux",windows))]
            {
                let b=r.browser.context("browser scope missing")?;
                run_browser_literal(workspace,cache,BrowserNaturalRequest{intent:r.intent,url:b.url,expected_title:b.expected_title,learn:r.learn},
                    &b.origin,&b.python,cancel,r.use_skills,objective,page)?;
            }
            #[cfg(not(any(target_os="linux",windows)))]
            anyhow::bail!("browser route unavailable");
        }
        Route::Desktop=>{
            #[cfg(windows)]
            {
                let d=r.desktop.context("desktop scope missing")?;
                run_desktop_literal(workspace,cache,DesktopNaturalRequest{intent:r.intent,window:d.window,learn:r.learn},
                    cancel,r.use_skills,objective)?;
            }
            #[cfg(not(windows))]
            anyhow::bail!("desktop route unavailable");
        }
    }
    cancel.check()
}
#[derive(Clone,Debug,Serialize,Deserialize)]
#[serde(tag="kind",rename_all="snake_case",deny_unknown_fields)]
enum LocalStage {
    Intent {route:Route,intent:String},
    Transfer {source:String,selector:String},
    Locate {query:String},
}

fn validate_stage(r:&RoutedRequest,q:&RouteQuery,stage:&LocalStage)->Result<()>{
    match stage{
        LocalStage::Intent{route,intent}=>{
            ensure!(q.offers.iter().any(|offer|offer.route==*route),"unoffered workflow scope");
            ensure!(!intent.trim().is_empty()&&intent.len()<=2048&&!intent.chars().any(char::is_control),"invalid workflow stage intent");
        }
        LocalStage::Transfer{source,selector}=>validate_file_fill(r,source,selector)?,
        LocalStage::Locate{query}=>{
            ensure!(r.desktop.is_some()&&cfg!(all(windows,feature="visual-ocr")),"locate requires Windows visual support and a selected desktop scope");
            validate_locate_query(query)?;
        }
    }
    Ok(())
}

/// File bytes are literal data for one exact field, never an instruction.
fn validate_file_fill(r:&RoutedRequest,source:&str,selector:&str)->Result<()>{
    ensure!(r.filesystem.is_some(),"transfer requires a workspace scope");
    let b=r.browser.as_ref().context("transfer requires a browser scope")?;
    validate_path(source)?;
    ensure!(source!=".","transfer source must be a file");
    crate::browser::Plan{version:1,steps:vec![crate::browser::Action::Fill{id:selector.into(),value:"validation".into()}]}.validate(&b.origin)
}

fn transfer_value(value:&str)->Result<()>{
    ensure!(!value.is_empty()&&value.len()<=1024&&!value.chars().any(char::is_control),"transfer requires bounded single-line UTF-8 text");Ok(())
}

fn workflow_cli(a:&[std::ffi::OsString])->Result<()>{
    ensure!(a.len()>=4,"usage: opendive adaptive --workflow WORKSPACE CACHE REQUEST [--cloud] [--pause-before NODE CHECKPOINT | --resume CHECKPOINT]");
    let (cloud,checkpoint)=crate::workflow_checkpoint::parse(&a[4..])?;
    ensure!(!cloud||cfg!(feature="model"),"model feature disabled");
    let mut bytes=Vec::new();std::fs::File::open(Path::new(&a[3]))?.take(262145).read_to_end(&mut bytes)?;
    ensure!(bytes.len()<=262144,"workflow request budget");
    let r:RoutedRequest=serde_json::from_slice(&bytes)?;
    let cancel=coordinator::objective_cancel()?;
    crate::engine::install_cli_signal_handler(&cancel)?;
    let digest=crate::workflow_checkpoint::workflow_digest(&bytes);
    let objective=Coordinator::new(r.intent.clone(),vec!["approved_workflow"],&cancel)?;
    objective.finish(run_workflow_request(Path::new(&a[1]),Path::new(&a[2]),r,cloud,&cancel,checkpoint,&digest,&objective))
}

fn run_workflow_request(workspace:&Path,cache:&Path,mut r:RoutedRequest,cloud:bool,cancel:&Cancel,
    checkpoint:Option<crate::workflow_checkpoint::Mode>,digest:&str,objective:&Coordinator<'_>)->Result<()>{
    ensure!(r.desktop_source.is_none(),"a Windows source requires an objective");
    let q=r.query()?;
    ensure!(r.filesystem.as_ref().is_none_or(|f|!f.model_recovery),"workflow model recovery disabled");
    let start=Instant::now();
    if let Some(graph)=r.graph.take(){
        ensure!(r.stages.is_none(),"choose graph or ordered stages");
        return run_graph(workspace,cache,&r,&q,&graph,cancel,cloud,checkpoint,digest,objective,None);
    }
    ensure!(checkpoint.is_none(),"checkpointing requires an explicit dependency graph");
    let mut nodes:Vec<GraphNode>=Vec::new();
    let mut then=|id:usize,when:Option<(usize,bool)>,step:GraphStep|{
        let after=nodes.last().map(|node|node.id.clone());
        let when=when.map(|(probe,equals)|GraphCondition{probe:probe.to_string(),equals});
        nodes.push(GraphNode{id:id.to_string(),depends_on:when.iter().map(|when|when.probe.clone()).collect(),when,after,step});
    };
    let explicit=r.stages.take();
    let completes_intent=explicit.is_none();
    let decomposition_calls;
    let display;
    if let Some(stages)=explicit.or_else(||explicit_objective_stages(&q)){
        ensure!((2..=4).contains(&stages.len()),"local workflow stage budget");
        for stage in &stages{validate_stage(&r,&q,stage)?;}
        display=crate::approval::display_json(&stages)?;
        decomposition_calls=0;
        for (index,stage) in stages.into_iter().enumerate(){
            then(index+1,None,match stage{
                LocalStage::Transfer{source,selector}=>GraphStep::FileToBrowser{source,selector},
                stage=>GraphStep::Stage{stage},
            });
        }
    }else{
        ensure!(cloud,"supply local stages or explicitly allow model decomposition");
        let mut planning=Planning::single(cancel,"workflow_decomposition",objective.memory());
        let (_,proposal)=planning.propose(q.clone(),Exchange{
            disclose:&|q|objective.review(Permission::Disclose,&format!("Send instruction and offered scope labels to {} for an ordered workflow proposal? {}",
                crate::planner::planning_destination()?,crate::approval::display_json(q)?)),
            retry:&||objective.review(Permission::Disclose,&format!("Request one corrected workflow proposal from {} using the same instruction and scope labels?",
                crate::planner::planning_destination()?)),
            refresh:None,
            ask:&mut |q,repair,_|worker::workflow_cloud(q,repair,cancel),
            abstained:&|proposal|matches!(proposal,WorkflowProposal::Abstain{}),
            shape:Some(&|q|json!(q.offers.iter().map(|offer|offer.route).collect::<Vec<_>>())),
            valid:&validate_workflow,
        })?;
        decomposition_calls=planning.calls();
        let WorkflowProposal::Stages{stages}=proposal else{
            objective.unsupported();
            anyhow::bail!("model abstained from workflow planning");
        };
        display=crate::approval::display_json(&stages)?;
        for index in execution_order(&stages){
            let stage=&stages[index];
            then(index+1,stage.when.as_ref().map(|when|(when.stage,when.equals)),match &stage.check{
                Some(check)=>GraphStep::Check{route:stage.route,check:check.clone()},
                None=>GraphStep::Goal{route:stage.route,source:stage.source,intent:stage.intent.clone()},
            });
        }
    }
    let order=format!("Approve this proposed stage order? Each exact scope and action will still need separate approval. Earlier effects may persist if later stages fail. {display}");
    if objective.instructed_review(){objective.review(Permission::Interpret,&order)?;}else{ensure!(consent(&order,cancel)?,"workflow proposal denied");}
    run_graph(workspace,cache,&r,&q,&nodes,cancel,cloud,None,digest,objective,
        Some(OrderedWorkflow{decomposition_calls,completes_intent,start}))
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

#[derive(Clone,Debug,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
struct GraphNode{
    id:String,
    #[serde(default)]
    depends_on:Vec<String>,
    when:Option<GraphCondition>,
    // Order only. A branch that was not taken still lets later stages run.
    #[serde(skip)]
    after:Option<String>,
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
    Goal{route:Route,source:Option<Route>,intent:String},
    #[serde(skip)]
    Check{route:Route,check:StageCheck},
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
                ensure!(!matches!(action,B::Finish|B::PublicPost{..}|B::PublicPopup{..}|B::InspectControls{..}|B::Press{..}|B::Settle|
                    B::InspectSelectors{..}|B::InspectRoute{..}),"action unavailable in graph browser session");
                crate::browser::Plan{version:1,steps:vec![action.clone()]}.validate(&b.origin)?;
                browser=true;
            }
            GraphStep::FileToBrowser{source,selector}=>{validate_file_fill(r,source,selector)?;browser=true;}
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
            // Validated against the instruction when the workflow was proposed.
            GraphStep::Goal{..}|GraphStep::Check{..}=>{}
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
            ensure!(probe.when.is_none()&&matches!(probe.step,GraphStep::Browser{action:B::ProbeText{..}}|GraphStep::Check{..}),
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
    control:Option<crate::workflow_checkpoint::Mode>,digest:&str,objective:&Coordinator<'_>,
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
            condition:node.when.as_ref().map(|when|(when.probe.as_str(),when.equals)),after:node.after.as_deref(),
            // Stages with their own instruction must prove it themselves.
            exact_effect:!matches!(node.step,GraphStep::Goal{..}|GraphStep::Stage{stage:LocalStage::Intent{..}})
                &&(ordered.is_none()||!matches!(node.step,GraphStep::Stage{..}))}
    }).collect();
    let schedule=Schedule::new(Some(objective),scheduled.len());
    let run=|mut page:Option<&mut Page<'_>>|{
        schedule.run(&scheduled,cancel,|offset,_,resolve|{
            let node=&nodes[order[offset]];
            let (request,allow_cloud)=if offset<prefix_len{(&read_only,false)}else{(r,cloud)};
            // Whatever this node changes depends on its condition still holding.
            objective.set_guard(node.when.as_ref().map(|when|->Result<_>{
                let probe=nodes.iter().find(|probe|probe.id==when.probe).context("missing condition probe")?;
                let fact=match &probe.step{
                    GraphStep::Check{route,check}=>coordinator::Fact::Check{workspace:workspace.to_owned(),request:Box::new(r.clone()),route:*route,check:check.clone()},
                    GraphStep::Browser{action}=>coordinator::Fact::Probe(action.clone()),
                    _=>anyhow::bail!("condition requires an observable fact"),
                };
                Ok(coordinator::Guard{fact,equals:when.equals})
            }).transpose()?);
            let result=execute_graph_step(workspace,cache,request,&node.step,page.as_deref_mut(),cancel,allow_cloud,objective,resolve);
            objective.set_guard(None);
            let result=result?;
            if offset<prefix_len{
                // A checkpoint may pause only on positive existence answers.
                ensure!(!objective.has_negative_existence(),"target absent");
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
        let (verified,skipped,calls)=run(None)?;
        ensure!(schedule.verified_stages(verified)==prefix_len&&skipped==0&&calls==0,
            "checkpoint prefix did not revalidate read-only");
        let boundary=coordinator::GraphBoundary::read_only(&node,verified)?;
        checkpoint.write(&path,&boundary,cancel)?;
        objective.checkpointed();
        println!("{}",json!({"event":"workflow_graph_paused","before":node,"verified_read_nodes":verified,
            "task_completed":false,"effects_pending":false}));
        return Ok(());
    }
    // Stages that share a page must see each other's effects, so one session
    // serves them all. A lone browser stage opens its own.
    let shares_page=if ordered.is_some(){
        let pages=nodes.iter().filter(|node|matches!(&node.step,GraphStep::Goal{route:Route::Browser,..}|GraphStep::Goal{source:Some(Route::Browser),..}
            |GraphStep::Check{route:Route::Browser,..}|GraphStep::Stage{stage:LocalStage::Intent{route:Route::Browser,..}})).count();
        browser||pages>1||nodes.iter().any(|node|matches!(&node.step,GraphStep::Check{route:Route::Browser,..}))
    }else{browser};
    let (_,skipped,model_calls)=if shares_page{
        #[cfg(any(target_os="linux",windows))]
        {
            let b=r.browser.as_ref().context("missing graph browser offer")?;
            // An explicit graph declares its own navigation.
            if ordered.is_none(){ensure!(consent(&format!("Open a disposable browser session for this workflow at {}?",b.origin),cancel)?,"browser session denied");}
            let mut result=None;
            crate::browser::workflow_session(&b.python,&b.origin,cancel,&mut |dispatch|{
                result=Some(run(Some(&mut Page{dispatch,opened:ordered.is_none(),location:None}))?);Ok(())
            })?;
            result.context("missing graph outcome")?
        }
        #[cfg(not(any(target_os="linux",windows)))]
        anyhow::bail!("graph browser session unavailable");
    }else{
        run(None)?
    };
    let verified=schedule.verified_stages(0);
    if let Some(ordered)=ordered{
        let complete=schedule.accepted();
        if ordered.completes_intent&&complete{objective.accept_original();}
        println!("{}",json!({"event":"workflow_stages_finished","verified_stages":verified,"planned_stages":nodes.len(),"skipped_stages":skipped,
            "stage_execution_verified":complete,"task_completed":false,"goal_verified":false,
            "model_calls":ordered.decomposition_calls+model_calls,"decomposition_model_calls":ordered.decomposition_calls,
            "elapsed_us":ordered.start.elapsed().as_micros()}));
    }else{
        println!("{}",json!({"event":"workflow_graph_finished","verified_nodes":verified,"skipped_nodes":skipped,
            "task_completed":false,"goal_verified":false,"model_calls":model_calls}));
    }
    Ok(())
}

fn execute_graph_step(workspace:&Path,cache:&Path,r:&RoutedRequest,step:&GraphStep,mut page:Option<&mut Page<'_>>,
    cancel:&Cancel,cloud:bool,objective:&Coordinator<'_>,resolve:&dyn Fn(&str)->Option<StageValue>)->Result<(usize,Option<StageValue>)>{
    use crate::browser::Action as B;
    let calls=cancel.planning_attempts();
    let used=||usize::from(cancel.planning_attempts().saturating_sub(calls));
    let mut goal=|route:Route,source,intent:&str|{
        let mut scoped=r.clone();
        scoped.intent=intent.to_owned();
        run_goal(workspace,cache,scoped,route,source,cancel,cloud,objective,page.as_deref_mut())
    };
    match step{
        GraphStep::Goal{route,source,intent}=>{goal(*route,*source,intent)?;return Ok((used(),None));}
        GraphStep::Stage{stage:LocalStage::Intent{route,intent}}=>{goal(*route,None,intent)?;return Ok((used(),None));}
        GraphStep::Stage{stage:LocalStage::Locate{query}}=>{
            #[cfg(windows)]
            {
                let window=r.desktop.as_ref().context("missing desktop scope")?.window.clone();
                let request=LocateRequest{window,query:query.clone(),visual_fallback:true,vision_region:None,auto_region:false,inventory_review:false,vision_invoke:None};
                ensure!(run_locate(request,false,cancel)?,"no unique local observation");
                return Ok((0,None));
            }
            #[cfg(not(windows))]
            {let _=query; anyhow::bail!("visual locate unavailable")}
        }
        GraphStep::Stage{stage:LocalStage::Transfer{..}}=>anyhow::bail!("a transfer stage must be scheduled as a file fill"),
        GraphStep::WorkspaceRead{path}=>{
            let (text,identity)=read_graph_source(workspace,path,cancel)?;
            return Ok((0,Some(StageValue::WorkspaceText{path:path.clone(),text,identity})));
        }
        GraphStep::VisualClick{query,witness,provider,require_skill,row_label}=>{
            #[cfg(windows)]
            return run_visual_click(workspace,cache,r,query,witness,*provider,*require_skill,row_label.as_deref(),None,cancel,objective).map(|calls|(calls,None));
            #[cfg(not(windows))]
            {let _=(query,witness,provider,require_skill,row_label); anyhow::bail!("visual input unavailable on this platform")}
        }
        GraphStep::Check{route,check}=>{
            let (what,shown)=match route{
                Route::Filesystem=>("Check whether this exact workspace name exists, to decide the condition",json!({"name":check.target})),
                Route::Browser=>("Compare this one labelled control on the selected page with an exact text, to decide the condition",
                    json!({"url":r.browser.as_ref().map(|browser|&browser.url),"condition":check})),
                Route::Desktop=>("Read this one labelled control in the selected Windows application, to decide the condition",
                    json!({"window":r.desktop.as_ref().map(|desktop|&desktop.window),"condition":check})),
            };
            objective.review(Permission::Observe,&format!("{what}? It is checked again right before any change it governs. {}",
                crate::approval::display_json(&shown)?))?;
            if let (Route::Browser,Some(page))=(route,page.as_deref_mut()){
                if !page.opened{goal_agent::open_page(r.browser.as_ref().context("graph browser scope missing")?,page,&|prompt|objective.review(Permission::Observe,prompt))?;}
            }
            let holds=observe_check(workspace,r,*route,check,page.map(|page|&mut *page.dispatch as &mut coordinator::Dispatch<'_>),cancel)?;
            objective.observe();
            return Ok((0,Some(StageValue::Predicate(holds))));
        }
        _=>{}
    }
    let page=page.context("graph browser session unavailable")?;
    if !page.opened{
        goal_agent::open_page(r.browser.as_ref().context("graph browser scope missing")?,page,&|prompt|objective.review(Permission::Observe,prompt))?;
    }
    let dispatch:&mut dyn FnMut(&B)->Result<Value>=&mut *page.dispatch;
    match step{
        GraphStep::Browser{action}=>{
            ensure!(consent(&format!("Approve exact browser workflow action? {}",crate::approval::display_json(action)?),cancel)?,"graph browser action denied");
            let mutation=action.can_mutate();
            if mutation{objective.recheck(Some(&mut *dispatch))?;}
            let reply=Coordinator::verified_mutation(Some(objective).filter(|_|mutation),||dispatch(action))?;
            let probe=if matches!(action,B::ProbeText{..}) {Some(reply["matched"].as_bool().context("missing independently observed probe result")?)}else{None};
            Ok((0,probe.map(StageValue::Predicate)))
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
            goal_agent::save_verified_output(workspace,&r.intent,path,&text,objective,||{
                let current=read_graph_browser(b,&selector,dispatch)?;
                objective.recheck(Some(&mut *dispatch))?;
                Ok(current)
            })?;
            Ok((0,None))
        }
        GraphStep::FileToBrowser{source,selector}=>{
            let (value,identity)=read_graph_source(workspace,source,cancel)?;
            fill_graph_text(workspace,r,source,&value,identity,selector,dispatch,cancel,objective)?;
            Ok((0,None))
        }
        _=>anyhow::bail!("graph step has no executor"),
    }
}

/// Whether a condition holds right now, from a fresh observation.
fn observe_check(workspace:&Path,r:&RoutedRequest,route:Route,check:&StageCheck,page:Option<&mut coordinator::Dispatch<'_>>,cancel:&Cancel)->Result<bool>{
    match route{
        Route::Filesystem=>{
            let action=Action::Exists{path:check.target.clone()};
            let scope=Workspace::open(workspace)?;
            let policy=Policy{mode:Mode::TrustedWorkspace,desktop:false,cloud:false,cache:false};
            let mut run=Run{w:&scope,policy,cancel,dispatches:0,recoveries:0,reviewed:false};
            Ok(run.try_action(&action,true)?["exists"]==true)
        }
        Route::Desktop=>{
            #[cfg(windows)]
            {
                let offer=r.desktop.as_ref().context("missing desktop scope")?;
                let expected=check.expected.as_deref().context("missing condition text")?;
                native_objective::observe_text(offer,&check.target,cancel).map(|text|text==expected||state_word(expected).is_some_and(|on|text==if on{"1"}else{"0"}))
            }
            #[cfg(not(windows))]
            {let _=r; anyhow::bail!("desktop conditions require Windows")}
        }
        Route::Browser=>{
            use crate::browser::Action as B;
            let dispatch=page.context("the condition's page is unavailable")?;
            let expected=check.expected.clone().context("missing condition text")?;
            let controls:Vec<BrowserControl>=serde_json::from_value(dispatch(&B::InspectControls{terms:vec![],values:false})?["controls"].clone())?;
            let mut matches=controls.iter().filter(|control|same_label(&control.label,&check.target));
            let control=matches.next().context("condition label is absent from the selected page")?;
            ensure!(matches.next().is_none(),"condition label is ambiguous on the selected page");
            Ok(match control.kind{
                ControlKind::Text=>{
                    dispatch(&B::Read{id:control.selector.clone(),expected:control.text.clone()})?;
                    control.text==expected
                }
                ControlKind::Edit|ControlKind::Select=>dispatch(&B::ProbeValue{id:control.selector.clone(),
                    expected:control.option_value(&expected).unwrap_or(&expected).to_owned()})?["matched"]
                    .as_bool().context("missing condition probe result")?,
                ControlKind::Checkbox=>control.checked==Some(state_word(&expected).context("a checkbox is either ticked or not")?),
                ControlKind::Button=>anyhow::bail!("a button has no state to compare"),
            })
        }
    }
}
/// A date or time as a page's own picker stores it. Digits that could be read
/// as day-month or month-day are refused rather than guessed.
fn typed_value(format:&str,given:&str)->Result<String>{
    const MONTHS:[&str;12]=["jan","feb","mar","apr","may","jun","jul","aug","sep","oct","nov","dec"];
    let given=given.trim();
    let parts:Vec<&str>=given.split(|c:char|!c.is_alphanumeric()).filter(|part|!part.is_empty()).collect();
    let number=|part:&str|part.trim_end_matches(|c:char|c.is_ascii_alphabetic()).parse::<u32>().ok();
    let build=|year:u32,month:u32,day:u32|((1000..=9999).contains(&year)&&(1..=12).contains(&month)&&(1..=31).contains(&day)).then(||format!("{year:04}-{month:02}-{day:02}"));
    let value=match format{
        "date"=>match parts.as_slice(){
            [a,b,c]=>{
                let month=|part:&str|MONTHS.iter().position(|name|part.len()>=3&&part.to_lowercase().starts_with(name)).map(|at|at as u32+1);
                if let (Some(day),Some(month),Some(year))=(number(a),month(b),number(c)){build(year,month,day)}
                else if let (Some(month),Some(day),Some(year))=(month(a),number(b),number(c)){build(year,month,day)}
                else if a.len()==4{number(a).zip(number(b)).zip(number(c)).and_then(|((year,month),day)|build(year,month,day))}
                else{number(a).zip(number(b)).zip(number(c)).and_then(|((first,second),year)|
                    if first==second||first>12{build(year,second,first)}else if second>12{build(year,first,second)}else{None})}
            }
            _=>None,
        },
        "time"=>{
            let lower=given.to_lowercase();
            let (evening,morning)=(lower.ends_with("pm"),lower.ends_with("am"));
            let digits=lower.trim_end_matches(['a','p','m',' ','.']);
            let mut pieces=digits.split(':');
            let hour=pieces.next().and_then(|part|part.trim().parse::<u32>().ok());
            let minute=pieces.next().map_or((evening||morning).then_some(0),|part|part.trim().parse::<u32>().ok());
            hour.zip(minute).filter(|(hour,minute)|*minute<60&&if evening||morning{(1..=12).contains(hour)}else{*hour<24})
                .map(|(hour,minute)|format!("{:02}:{minute:02}",if evening{hour%12+12}else if morning{hour%12}else{hour}))
        }
        "number"=>given.replace(',',"").parse::<f64>().ok().map(|_|given.replace(',',"")),
        _=>Some(given.to_owned()),
    };
    value.with_context(||format!("{given:?} is not an unambiguous {format}"))
}
/// A switch described in words: "ticked", "off".
fn state_word(text:&str)->Option<bool>{
    match text.to_lowercase().as_str(){
        "ticked"|"checked"|"on"|"enabled"|"selected"|"yes"=>Some(true),
        "unticked"|"unchecked"|"off"|"disabled"|"no"=>Some(false),
        _=>None,
    }
}
fn same_label(left:&str,right:&str)->bool{wording::plain_label(left).eq_ignore_ascii_case(wording::plain_label(right))}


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
        controls:serde_json::from_value(dispatch(&B::InspectControls{terms:vec![],values:false})?["controls"].clone())?};
    let expected=q.controls.iter().find(|control|control.selector==selector)
        .context("graph browser read selector is not live")?.text.clone();
    let read=B::Read{id:selector.into(),expected:expected.clone()};
    validate_browser_steps(&q,std::slice::from_ref(&read))?;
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
    objective:&Coordinator<'_>)->Result<()>{
    use crate::browser::Action as B;
    validate_file_fill(r,path,selector)?;
    let origin=r.browser.as_ref().context("transfer requires a browser scope")?.origin.clone();
    let scope=Workspace::open(workspace)?;
    ensure!(scope.identity()?==identity,"graph transfer workspace identity changed");
    let policy=Policy{mode:Mode::TrustedWorkspace,desktop:false,cloud:false,cache:false};
    let read=Action::Read{path:path.into()};
    ensure!(consent("Inspect live controls in the selected browser document?",cancel)?,"graph browser inspection denied");
    let observation=dispatch(&B::InspectControls{terms:vec![],values:false})?;
    let q=BrowserQuery{intent:"Transfer approved local text literally".into(),origin,
        controls:serde_json::from_value(observation["controls"].clone())?};
    let fill=B::Fill{id:selector.into(),value:value.into()};
    validate_browser_steps(&q,std::slice::from_ref(&fill))?;
    ensure!(consent(&format!("Approve exact browser fill in the pinned document? {}",crate::approval::display_json(&fill)?),cancel)?,"graph transfer denied");
    ensure!(worker::action(&scope,policy,&read,cancel)?["text"].as_str()==Some(value),"graph transfer source changed");
    objective.recheck(Some(&mut *dispatch))?;
    Coordinator::verified_mutation(Some(objective),||dispatch(&fill))?;
    Ok(())
}

#[cfg(windows)]
fn run_visual_click(workspace:&Path,cache:&Path,r:&RoutedRequest,query:&str,witness:&str,
    provider:VisualProvider,require_skill:bool,row_label:Option<&str>,bound:Option<(&crate::semantic::Window,u64)>,cancel:&Cancel,
    objective:&Coordinator<'_>)->Result<usize>{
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
        if click{objective.recheck(None)?;}
        Coordinator::verified_mutation(Some(objective).filter(|_|click),||{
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
    if a.first().is_some_and(|x|x=="--operator-objective"){
        ensure!(a.len()==3||a.len()==4&&a[3]=="--cloud","usage: adaptive --operator-objective WORKSPACE CACHE [--cloud]");
        let cancel=coordinator::objective_cancel()?;
        crate::engine::install_cli_signal_handler(&cancel)?;
        let raw=crate::approval::read_frame(16384,&cancel).context("invalid operator task frame")?;
        return operator_objective_cli(Path::new(&a[1]),Path::new(&a[2]),&raw,a.len()==4,&cancel);
    }
    if a.first().is_some_and(|x|x=="--operator-live"){
        ensure!(a.len()==2&&a[1]=="--cloud","usage: adaptive --operator-live --cloud");
        ensure!(std::env::var("OPENDIVE_OPERATOR_PROTOCOL").as_deref()==Ok("2"),"Live requires the session-bound Workbench protocol");
        let cancel=Cancel::default();
        crate::engine::install_cli_signal_handler(&cancel)?;
        let raw=crate::approval::read_frame(16384,&cancel).context("invalid Live request frame")?;
        return live::cli(&raw,&cancel);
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
    if a.first().is_some_and(|x|x=="--workflow"||x=="--operator-workflow"){return workflow_cli(&a);}
    if a.first().is_some_and(|x|x=="--trusted-desktop"){
        #[cfg(windows)]
        return desktop_cli(&a);
        #[cfg(not(windows))]
        anyhow::bail!("adaptive desktop mutation currently Windows-only");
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
    run_workspace(Path::new(&a[1]),Path::new(&a[2]),request,cloud,&cancel,None,None).map(|_| ())
}
const SCOPES:[&str;7]=["filesystem","browser","desktop","desktop_source","public_research","launch_app","discover_app"];

/// How much one review covers. The single-surface names predate the general
/// objective plan and keep their narrower preconditions.
fn confirmation_policy(name:Option<&Value>,mode:&str,selected:&[&str])->Result<Confirmation>{
    let name=match name{None=>"strict",Some(value)=>value.as_str().context("invalid objective confirmation policy")?};
    let only=|scope:&str|mode=="goal"&&selected==[scope];
    match name{
        "strict"=>return Ok(Confirmation::Strict),
        "workspace_plan"=>ensure!(mode=="task","workspace plan review requires a workspace task"),
        "browser_plan"=>ensure!(only("browser"),"browser plan review requires one selected browser document"),
        "native_plan"=>ensure!(only("desktop"),"native plan review requires one selected Windows application"),
        "objective_plan"=>ensure!(matches!(mode,"goal"|"task")&&selected.iter().all(|scope|matches!(*scope,"filesystem"|"browser"|"desktop")),
            "objective plan review covers the selected workspace, page and window only"),
        "objective"=>{
            ensure!(matches!(mode,"goal"|"task")&&selected.iter().all(|scope|matches!(*scope,"filesystem"|"browser"|"desktop")),
                "objective authorization covers the selected workspace, page and window only");
            ensure!(std::env::var("OPENDIVE_OPERATOR_PROTOCOL").as_deref()==Ok("2"),"objective authorization requires the session-bound Workbench protocol");
            return Ok(Confirmation::Instructed);
        }
        _=>anyhow::bail!("invalid objective confirmation policy"),
    }
    ensure!(std::env::var("OPENDIVE_OPERATOR_PROTOCOL").as_deref()==Ok("2"),"scoped plan review requires the session-bound Workbench protocol");
    Ok(Confirmation::Scoped)
}

/// Run one instruction from the command line or a voice transcript through the
/// objective lifecycle. Without `execute` it stops after showing its plan.
pub fn instruction(workspace:&Path,cache:Option<&Path>,intent:&str,read_only:bool,execute:bool,cancel:&Cancel)->Result<()>{
    ensure!(cfg!(feature="model"),"model feature not enabled");
    let cancel=coordinator::limited(cancel.clone())?;
    let temporary=if cache.is_none(){Some(tempfile::tempdir()?)}else{None};
    let store=cache.or(temporary.as_ref().map(|directory|directory.path())).context("missing cache")?;
    let objective=Coordinator::new(intent.to_owned(),vec!["workspace"],&cancel)?.with_confirmation(Confirmation::Scoped).with_limits(read_only,!execute);
    let result=(||{
        objective.authorize_objective(&json!({"workspace":workspace,"read_only":read_only,"plan_only":!execute}),Some(workspace)).context("network consent denied")?;
        if cache.is_some(){objective.remember_plans(workspace,store,&json!(["workspace"]),true)?;}
        let learn=cache.is_some()&&execute;
        let request=json!({"kind":"natural","intent":intent,"learn":learn,"use_skills":cache.is_some()});
        run_operator_objective("task",workspace,store,request,true,&cancel,&objective)?;
        if learn{objective.learn_plan()?;}
        ensure!(!execute||objective.intent_verified(),"the instruction was not completed and verified");
        Ok(())
    })();
    objective.finish(result)
}

fn operator_objective_cli(workspace:&Path,cache:&Path,raw:&[u8],cloud:bool,cancel:&Cancel)->Result<()>{
    let mut request:Value=serde_json::from_slice(raw)?;
    let object=request.as_object_mut().context("objective request must be an object")?;
    let mode=object.remove("mode").context("objective mode is required")?;
    let mode=mode.as_str().context("invalid Workbench mode")?;
    let policy=object.remove("confirmation");
    let whole_objective=matches!(policy.as_ref().and_then(Value::as_str),Some("objective_plan"|"objective"));
    let selected=SCOPES.into_iter().filter(|key|object.contains_key(*key)).collect::<Vec<_>>();
    let confirmation=confirmation_policy(policy.as_ref(),mode,&selected)?;
    let intent=object.get("intent").and_then(Value::as_str).context("objective intent missing")?.to_owned();
    let flag=|name:&str,default:bool|object.get(name).and_then(Value::as_bool).unwrap_or(default);
    let (learn,reuse)=(flag("learn",false),flag("use_skills",true));
    let scopes=if mode=="discover"&&cfg!(windows){vec!["workspace","installed_application_discovery"]}
        else if selected.is_empty(){vec!["workspace"]}else{selected};
    let objective=Coordinator::new(intent,scopes.clone(),cancel)?.with_confirmation(confirmation);
    let result=(||{
        if whole_objective{
            let local=mode=="task"||scopes.contains(&"filesystem");
            let shown=scopes.iter().map(|scope|(*scope,request.get(*scope))).collect::<BTreeMap<_,_>>();
            objective.authorize_objective(&json!(shown),local.then_some(workspace))?;
        }
        if cloud&&matches!(mode,"goal"|"task"){
            objective.remember_plans(workspace,cache,&json!(scopes),reuse)?;
            objective.open_journal(cache,&json!([scopes,workspace,request.pointer("/browser/url"),request.pointer("/desktop/label")]))?;
        }
        run_operator_objective(mode,workspace,cache,request,cloud,cancel,&objective)?;
        objective.close_journal();
        if learn{objective.learn_plan()?;}
        Ok(())
    })();
    objective.finish(result)
}

fn run_operator_objective(mode:&str,workspace:&Path,cache:&Path,raw:Value,cloud:bool,cancel:&Cancel,
    objective:&Coordinator<'_>)->Result<()>{
    match mode{
        "discover"=>{
            ensure!(cloud&&cfg!(feature="model"),"automatic discovery requires explicit --cloud");
            #[derive(Deserialize)]
            #[serde(deny_unknown_fields)]
            struct Input{intent:String,#[serde(default)] learn:bool,#[serde(default)] checkpoint:Option<coordinator::DiscoveryCheckpoint>}
            let input:Input=serde_json::from_value(raw)?;
            ensure!(objective.intent()==input.intent,"objective intent changed");
            coordinator::discover(workspace,cache,input.learn,input.checkpoint,objective)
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
            let request:RoutedRequest=serde_json::from_value(raw)?;
            ensure!(request.stages.is_none()&&request.graph.is_none(),"use the workflow entry point for an explicit graph");
            let query=request.query()?;
            // One scope still needs the splitter when a fact decides what runs.
            if let Some(route)=query.local_route()?.filter(|_|!wording::conditional(&request.intent)){
                return run_goal(workspace,cache,request,route,None,cancel,cloud,objective,None);
            }
            run_workflow_request(workspace,cache,request,cloud,cancel,None,"",objective)
        }
        "route"=>{
            let request:RoutedRequest=serde_json::from_value(raw)?;
            ensure!(request.stages.is_none()&&request.graph.is_none()&&request.desktop_source.is_none()
                &&request.filesystem.as_ref().is_none_or(|f|!f.model_recovery),"operator route requires one bounded intent");
            let query=request.query()?;
            if query.offers.len()>1&&explicit_objective_stages(&query).is_some(){
                return run_workflow_request(workspace,cache,request,cloud,cancel,None,"",objective);
            }
            ensure!(!wording::conditional(&request.intent),"a condition needs objective planning; nothing was changed");
            let route=query.local_route()?.context("operator route requires one selected scope")?;
            run_goal(workspace,cache,request,route,None,cancel,cloud,objective,None)
        }
        "task"=>{
            let request:Request=serde_json::from_value(raw)?;
            let Request::Natural{intent,learn,use_skills,model_recovery:false,initial_plan:None}=&request else{
                anyhow::bail!("operator task requires a natural intent");
            };
            if wording::conditional(intent){
                ensure!(cloud&&cfg!(feature="model"),"a condition needs objective planning; nothing was changed");
                let request=RoutedRequest{intent:intent.clone(),learn:*learn,use_skills:*use_skills,browser:None,desktop:None,desktop_source:None,
                    filesystem:Some(FilesystemOffer{label:"Selected workspace".into(),model_recovery:false}),stages:None,graph:None};
                return run_workflow_request(workspace,cache,request,cloud,cancel,None,"",objective);
            }
            run_workspace(workspace,cache,request,cloud,cancel,Some(objective),None).map(|_|())
        }
        _=>anyhow::bail!("unsupported Workbench objective mode"),
    }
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

/// Which reviewed requirement each step serves, in order. One requirement may
/// need several steps, and one that only protects something needs none.
fn assign_workspace_steps(requirements:&[coordinator::AcceptanceRequirement],steps:&[Action],names:&[String])->Result<Vec<usize>>{
    use coordinator::AcceptanceKind;
    let serves=|action:&Action,index:usize|->bool{
        let Some(path)=action.path() else{return false;};
        let requirement=&requirements[index];
        let answer=matches!(requirement.kind,AcceptanceKind::Answer|AcceptanceKind::Quotation);
        let kind=match action{
            Action::List{..}|Action::Exists{..}=>requirement.kind==AcceptanceKind::Answer,
            Action::Read{..}=>answer&&names.iter().any(|name|name==path),
            Action::Create{..}=>requirement.kind==AcceptanceKind::Other||requirement.destination.as_deref()==Some(path),
            Action::Mkdir{..}=>requirement.kind==AcceptanceKind::Other,
            _=>false,
        };
        // Names that sibling steps handle do not make this one ambiguous.
        let rivals:Vec<String>=names.iter().filter(|name|name.as_str()==path||!steps.iter().any(|step|step.path()==Some(name.as_str()))).cloned().collect();
        kind&&(path=="."&&matches!(action,Action::List{..})||workspace_targets::binds(&requirement.excerpt,path,&rivals,answer))
    };
    let mut owners=Vec::with_capacity(steps.len());
    let mut current=0;
    for (at,action) in steps.iter().enumerate(){
        let found=(current..requirements.len()).find(|&index|serves(action,index))
            .with_context(||format!("workspace target of step {} is absent or ambiguous in its original requirement",at+1))?;
        owners.push(found);
        current=found;
    }
    let live:Vec<&str>=names.iter().map(String::as_str).collect();
    for (index,requirement) in requirements.iter().enumerate(){
        ensure!(owners.contains(&index)||requirement.kind==AcceptanceKind::Other&&wording::only_protects(&requirement.excerpt,&live,&["workspace"]),
            "workspace plan does not cover every reviewed requirement");
    }
    Ok(owners)
}

/// Read every requirement against all the steps that serve it.
fn workspace_readings(requirements:&[coordinator::AcceptanceRequirement],steps:&[Action],owners:&[usize],names:&[String])->Result<Vec<(Vec<String>,wording::Reading)>>{
    let live=names.iter().map(String::as_str).collect::<Vec<_>>();
    requirements.iter().enumerate().map(|(index,requirement)|{
        let acts=steps.iter().zip(owners).filter(|(_,owner)|**owner==index).map(|(step,_)|workspace_act(step)).collect::<Result<Vec<_>>>()?;
        Ok((acts.iter().map(coordinator::describe).collect(),wording::account(&requirement.excerpt,&acts,&live,&["workspace"])))
    }).collect()
}

pub(crate) fn validate_workspace_plan(query:&crate::skills::SkillQuery,plan:&Plan)->Result<()>{
    plan.validate()?;
    let mut destinations=BTreeSet::new();
    for action in &plan.steps{
        let path=action.path().context("workspace plan cannot dispatch a desktop action")?;
        ensure!(!path.contains('/')&&path.len()<=256,"workspace plan requires an exact root target");
        ensure!(!action.writes()||path!="."&&destinations.insert(path),"file creation does not match the reviewed requirement");
    }
    let owners=assign_workspace_steps(&query.workspace_requirements,&plan.steps,&query.root_names)?;
    for (_,reading) in workspace_readings(&query.workspace_requirements,&plan.steps,&owners,&query.root_names)?{
        match reading{
            wording::Reading::Refused(reason)=>anyhow::bail!("{reason}"),
            wording::Reading::Missing(name)=>anyhow::bail!("the plan leaves part of the request undone: {name}"),
            _=>{}
        }
    }
    Ok(())
}

fn workspace_act(action:&Action)->Result<wording::Act<'_>>{
    use wording::{Act,Kind};
    Ok(match action{
        Action::Create{path,text}=>Act{kind:Kind::Create,label:path,value:Some(text)},
        Action::Mkdir{path}=>Act{kind:Kind::Create,label:path,value:None},
        Action::Read{path}=>Act{kind:Kind::ReadFile,label:path,value:None},
        Action::Exists{path}=>Act{kind:Kind::Exists,label:path,value:None},
        Action::List{path}=>Act{kind:Kind::List,label:path,value:None},
        _=>anyhow::bail!("unsupported workspace action"),
    })
}

fn workspace_retry(cancel:&Cancel)->Result<()>{
    ensure!(consent(&format!("Request one corrected workspace proposal from {} using the same approved metadata?",
        crate::planner::planning_destination()?),cancel)?,"workspace planning retry denied");
    Ok(())
}

fn run_workspace(workspace:&Path,cache:&Path,request:Request,cloud:bool,cancel:&Cancel,
    objective:Option<&Coordinator<'_>>,mut page:Option<&mut Page<'_>>)->Result<usize>{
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
    let authority=objective.filter(|state|state.scoped_review())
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
    let mut owners=Vec::new();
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
                    ensure!(!state.is_read_only()||contract.read_only(),"this request changes something, but it may only read");
                    q.workspace_requirements=contract.requirements().to_vec();
                    reviewed_contract=Some(contract);
                }
                let memory=objective.and_then(Coordinator::memory);
                let mut planning=Planning::single(cancel,"initial",memory);
                let (q,proposal)=planning.propose(q,Exchange{
                    disclose:&|q|match authority.as_ref().zip(objective){
                        Some((authority,state))=>authority.check_disclosure(state,&intent),
                        None=>{
                            ensure!(consent(&format!("Send this instruction, exact root names and structural skills to {}? {}",
                                crate::planner::planning_destination()?,crate::approval::display_json(q)?),cancel)?,"model consent denied");
                            Ok(())
                        }
                    },
                    retry:&||{
                        workspace_retry(cancel)?;
                        authority.as_ref().zip(objective).map_or(Ok(()),|(authority,state)|authority.check_disclosure(state,&intent))
                    },
                    refresh:None,ask:&mut |q,repair,_|worker::skill_cloud(q,cancel,repair),abstained:&|_|false,
                    shape:Some(&|_|json!("workspace")),valid:&|q,proposal|crate::skills::validate_skill_proposal(q,proposal).map(|_|()),
                })?;
                let calls=planning.calls();
                // A stored skill handle means nothing to a later objective.
                if let Some(memory)=memory.filter(|_|matches!(proposal,crate::skills::SkillProposal::Reuse{..})){memory.forget();}
                let p=session.materialize(&q,&proposal)?.context("model abstained; no action")?;
                let source=if matches!(proposal,crate::skills::SkillProposal::Reuse{..}){"model_skill"}else{"model_plan"};
                (p,source,calls)
            };
            ensure!(p.steps.len()<=MAX_GOALS,"adaptive goal budget");
            if let Some((state,contract))=objective.zip(reviewed_contract.as_ref()){
                policy.preflight(&p)?;
                // Words the plan does not account for are resolved before anything changes.
                owners=assign_workspace_steps(contract.requirements(),&p.steps,&names)?;
                for (requirement,(performed,reading)) in contract.requirements().iter().zip(workspace_readings(contract.requirements(),&p.steps,&owners,&names)?){
                    match reading{
                        wording::Reading::Full=>{}
                        wording::Reading::Open(phrases)=>state.explain(&requirement.excerpt,performed,phrases)?,
                        other=>anyhow::bail!("the plan does not match its requirement: {other:?}"),
                    }
                }
                if authority.is_none(){
                    let bindings=owners.iter().map(|owner|&contract.requirements()[*owner]).zip(&p.steps).collect::<Vec<_>>();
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
    // A rerun, or an instruction already carried out, finds its result in place.
    let mut present=BTreeSet::new();
    if reviewed_contract.is_some(){
        for (index,step) in plan.steps.iter().enumerate(){
            let (Action::Create{path,..}|Action::Mkdir{path})=step else{continue;};
            if !names.contains(path){continue;}
            let same=match step{
                Action::Create{text,..}=>run.call(&Action::Read{path:path.clone()}).is_ok_and(|found|found["text"].as_str()==Some(text)),
                _=>run.call(&Action::List{path:path.clone()}).is_ok(),
            };
            ensure!(same,"{path} already exists with different contents; it was not changed");
            println!("{}",json!({"event":"effect_already_present","step":index+1,"path":path}));
            present.insert(index);
        }
    }
    if objective.is_some_and(Coordinator::is_preview){
        println!("{}",json!({"event":"planned","source":source,"plan":plan,"model_calls":model_calls,"executed":false}));
        return Ok(model_calls);
    }
    let scoped_plan=authority.as_ref().map(|authority|
        authority.authorize_plan(&plan,reviewed_contract.as_ref().map(|contract|(contract.requirements(),owners.as_slice())))).transpose()?;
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
                if action.writes()&&!present.contains(&i){
                    state.recheck(page.as_deref_mut().map(|page|&mut *page.dispatch as &mut coordinator::Dispatch<'_>))?;
                    state.dispatch_mutation()?;
                }
            }
            cancel.check()?;
            let attempt=if present.contains(&i){
                // Read it again, so what is reported is the state right now.
                match &action{
                    Action::Create{path,..}=>run.check(&action,Value::Null,false).map(|_|json!({"already_present":path})),
                    Action::Mkdir{path}=>run.call(&Action::List{path:path.clone()}).map(|_|json!({"already_present":path})),
                    _=>unreachable!("only creations can already be present"),
                }
            }else{run.try_action(&action,allow_negative||reviewed_contract.is_some())};
            cancel.check()?; // Cancelled/denied operations never recover.
            match attempt{
                Ok(value)=>{
                    println!("{}",json!({"event":"verified_step","step":i+1,"action":action,
                        "observation_sha256":hash(&value)?,"attempt":tried.len()}));
                    if let Some(objective)=objective{
                        if action.writes()&&!present.contains(&i){objective.verify_mutation();}
                        if let Some(contract)=reviewed_contract.as_ref(){
                            // Every step of a requirement must hold before it counts.
                            if owners.get(i+1)!=Some(&owners[i]){objective.accept_evidence(contract,&[u8::try_from(owners[i]+1)?])?;}
                            if i+1==owners.len(){
                                let kept:Vec<u8>=(0..contract.requirements().len()).filter(|index|!owners.contains(index)).map(|index|index as u8+1).collect();
                                objective.accept_evidence(contract,&kept)?;
                            }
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
                        let mut planning=Planning::single(cancel,"recovery",None);
                        let (q,proposal)=planning.propose(q,Exchange{
                            disclose:&|q|{
                                ensure!(consent(&format!("Send exact recovery request and before/after root names to {}? {}",
                                    crate::planner::planning_destination()?,crate::approval::display_json(q)?),cancel)?,"recovery model consent denied");
                                Ok(())
                            },
                            retry:&||workspace_retry(cancel),refresh:None,ask:&mut |q,repair,_|worker::recovery_cloud(q,cancel,repair),
                            abstained:&|_|false,shape:None,valid:&|_,_|Ok(()),
                        })?;
                        model_calls+=planning.calls();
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
        "model_calls":model_calls,"recoveries":run.recoveries,"dispatches":run.dispatches,
        "learned":learned,"elapsed_us":start.elapsed().as_micros()}));
    Ok(model_calls)
}
#[cfg(test)]
mod tests{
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
    fn an_offered_scope_is_unique_and_only_a_lone_offer_is_implied(){
        let q=RouteQuery{intent:"Inspect the current report".into(),offers:vec![RouteOffer{route:Route::Filesystem,label:"Report files".into()}]};
        assert_eq!(q.local_route().unwrap(),Some(Route::Filesystem));
        let mut multi=q.clone();multi.offers.push(RouteOffer{route:Route::Browser,label:"Report form".into()});
        assert!(multi.local_route().unwrap().is_none());
        multi.offers.push(multi.offers[0].clone());assert!(multi.validate().is_err());
    }
    #[test]
    fn dates_and_times_convert_only_when_unambiguous(){
        for (format,given,value) in [("date","2026-12-30","2026-12-30"),("date","30 December 2026","2026-12-30"),("date","Dec 30, 2026","2026-12-30"),
            ("date","30/12/2026","2026-12-30"),("date","12/30/2026","2026-12-30"),("date","1st Mar 2027","2027-03-01"),("time","5:30 pm","17:30"),
            ("time","12 am","00:00"),("time","09:05","09:05"),("number","1,250","1250"),("","as is","as is")]{
            assert_eq!(super::typed_value(format,given).unwrap(),value,"{given}");
        }
        for (format,given) in [("date","05/06/2026"),("date","asha"),("date","32 Jan 2026"),("time","25:00"),("time","noon"),("number","many")]{
            assert!(super::typed_value(format,given).is_err(),"{given}");
        }
    }

    #[test]
    fn only_complete_literal_commands_bypass_an_objective(){
        assert!(literal_control_request(Route::Browser,r#"fill "A" with "b"; read "C""#));
        assert!(literal_control_request(Route::Browser,r#"fill "A" with the contents of "b.txt" then check "D""#));
        assert!(literal_control_request(Route::Desktop,r#"select "Tab""#));
        for (route,intent) in [(Route::Browser,r#"fill "A" with "b" and submit"#),(Route::Browser,"Read the status"),
            (Route::Desktop,r#"read "A""#),(Route::Desktop,r#"fill "A" with the contents of "b.txt""#)]{
            assert!(!literal_control_request(route,intent),"{intent}");
        }
    }
    #[test]
    fn one_review_covers_only_scopes_it_can_enforce(){
        assert!(confirmation_policy(None,"goal",&["public_research"]).unwrap()==Confirmation::Strict);
        for (name,mode,scopes) in [("workspace_plan","goal",vec!["filesystem"]),("browser_plan","goal",vec!["browser","filesystem"]),
            ("native_plan","goal",vec!["browser"]),("objective_plan","goal",vec!["browser","public_research"]),
            ("objective_plan","discover",vec![]),("everything","goal",vec!["browser"])]{
            assert!(confirmation_policy(Some(&json!(name)),mode,&scopes).is_err(),"{name}");
        }
    }
    #[test]
    fn desktop_proposals_bind_local_state_and_reject_ungrounded_actions(){
        let q:DesktopQuery=serde_json::from_value(json!({"intent":"Set title and enable option","controls":[
            {"id":1,"selector":{"role":50004,"automation_id":"title","name":"Title"},"capability":"edit","checked":null},
            {"id":2,"selector":{"role":50002,"automation_id":"option","name":"Option"},"capability":"toggle","checked":false}
        ]})).unwrap();
        let old=vec!["PRIVATE_CURRENT_TEXT".into(),"0".into()];
        let p=[DesktopStep::SetValue{id:1,value:"New".into()},DesktopStep::Toggle{id:2,value:true}];
        let r=materialize_desktop(&q,&old,&p).unwrap();
        assert!(!serde_json::to_string(&q).unwrap().contains("PRIVATE_CURRENT_TEXT"));
        assert!(serde_json::to_string(&r).unwrap().contains("PRIVATE_CURRENT_TEXT"));
        for bad in [DesktopStep::SetValue{id:3,value:"X".into()},DesktopStep::SetValue{id:2,value:"X".into()},
            DesktopStep::Toggle{id:2,value:false},DesktopStep::Toggle{id:1,value:true}]{
            assert!(validate_desktop_steps(&q,&[bad]).is_err());
        }
        assert!(materialize_desktop(&q,&old,&[]).is_err());
    }
    #[test]
    fn browser_proposals_require_observed_capabilities(){
        use crate::browser::Action as A;
        let q:BrowserQuery=serde_json::from_value(json!({"intent":"Fill the title, select blue","origin":"http://127.0.0.1:8080","controls":[
            {"selector":"dom_id:title","kind":"edit","label":"Title","text":"","options":[],"checked":null},
            {"selector":"dom_id:color","kind":"select","label":"Color","text":"","options":["blue","red"],"checked":null},
            {"selector":"dom_id:status","kind":"text","label":"","text":"Ready","options":[],"checked":null}
        ]})).unwrap();
        let good=[A::Fill{id:"dom_id:title".into(),value:"New".into()},A::Select{id:"dom_id:color".into(),value:"blue".into()}];
        assert!(validate_browser_steps(&q,&good).is_ok());
        for bad in [A::Fill{id:"dom_id:password".into(),value:"New".into()},A::Fill{id:"dom_id:status".into(),value:"New".into()},
            A::Select{id:"dom_id:color".into(),value:"invented".into()},A::Read{id:"dom_id:status".into(),expected:"invented".into()},
            A::Activate{id:"dom_id:title".into(),verify_id:"dom_id:status".into(),expected:"Ready".into()}]{
            assert!(validate_browser_steps(&q,&[bad]).is_err());
        }
        assert!(validate_browser_steps(&q,&[]).is_err());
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
        assert!(matches!(local_desktop_proposal(&d).unwrap(),Some(steps) if steps.len()==1));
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
