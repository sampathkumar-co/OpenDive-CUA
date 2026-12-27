//! One bounded local batch, with no model callbacks, implicit approvals or replay.
use super::{PinMode,Action,Plan,RouteCapability,browser_scope,read_session_frame};
use crate::{desktop_goal::{self,Goal},engine::{self,Cancel},permissions::{self,Session},
    policy::{Mode,Policy},worker::PersistentDesktop};
use anyhow::{ensure,Context,Result};
use serde::Deserialize;
use serde_json::{json,Value};
use std::io::Write;

#[derive(Deserialize)]
#[serde(try_from="Request")]
struct Batch {
    steps: Vec<Step>,
    final_checks: Vec<FinalCheck>,
    api_checks: usize,
}

// Batch-wide surfaces describe where equivalent controls may be sought.
// They never convey broker permissions. Validate every compiled step using
// the same policy, origin, budget, activation and visual gates as raw steps.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    steps: Option<Vec<Step>>,
    #[serde(default)] final_checks: Vec<FinalCheck>,
    scope: Option<Surfaces>,
    page: Option<Page>,
    outcomes: Option<Vec<Outcome>>,
    #[serde(default)] api_checks: Vec<ApiCheck>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Surfaces {
    desktop: Option<crate::semantic::UiaPageRequest>,
    #[serde(default)] browser: bool,
    #[serde(default)] allow_visual: bool,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Page { url:String, expected_title:String }
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Outcome { label:String, desired:ResolveDesired }
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ApiCheck { url:String, expected:Value }

impl TryFrom<Request> for Batch {
    type Error=anyhow::Error;
    fn try_from(request:Request)->Result<Self>{
        let Request{steps,final_checks,scope,page,outcomes,api_checks}=request;
        if let Some(steps)=steps {
            ensure!(scope.is_none()&&outcomes.is_none()&&page.is_none()&&api_checks.is_empty(),
                "do not mix steps and scoped outcomes");
            return Ok(Self{steps,final_checks,api_checks:0});
        }
        ensure!(final_checks.is_empty(),"step references require explicit steps");
        let scope=scope.context("missing outcome scope")?;
        let outcomes=outcomes.context("missing outcomes")?;
        ensure!((1..=7).contains(&outcomes.len())&&api_checks.len()<=4,"outcome budget");
        ensure!(!scope.allow_visual||scope.desktop.is_some(),"visual scope requires a desktop");
        ensure!(scope.browser||(page.is_none()&&api_checks.is_empty()),"browser scope required");
        if let Some(d)=&scope.desktop{d.validate()?;}
        let browser=|action|Step::Browser{action,when:None,until:None};
        let mut steps=Vec::new();
        if let Some(Page{url,expected_title})=page{
            steps.push(browser(Action::Navigate{url,expected_title}));
        }
        for Outcome{label,desired} in outcomes{
            // Only offer adapters with equivalent effects. In particular,
            // focused typing is never interpreted as absolute form filling.
            let (native,web,visual)=match &desired{
                ResolveDesired::Select{native_role,browser_binding}=>{
                    (native_role.is_some(),browser_binding.is_some(),false)
                }
                ResolveDesired::Type{..}|ResolveDesired::Scroll{..}=>(true,false,true),
                ResolveDesired::Drag{browser_binding,..}=>(scope.allow_visual,browser_binding.is_some(),scope.allow_visual),
                _=>(true,true,scope.allow_visual),
            };
            ensure!(!visual||scope.allow_visual,"visual operation outside declared scope");
            let target=ResolveGoal{
                label,desired,
                desktop:if native{scope.desktop.clone()}else{None},
                browser:web&&scope.browser,
                allow_visual:visual,
            };
            ensure!(!target.browser||matches!(steps.first(),Some(Step::Browser{action:Action::Navigate{..},..})),
                "outcome browser discovery requires an initial page");
            steps.push(Step::Resolve{target,when:None});
        }
        let count=api_checks.len();
        let mut seen=std::collections::BTreeSet::new();
        for ApiCheck{url,expected} in api_checks{
            ensure!(seen.insert(url.clone()),"duplicate final API check");
            steps.push(browser(Action::ApiGet{url,expected}));
        }
        steps.push(browser(Action::Finish));
        Ok(Self{steps,final_checks,api_checks:count})
    }
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct FinalCheck { probe:usize, equals:bool }

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct When { probe: usize, equals: bool, #[serde(default)] fresh: bool }

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Until { equals: bool, attempts: usize, interval_ms: u64 }

impl Until {
    fn validate(&self)->Result<()> {
        ensure!((2..=8).contains(&self.attempts) && (25..=1000).contains(&self.interval_ms),
            "wait requires 2-8 samples spaced 25-1000 ms apart");
        Ok(())
    }
}

// A single logical goal, not separately authored executor actions. The
// caller explicitly offers equivalent surfaces; labels never grant access.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ResolveGoal{
    label:String,
    desired:ResolveDesired,
    desktop:Option<crate::semantic::UiaPageRequest>,
    #[serde(default)] browser:bool,
    #[serde(default)] allow_visual:bool,
}
#[derive(Deserialize)]
#[serde(tag="kind",rename_all="snake_case",deny_unknown_fields)]
enum ResolveDesired{
    Text{value:String},
    Toggle{value:bool},
    Select{native_role:Option<i32>,browser_binding:Option<SelectBinding>},
    Invoke{witness_id:String,expected_name:String,icon:Option<Icon>},
    Scroll{detents:i32,expected_name:String},
    Type{text:String,expected_name:String},
    Drag{destination:String,expected_name:String,browser_binding:Option<DragBinding>},
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Icon{width:u32,height:u32,rgb_hex:String,#[serde(default)] scaled_glyph:bool,#[serde(default)] right_label:Option<String>}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct DragBinding{source:String,destination:String,witness:String,before:String}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SelectBinding{control:String,value:String}
impl ResolveGoal{
    fn compile(&self)->Result<(Option<Goal>,Option<Action>,Option<crate::visual_grounding::LabelGoal>)>{
        use crate::uep_resolver::{Capability,Query};
        use desktop_goal::Desired;
        ensure!(self.desktop.is_some()||self.browser,"no offered execution scope");
        ensure!(crate::browser::id(&format!("label:{}",self.label)),"invalid exact target label");
        ensure!(!self.allow_visual||self.desktop.is_some(),"visual assistance requires explicit desktop scope");
        use crate::visual_grounding::{LabelGoal,LabelOperation};
        let visual=match &self.desired{
            ResolveDesired::Scroll{detents,expected_name}=>Some((LabelOperation::Scroll{detents:*detents},expected_name)),
            ResolveDesired::Type{text,expected_name}=>Some((LabelOperation::Type{text:text.clone()},expected_name)),
            ResolveDesired::Drag{destination,expected_name,..}=>Some((LabelOperation::Drag{destination:destination.clone()},expected_name)),
            _=>None,
        };
        if let Some((operation,witness))=visual{
            // Absolute value assignment and relative text/wheel input are
            // different effects. Do not invent native equivalents for them.
            let web=if let ResolveDesired::Drag{browser_binding,..}=&self.desired{
                ensure!(self.browser==browser_binding.is_some(),"browser drag requires explicit equivalent selector bindings");
                browser_binding.as_ref().map(|b|Action::DragTransition{id:b.source.clone(),destination:b.destination.clone(),
                    verify_id:b.witness.clone(),before:b.before.clone(),expected:witness.clone()})
            }else{
                ensure!(!self.browser,"no equivalent browser operation for this goal");None
            };
            let local=if let Some(scope)=&self.desktop{
                scope.validate()?;
                ensure!(self.allow_visual&&scope.path.is_empty()&&scope.parent_runtime.is_empty()&&scope.hosted.is_none()
                    &&scope.offset==0&&scope.limit==16,"visual goal requires approved whole-window scope");
                let goal=LabelGoal{window:scope.window.clone(),process_created:scope.process_created,
                    label:self.label.clone(),witness:witness.clone(),operation};
                goal.validate()?;Some(goal)
            }else{None};
            ensure!(local.is_some()||web.is_some(),"no compatible offered execution route");
            return Ok((None,web,local));
        }
        if let ResolveDesired::Select{native_role,browser_binding}=&self.desired{
            ensure!(!self.allow_visual,"selection requires verified provider identity, not coordinates");
            ensure!(self.browser==browser_binding.is_some(),"browser selection requires explicit equivalent option binding");
            ensure!(self.desktop.is_some()==native_role.is_some(),"native selection requires exact item role");
            let native=if let (Some(scope),Some(role))=(&self.desktop,native_role){
                ensure!(matches!(role,50007|50013|50019|50024|50029),"unsupported selection item role");
                let g=Goal{scope:scope.clone(),query:Query{capability:Capability::Select,name:Some(self.label.clone()),
                    automation_id:None,role_hint:Some(*role),parent_name:None},desired:Desired::Select,batch_discovery:None};
                g.validate()?;Some(g)
            }else{None};
            let web=browser_binding.as_ref().map(|b|Action::Select{id:b.control.clone(),value:b.value.clone()});
            return Ok((native,web,None));
        }
        let (capability,role,desired,web)=match &self.desired{
            ResolveDesired::Text{value}=>(Capability::SetValue,Some(50004),Desired::Text{value:value.clone()},Action::Fill{id:format!("role:textbox:{}",self.label),value:value.clone()}),
            ResolveDesired::Toggle{value}=>(Capability::Toggle,Some(50002),Desired::Toggle{value:*value},if *value{Action::Check{id:format!("role:checkbox:{}",self.label)}}else{Action::Uncheck{id:format!("role:checkbox:{}",self.label)}}),
            ResolveDesired::Invoke{witness_id,expected_name,..}=>{
                self.icon()?;
                ensure!(crate::browser::id(witness_id)&&!witness_id.contains(':')&&self.label!=*expected_name,"invalid independent witness");
                (Capability::Invoke,None,Desired::InvokeAppear{witness_id:witness_id.clone(),expected_name:expected_name.clone()},Action::Activate{id:format!("role:button:{}",self.label),verify_id:format!("dom_id:{witness_id}"),expected:expected_name.clone()})
            },
            _=>unreachable!(),
        };
        let native=self.desktop.as_ref().map(|scope|Goal{scope:scope.clone(),query:Query{capability,name:Some(self.label.clone()),automation_id:None,role_hint:role,parent_name:None},desired,batch_discovery:None});
        if let Some(g)=&native{
            g.validate()?;
            if self.allow_visual{
                if self.independent_fallback(){desktop_goal::validate_auto_invoke(g,&self.label)?;}
                else{desktop_goal::validate_assisted(g,&self.label)?;}
            }
        }
        Ok((native,self.browser.then_some(web),None))
    }
    // Derive the icon scope from the same process lifetime and whole window.
    // Hints cannot introduce a second subject, crop or outcome witness.
    fn icon(&self)->Result<Option<crate::visual_reference::icon::Goal>>{
        let ResolveDesired::Invoke{icon:Some(hint),expected_name,..}=&self.desired else{return Ok(None)};
        let d=self.desktop.as_ref().context("icon requires approved desktop scope")?;
        ensure!(self.allow_visual&&d.path.is_empty()&&d.parent_runtime.is_empty()&&d.hosted.is_none(),
            "icon requires approved whole-window visual scope");
        let reference=crate::visual_reference::ReferenceRequest{
            window:d.window.clone(),process_created:d.process_created,width:hint.width,height:hint.height,
            rgb_hex:hint.rgb_hex.clone(),scaled_glyph:hint.scaled_glyph,region:None,
        };
        reference.validate()?;
        Ok(Some(crate::visual_reference::icon::Goal{reference,witness:expected_name.clone(),right_label:hint.right_label.clone()}))
    }
    fn independent_fallback(&self)->bool{
        self.allow_visual&&matches!(self.desired,ResolveDesired::Invoke{..})
    }
    fn inspect(action:&Action)->Result<Action>{
        let (ids,capability)=match action{
            Action::Activate{id,verify_id,..}=>(vec![id.clone(),verify_id.clone()],RouteCapability::Activate),
            Action::DragTransition{id,destination,verify_id,..}=>(vec![id.clone(),destination.clone(),verify_id.clone()],RouteCapability::Drag),
            Action::Fill{id,..}=>(vec![id.clone()],RouteCapability::Fill),
            Action::Select{id,..}=>(vec![id.clone()],RouteCapability::Select),
            Action::Check{id}|Action::Uncheck{id}=>(vec![id.clone()],RouteCapability::Check),
            _=>anyhow::bail!("missing resolved browser capability")
        };
        Ok(Action::InspectRoute{ids,capability})
    }
}
#[derive(Deserialize)]
#[serde(tag="kind",rename_all="snake_case",deny_unknown_fields)]
enum Step {
    Resolve { target:ResolveGoal, when:Option<When> },
    Auto { goal:Goal, action:Action, phrase:Option<String>, desktop_ready:usize, browser_ready:usize, #[serde(default)] refresh_routes:bool, when:Option<When> },
    Browser { action: Action, when: Option<When>, until: Option<Until> },
    Visual { action: engine::Action, when: Option<When> },
    #[serde(skip)]
    GroundedVisual { goal:crate::visual_grounding::LabelGoal },
    Desktop { goal: Goal, owner:Option<crate::semantic::Window>, phrase: Option<String>, #[serde(default)] require_visual: bool, #[serde(default)] allow_visual_fallback:bool, when: Option<When>, until: Option<Until> },
}
impl Step {
    fn probe(&self)->bool {
        matches!(self,Self::Browser{action:Action::ProbeText{..},..}) ||
            matches!(self,Self::Desktop{goal,..} if goal.desired.is_probe())
    }
    fn wait(&self)->Option<&Until> {
        match self {Self::Auto{..}|Self::Resolve{..}|Self::Visual{..}|Self::GroundedVisual{..}=>None,Self::Browser{until,..}|Self::Desktop{until,..}=>until.as_ref()}
    }
    fn condition(&self) -> Option<&When> {
        match self { Self::GroundedVisual{..}=>None,Self::Auto{when,..}|Self::Resolve{when,..}|Self::Visual{when,..}|Self::Browser{when,..}|Self::Desktop{when,..}=>when.as_ref() }
    }
}

impl Batch {
    // A late refusal of a required URL (including a final API observation)
    // could leave earlier writes committed. Preflight the entire contract.
    fn check_grant(&self,grant:&super::public::Grant,origin:&str)->Result<()>{
        for step in &self.steps{
            match step{
                Step::Browser{action,..}|Step::Auto{action,..}=>{grant.action(action,origin)?;}
                Step::Resolve{target,..}=>{
                    if let Some(web)=target.compile()?.1 {grant.action(&web,origin)?;}
                }
                Step::Desktop{..}|Step::Visual{..}|Step::GroundedVisual{..}=>{}
            }
        }
        Ok(())
    }
    fn validate(&self,origin:&str)->Result<()> {
        ensure!((2..=8).contains(&self.steps.len()),"expected 2-8 steps including finish");
        let mut worst=0;
        for (i,s) in self.steps.iter().enumerate() {
            worst+=if let Some(wait)=s.wait() {
                ensure!(s.probe(),"only observation probes may loop");
                wait.validate()?;
                wait.attempts
            } else if matches!(s,Step::Desktop{..}|Step::Auto{..}) && !s.probe(){3}else{1};
            if let Some(w)=s.condition() {
                worst+=usize::from(w.fresh);
                ensure!(w.probe>0 && w.probe<=i && self.steps[w.probe-1].probe() && !s.probe(),"condition requires earlier unconditional probe");
            }
            let finish=matches!(s,Step::Browser{action:Action::Finish,when:None,..});
            ensure!(finish==(i+1==self.steps.len()),"require one unconditional final finish");
            match s {
                Step::Resolve{target,..}=>{
                    ensure!(!target.allow_visual||cfg!(feature="visual-ocr"),"local visual feature unavailable");
                    let (_,web,_)=target.compile()?;
                    if let Some(a)=web{
                        Plan{version:1,steps:vec![a.clone(),ResolveGoal::inspect(&a)?]}.validate(origin)?;
                    }
                    // At most one browser observation and three native or
                    // visual operations, never more than one mutation.
                    worst+=3;
                }
                Step::Auto{goal,action,phrase,desktop_ready,browser_ready,refresh_routes,..}=>{
                    // At most one fresh read per route; never replay a mutation.
                    if *refresh_routes{worst+=2;}
                    use desktop_goal::Desired;
                    goal.validate()?;
                    Plan{version:1,steps:vec![action.clone()]}.validate(origin)?;
                    ensure!(match (&goal.desired,action) {
                        (Desired::Text{value},Action::Fill{value:v,..})=>value==v,
                        (Desired::Toggle{value:true},Action::Check{..}) |
                        (Desired::Toggle{value:false},Action::Uncheck{..})=>true,
                        _=>false,
                    },"auto alternatives must have an equivalent text or checkbox outcome");
                    ensure!((1..=i).contains(desktop_ready)&&(1..=i).contains(browser_ready),"route probe order");
                    let d=&self.steps[desktop_ready-1];
                    let b=&self.steps[browser_ready-1];
                    ensure!(d.probe()&&matches!(d,Step::Desktop{goal:g,..} if g.scope==goal.scope)
                        && b.probe()&&matches!(b,Step::Browser{..}),"route readiness scope mismatch");
                    if let Some(p)=phrase {
                        ensure!(cfg!(feature="visual-ocr"),"local OCR unavailable");
                        desktop_goal::validate_assisted(goal,p)?;
                    }
                }
                Step::GroundedVisual{..}=>anyhow::bail!("internal grounded visual route cannot be supplied directly"),
                Step::Visual{action,..}=>{
                    ensure!(matches!(action,engine::Action::DesktopVisualClick{..}|engine::Action::DesktopVisualScroll{..}|engine::Action::DesktopVisualDrag{..}|engine::Action::DesktopVisualType{..}),"unsupported independent visual batch action");
                    engine::Plan{version:1,steps:vec![action.clone()]}.validate()?;
                }
                Step::Browser{action,when,..}=>{
                    ensure!(when.is_none() || !matches!(action,Action::Finish|Action::ProbeText{..}),"conditional control step");
                    Plan{version:1,steps:vec![action.clone()]}.validate(origin)?;
                }
                Step::Desktop{goal,phrase,require_visual,owner,allow_visual_fallback,..}=>{
                    goal.validate()?;
                    if *allow_visual_fallback{
                        ensure!(!require_visual&&owner.is_none()&&cfg!(feature="visual-ocr"),"auto fallback requires whole-window visual opt-in");
                        desktop_goal::validate_auto_invoke(goal,phrase.as_deref().context("auto fallback needs exact phrase")?)?;
                    }
                    if let Some(o)=owner {
                        crate::semantic::Snapshot{windows:vec![o.clone()],truncated:false}.validate()?;
                        ensure!(goal.scope.hosted.is_none()&&o.pid==goal.scope.window.pid&&o.handle!=goal.scope.window.handle,"invalid popup scope");
                    }
                    if let Some(p)=phrase {
                        ensure!(cfg!(feature="visual-ocr"),"local OCR unavailable");
                        if *require_visual {desktop_goal::validate_visual(goal,p)?;}
                        else {desktop_goal::validate_assisted(goal,p)?;}
                    } else {ensure!(!require_visual,"visual confirmation needs phrase");}
                }
            }
        }
        ensure!(self.final_checks.len()<=4,"final check budget");
        let mut unique=std::collections::BTreeSet::new();
        for check in &self.final_checks{
            ensure!(check.probe>0&&check.probe<self.steps.len(),"final check requires earlier probe");
            let probe=&self.steps[check.probe-1];
            ensure!(probe.probe()&&probe.condition().is_none(),"final check requires unconditional read-only probe");
            ensure!(unique.insert(check.probe),"duplicate final check");
            // Charge a conservative three actions for a native discovery/read.
            worst+=if matches!(probe,Step::Desktop{..}){3}else{1};
        }
        ensure!(worst<=engine::MAX_STEPS,"batch could exceed dispatch budget");
        Ok(())
    }
}

fn emit(v:Value)->Result<()> {
    let mut out=std::io::stdout().lock();
    writeln!(out,"{v}")?;
    out.flush()?;
    Ok(())
}

// Only verified operations in this batch inform ranking. History carries no
// text values, selectors, authorizations or reusable UIA target identities.
#[derive(Clone,Copy,PartialEq)]
enum Operation { Text, Toggle }
struct Sample {
    op:Operation,
    native:Option<crate::semantic::UiaPageRequest>,
    cost_us:u128,
    observed:std::time::Instant,
}
impl Sample {
    fn verified(step:&Step,route:&str,timing:&Value,result:&Value)->Option<Self>{
        use desktop_goal::Desired;
        let (op,native,discovery)=match step{
            Step::Desktop{goal,owner:None,..} if route=="G2"&&goal.query.role_hint.is_some()=>{
                let op=match goal.desired{
                    Desired::Text{..}=>Operation::Text,Desired::Toggle{..}=>Operation::Toggle,_=>return None,
                };
                (op,Some(goal.scope.clone()),result["discovery_us"].as_u64()?)
            }
            Step::Browser{action,..} if route=="G3"=>{
                let op=match action{
                    Action::Fill{..}=>Operation::Text,Action::Check{..}|Action::Uncheck{..}=>Operation::Toggle,_=>return None,
                };
                (op,None,0)
            }
            _=>return None,
        };
        let cost_us=discovery as u128+timing["prepare_us"].as_u64()? as u128
            +timing["dispatch_us"].as_u64()? as u128+timing["verify_us"].as_u64()? as u128;
        Some(Self{op,native,cost_us,observed:std::time::Instant::now()})
    }
}

// For equivalent exact role/name assignments, prefer stronger local success
// evidence, breaking ties on measured end-to-end worker cost. Never infer
// capability from speed. Both executors still discover the exact target anew.
fn prefer_native(history:&[Sample],goal:&Goal)->bool{
    let op=match goal.desired{
        desktop_goal::Desired::Text{..}=>Operation::Text,
        desktop_goal::Desired::Toggle{..}=>Operation::Toggle,
        _=>return false,
    };
    let mut native=(0usize,0u128);
    let mut web=(0usize,0u128);
    for sample in history.iter().filter(|x|x.op==op&&x.observed.elapsed().as_secs()<15){
        let score=match &sample.native{
            Some(scope) if scope==&goal.scope=>&mut native,
            None=>&mut web,
            _=>continue,
        };
        score.0+=1;
        score.1+=sample.cost_us;
    }
    web.0>0 && (native.0>web.0 || native.0==web.0 && native.1<web.1)
}

// Reporting is deliberately separate from fallback eligibility. A printed
// status never grants a retry. Only the private completed-discovery marker
// can cause route escalation after the first route returned an error.
#[derive(Clone,Copy,Debug,PartialEq,Eq,serde::Serialize)]
#[serde(rename_all="snake_case")]
enum Stop {
    UnsupportedCapability, TargetNotFound, AmbiguousTarget, PermissionDenied,
    StaleObservation, VerifiedFailure, UncertainMutation, Unverified, Cancelled,
}
impl std::fmt::Display for Stop {
    fn fmt(&self,f:&mut std::fmt::Formatter<'_>)->std::fmt::Result{write!(f,"{self:?}")}
}
impl std::error::Error for Stop {}
fn stopped(reason:Stop,detail:&'static str)->anyhow::Error{
    anyhow::Error::new(reason).context(detail)
}
fn classify(e:&anyhow::Error,in_flight:bool,cancel:&Cancel)->Stop{
    if in_flight{return Stop::UncertainMutation;}
    if cancel.check().is_err(){return Stop::Cancelled;}
    if e.is::<permissions::Declined>(){return Stop::PermissionDenied;}
    if desktop_goal::absent_before_mutation(e){return Stop::TargetNotFound;}
    if e.is::<desktop_goal::AmbiguousTarget>(){return Stop::AmbiguousTarget;}
    e.downcast_ref::<Stop>().copied().unwrap_or(Stop::Unverified)
}
fn browser_effect(action:&Action)->bool{
    !matches!(action,Action::Observe|Action::Read{..}|Action::ProbeText{..}|Action::ApiGet{..}
        |Action::InspectRoute{..}|Action::InspectControls{..}|Action::Settle|Action::InspectSelectors{..}|Action::Finish)
}

#[cfg(test)]
fn drive(batch:&Batch,cancel:&Cancel,run:impl FnMut(&Step,usize)->Result<Value>)->Result<()> {
    drive_tracked(batch,cancel,&std::cell::Cell::new(false),run)
}
fn drive_tracked(batch:&Batch,cancel:&Cancel,in_flight:&std::cell::Cell<bool>,mut run:impl FnMut(&Step,usize)->Result<Value>)->Result<()> {
    let mut probes=[None;8];
    let mut history=Vec::new();
    // Readiness evidence is short lived. Track only match results and timing.
    // The actual operation always resolves and revalidates its own target.
    let mut evidence:[Option<(std::time::Instant,u128,usize,bool)>;8]=[None;8];
    let total=std::time::Instant::now();
    let mut executed=0;
    for (i,s) in batch.steps.iter().enumerate() {
        cancel.check()?;
        let step_clock=std::time::Instant::now();
        // Fresh final checks run after every mutation, before session closure.
        // Earlier observations are never accepted as proof of final state.
        if i+1==batch.steps.len(){
            for check in &batch.final_checks{
                cancel.check()?;
                let observation=run(&batch.steps[check.probe-1],check.probe)
                    .context("final outcome observation failed; no replay")?;
                cancel.check()?;
                ensure!(observation["verified"]==true,"unverified final outcome observation");
                let matched=observation["matched"].as_bool().context("missing final outcome predicate")?;
                emit(json!({"final_check":check.probe,"expected_match":check.equals,"matched":matched,"verified":matched==check.equals}))?;
                if matched!=check.equals{return Err(stopped(Stop::VerifiedFailure,"declared final outcome not established; no replay"));}
            }
        }
        if let Some(w)=s.condition() {
            if w.fresh {
                let refresh=std::time::Instant::now();
                let obs=run(&batch.steps[w.probe-1],w.probe)?;
                cancel.check()?;
                ensure!(obs["verified"]==true,"unverified condition refresh");
                let value=obs["matched"].as_bool().context("missing refreshed predicate")?;
                emit(json!({"refreshed_probe":w.probe,"changed":probes[w.probe-1]!=Some(value),"matched":value}))?;
                // Preserve historical conditions, but never route on contradicted evidence.
                evidence[w.probe-1]=Some((std::time::Instant::now(),refresh.elapsed().as_micros(),1,value));
                if value!=w.equals {
                    emit(json!({"batch_step":i+1,"skipped":true,"probe":w.probe}))?;
                    continue;
                }
            } else if probes[w.probe-1].context("missing verified probe")? != w.equals {
                emit(json!({"batch_step":i+1,"skipped":true,"probe":w.probe}))?;
                continue;
            }
        }
        let routing=std::time::Instant::now();
        let chosen;
        let mut alternate=None;
        let mut s=if let Step::Resolve{target,..}=s{
            let (native,web,visual)=target.compile()?;
            let mut selected=None;
            if let Some(a)=web{
                let inspection=ResolveGoal::inspect(&a)?;
                let Action::InspectRoute{ids,..}=&inspection else{unreachable!()};
                let expected_count=ids.len();
                let observation=Step::Browser{action:inspection,when:None,until:None};
                cancel.check()?;
                let v=run(&observation,i+1).context("browser route observation failed; no mutation attempted")?;
                cancel.check()?;
                ensure!(v["verified"]==true,"unverified route observation");
                let counts=v["counts"].as_array().context("missing selector counts")?;
                ensure!(counts.len()==expected_count&&counts.iter().all(|n|n.as_u64().is_some_and(|n|n<=2)),"invalid route counts");
                if counts.iter().any(|n|n==2){return Err(stopped(Stop::AmbiguousTarget,"ambiguous browser route target or witness"));}
                let status=v["capability_status"].as_str().context("missing browser capability evidence")?;
                ensure!(v["input_dispatched"]==false,"route inspection was not read-only");
                match status{
                    "ready"=>{
                        ensure!(counts.iter().all(|n|n==1),"inconsistent ready browser route");
                        selected=Some(Step::Browser{action:a,when:None,until:None});
                    },
                    "missing"=>ensure!(counts[0]==0,"inconsistent missing route"),
                    "unsupported"=>ensure!(counts.iter().all(|n|n==1),"inconsistent unsupported route"),
                    _=>anyhow::bail!("browser route blocked; no fallback"),
                }
                emit(json!({"batch_step":i+1,"route_capability_status":status}))?;
                if selected.is_none()&&native.is_none()&&visual.is_none(){
                    return Err(stopped(if status=="missing"{Stop::TargetNotFound}else{Stop::UnsupportedCapability},
                        "no unique offered route"));
                }
                // Only verified absence or verified capability mismatch permits
                // another explicitly offered equivalent surface. No error replay.
            }
            if selected.is_some() && native.as_ref().is_some_and(|g|prefer_native(&history,g)){
                alternate=selected.take();
            }
            chosen=match selected{
                Some(s)=>s,
                None if visual.is_some()=>Step::GroundedVisual{goal:visual.context("missing visual route")?},
                None=>Step::Desktop{goal:native.context("no unique offered route")?,owner:None,
                    phrase:target.allow_visual.then(||target.label.clone()),require_visual:false,
                    allow_visual_fallback:target.independent_fallback(),when:None,until:None},
            };
            emit(json!({"batch_step":i+1,"routing_ns":routing.elapsed().as_nanos(),
                "auto_route":if matches!(chosen,Step::Browser{..}){"G3"}else if matches!(chosen,Step::GroundedVisual{..}){"G4"}else{"native_first"},
                "compiled_from_single_goal":true,"measured_native_preference":alternate.is_some()}))?;
            &chosen
        }else if let Step::Auto{goal,action,desktop_ready,browser_ready,phrase,refresh_routes,..}=s {
            if *refresh_routes{
                for probe in [*desktop_ready,*browser_ready]{
                    if evidence[probe-1].is_some_and(|(ts,..)|ts.elapsed().as_secs()<15){continue;}
                    cancel.check()?;
                    let start=std::time::Instant::now();
                    let v=run(&batch.steps[probe-1],probe).context("route readiness refresh failed; no mutation attempted")?;
                    cancel.check()?;
                    ensure!(v["verified"]==true,"unverified route readiness refresh");
                    let matched=v["matched"].as_bool().context("missing refreshed readiness")?;
                    evidence[probe-1]=Some((std::time::Instant::now(),start.elapsed().as_micros(),1,matched));
                    emit(json!({"batch_step":i+1,"route_refreshed_probe":probe,"matched":matched}))?;
                }
            }
            let rank=|i:usize,strong:bool| {
                let (ts,micros,samples,matched)=evidence[i-1]?;
                if !matched||ts.elapsed().as_secs()>=15{return None;}
                Some((strong,std::cmp::Reverse(samples),std::cmp::Reverse(micros)))
            };
            let native=rank(*desktop_ready,goal.query.automation_id.is_some() || goal.query.name.is_some()&&goal.query.role_hint.is_some());
            let dom=rank(*browser_ready,action.adaptive_selector().is_some_and(|id|id.starts_with("dom_id:")||id.starts_with("role:")));
            if native.is_none()&&dom.is_none(){
                let stale=[desktop_ready,browser_ready].iter().any(|p| evidence[**p-1].is_none_or(|(ts,..)|ts.elapsed().as_secs()>=15));
                return Err(stopped(if stale{Stop::StaleObservation}else{Stop::TargetNotFound},"no fresh matching route"));
            }
            let web=dom>native;
            emit(json!({"batch_step":i+1,"routing_ns":routing.elapsed().as_nanos(),"auto_route":if web{"G3"}else{"G2"},"native_ready":native.is_some(),"browser_ready":dom.is_some()}))?;
            chosen=if web {Step::Browser{action:action.clone(),when:None,until:None}}
                else {Step::Desktop{goal:goal.clone(),owner:match &batch.steps[desktop_ready-1] {
                    Step::Desktop{owner,..}=>owner.clone(),
                    _=>anyhow::bail!("missing desktop readiness scope"),
                },phrase:phrase.clone(),require_visual:false,allow_visual_fallback:false,when:None,until:None}};
            &chosen
        }else{s};
        let start=std::time::Instant::now();
        let mut samples=0;
        let result=loop {
            cancel.check()?;
            let attempt=run(s,i+1);
            let v=match (attempt,alternate.as_ref()){
                (Err(e),Some(web)) if desktop_goal::absent_before_mutation(&e)=>{
                    cancel.check()?;
                    emit(json!({"batch_step":i+1,"auto_route":"G3","reason":"verified_native_absence"}))?;
                    history.retain(|sample:&Sample|sample.native.is_none());
                    s=web;
                    run(s,i+1)
                }
                (outcome,_)=>outcome,
            }.with_context(||format!("batch step {} stopped, no replay",i+1))?;
            samples+=1;
            cancel.check()?;
            ensure!(v["verified"]==true,"unverified batch step {}",i+1);
            let Some(wait)=s.wait() else {break v};
            ensure!(s.probe(),"mutation loop denied");
            if v["matched"].as_bool().context("missing wait observation")?==wait.equals {break v;}
            ensure!(samples<wait.attempts,"wait exhausted at batch step {}",i+1);
            let pause=std::time::Duration::from_millis(wait.interval_ms);
            let clock=std::time::Instant::now();
            while clock.elapsed()<pause {
                cancel.check()?;
                std::thread::sleep(pause.saturating_sub(clock.elapsed()).min(std::time::Duration::from_millis(10)));
            }
        };
        if s.probe() {
            let matched=result["matched"].as_bool().context("missing predicate result")?;
            probes[i]=Some(matched);
            evidence[i]=Some((std::time::Instant::now(),start.elapsed().as_micros()/samples as u128,samples,matched));
        }
        if !s.probe() {
            // A mutation on an equivalent surface may change both views.
            // Keep historical conditions, but invalidate route readiness.
            let equivalent=match &batch.steps[i]{
                Step::Auto{goal,..}=>Some(&goal.scope.window),
                Step::Resolve{target,..} if target.browser=>target.desktop.as_ref().map(|d|&d.window),
                _=>None,
            };
            for (prior,slot) in batch.steps[..i].iter().zip(evidence.iter_mut()) {
                if let Some(window)=equivalent{
                    if matches!(prior,Step::Browser{..})||matches!(prior,Step::Desktop{goal,..} if &goal.scope.window==window){
                        *slot=None;
                    }
                }
                match (s,prior) {
                    (Step::Desktop{goal:a,..},Step::Desktop{goal:b,..}) if a.scope.window==b.scope.window=>*slot=None,
                    (Step::Browser{..},Step::Browser{..})=>*slot=None,
                    (Step::Visual{..}|Step::GroundedVisual{..},_)=>*slot=None,
                    (Step::Desktop{..},_) if result["independent_visual"]==true=>*slot=None,
                    _=>{}
                }
            }
        }
        let route=match s {
            Step::Auto{..}|Step::Resolve{..}=>anyhow::bail!("unresolved route"),
            Step::Browser{..}=>"G3",
            Step::Visual{..}|Step::GroundedVisual{..}=>{
                ensure!(result["visible_witness_verified"]==true&&result["input_dispatched"]==true,"missing independent visual witness");
                "G4"
            },
            Step::Desktop{require_visual,..}=>{
                let visual=result["visual_confirmed"]==true;
                ensure!(!require_visual||visual,"missing required visual evidence");
                if result["independent_visual"]==true{
                    ensure!(result["result"]["visible_witness_verified"]==true&&result["result"]["input_dispatched"]==true,"missing fallback witness");
                    "G4"
                }else if visual {"G2+G4"} else {"G2"}
            }
        };
        // The provider and the route-specific witness have now verified.
        // A later failure must not be misattributed to this mutation.
        in_flight.set(false);
        executed+=1;
        let timing=if route=="G3"||matches!(s,Step::Visual{..}|Step::GroundedVisual{..}) {&result} else {&result["result"]};
        if matches!(s,Step::Browser{action:Action::Navigate{..}|Action::Open{..}|Action::SpaTransition{..},..}){
            history.clear();
        }
        if let Some(sample)=Sample::verified(s,route,timing,&result){history.push(sample);}
        emit(json!({"batch_step":i+1,"step_total_us":step_clock.elapsed().as_micros(),
            "last_sample":{"dispatch_us":timing["dispatch_us"],"verify_us":timing["verify_us"],
            "perception_us":if route=="G3"{&result["prepare_us"]}else{&result["discovery_us"]}},
            "route":route,"step_verified":true,"outcome":"verified_success","samples":samples,"elapsed_us":start.elapsed().as_micros(),
            "matched":probes[i]}))?;
    }
    emit(json!({"batch_done":true,"batch_wall_us":total.elapsed().as_micros(),"executed_including_finish":executed,"skipped":batch.steps.len()-executed,
        "declared_postconditions_verified":!batch.final_checks.is_empty()||batch.api_checks>0,
        "final_checks_verified":batch.final_checks.len()+batch.api_checks,"api_checks_verified":batch.api_checks,
        "task_outcome_verified":false}))
}

pub(super) fn execute(origin:&str,cancel:&Cancel,enabled:bool,visual_input:bool,
    public:Option<(&super::public::Grant,&std::cell::RefCell<String>)>,
    dispatch:&mut impl FnMut(&Action,usize,usize,bool,PinMode)->Result<Value>)->Result<()> {
    emit(json!({"ready":true,"batch":true,"scoped_outcomes":true,"origin":origin,"max_steps":8,"permissions":enabled}))?;
    let batch:Batch=serde_json::from_slice(&read_session_frame(262144,cancel)?)?;
    batch.validate(origin)?;
    let public_page=if let Some((grant,page))=public{
        if let Err(error)=batch.check_grant(grant,origin){
            emit(json!({"batch_stopped":true,"outcome":Stop::PermissionDenied,"replay_allowed":false,"task_outcome_verified":false}))?;
            return Err(error);
        }
        Some(page)
    }else{None};
    ensure!(!batch.steps.iter().any(|s|matches!(s,Step::Visual{..}|Step::Desktop{allow_visual_fallback:true,..}|Step::Resolve{target:ResolveGoal{allow_visual:true,..},..}))||(visual_input&&cfg!(feature="visual-ocr")),"independent visual batch requires explicit opt-in");
    let policy=Policy{mode:Mode::TrustedWorkspace,desktop:true,cloud:false,cache:false};
    let mut worker=None;
    let mut grants=Session::default();
    let mut sequence=0;
    let mut budget=0;
    let in_flight=std::cell::Cell::new(false);
    let result=drive_tracked(&batch,cancel,&in_flight,|step,index|{
        let mut approve=|scope,action:Value|->Result<PinMode>{
            budget+=1;
            ensure!(budget<=engine::MAX_STEPS,"action budget");
            grants.authorize(if enabled{scope}else{None},budget,&action,cancel,
                |mut event|{
                    event["batch_step"]=json!(index);
                    if matches!(step,Step::Browser{..}){
                        if let Some(page)=public_page{event["source_url"]=json!(*page.borrow());}
                    }
                    emit(event)
                },||read_session_frame(128,cancel))
        };
        match step {
            Step::Auto{..}|Step::Resolve{..}=>anyhow::bail!("unresolved route"),
            Step::GroundedVisual{goal}=>{
                ensure!(visual_input&&cfg!(feature="visual-ocr"),"grounded visual input unavailable");
                goal.run(|a|{
                    policy.preflight(&engine::Plan{version:1,steps:vec![a.clone()]})?;
                    // Only read-only window observations may inherit consent.
                    let grant=if a.writes(){None}else{permissions::desktop(a)};
                    approve(grant,serde_json::to_value(a)?)?;
                    cancel.check()?;
                    if worker.is_none(){worker=Some(PersistentDesktop::start(policy,cancel)?);}
                    in_flight.set(a.writes());
                    let v=worker.as_mut().unwrap().action(a,policy,cancel)?;
                    cancel.check()?;Ok(v)
                })
            },
            Step::Visual{action,..}=>{
                ensure!(visual_input&&cfg!(feature="visual-ocr"),"independent visual input unavailable");
                policy.preflight(&engine::Plan{version:1,steps:vec![action.clone()]})?;
                // Coordinate mutations always require exact approval, never a reused grant.
                approve(None,serde_json::to_value(action)?)?;
                cancel.check()?;
                if worker.is_none(){worker=Some(PersistentDesktop::start(policy,cancel)?);}
                in_flight.set(action.writes());
                let observation=worker.as_mut().unwrap().action(action,policy,cancel)?;
                cancel.check()?;
                Ok(observation)
            },
            Step::Browser{action,..}=>{
                // Bind reads and reusable controls to the exact approved public
                // page. The worker compares the same URL again before dispatch.
                let source=public_page.map(|page|page.borrow().clone());
                let bound=if matches!(action,Action::Open{..}|Action::Navigate{..}){
                    origin
                }else{source.as_deref().unwrap_or(origin)};
                let pin=approve(browser_scope(action,bound),serde_json::to_value(action)?)?;
                sequence+=1;
                in_flight.set(browser_effect(action));
                dispatch(action,0,sequence-1,matches!(action,Action::Finish),pin)
            }
            Step::Desktop{goal,phrase,require_visual,owner,allow_visual_fallback,..}=>{
                let validate_popup=||->Result<()>{
                    if let Some(o)=owner {
                        crate::windows_discovery::validate_popup(o,&goal.scope.window,goal.scope.process_created)?;
                    }
                    Ok(())
                };
                let mut native=|a:&engine::Action|->Result<Value>{
                    ensure!(a.desktop(),"non-desktop action");
                    policy.preflight(&engine::Plan{version:1,steps:vec![a.clone()]})?;
                    validate_popup()?;
                    if let Some(o)=owner {
                        approve(None,json!({"popup_owner":o,"operation":a}))?;
                    } else {approve(permissions::desktop(a),serde_json::to_value(a)?)?;}
                    cancel.check()?;
                    if worker.is_none(){worker=Some(PersistentDesktop::start(policy,cancel)?);}
                    validate_popup()?;
                    in_flight.set(a.writes());
                    let observation=worker.as_mut().unwrap().action(a,policy,cancel)?;
                    cancel.check()?;
                    validate_popup().context("popup changed after dispatch, outcome uncertain")?;
                    Ok(observation)
                };
                let result=match phrase {
                    Some(p) if *allow_visual_fallback=>{
                        let icon=match &batch.steps[index-1]{
                            Step::Resolve{target,..}=>target.icon()?,
                            _=>None,
                        };
                        if let Some(icon)=icon{
                            let mut attempted=false;
                            let result=desktop_goal::run_assisted(goal,p,|a|{
                                attempted|=a.writes();
                                native(a)
                            });
                            match result{
                                Err(e) if !attempted&&desktop_goal::absent_before_mutation(&e)=>{
                                    cancel.check()?;
                                    let mut observed=icon.run(&mut native)?;
                                    observed["independent_visual"]=json!(true);
                                    Ok(observed)
                                }
                                outcome=>outcome,
                            }
                        }else{desktop_goal::run_auto_invoke(goal,p,&mut native)}
                    },
                    None=>desktop_goal::run(goal,&mut native),
                    Some(p) if *require_visual=>desktop_goal::run_visual(goal,p,&mut native),
                    Some(p)=>desktop_goal::run_assisted(goal,p,&mut native),
                }?;
                if !step.probe(){emit(json!({"desktop_step":index,"result":result["result"]}))?;}
                Ok(result)
            }
        }
    });
    if let Err(error)=&result {
        let outcome=classify(error,in_flight.get(),cancel);
        emit(json!({"batch_stopped":true,"outcome":outcome,"replay_allowed":false,"task_outcome_verified":false}))?;
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn terminal_status_follows_evidence_and_never_error_words(){
        let cancel=Cancel::default();
        let forged=anyhow::anyhow!("action declined");
        assert_eq!(classify(&forged,false,&cancel),Stop::Unverified);
        let denial=anyhow::Error::new(permissions::Declined).context("approval");
        assert_eq!(classify(&denial,false,&cancel),Stop::PermissionDenied);
        let failure=stopped(Stop::VerifiedFailure,"final predicate mismatch");
        assert_eq!(classify(&failure,false,&cancel),Stop::VerifiedFailure);
        assert_eq!(classify(&failure,true,&cancel),Stop::UncertainMutation);
        assert!(!browser_effect(&Action::Finish));
        assert!(browser_effect(&Action::Check{id:"a".into()}));
        cancel.stop();
        assert_eq!(classify(&forged,false,&cancel),Stop::Cancelled);
        assert_eq!(classify(&forged,true,&cancel),Stop::UncertainMutation);
    }
    #[test]
    fn typed_failures_before_mutation_do_not_depend_on_error_text(){
        let batch:Batch=serde_json::from_value(json!({"steps":[
            {"kind":"resolve","target":{"label":"X","browser":true,"desired":{"kind":"toggle","value":true}}},
            {"kind":"browser","action":{"type":"finish"}}
        ]})).unwrap();
        let cancel=Cancel::default();
        for (n,status,kind) in [(0,"missing",Stop::TargetNotFound),
            (1,"unsupported",Stop::UnsupportedCapability),(2,"ready",Stop::AmbiguousTarget)]{
            let e=drive(&batch,&cancel,|step,_|{
                assert!(matches!(step,Step::Browser{action:Action::InspectRoute{..},..}));
                Ok(json!({"verified":true,"input_dispatched":false,"counts":[n],"capability_status":status}))
            }).unwrap_err();
            assert_eq!(classify(&e,false,&cancel),kind);
        }
    }
    #[test]
    fn scoped_outcomes_bind_once_and_check_api_after_all_writes(){
        let page=json!({"url":"http://127.0.0.1:8100/","expected_title":"Test"});
        let scope=json!({"window":{"handle":11,"pid":7,"name":"Editor","class":"Fixture"},
            "process_created":10,"path":[],"parent_runtime":[],"offset":0,"limit":16});
        let request=json!({"page":page,"scope":{"desktop":scope,"browser":true},
            "outcomes":[{"label":"Title","desired":{"kind":"text","value":"Draft"}},
                        {"label":"Save","desired":{"kind":"toggle","value":true}}],
            "api_checks":[{"url":"http://127.0.0.1:8100/state","expected":{"saved":true}}]});
        let batch:Batch=serde_json::from_value(request.clone()).unwrap();
        batch.validate("http://127.0.0.1:8100").unwrap();
        for ok in [false,true]{
            let mut calls=vec![];
            let result=drive(&batch,&Cancel::default(),|step,index|{
                match step{
                    Step::Browser{action:Action::Navigate{..},..}=>calls.push("page"),
                    Step::Browser{action:Action::InspectRoute{..},..}=>{
                        calls.push("probe");
                        let ready=index==2;
                        return Ok(json!({"verified":true,"counts":[usize::from(ready)],
                            "input_dispatched":false,"capability_status":if ready{"ready"}else{"missing"}}));
                    }
                    Step::Browser{action:Action::Fill{..},..}=>calls.push("fill"),
                    Step::Desktop{goal,..}=>{
                        assert_eq!(serde_json::to_value(&goal.scope).unwrap()["window"],scope["window"]);
                        calls.push("toggle");
                    }
                    Step::Browser{action:Action::ApiGet{..},..}=>{
                        calls.push("check");
                        ensure!(ok,"state mismatch");
                    }
                    Step::Browser{action:Action::Finish,..}=>calls.push("finish"),
                    _=>panic!("unexpected route"),
                }
                Ok(json!({"verified":true}))
            });
            let mut expected=vec!["page","probe","fill","probe","toggle","check"];
            if ok{expected.push("finish");}
            assert_eq!(calls,expected);
            assert_eq!(result.is_ok(),ok);
        }
        for (field,value) in [
            ("scope",json!({"desktop":scope})),("steps",json!([])),("page",Value::Null),
            ("outcomes",json!([{"label":"x","browser":true,"desired":{"kind":"toggle","value":true}}])),
            ("outcomes",json!([{"label":"x","desired":{"kind":"type","text":"a","expected_name":"Done"}}])),
            ("api_checks",json!([{"url":"http://127.0.0.1:8200/state","expected":true}]))
        ]{
            let mut invalid=request.clone();invalid[field]=value;
            if let Ok(b)=serde_json::from_value::<Batch>(invalid){
                assert!(b.validate("http://127.0.0.1:8100").is_err(),"{field}");
            }
        }
    }
    #[test]
    fn public_final_observation_must_be_granted_before_any_writes(){
        let origin="https://example.org";
        let page=format!("{origin}/");
        let state=format!("{origin}/state");
        let request=json!({"scope":{"browser":true},"page":{"url":page,"expected_title":"Test"},
            "outcomes":[{"label":"Title","desired":{"kind":"text","value":"Draft"}}],
            "api_checks":[{"url":state,"expected":{"saved":true}}]});
        let batch:Batch=serde_json::from_value(request).unwrap();
        batch.validate(origin).unwrap();
        let mut grant=crate::browser::public::Grant{enabled:true,urls:vec![page],..Default::default()};
        assert!(batch.check_grant(&grant,origin).is_err());
        grant.urls.push(state);
        batch.check_grant(&grant,origin).unwrap();
    }
    #[test]
    fn icon_hint_is_bound_to_same_approved_window_and_witness(){
        let mut value=json!({"label":"Search","desired":{"kind":"invoke","expected_name":"Ready","witness_id":"state",
            "icon":{"width":8,"height":8,"rgb_hex":format!("ffffff{}","000000".repeat(63))}},
            "desktop":{"window":{"handle":11,"pid":7,"name":"Editor","class":"Fixture"},
                "process_created":10,"path":[],"parent_runtime":[],"offset":0,"limit":16},"allow_visual":true});
        let goal:ResolveGoal=serde_json::from_value(value.clone()).unwrap();
        goal.compile().unwrap();
        let icon=goal.icon().unwrap().unwrap();
        assert_eq!(icon.reference.window.handle,11);
        assert_eq!(icon.reference.process_created,10);
        assert_eq!(icon.witness,"Ready");
        assert!(icon.reference.region.is_none());
        value["allow_visual"]=json!(false);
        assert!(serde_json::from_value::<ResolveGoal>(value.clone()).unwrap().compile().is_err());
        value["allow_visual"]=json!(true);
        value["desired"]["icon"]["window"]=json!({"handle":12});
        assert!(serde_json::from_value::<ResolveGoal>(value).is_err());
    }
    fn example()->Batch {
        serde_json::from_value(json!({"steps":[
            {"kind":"browser","action":{"type":"probe_text","id":"status","expected":"ready"}},
            {"kind":"browser","action":{"type":"check","id":"a"},"when":{"probe":1,"equals":true}},
            {"kind":"browser","action":{"type":"finish"}}
        ]})).unwrap()
    }
    #[test]
    fn false_is_a_verified_skip_and_failure_is_terminal() {
        let b=example();
        b.validate("http://127.0.0.1:8100").unwrap();
        let mut seen=vec![];
        drive(&b,&Cancel::default(),|_,n|{seen.push(n);Ok(json!({"verified":true,"matched":false}))}).unwrap();
        assert_eq!(seen,[1,3]);
        seen.clear();
        assert!(drive(&b,&Cancel::default(),|_,n|{
            seen.push(n);
            if n==2 {anyhow::bail!("uncertain");}
            Ok(json!({"verified":true,"matched":true}))
        }).is_err());
        assert_eq!(seen,[1,2]);
        assert!(drive(&b,&Cancel::default(),|_,_|Ok(json!({"verified":true}))).is_err());
    }
    #[test]
    fn wait_is_bounded_and_only_repeats_reads() {
        let mut b=example();
        let Step::Browser{until,..}=&mut b.steps[0] else {unreachable!()};
        *until=Some(Until{equals:true,attempts:2,interval_ms:25});
        b.validate("http://127.0.0.1:8100").unwrap();
        let mut calls=vec![];
        drive(&b,&Cancel::default(),|_,i| {
            calls.push(i); Ok(json!({"verified":true,"matched":calls.len()>1}))
        }).unwrap();
        assert_eq!(calls,[1,1,2,3]);
        calls.clear();
        assert!(drive(&b,&Cancel::default(),|_,i| {
            calls.push(i);Ok(json!({"verified":true,"matched":false}))
        }).is_err());
        assert_eq!(calls,[1,1]);
        let Step::Browser{until,..}=&mut b.steps[1] else {unreachable!()};
        *until=Some(Until{equals:true,attempts:2,interval_ms:25});
        assert!(b.validate("http://127.0.0.1:8100").is_err());
    }
    #[test]
    fn refreshed_false_skips_mutation() {
        let mut b=example();
        let Step::Browser{when:Some(w),..}=&mut b.steps[1] else {unreachable!()};
        w.fresh=true;
        let mut calls=vec![];
        drive(&b,&Cancel::default(),|_,i| {
            calls.push(i);Ok(json!({"verified":true,"matched":calls.len()==1}))
        }).unwrap();
        assert_eq!(calls,[1,1,3]);
    }
    #[test]
    fn reject_forward_reference_and_unfinished_batch() {
        let mut b=example();
        b.steps.swap(0,1);
        assert!(b.validate("http://127.0.0.1:8100").is_err());
        b.steps.swap(0,1);
        b.steps.pop();
        assert!(b.validate("http://127.0.0.1:8100").is_err());
    }
    #[test]
    fn auto_refreshes_invalidated_route_once_before_mutation(){
        let scope=json!({"window":{"handle":11,"pid":7,"name":"Editor","class":"Fixture"},
            "process_created":10,"path":[],"parent_runtime":[],"offset":0,"limit":16});
        let goal=|kind:&str,cap:&str,value:Value|json!({"scope":scope,"query":{"capability":cap,"automation_id":"21"},"desired":{"kind":kind,"value":value}});
        let mut probe=goal("probe_text","read",json!("ready"));
        probe["desired"]=json!({"kind":"probe_text","expected":"ready"});
        let batch:Batch=serde_json::from_value(json!({"steps":[
            {"kind":"desktop","goal":probe},
            {"kind":"browser","action":{"type":"probe_text","id":"dom_id:state","expected":"ready"}},
            {"kind":"desktop","goal":goal("text","set_value",json!("changed"))},
            {"kind":"auto","goal":goal("text","set_value",json!("final")),"action":{"type":"fill","id":"dom_id:edit","value":"final"},"desktop_ready":1,"browser_ready":2,"refresh_routes":true},
            {"kind":"browser","action":{"type":"finish"}}
        ]})).unwrap();
        batch.validate("http://127.0.0.1:8100").unwrap();
        let mut calls=Vec::new();
        drive(&batch,&Cancel::default(),|step,n|{
            calls.push(n);
            if n==4{assert!(matches!(step,Step::Desktop{..}));}
            Ok(json!({"verified":true,"matched":n==1}))
        }).unwrap();
        assert_eq!(calls,[1,2,3,1,4,5]);
        let mut calls=Vec::new();
        assert!(drive(&batch,&Cancel::default(),|_,n|{
            let first=calls.is_empty();calls.push(n);
            Ok(json!({"verified":true,"matched":first}))
        }).is_err());
        assert_eq!(calls,[1,2,3,1]);
    }

    #[test]
    fn equivalent_surfaces_lose_readiness_together(){
        let scope=json!({"window":{"handle":11,"pid":7,"name":"Editor","class":"Fixture"},
            "process_created":10,"path":[],"parent_runtime":[],"offset":0,"limit":16});
        let batch:Batch=serde_json::from_value(json!({"steps":[
            {"kind":"desktop","goal":{"scope":scope,"query":{"capability":"read","automation_id":"21"},
                "desired":{"kind":"probe_text","expected":"ready"}}},
            {"kind":"browser","action":{"type":"probe_text","id":"dom_id:state","expected":"ready"}},
            {"kind":"resolve","target":{"label":"Title","desired":{"kind":"text","value":"A"},"desktop":scope,"browser":true}},
            {"kind":"auto","goal":{"scope":scope,"query":{"capability":"set_value","automation_id":"21"},
                "desired":{"kind":"text","value":"B"}},"action":{"type":"fill","id":"dom_id:edit","value":"B"},
                "desktop_ready":1,"browser_ready":2},
            {"kind":"browser","action":{"type":"finish"}}
        ]})).unwrap();
        batch.validate("http://127.0.0.1:8100").unwrap();
        for count in 0..=1{
            let mut calls=Vec::new();
            let err=drive(&batch,&Cancel::default(),|step,n|{
                calls.push(n);
                if matches!(step,Step::Browser{action:Action::InspectRoute{..},..}){
                    return Ok(json!({"verified":true,"counts":[count],"input_dispatched":false,
                        "capability_status":if count==0{"missing"}else{"ready"}}));
                }
                Ok(json!({"verified":true,"matched":true}))
            }).unwrap_err();
            assert!(err.to_string().contains("no fresh matching route"));
            assert_eq!(calls,[1,2,3,3]);
        }
    }
    #[test]
    fn measured_assignment_never_replays_uncertain_native_mutation(){
        let scope=json!({"window":{"handle":11,"pid":7,"name":"Editor","class":"Fixture"},
            "process_created":10,"path":[],"parent_runtime":[],"offset":0,"limit":16});
        let resolve=|label:&str,web:bool|json!({"kind":"resolve","target":{"label":label,
            "desired":{"kind":"text","value":"Report"},"desktop":scope,"browser":web}});
        let batch:Batch=serde_json::from_value(json!({"steps":[
            resolve("A",false),resolve("B",true),resolve("C",true),
            {"kind":"browser","action":{"type":"finish"}}
        ]})).unwrap();
        batch.validate("http://127.0.0.1:8100").unwrap();
        for (scenario,cost,expected) in [
            ("native",1,vec!["native"]),("browser",900,vec!["browser"]),
            ("absent",1,vec!["native","browser"]),("uncertain",1,vec!["native"]),
            ("skipped",1,vec!["native"])
        ]{
            let mut attempts=Vec::new();
            let result=drive(&batch,&Cancel::default(),|step,index|match step{
                Step::Browser{action:Action::InspectRoute{..},..}=>Ok(json!({"verified":true,"counts":[1],
                    "input_dispatched":false,"capability_status":"ready"})),
                Step::Browser{action:Action::Fill{..},..}=>{
                    if index==3{attempts.push("browser");}
                    Ok(json!({"verified":true,"prepare_us":2,"dispatch_us":200,"verify_us":2}))
                }
                Step::Desktop{goal,..}=>{
                    if index==3{
                        attempts.push("native");
                        if scenario=="uncertain"{anyhow::bail!("goal has no unique exact candidate");}
                        if matches!(scenario,"absent"|"skipped"){
                            return desktop_goal::run(goal,|a|{
                                assert!(matches!(a,engine::Action::DesktopUiaSearch{..}));
                                Ok(json!({"verified":true,"authorization":"proposal_only","visible_traversal_exhausted":true,
                                    "candidates":[],"candidate_count":0,"identity_skipped":usize::from(scenario=="skipped"),
                                    "pending_pages":0,"depth_limited":false,"sibling_limited":false,
                                    "status":"no_candidate_in_observed_scope"}))
                            });
                        }
                    }
                    Ok(json!({"verified":true,"discovery_us":cost,"result":{"prepare_us":1,"dispatch_us":1,"verify_us":1}}))
                }
                Step::Browser{action:Action::Finish,..}=>Ok(json!({"verified":true})),
                _=>panic!("unexpected route"),
            });
            assert_eq!(result.is_ok(),!matches!(scenario,"uncertain"|"skipped"),"{scenario}: {result:?}");
            assert_eq!(attempts,expected,"{scenario}");
        }
    }
    #[test]
    fn single_goal_compiles_routes_and_refuses_ambiguity_or_replay(){
        let scope=json!({"window":{"handle":11,"pid":7,"name":"Editor","class":"Fixture"},
            "process_created":10,"path":[],"parent_runtime":[],"offset":0,"limit":16});
        let batch:Batch=serde_json::from_value(json!({"steps":[
            {"kind":"resolve","target":{"label":"Title","desired":{"kind":"text","value":"Report"},"desktop":scope,"browser":true}},
            {"kind":"browser","action":{"type":"finish"}}
        ]})).unwrap();
        batch.validate("http://127.0.0.1:8100").unwrap();
        for count in 0..=2{
            let mut calls=Vec::new();
            let result=drive(&batch,&Cancel::default(),|step,_|{
                match step{
                    Step::Browser{action:Action::InspectRoute{ids,capability},..}=>{
                        calls.push("probe");assert_eq!(ids, &vec!["role:textbox:Title".to_owned()]);assert_eq!(*capability,RouteCapability::Fill);
                        Ok(json!({"verified":true,"counts":[count],"input_dispatched":false,"capability_status":if count==0{"missing"}else{"ready"}}))
                    },
                    Step::Browser{action:Action::Fill{id,value},..}=>{
                        calls.push("browser");assert_eq!(id,"role:textbox:Title");assert_eq!(value,"Report");Ok(json!({"verified":true}))
                    },
                    Step::Desktop{goal,..}=>{
                        calls.push("native");assert_eq!(goal.query.name.as_deref(),Some("Title"));Ok(json!({"verified":true}))
                    },
                    Step::Browser{action:Action::Finish,..}=>{calls.push("finish");Ok(json!({"verified":true}))},
                    _=>panic!("uncompiled route"),
                }
            });
            assert_eq!(result.is_ok(),count!=2);
            assert_eq!(calls,match count{0=>vec!["probe","native","finish"],1=>vec!["probe","browser","finish"],_=>vec!["probe"]});
        }
        let mut calls=0;
        assert!(drive(&batch,&Cancel::default(),|step,_|{
            calls+=1;
            if matches!(step,Step::Browser{action:Action::InspectRoute{..},..}){
                Ok(json!({"verified":true,"counts":[1],"input_dispatched":false,"capability_status":"ready"}))
            }else{anyhow::bail!("uncertain browser action")}
        }).is_err());assert_eq!(calls,2);
        for (status,allowed) in [("unsupported",true),("blocked",false),("missing",false),("forged",false)]{
            let mut calls=0;
            let r=drive(&batch,&Cancel::default(),|step,_|{
                calls+=1;
                match step{
                    Step::Browser{action:Action::InspectRoute{..},..}=>Ok(json!({"verified":true,"counts":[1],"input_dispatched":false,"capability_status":status})),
                    Step::Desktop{..}|Step::Browser{action:Action::Finish,..}=>Ok(json!({"verified":true})),
                    _=>panic!("unexpected route")
                }
            });
            assert_eq!(r.is_ok(),allowed);assert_eq!(calls,if allowed{3}else{1});
        }
    }
    #[test]
    fn independent_visual_steps_require_exact_action_and_verified_witness(){
        let surface=json!({"window":{"handle":11,"pid":7,"name":"Canvas","class":"Fixture"},
            "process_created":10,"source":{"x":0,"y":0,"width":640,"height":480},
            "frame_sha256_base64":"a".repeat(64),"target":{"x":20,"y":40,"width":100,"height":50},"witness":"Completed"});
        let mut batch:Batch=serde_json::from_value(json!({"steps":[
            {"kind":"visual","action":{"type":"desktop_visual_click","request":surface}},
            {"kind":"browser","action":{"type":"finish"}}
        ]})).unwrap();
        batch.validate("http://127.0.0.1:8100").unwrap();
        let mut calls=Vec::new();
        drive(&batch,&Cancel::default(),|_,n|{calls.push(n);Ok(json!({"verified":true,"visible_witness_verified":true,"input_dispatched":true}))}).unwrap();
        assert_eq!(calls,[1,2]);
        calls.clear();
        assert!(drive(&batch,&Cancel::default(),|_,n|{calls.push(n);Ok(json!({"verified":true}))}).is_err());
        assert_eq!(calls,[1]);
        let Step::Visual{action,..}=&mut batch.steps[0] else{unreachable!()};
        *action=engine::Action::DesktopInspect;
        assert!(batch.validate("http://127.0.0.1:8100").is_err());
    }

    #[test]
    fn final_checks_use_fresh_state_and_never_replay_mutations(){
        let mut b=example();
        b.final_checks.push(FinalCheck{probe:1,equals:false});
        b.validate("http://127.0.0.1:8100").unwrap();
        let mut calls=vec![];
        drive(&b,&Cancel::default(),|_,n|{
            let first=calls.is_empty();calls.push(n);
            Ok(json!({"verified":true,"matched":first}))
        }).unwrap();
        assert_eq!(calls,[1,2,1,3]);
        calls.clear();
        assert!(drive(&b,&Cancel::default(),|_,n|{
            calls.push(n);Ok(json!({"verified":true,"matched":true}))
        }).is_err());
        assert_eq!(calls,[1,2,1]);
        b.final_checks[0].probe=2;
        assert!(b.validate("http://127.0.0.1:8100").is_err());
        b.final_checks[0].probe=1;
        b.final_checks.push(FinalCheck{probe:1,equals:true});
        assert!(b.validate("http://127.0.0.1:8100").is_err());
    }

    #[test]
    fn select_goal_retains_provider_role_and_explicit_browser_binding(){
        let scope=json!({"window":{"handle":11,"pid":7,"name":"Editor","class":"Fixture"},
            "process_created":10,"path":[],"parent_runtime":[],"offset":0,"limit":16});
        let request=json!({"label":"Second","desired":{"kind":"select","native_role":50019,
            "browser_binding":{"control":"dom_id:options","value":"second"}},"desktop":scope,"browser":true});
        let g:ResolveGoal=serde_json::from_value(request.clone()).unwrap();
        let (native,web,visual)=g.compile().unwrap();
        let n=native.unwrap();
        assert!(matches!(n.desired,desktop_goal::Desired::Select));
        assert_eq!(n.query.role_hint,Some(50019));
        assert_eq!(n.query.name.as_deref(),Some("Second"));
        assert_eq!(web,Some(Action::Select{id:"dom_id:options".into(),value:"second".into()}));
        assert!(visual.is_none());
        for (field,value) in [("native_role",json!(50004)),("browser_binding",Value::Null)]{
            let mut invalid=request.clone();invalid["desired"][field]=value;
            let g:ResolveGoal=serde_json::from_value(invalid).unwrap();
            assert!(g.compile().is_err());
        }
        let mut invalid=request;invalid["allow_visual"]=json!(true);
        assert!(serde_json::from_value::<ResolveGoal>(invalid).unwrap().compile().is_err());
    }

}
