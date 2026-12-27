//! Shared Workbench objective lifecycle. Execution authority stays with scoped brokers.
use super::*;
use super::{planning::{rejected,Exchange,Planning},wording::{self,Act,Kind,Reading}};
use std::{cell::{Cell,OnceCell,RefCell},collections::BTreeMap,time::Duration};

pub(super) fn objective_cancel()->Result<Cancel>{
    // A single ceiling covers all stages, including contract and review calls.
    // Adapters retain their smaller stage limits.
    limited(Cancel::default())
}
pub(super) fn limited(cancel:Cancel)->Result<Cancel>{cancel.with_planning_limit(planning::limiter_with_default(12)?)}

#[derive(Clone,Copy,PartialEq,Eq,Serialize)]
#[serde(rename_all="snake_case")]
enum Status{FullyVerified,PartiallySatisfied,Unsupported,Blocked,EffectUncertain,Cancelled}

#[derive(Clone,Copy,PartialEq,Eq,Serialize)]
#[serde(rename_all="snake_case")]
pub(super) enum Criterion{OriginalIntent,Answer,Delivery,ObservedOutcome,WorkflowNode}

#[derive(Clone,Copy,Serialize)]
#[serde(rename_all="snake_case")]
pub(super) enum Progress{TargetIdentified,ActionProposed,ActionApproved,ActionDispatched,EffectIndependentlyVerified}

#[derive(Serialize)]
struct Requirement{
    criterion:Criterion,
    satisfied:bool,
    #[serde(skip_serializing_if="Option::is_none")]
    stage:Option<usize>,
    #[serde(skip_serializing_if="is_false")]
    skipped:bool,
    #[serde(skip_serializing_if="Option::is_none")]
    excerpt:Option<String>,
}

fn is_false(value:&bool)->bool{!*value}

#[derive(Serialize)]
struct ResultEvent<'a>{
    event:&'static str,
    status:Status,
    objective_verified:bool,
    verified_effects:usize,
    satisfied_requirements:usize,
    outstanding_requirements:usize,
    requirements:&'a [Requirement],
    observation_count:usize,
    planning_attempts:u8,
    reason:Option<&'static str>,
    read_results:&'a [Value],
}

#[derive(Clone,Copy,Default,PartialEq,Eq)]
pub(super) enum Confirmation{
    #[default]
    Strict,
    /// One reviewed plan covers its exact listed effects.
    Scoped,
    /// The instruction itself covers ordinary edits it states word for word.
    /// Presses, public sites and anything uncertain still need a plan review.
    Instructed,
}

/// The fact a conditional stage depends on, kept so that it can be observed
/// again right before each change the stage makes.
pub(super) struct Guard{
    pub(super) fact:Fact,
    pub(super) equals:bool,
}
pub(super) enum Fact{
    Check{workspace:std::path::PathBuf,request:Box<RoutedRequest>,route:Route,check:StageCheck},
    Probe(crate::browser::Action),
}
pub(super) type Dispatch<'d>=dyn FnMut(&crate::browser::Action)->Result<Value>+'d;

/// Something the operator has either granted for the whole objective or must
/// review now. Effects are absent on purpose: a grant never covers one.
#[derive(Clone,Copy)]
pub(super) enum Permission<'p>{
    /// Open, inspect or read back a selected scope.
    Observe,
    /// Send the instruction and control metadata to the named planner.
    Disclose,
    /// Accept a reading of the instruction that a later effect review repeats.
    Interpret,
    /// Read one workspace file the instruction names.
    Source(&'p str),
    /// Send short visible text from a selected scope to check an answer.
    Answer,
}

struct Grant{reviewed:Duration,granted:Instant,destination:String,workspace:Option<(std::path::PathBuf,[u64;2])>}

pub(super) struct Coordinator<'a>{
    intent:String,
    scopes:Vec<&'static str>,
    task:goal_agent::ObjectiveSession<'a>,
    cancel:&'a Cancel,
    requirements:RefCell<Vec<Requirement>>,
    // Mutation dispatch is tracked independently of verification or exit status.
    in_flight:Cell<bool>,
    acceptance_slot:Cell<usize>,
    effects:Cell<usize>,
    observations:Cell<usize>,
    reason:Cell<Option<&'static str>>,
    read_only:Cell<bool>,
    preview:bool,
    confirmation:Confirmation,
    grant:RefCell<Option<Grant>>,
    memory:OnceCell<plan_memory::PlanMemory>,
    reads:RefCell<Vec<Value>>,
    guard:RefCell<Option<Guard>>,
    guard_fresh:Cell<bool>,
    background:RefCell<BTreeSet<String>>,
    journal:OnceCell<journal::Journal>,
}

/// Time an objective grant covers, not counting waits for the operator.
const GRANT:Duration=Duration::from_secs(300);

impl<'a> Coordinator<'a>{
    pub(super) fn new(intent:String,scopes:Vec<&'static str>,cancel:&'a Cancel)->Result<Self>{
        ensure!(!intent.trim().is_empty()&&intent.len()<=4096&&!intent.chars().any(char::is_control),
            "invalid Workbench objective intent");
        let state=Self{intent,scopes,task:goal_agent::ObjectiveSession::start(cancel)?,cancel,
            requirements:RefCell::new(vec![Requirement{criterion:Criterion::OriginalIntent,satisfied:false,stage:None,skipped:false,excerpt:None}]),
            acceptance_slot:Cell::new(0),in_flight:Cell::new(false),effects:Cell::new(0),observations:Cell::new(0),
            reason:Cell::new(None),read_only:Cell::new(false),preview:false,confirmation:Confirmation::Strict,
            grant:RefCell::new(None),memory:OnceCell::new(),reads:RefCell::new(Vec::new()),
            guard:RefCell::new(None),guard_fresh:Cell::new(false),background:RefCell::new(BTreeSet::new()),journal:OnceCell::new()};
        println!("{}",json!({"event":"objective_started","intent_sha256":hash(&json!(state.intent))?,
            "authorized_scope_kinds":state.scopes}));
        Ok(state)
    }
    pub(super) fn with_confirmation(mut self,policy:Confirmation)->Self{
        self.confirmation=policy;
        self
    }
    pub(super) fn with_limits(mut self,read_only:bool,preview:bool)->Self{
        self.read_only.set(read_only);
        self.preview=preview;
        self
    }
    /// Show the plan and stop before doing any of it.
    pub(super) fn is_preview(&self)->bool{self.preview}
    pub(super) fn scoped_review(&self)->bool{self.confirmation!=Confirmation::Strict}
    pub(super) fn instructed_review(&self)->bool{self.confirmation==Confirmation::Instructed}
    /// Whether the reviewed instruction already authorizes these acts: ordinary
    /// edits on the operator's own surfaces, each stated in full.
    pub(super) fn instructed(&self,acts:&[Act<'_>],own_surface:bool)->Result<bool>{
        let ordinary=self.confirmation==Confirmation::Instructed&&own_surface&&!acts.is_empty()
            &&acts.iter().all(|act|!matches!(act.kind,Kind::Press))&&self.covered(Permission::Observe)?;
        if ordinary{
            println!("{}",json!({"event":"effects_covered_by_instruction","acts":acts.iter().map(describe).collect::<Vec<_>>()}));
        }
        Ok(ordinary)
    }
    /// Make every change until `lift` depend on this fact still holding.
    pub(super) fn set_guard(&self,guard:Option<Guard>){
        *self.guard.borrow_mut()=guard;
        self.guard_fresh.set(false);
    }
    /// Observe the governing condition again. Call right before a change.
    pub(super) fn recheck(&self,page:Option<&mut Dispatch<'_>>)->Result<()>{
        let guard=self.guard.borrow();
        let Some(guard)=guard.as_ref() else{return Ok(());};
        let holds=match &guard.fact{
            Fact::Check{workspace,request,route,check}=>observe_check(workspace,request,*route,check,page,self.cancel)?,
            Fact::Probe(action)=>page.context("the condition's page is unavailable for a fresh check")?(action)?["matched"]
                .as_bool().context("missing condition probe result")?,
        };
        println!("{}",json!({"event":"condition_rechecked","holds":holds==guard.equals}));
        ensure!(holds==guard.equals,"the condition no longer holds, so the change it governs was not made");
        self.guard_fresh.set(true);
        Ok(())
    }
    pub(super) fn memory(&self)->Option<&plan_memory::PlanMemory>{self.memory.get()}
    pub(super) fn remember_plans(&self,workspace:&Path,cache:&Path,scope:&Value,reuse:bool)->Result<()>{
        // A plan cache inside the workspace would be readable as user files.
        let Ok(opened)=Workspace::open(cache) else{return Ok(());};
        let workspace=Workspace::open(workspace)?;
        ensure!(!opened.root().starts_with(workspace.root())&&!workspace.root().starts_with(opened.root()),"cache must be separate from workspace");
        let memory=plan_memory::PlanMemory::open(cache,scope,&self.intent,reuse,|prompt|self.task.approve(prompt))?;
        ensure!(self.memory.set(memory).is_ok(),"objective plan memory is already open");
        Ok(())
    }
    /// Remember presses across an interrupted run of this same objective.
    pub(super) fn open_journal(&self,cache:&Path,scope:&Value)->Result<()>{
        if Workspace::open(cache).is_ok(){let _=self.journal.set(journal::Journal::open(cache,&json!([self.intent,scope]))?);}
        Ok(())
    }
    pub(super) fn close_journal(&self){
        if let Some(journal)=self.journal.get().filter(|_|self.intent_verified()&&!self.in_flight.get()){journal.finish();}
    }
    /// A warning for the review of a press that may already have happened.
    pub(super) fn repeat_warning(&self,acts:&[Act<'_>])->&'static str{
        if acts.iter().any(|act|act.kind==Kind::Press&&self.journal.get().is_some_and(|journal|journal.repeats(&describe(act)))){
            "An earlier run of this objective already pressed this and did not finish, so pressing it again may repeat its effect. "
        }else{""}
    }
    pub(super) fn note_press(&self,act:&Act<'_>)->Result<()>{self.journal.get().map_or(Ok(()),|journal|journal.note(&describe(act)))}
    /// Offer to keep the plan once every original requirement is verified.
    pub(super) fn learn_plan(&self)->Result<()>{
        if let Some(memory)=self.memory().filter(|_|self.intent_verified()&&!self.in_flight.get()){
            memory.store(|prompt|consent(prompt,self.cancel))?;
        }
        Ok(())
    }

    /// Review the whole objective once. Later reviews within these exact
    /// scopes and this destination are then covered, but never an effect.
    pub(super) fn authorize_objective(&self,scopes:&Value,workspace:Option<&Path>)->Result<()>{
        let destination=crate::planner::planning_destination()?;
        let workspace=workspace.map(|path|->Result<_>{let opened=Workspace::open(path)?;Ok((opened.root().to_owned(),opened.identity()?))}).transpose()?;
        let effects=if self.confirmation==Confirmation::Instructed{
            "Ordinary edits and new files that the instruction states in full are made without asking again, and each one is checked. You are asked before any button is pressed, before anything is changed on a public website, and whenever the request is unclear."
        }else{"Every change still needs its exact plan reviewed."};
        self.task.approve(&format!("Authorize this objective within these scopes? Allow local observation of the selected scopes, reading files the instruction names, and sending the instruction, file names, control labels and the short visible text needed to check an answer only to the listed destination. {effects} {}",
            crate::approval::display_json(&json!({"instruction":self.intent,"scopes":scopes,
                "workspace":workspace.as_ref().map(|(path,_)|path),"planning_destination":destination}))?))?;
        *self.grant.borrow_mut()=Some(Grant{granted:Instant::now(),reviewed:self.cancel.review_time(),destination,workspace});
        println!("{}",json!({"event":"objective_authorization_granted","expires_after_secs":GRANT.as_secs(),"covers_effects":self.confirmation==Confirmation::Instructed}));
        Ok(())
    }
    fn covered(&self,permission:Permission<'_>)->Result<bool>{
        let grant=self.grant.borrow();
        let Some(grant)=grant.as_ref() else{return Ok(false);};
        self.cancel.check()?;
        let waited=self.cancel.review_time().saturating_sub(grant.reviewed);
        ensure!(grant.granted.elapsed().saturating_sub(waited)<GRANT,"objective authorization expired");
        if let Some((path,identity))=&grant.workspace{
            ensure!(Workspace::open(path)?.identity()?==*identity,"authorized workspace identity changed");
        }
        Ok(match permission{
            Permission::Disclose=>{
                ensure!(crate::planner::planning_destination()?==grant.destination,"authorized planning destination changed");
                true
            }
            Permission::Source(path)=>grant.workspace.is_some()&&goal_agent::names_output(&self.intent,path),
            Permission::Answer=>{
                ensure!(crate::planner::planning_destination()?==grant.destination,"authorized planning destination changed");
                true
            }
            Permission::Observe|Permission::Interpret=>true,
        })
    }
    /// Ask unless the operator's objective grant already answers this.
    pub(super) fn review(&self,permission:Permission<'_>,prompt:&str)->Result<()>{
        if self.covered(permission)?{Ok(())}else{self.task.approve(prompt)}
    }
    pub(super) fn session(&self)->&goal_agent::ObjectiveSession<'a>{&self.task}
    pub(super) fn intent(&self)->&str{&self.intent}
    pub(super) fn has_negative_existence(&self)->bool{self.reads.borrow().iter().any(|read|read.pointer("/result/exists")==Some(&Value::Bool(false)))}
    pub(super) fn is_read_only(&self)->bool{self.read_only.get()}
    pub(super) fn require(&self,criterion:Criterion)->usize{
        let mut requirements=self.requirements.borrow_mut();
        let slot=requirements.len();
        requirements.push(Requirement{criterion,satisfied:false,stage:None,skipped:false,excerpt:None});
        slot
    }
    pub(super) fn verify(&self,requirement:usize){
        self.requirements.borrow_mut()[requirement].satisfied=true;
    }
    pub(super) fn semantic_contract(&self,intent:&str,surface:AcceptanceSurface)->Result<Acceptance>{
        self.semantic_contract_impl(intent,surface,None)
    }
    pub(super) fn semantic_workspace_contract(&self,intent:&str,authorization:&workspace_authorization::WorkspaceAuthorization<'_>)->Result<Acceptance>{
        self.semantic_contract_impl(intent,AcceptanceSurface::Workspace,Some(authorization))
    }
    fn semantic_contract_impl(&self,intent:&str,surface:AcceptanceSurface,
        authorization:Option<&workspace_authorization::WorkspaceAuthorization<'_>>)->Result<Acceptance>{
        ensure!(self.cancel.planning_available(None),"objective-wide planning call budget exhausted");
        // Splitting a sentence into requirements must not lose what governs it.
        ensure!(matches!(surface,AcceptanceSurface::Research)||!wording::conditional(intent),
            "part of this request depends on a condition that was not checked");
        let query=AcceptanceQuery{intent:intent.to_owned(),surface};
        let display=crate::approval::display_json(&query)?;
        let (_,requirements)=Planning::single(self.cancel,"objective_acceptance_contract",self.memory()).propose(query,Exchange{
            disclose:&|_|match authorization{
                Some(authority)=>authority.check_disclosure(self,intent),
                None=>self.review(Permission::Disclose,&format!("Send the original instruction to {} to identify its material requirements before choosing evidence? {display}",
                    crate::planner::planning_destination()?)),
            },
            retry:&||{
                self.review(Permission::Disclose,&format!("Request one corrected acceptance contract from {} using only the same original instruction? {display}",
                    crate::planner::planning_destination()?))?;
                authorization.map_or(Ok(()),|authority|authority.check_disclosure(self,intent))
            },
            refresh:None,
            ask:&mut |query,repair,_|{
                // Reviewed requirements are the same type from any reply format.
                let requirements=crate::worker::acceptance_contract(query,repair,self.cancel)?.requirements_for_review(query)
                    .map_err(|error|crate::planner::InvalidPlanningReply{message:error.to_string(),usage:json!({})})?;
                Ok(AcceptanceProposal::Verbatim{requirements})
            },
            abstained:&|_|false,
            shape:Some(&|query|json!(query.surface)),
            valid:&|query,proposal|proposal.clone().requirements_for_review(query).map(|_|()),
        })?;
        let AcceptanceProposal::Verbatim{requirements}=requirements else{anyhow::bail!("unreviewable acceptance contract");};
        // "What happens if a pod fails?" is a topic. "If it fails, save it" is an
        // order for the delivery, which research has no way to check.
        ensure!(!matches!(surface,AcceptanceSurface::Research)||!requirements.iter().any(|item|item.kind.is_delivery())
            ||!wording::orders_conditionally(intent)&&!requirements.iter().any(|item|item.kind.is_delivery()&&wording::conditional(&item.excerpt)),
            "saving or transferring this result depends on a condition that was not checked");
        if authorization.is_none(){
            self.review(Permission::Interpret,&format!("Approve these acceptance requirements for the original objective? Execution still needs separate approval. {}",
                crate::approval::display_json(&requirements)?))?;
        }
        let slots=requirements.iter().map(|requirement|{
            let slot=self.require(match requirement.kind{
                AcceptanceKind::WorkspaceDelivery|AcceptanceKind::NativeDelivery=>Criterion::Delivery,
                AcceptanceKind::Other=>Criterion::ObservedOutcome,
                AcceptanceKind::Answer|AcceptanceKind::Quotation=>Criterion::Answer,
            });
            self.requirements.borrow_mut()[slot].excerpt=Some(requirement.excerpt.clone());
            slot
        }).collect();
        Ok(Acceptance{requirements,slots,parent:self.acceptance_slot.get()})
    }
    pub(super) fn accept_evidence(&self,contract:&Acceptance,ids:&[u8])->Result<()>{
        for id in ids{
            let index=usize::from(*id).checked_sub(1).context("invalid acceptance requirement ID")?;
            self.verify(*contract.slots.get(index).context("unoffered acceptance requirement")?);
        }
        if contract.slots.iter().all(|&slot|self.requirements.borrow()[slot].satisfied){
            self.verify(contract.parent);
        }
        Ok(())
    }
    /// The effect clauses these acts fully account for. Words they leave
    /// unexplained go to one independent review, which can only call them
    /// background. Anything else stops the objective before it changes more.
    pub(super) fn settle(&self,contract:&Acceptance,acts:&[Act<'_>],live:&[&str],context:&[&str],complete:bool)->Result<Vec<u8>>{
        let mut settled=Vec::new();
        for (id,performed,reading) in contract.readings(acts,live,context,complete){
            match reading{
                Reading::Full=>settled.push(id),
                Reading::Open(phrases)=>{
                    if !complete{continue;}
                    self.explain(&contract.requirements[usize::from(id)-1].excerpt,performed,phrases)?;
                    settled.push(id);
                }
                Reading::Refused(reason)=>anyhow::bail!("{reason}"),
                Reading::Missing(name)=>{if complete{anyhow::bail!("part of the request is not done: {name}");}}
            }
        }
        Ok(settled)
    }
    /// Ask once whether unexplained words are only background.
    pub(super) fn explain(&self,clause:&str,performed:Vec<String>,phrases:Vec<String>)->Result<()>{
        let phrases:Vec<_>=phrases.into_iter().filter(|phrase|!self.background.borrow().contains(&format!("{clause}\0{phrase}"))).collect();
        if phrases.is_empty(){return Ok(());}
        let unclear=||format!("the request also says \"{}\", which this task did not do or could not confirm",phrases.join("\", \""));
        ensure!(phrases.len()<=12&&!performed.is_empty()&&self.cancel.planning_available(None),"{}",unclear());
        let query=read_review::CoverageReview{instruction:clause.to_owned(),performed,
            unexplained:phrases.iter().enumerate().map(|(index,phrase)|(index as u8+1,phrase.clone())).collect()};
        query.validate()?;
        let shown=crate::approval::display_json(&query)?;
        let disclose=||self.review(Permission::Disclose,&format!("Ask {} whether these words of the request need anything more? {shown}",
            crate::planner::planning_destination()?));
        let (_,decision)=Planning::single(self.cancel,"coverage_review",self.memory()).propose(query.clone(),Exchange{
            disclose:&|_|disclose(),retry:&disclose,refresh:None,
            ask:&mut |query,_,_|worker::coverage_review(query,self.cancel),abstained:&|_|false,
            shape:Some(&|query|json!(query)),valid:&|_,_|Ok(()),
        }).with_context(unclear)?;
        if let Some(phrase)=query.unmet(&decision){
            println!("{}",json!({"event":"objective_requirement_unfinished","remaining":phrase}));
            anyhow::bail!("{}",unclear());
        }
        self.background.borrow_mut().extend(phrases.iter().map(|phrase|format!("{clause}\0{phrase}")));
        Ok(())
    }
    pub(super) fn accept_original(&self){self.verify(self.acceptance_slot.get());}
    pub(super) fn intent_verified(&self)->bool{self.requirements.borrow().iter().all(|r|r.satisfied||r.skipped)}
    pub(super) fn observe(&self){self.observations.set(self.observations.get()+1);}
    pub(super) fn progress(&self,phase:Progress){
        println!("{}",json!({"event":"objective_progress","phase":phase}));
    }
    pub(super) fn read(&self,value:Value){
        let mut reads=self.reads.borrow_mut();
        if reads.len()<32{reads.push(value);}
    }
    /// The broker closure must include its effect witness. Errors after
    /// dispatch leave the objective uncertain, including late cancellation.
    pub(super) fn verified_mutation<T>(state:Option<&Self>,perform:impl FnOnce()->Result<T>)->Result<T>{
        if let Some(state)=state{state.dispatch_mutation()?;}
        let receipt=perform()?;
        if let Some(state)=state{
            state.cancel.check()?;
            state.verify_mutation();
        }
        Ok(receipt)
    }

    pub(super) fn dispatch_mutation(&self)->Result<()>{
        self.cancel.check()?;
        ensure!(!self.read_only.get(),"the discovered objective grants only read-only work");
        ensure!(self.guard.borrow().is_none()||self.guard_fresh.replace(false),"a conditional change was not rechecked");
        ensure!(!self.in_flight.replace(true),"cannot replay an uncertain objective effect");
        self.progress(Progress::ActionDispatched);
        Ok(())
    }
    pub(super) fn verify_mutation(&self){
        if self.in_flight.replace(false){
            self.effects.set(self.effects.get()+1);
            self.progress(Progress::EffectIndependentlyVerified);
        }
    }
    /// A dispatched change whose effect never showed. It stays unverified for the
    /// final result, and a later look decides what happens next.
    pub(super) fn accept_unclear(&self){self.in_flight.set(false);}
    pub(super) fn unsupported(&self){self.reason.set(Some("unsupported_capability"));}
    pub(super) fn checkpointed(&self){self.reason.set(Some("checkpoint_saved"));}
    fn result<'b>(&self,successful_exit:bool,requirements:&'b [Requirement],reads:&'b [Value])->ResultEvent<'b>{
        let satisfied=requirements.iter().filter(|requirement|requirement.satisfied).count();
        let outstanding=requirements.iter().filter(|requirement|!requirement.satisfied&&!requirement.skipped).count();
        let cancelled=self.cancel.check().is_err();
        let uncertain=self.in_flight.get();
        let effects=self.effects.get();
        let status=if uncertain{Status::EffectUncertain}else if cancelled{Status::Cancelled}
            else if successful_exit&&outstanding==0{Status::FullyVerified}
            else if satisfied>0||effects>0{Status::PartiallySatisfied}
            else if self.reason.get()==Some("unsupported_capability"){Status::Unsupported}
            else{Status::Blocked};
        ResultEvent{event:"objective_result",status,objective_verified:status==Status::FullyVerified,
            verified_effects:effects,satisfied_requirements:satisfied,outstanding_requirements:outstanding,
            requirements,observation_count:self.observations.get(),planning_attempts:self.cancel.planning_attempts(),
            reason:self.reason.get(),read_results:reads}
    }
    // Adapters verify their own acceptance slot. A nested stage cannot
    // discharge the user's original objective.
    fn in_stage<T>(&self,slot:usize,run:impl FnOnce()->Result<T>)->Result<T>{
        ensure!(!self.in_flight.get(),"cannot start a stage after an uncertain effect");
        let previous=self.acceptance_slot.replace(slot);
        let result=run();
        self.acceptance_slot.set(previous);
        result
    }

    pub(super) fn finish<T>(&self,result:Result<T>)->Result<T>{
        let requirements=self.requirements.borrow();
        let reads=self.reads.borrow();
        let event=self.result(result.is_ok(),&requirements,&reads);
        if let Some(budget)=self.cancel.inference_budget_summary(){
            println!("{}",json!({"event":"objective_inference_budget","budget":budget}));
        }
        println!("{}",serde_json::to_string(&event)?);
        result
    }
}

#[derive(Clone,Copy,Serialize,Deserialize)]
#[serde(rename_all="snake_case")]
pub(crate) enum AcceptanceSurface{Native,Browser,Research,Workspace}

#[derive(Clone,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct AcceptanceQuery{
    pub(crate) intent:String,
    pub(crate) surface:AcceptanceSurface,
}

// A boundary is the end of a whitespace-delimited word in the original UTF-8
// source. Punctuation and spacing inside a requirement are never normalized.
fn acceptance_words(intent:&str)->impl Iterator<Item=(usize,&str)>{
    let mut offset=0;
    intent.split_inclusive(char::is_whitespace).filter_map(move |part|{
        let start=offset;
        offset+=part.len();
        let word=part.trim_end();
        (!word.is_empty()).then_some((start+word.len(),word))
    })
}

impl AcceptanceQuery{
    #[cfg(feature="model")]
    pub(crate) fn numbered_words(&self)->Vec<(usize,&str)>{
        acceptance_words(&self.intent).enumerate().map(|(index,(_,word))|(index+1,word)).collect()
    }
}

#[derive(Clone,Debug,PartialEq,Eq,Serialize,Deserialize)]
#[serde(rename_all="snake_case")]
pub(crate) enum AcceptanceKind{Answer,Quotation,WorkspaceDelivery,NativeDelivery,Other}

impl AcceptanceKind{
    fn is_delivery(&self)->bool{matches!(self,Self::WorkspaceDelivery|Self::NativeDelivery)}
}

#[derive(Clone,Debug,PartialEq,Eq,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct AcceptanceRequirement{
    pub(crate) kind:AcceptanceKind,
    pub(crate) excerpt:String,
    #[serde(default,skip_serializing_if="Option::is_none")]
    pub(crate) destination:Option<String>,
}

#[derive(Clone,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct IndexedAcceptanceRequirement{
    kind:AcceptanceKind,
    through_word:usize,
    #[serde(default,skip_serializing_if="Option::is_none")]
    destination:Option<String>,
}

#[derive(Clone,Serialize,Deserialize)]
#[serde(untagged,deny_unknown_fields)]
pub(crate) enum AcceptanceProposal{
    Indexed{requirements_by_word:Vec<IndexedAcceptanceRequirement>},
    Verbatim{requirements:Vec<AcceptanceRequirement>},
}

#[cfg(feature="model")]
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct SchemaAcceptanceProposal{
    requirements_by_word:Vec<SchemaRequirement>,
}

#[cfg(feature="model")]
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SchemaRequirement{
    kind:AcceptanceKind,
    through_word:usize,
    #[serde(deserialize_with="required_destination")]
    destination:Option<String>,
}

#[cfg(feature="model")]
fn required_destination<'de,D:serde::Deserializer<'de>>(deserializer:D)->std::result::Result<Option<String>,D::Error>{
    Option::deserialize(deserializer)
}

#[cfg(feature="model")]
impl From<SchemaAcceptanceProposal> for AcceptanceProposal{
    fn from(proposal:SchemaAcceptanceProposal)->Self{
        Self::Indexed{requirements_by_word:proposal.requirements_by_word.into_iter().map(|item|
            IndexedAcceptanceRequirement{kind:item.kind,through_word:item.through_word,destination:item.destination}
        ).collect()}
    }
}

pub(super) struct Acceptance{
    requirements:Vec<AcceptanceRequirement>,
    slots:Vec<usize>,
    parent:usize,
}

impl Acceptance{
    pub(super) fn requirements(&self)->&[AcceptanceRequirement]{&self.requirements}

    /// Locate one original effect clause for a concrete target and any
    /// literal value or outcome. Review and fresh verification are separate.
    pub(super) fn effect_binding(&self,target:&str,literal:Option<&str>)->Option<(u8,&AcceptanceRequirement)>{
        let mut matches=self.requirements.iter().enumerate().filter(|(_,requirement)|
            requirement.kind==AcceptanceKind::Other&&wording::names(&requirement.excerpt,target)&&
            literal.is_none_or(|value|wording::states(&requirement.excerpt,value)));
        let (index,requirement)=matches.next()?;
        if matches.next().is_some(){return None;}
        Some((u8::try_from(index+1).ok()?,requirement))
    }

    /// Bind every proposed change to its original clause, or none of them. One
    /// clause may ask for several changes.
    pub(super) fn bind_effects(&self,acts:&[Act<'_>])->Option<Vec<(u8,&AcceptanceRequirement)>>{
        acts.iter().map(|act|self.effect_binding(act.label,act.value)).collect()
    }

    /// Read each clause against the acts that belong to it. `complete` means no
    /// later plan will add to them, so every effect clause must be explained.
    fn readings(&self,acts:&[Act<'_>],live:&[&str],context:&[&str],complete:bool)->Vec<(u8,Vec<String>,Reading)>{
        self.requirements.iter().enumerate().filter(|(_,requirement)|requirement.kind==AcceptanceKind::Other).filter_map(|(index,requirement)|{
            let id=index as u8+1;
            let own=acts.iter().filter(|act|self.effect_binding(act.label,act.value).is_some_and(|(bound,_)|bound==id)).copied().collect::<Vec<_>>();
            if own.is_empty()&&!complete{return None;}
            let reading=if own.is_empty()&&!wording::only_protects(&requirement.excerpt,live,context){Reading::Missing(requirement.excerpt.clone())}
                else{wording::account(&requirement.excerpt,&own,live,context)};
            Some((id,own.iter().map(describe).collect(),reading))
        }).collect()
    }

    /// Whether this plan can be what the request asks for. A refusal or a gap
    /// earns the planner its one corrected attempt.
    pub(super) fn check_plan(&self,acts:&[Act<'_>],live:&[&str],context:&[&str],complete:bool)->Result<()>{
        for act in acts{
            if self.effect_binding(act.label,act.value).is_none(){
                return Err(rejected(format!("no single part of the request asks to {}",describe(act))));
            }
        }
        for (_,_,reading) in self.readings(acts,live,context,complete){
            match reading{
                Reading::Refused(reason)=>return Err(rejected(reason)),
                Reading::Missing(name) if complete=>return Err(rejected(format!("the plan leaves part of the request undone: {name}"))),
                _=>{}
            }
        }
        Ok(())
    }

    pub(super) fn answer_requirements(&self)->Vec<(u8,AcceptanceRequirement)>{
        self.requirements.iter().enumerate().filter(|(_,r)|matches!(r.kind,AcceptanceKind::Answer|AcceptanceKind::Quotation))
            .map(|(index,r)|(index as u8+1,r.clone())).collect()
    }
    pub(super) fn delivery(&self)->Option<(u8,&AcceptanceRequirement)>{
        self.requirements.iter().enumerate().find(|(_,r)|r.kind.is_delivery()).map(|(i,r)|(i as u8+1,r))
    }
    pub(super) fn has_effects(&self)->bool{self.has_other()||self.delivery().is_some()}
    pub(super) fn read_only(&self)->bool{
        self.requirements.iter().all(|r|matches!(r.kind,AcceptanceKind::Answer|AcceptanceKind::Quotation))
    }
    pub(super) fn has_other(&self)->bool{
        self.requirements.iter().any(|r|r.kind==AcceptanceKind::Other)
    }
}

pub(super) fn describe(act:&Act<'_>)->String{
    let (label,value)=(act.label,act.value.unwrap_or_default());
    match act.kind{
        Kind::Copy=>format!("copy {value:?} into {label:?}"),
        Kind::Put=>format!("put {value:?} in {label:?}"),
        Kind::State(on)=>format!("turn {label:?} {}",if on{"on"}else{"off"}),
        Kind::Press|Kind::Pick if value.is_empty()=>format!("press {label:?}"),
        Kind::Press|Kind::Pick=>format!("press {label:?} and see {value:?}"),
        Kind::Edit if wording::document_word(label).is_some_and(|word|word==label)=>format!("add {value:?} at the end of the document"),
        Kind::Edit=>format!("replace {label:?} with {value:?} in the document"),
        Kind::Read=>format!("report the value of {label:?}"),
        Kind::Create if value.is_empty()=>format!("create {label:?}"),
        Kind::Create=>format!("create the file {label:?} containing {value:?}"),
        Kind::Exists=>format!("report whether {label:?} exists"),
        Kind::ReadFile=>format!("report the full contents of the file {label:?}"),
        Kind::List=>"list the names in the workspace".into(),
    }
}

fn next_requirement<'a>(remaining:&'a str,excerpt:&str)->Result<&'a str>{
    ensure!(!excerpt.is_empty()&&excerpt.trim()==excerpt&&excerpt.len()<=4096,
        "invalid objective requirement excerpt");
    let rest=remaining.strip_prefix(excerpt).context("requirement does not match the original instruction")?;
    ensure!(rest.chars().next().is_none_or(char::is_whitespace),"requirements must end at a source phrase boundary");
    Ok(rest.trim_start())
}

impl AcceptanceProposal{
    fn requirements_for_review(self,query:&AcceptanceQuery)->Result<Vec<AcceptanceRequirement>>{
        let requirements=self.validate(query)?;
        if matches!(query.surface,AcceptanceSurface::Research)&&requirements.iter().any(|item|item.kind.is_delivery()){
            // The research adapter needs a factual requirement to verify before
            // delivery. A valid delivery span cannot substitute for that proof.
            ensure!(requirements.iter().any(|item|matches!(item.kind,AcceptanceKind::Answer|AcceptanceKind::Quotation)),
                "research delivery requires a separate answer or quotation requirement");
        }
        Ok(requirements)
    }

    fn bind_words(query:&AcceptanceQuery,indexed:Vec<IndexedAcceptanceRequirement>)->Result<Vec<AcceptanceRequirement>>{
        let ends=acceptance_words(&query.intent).map(|(end,_)|end).collect::<Vec<_>>();
        let mut start=0;
        let mut previous=0;
        let mut requirements=Vec::with_capacity(indexed.len());
        for requirement in indexed{
            ensure!(requirement.through_word>previous,"acceptance word boundaries must strictly advance");
            let end=*ends.get(requirement.through_word-1).context("acceptance word boundary outside original instruction")?;
            requirements.push(AcceptanceRequirement{kind:requirement.kind,
                excerpt:query.intent[start..end].trim_start().to_owned(),destination:requirement.destination});
            previous=requirement.through_word;
            start=end;
        }
        ensure!(previous==ends.len(),"acceptance requirements omit original instruction text");
        Ok(requirements)
    }

    fn validate(self,query:&AcceptanceQuery)->Result<Vec<AcceptanceRequirement>>{
        let requirements=match self{
            Self::Indexed{requirements_by_word}=>{
                ensure!((1..=6).contains(&requirements_by_word.len()),"invalid acceptance requirement count");
                Self::bind_words(query,requirements_by_word)?
            }
            Self::Verbatim{requirements}=>requirements,
        };
        ensure!((1..=6).contains(&requirements.len()),"invalid acceptance requirement count");
        let mut rest=query.intent.trim();
        let mut delivery=false;
        for requirement in &requirements{
            rest=next_requirement(rest,&requirement.excerpt)?;
            if requirement.kind.is_delivery(){
                ensure!(!delivery,"only one delivery destination is supported");
                delivery=true;
                let name=requirement.destination.as_deref().filter(|name|!name.is_empty()).context("missing delivery destination")?;
                let named=if matches!(query.surface,AcceptanceSurface::Workspace)
                    &&requirement.kind==AcceptanceKind::WorkspaceDelivery{
                    super::workspace_targets::binds(&requirement.excerpt,name,&[],false)
                }else{goal_agent::names_output(&requirement.excerpt,name)};
                ensure!(named,"delivery destination must occur in the original requirement");
                if requirement.kind==AcceptanceKind::WorkspaceDelivery{goal_agent::validate_output_name(name)?;}
                else{ensure!(matches!(query.surface,AcceptanceSurface::Research),"native delivery is unavailable in this contract");}
            }else{
                ensure!(requirement.destination.is_none(),"unexpected destination on acceptance requirement");
            }
        }
        ensure!(rest.is_empty(),"acceptance requirements omit original instruction text");
        Ok(requirements)
    }
}

#[derive(Clone,Debug,Serialize,Deserialize)]
#[serde(rename_all="snake_case")]
pub(crate) enum DiscoveryCapability{Workspace,InstalledApplication}

#[derive(Clone,Debug,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct DiscoveryQuery{
    pub(crate) intent:String,
    pub(crate) capabilities:Vec<DiscoveryCapability>,
}

impl DiscoveryQuery{
    pub(crate) fn validate(&self)->Result<()>{
        ensure!(!self.intent.trim().is_empty()&&self.intent.len()<=4096
            &&!self.intent.chars().any(char::is_control)
            &&(1..=2).contains(&self.capabilities.len()),"invalid objective discovery envelope");
        Ok(())
    }
}

#[derive(Clone,Debug,Serialize,Deserialize)]
#[serde(tag="kind",rename_all="snake_case",deny_unknown_fields)]
pub(crate) enum DiscoveredStage{
    Workspace{requirement:String},
    InstalledApplication{requirement:String,application:String},
}

impl DiscoveredStage{
    fn requirement(&self)->&str{
        match self{Self::Workspace{requirement}|Self::InstalledApplication{requirement,..}=>requirement}
    }
}

#[derive(Clone,Debug,Serialize,Deserialize)]
#[serde(tag="kind",rename_all="snake_case",deny_unknown_fields)]
pub(crate) enum DiscoveryPlan{
    Contract{stages:Vec<DiscoveredStage>},
    Abstain{},
}

impl DiscoveryPlan{
    fn into_contract(self,query:&DiscoveryQuery)->Result<Vec<DiscoveredStage>>{
        let Self::Contract{stages}=self else{anyhow::bail!("no complete objective contract proposed");};
        ensure!((1..=4).contains(&stages.len()),"discovered objective stage limit");
        let mut remaining=query.intent.trim();
        for stage in &stages{
            let excerpt=stage.requirement();
            ensure!(excerpt.len()<=2048,"discovery requirement exceeds its text budget");
            remaining=next_requirement(remaining,excerpt)?;
            match stage{
                DiscoveredStage::Workspace{..}=>ensure!(query.capabilities.iter().any(|c|matches!(c,DiscoveryCapability::Workspace)),
                    "workspace capability was not offered"),
                DiscoveredStage::InstalledApplication{application,..}=>{
                    ensure!(query.capabilities.iter().any(|c|matches!(c,DiscoveryCapability::InstalledApplication)),
                        "application discovery capability was not offered");
                    crate::app_identity::query_valid(application)?;
                    ensure!(goal_agent::names_output(&excerpt.to_lowercase(),&application.to_lowercase()),
                        "the discovered application's exact name must be identified by its own requirement");
                }
            }
        }
        ensure!(remaining.is_empty(),"objective requirements omit original instruction text");
        Ok(stages)
    }
}

#[derive(Deserialize)]
#[serde(tag="mode",rename_all="snake_case",deny_unknown_fields)]
pub(super) enum DiscoveryCheckpoint{Pause{name:String},Resume{name:String}}

#[derive(Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
struct DiscoveryBoundary{
    version:u8,
    verified_prefix:usize,
    pending_mutation:bool,
    contract:DiscoveryPlan,
}

pub(super) fn discover(workspace:&Path,cache:&Path,learn:bool,checkpoint:Option<DiscoveryCheckpoint>,
    state:&Coordinator<'_>)->Result<()>{
    use crate::workflow_checkpoint::{self,Checkpoint};
    let mut capabilities=vec![DiscoveryCapability::Workspace];
    if cfg!(windows){capabilities.push(DiscoveryCapability::InstalledApplication);}
    let query=DiscoveryQuery{intent:state.intent().to_owned(),capabilities};
    let mut resume=None;
    let mut pause=None;
    if let Some(checkpoint)=checkpoint{
        let name=match &checkpoint{DiscoveryCheckpoint::Pause{name}|DiscoveryCheckpoint::Resume{name}=>name};
        ensure!(name.strip_suffix(".json").is_some_and(|n|!n.is_empty()&&n.len()<=64
            &&n.bytes().all(|c|c.is_ascii_alphanumeric()||c==b'-'||c==b'_')),
            "invalid objective checkpoint name");
        let path=Workspace::open(workspace)?.root().join(name);
        let digest=workflow_checkpoint::workflow_digest(&serde_json::to_vec(&("discovery-contract-v1",&query))?);
        let envelope=Checkpoint::for_scope(&digest,workspace,cache)?;
        match checkpoint{
            DiscoveryCheckpoint::Pause{..}=>pause=Some((path,envelope)),
            DiscoveryCheckpoint::Resume{..}=>{
                let saved=Checkpoint::read(&path,&envelope)?;
                let boundary:DiscoveryBoundary=serde_json::from_str(saved.boundary())?;
                ensure!(boundary.version==1&&boundary.verified_prefix==1&&!boundary.pending_mutation,
                    "objective checkpoint has no replay-safe read-only boundary");
                resume=Some((path,boundary.contract.into_contract(&query)?));
            }
        }
    }
    let mut resumed_path=None;
    let contract=if let Some((path,contract))=resume{
        resumed_path=Some(path);
        contract
    }else if exact_workspace_question(&query.intent).is_some(){
        vec![DiscoveredStage::Workspace{requirement:query.intent.clone()}]
    }else{
        query.validate()?;
        let (query,plan)=Planning::single(state.cancel,"objective_contract",None).propose(query.clone(),Exchange{
            disclose:&|query|state.session().approve(&format!("Send the instruction and available capability names to {} for a read-only objective contract? {}",
                crate::planner::planning_destination()?,crate::approval::display_json(query)?)),
            retry:&||state.session().approve(&format!("Request one corrected read-only objective contract from {} using the same instruction?",
                crate::planner::planning_destination()?)),
            refresh:None,ask:&mut |query,_,_|{
                let plan=crate::worker::objective_contract(query,state.cancel)?;
                if matches!(plan,DiscoveryPlan::Contract{..}){
                    plan.clone().into_contract(query).map_err(|error|crate::planner::InvalidPlanningReply{message:error.to_string(),usage:json!({})})?;
                }
                Ok(plan)
            },abstained:&|plan|matches!(plan,DiscoveryPlan::Abstain{}),shape:None,valid:&|_,_|Ok(()),
        })?;
        plan.into_contract(&query)?
    };
    state.session().approve(&format!("Approve these requirements in this order? Every observation and application activation still requires its own scope approval. {}",
        crate::approval::display_json(&contract)?))?;
    if let Some(path)=resumed_path{
        ensure!(contract.len()>1,"objective checkpoint has no remaining stage");
        state.session().approve("Consume this checkpoint once and revalidate the read-only prefix before continuing?")?;
        workflow_checkpoint::claim(&path,state.cancel)?;
    }
    let checkpoint_payload=if pause.is_some(){
        ensure!(contract.len()>1,"pausing requires a remaining read-only stage");
        // Copy only the operator-approved contract. No observed values are written.
        let wire=serde_json::json!({"version":1,"verified_prefix":1,"pending_mutation":false,
            "contract":{"kind":"contract","stages":contract}});
        let payload=serde_json::to_string(&wire)?;
        ensure!(payload.len()<=512,"objective contract exceeds durable checkpoint capacity");
        state.session().approve("Save the approved read-only contract and its first verified stage as a new checkpoint in this workspace?")?;
        Some(payload)
    }else{None};
    let names:Vec<_>=(1..=contract.len()).map(|index|index.to_string()).collect();
    let stages:Vec<_>=names.iter().enumerate().map(|(index,id)|ScheduledStage{
        id,dependencies:if index==0{&[]}else{&names[index-1..index]},condition:None,after:None,exact_effect:false,
    }).collect();
    let schedule=Schedule::new(Some(state),stages.len());
    state.read_only.set(true);
    let end=if pause.is_some(){1}else{stages.len()};
    let (observed,skipped,_)=schedule.run(&stages[..end],state.cancel,|index,_,_|{
        let requirement=contract[index].requirement().to_owned();
        match &contract[index]{
            DiscoveredStage::Workspace{..}=>{
                let request=Request::Natural{intent:requirement,learn,use_skills:true,model_recovery:false,initial_plan:None};
                run_workspace(workspace,cache,request,false,state.cancel,Some(state),None).map(|calls|(calls,None))
            }
            DiscoveredStage::InstalledApplication{application,..}=>{
                #[cfg(windows)]
                {
                    let raw=serde_json::to_vec(&json!({"intent":requirement,"launch_app":application,"learn":false}))?;
                    native_objective::launch(workspace,cache,&raw,state.cancel,state).map(|_|(0,None))
                }
                #[cfg(not(windows))]
                {let _=application; anyhow::bail!("installed application discovery requires Windows")}
            }
        }
    },|index,_,event|{
        let status=match event{
            StageEvent::Started=>"started",StageEvent::Skipped=>"blocked",
            StageEvent::Observed{verified:true,..}=>"verified",StageEvent::Observed{..}=>"observed",
            StageEvent::Stopped=>"stopped",
        };
        println!("{}",json!({"event":"objective_stage","stage":index+1,"status":status}));
    })?;
    if let Some((path,envelope))=pause{
        ensure!(observed==1&&skipped==0&&schedule.slot_accepted(0)&&!state.in_flight.get(),
            "no verified read-only prefix to checkpoint");
        envelope.write(&path,&checkpoint_payload.context("missing checkpoint contract")?,state.cancel)?;
        state.checkpointed();
    }else if observed==contract.len()&&skipped==0&&schedule.accepted(){state.accept_original();}
    Ok(())
}

// Persist only the safe restart boundary. The existing checkpoint envelope
// binds it to the original request and scope, and its claim forbids replay.
#[derive(Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct GraphBoundary{
    node:String,
    verified_read_stages:Option<usize>,
    pending_mutation:bool,
}

impl GraphBoundary{
    pub(super) fn read_only(node:&str,verified_read_stages:usize)->Result<String>{
        Ok(serde_json::to_string(&Self{node:node.to_owned(),
            verified_read_stages:Some(verified_read_stages),pending_mutation:false})?)
    }
    pub(super) fn from_checkpoint(boundary:&str)->Result<Self>{
        if boundary.starts_with('{'){
            let value:Self=serde_json::from_str(boundary)?;
            ensure!(value.verified_read_stages.is_some()&&!value.pending_mutation,
                "checkpoint contains an uncertain effect or lacks a verified prefix");
            Ok(value)
        }else{
            Ok(Self{node:boundary.to_owned(),verified_read_stages:None,pending_mutation:false})
        }
    }
    pub(super) fn node(&self)->&str{&self.node}
    pub(super) fn validate_prefix(&self,length:usize)->Result<()>{
        ensure!(self.verified_read_stages.is_none_or(|n|n==length),
            "checkpoint verified prefix does not match the current graph");
        Ok(())
    }
}

/// Verified runtime values stay local. Only a declared dependency can consume one.
#[derive(Clone)]
pub(super) enum StageValue{
    Predicate(bool),
    WorkspaceText{path:String,text:String,identity:[u64;2]},
    BrowserText{selector:String,text:String},
}

pub(super) struct ScheduledStage<'a>{
    pub(super) id:&'a str,
    pub(super) dependencies:&'a [String],
    pub(super) condition:Option<(&'a str,bool)>,
    // Order without data: the earlier stage finished or its branch was not taken.
    pub(super) after:Option<&'a str>,
    // Typed broker actions have an explicit effect contract. Freeform stage
    // intents must prove their acceptance criterion inside the stage.
    pub(super) exact_effect:bool,
}

pub(super) struct Schedule<'a,'state>{
    objective:Option<&'state Coordinator<'a>>,
    slots:Vec<usize>,
}

impl<'a,'state> Schedule<'a,'state>{
    pub(super) fn new(objective:Option<&'state Coordinator<'a>>,count:usize)->Self{
        let slots=objective.map_or_else(Vec::new,|state|{
            (1..=count).map(|stage|{
                let slot=state.require(Criterion::WorkflowNode);
                state.requirements.borrow_mut()[slot].stage=Some(stage);
                slot
            }).collect()
        });
        Self{objective,slots}
    }

    pub(super) fn slot_accepted(&self,index:usize)->bool{
        self.objective.zip(self.slots.get(index)).is_some_and(|(state,slot)|state.requirements.borrow()[*slot].satisfied)
    }

    /// Every stage verified, or belongs to a branch its condition ruled out.
    pub(super) fn accepted(&self)->bool{
        self.objective.is_some_and(|state|{
            let requirements=state.requirements.borrow();
            self.slots.iter().all(|&slot|requirements[slot].satisfied||requirements[slot].skipped)
        })
    }

    pub(super) fn verified_stages(&self,legacy_observed:usize)->usize{
        self.objective.map_or(legacy_observed,|state|{
            let requirements=state.requirements.borrow();
            self.slots.iter().filter(|&&slot|requirements[slot].satisfied).count()
        })
    }

    pub(super) fn run(&self,stages:&[ScheduledStage<'_>],cancel:&Cancel,
        mut execute:impl FnMut(usize,usize,&dyn Fn(&str)->Option<StageValue>)->Result<(usize,Option<StageValue>)>,
        mut report:impl FnMut(usize,usize,StageEvent),
    )->Result<(usize,usize,usize)>{
        let mut completed=BTreeMap::new();
        let mut settled=BTreeSet::new();
        let (mut skipped,mut calls,mut observed)=(0,0,0);
        for (index,stage) in stages.iter().enumerate(){
            cancel.check()?;
            let slot=self.slots.get(index).copied();
            let dependency_missing=stage.dependencies.iter().any(|id|!completed.contains_key(id.as_str()))
                ||stage.after.is_some_and(|id|!settled.contains(id));
            let branch_inactive=stage.condition.is_some_and(|(id,value)|matches!(completed.get(id),Some(Some(StageValue::Predicate(actual))) if *actual!=value));
            let condition_missing=stage.condition.is_some_and(|(id,_)|!matches!(completed.get(id),Some(Some(StageValue::Predicate(_)))));
            if dependency_missing||branch_inactive||condition_missing{
                skipped+=1;
                if let Some((state,slot))=self.objective.zip(slot).filter(|_|branch_inactive){
                    state.requirements.borrow_mut()[slot].skipped=true;
                }
                if branch_inactive&&!dependency_missing{settled.insert(stage.id);}
                report(index,observed,StageEvent::Skipped);
                continue;
            }
            report(index,self.verified_stages(observed),StageEvent::Started);
            let first_nested=self.objective.map_or(0,|state|state.requirements.borrow().len());
            let resolve=|id:&str|{
                if !stage.dependencies.iter().any(|dep|dep==id){return None;}
                completed.get(id).and_then(Option::as_ref).cloned()
            };
            let mut start=||execute(index,observed,&resolve);
            let result=if let Some((state,slot))=self.objective.zip(slot){state.in_stage(slot,start)}else{start()};
            match result.and_then(|value|{cancel.check()?;Ok(value)}){
                Ok((used,value))=>{
                    let probe=match &value{Some(StageValue::Predicate(matched))=>Some(*matched),_=>None};
                    calls+=used;
                    observed+=1;
                    let verified=if let Some((state,slot))=self.objective.zip(slot){
                        let nested_accepted=state.requirements.borrow()[first_nested..].iter()
                            .all(|requirement|requirement.satisfied||requirement.skipped);
                        if !nested_accepted{state.requirements.borrow_mut()[slot].satisfied=false;}
                        else if stage.exact_effect{state.verify(slot);}
                        if let Some(matched)=probe{state.read(json!({"node":stage.id,"matched":matched}));}
                        state.requirements.borrow()[slot].satisfied
                    }else{true};
                    if verified{completed.insert(stage.id,value);settled.insert(stage.id);}
                    report(index,self.verified_stages(observed),StageEvent::Observed{used,probe,verified});
                }
                Err(error)=>{
                    report(index,self.verified_stages(observed),StageEvent::Stopped);
                    return Err(error);
                }
            }
        }
        Ok((observed,skipped,calls))
    }
}

pub(super) enum StageEvent{Skipped,Started,Observed{used:usize,probe:Option<bool>,verified:bool},Stopped}

#[cfg(test)]
mod tests{
    use super::*;
    #[cfg(feature="model")]
    #[test]
    fn schema_acceptance_checks_required_fields_and_exact_json_types(){
        let decode=|raw|serde_json::from_str::<SchemaAcceptanceProposal>(raw);
        assert!(decode(r#"{"requirements_by_word":[{"kind":"answer","through_word":2,"destination":null}]}"#).is_ok());
        for raw in [
            r#"{"requirements_by_word":[{"kind":"answer","through_word":"2","destination":null}]}"#,
            r#"{"requirements_by_word":[{"kind":"answer","through_word":2}]}"#,
            r#"{"requirements_by_word":[{"kind":"answer","through_word":2,"destination":false}]}"#,
            r#"{"requirements_by_word":[{"kind":"answer","through_word":2,"through_word":3,"destination":null}]}"#,
            r#"{"requirements_by_word":[{"kind":"answer","through_word":2,"destination":null,"excerpt":"extra"}]}"#,
        ]{
            assert!(decode(raw).is_err(),"{raw}");
        }
    }

    #[test]
    fn model_copying_its_instruction_is_rejected_but_source_indices_bind(){
        let query=AcceptanceQuery{intent:"Set the Recheck note to Saffron 18 in the sample form.".into(),
            surface:AcceptanceSurface::Native};
        let provider_reply=json!({"requirements":[{"kind":"answer",
            "excerpt":"Identify the material acceptance requirements before seeing any candidate answer or control."}]});
        let error=serde_json::from_value::<AcceptanceProposal>(provider_reply).unwrap().validate(&query).unwrap_err();
        assert_eq!(error.to_string(),"requirement does not match the original instruction");
        let indexed=json!({"requirements_by_word":[{"kind":"other","through_word":11}]});
        let bound=serde_json::from_value::<AcceptanceProposal>(indexed).unwrap().validate(&query).unwrap();
        assert_eq!(bound[0].excerpt,query.intent);
        assert_eq!(bound[0].kind,AcceptanceKind::Other);
    }

    #[test]
    fn indexed_acceptance_keeps_original_utf8_punctuation_and_spacing(){
        let query=AcceptanceQuery{intent:"  Read café  notes.\u{2003}Save to report.txt.  ".into(),
            surface:AcceptanceSurface::Research};
        let proposal=json!({"requirements_by_word":[{"kind":"answer","through_word":3},
            {"kind":"workspace_delivery","through_word":6,"destination":"report.txt"}]});
        let bound=serde_json::from_value::<AcceptanceProposal>(proposal).unwrap().validate(&query).unwrap();
        assert_eq!(bound[0].excerpt,"Read café  notes.");
        assert_eq!(bound[1].excerpt,"Save to report.txt.");
        assert_eq!(bound[1].destination.as_deref(),Some("report.txt"));
    }

    #[test]
    fn indexed_acceptance_rejects_gaps_invalid_boundaries_and_foreign_destinations(){
        let query=AcceptanceQuery{intent:"Read status. Save to report.txt.".into(),surface:AcceptanceSurface::Research};
        let proposal=|first,last,destination|json!({"requirements_by_word":[{"kind":"answer","through_word":first},
            {"kind":"workspace_delivery","through_word":last,"destination":destination}]});
        for invalid in [proposal(0,5,"report.txt"),proposal(2,4,"report.txt"),proposal(5,5,"report.txt"),
            proposal(5,2,"report.txt"),proposal(2,6,"report.txt"),proposal(2,5,"wrong.txt"),
            proposal(2,5,"../report.txt"),proposal(2,5,"status")]{
            assert!(serde_json::from_value::<AcceptanceProposal>(invalid).unwrap().validate(&query).is_err());
        }
        let invalid=json!({"requirements_by_word":[{"kind":"answer","through_word":5,"excerpt":"fabricated"}]});
        assert!(serde_json::from_value::<AcceptanceProposal>(invalid).is_err());
        let mixed=json!({"requirements_by_word":[{"kind":"answer","through_word":5}],"requirements":[]});
        assert!(serde_json::from_value::<AcceptanceProposal>(mixed).is_err());
    }

    #[test]
    fn research_delivery_cannot_replace_the_factual_requirement_at_review(){
        let query=AcceptanceQuery{intent:"Read the title. Put it in Review note.".into(),
            surface:AcceptanceSurface::Research};
        let response=|requirements|serde_json::from_value::<AcceptanceProposal>(json!({"requirements_by_word":requirements})).unwrap();
        let delivery=json!({"kind":"native_delivery","through_word":8,"destination":"Review note"});
        let incomplete=response(vec![delivery.clone()]).requirements_for_review(&query).unwrap_err();
        assert_eq!(incomplete.to_string(),"research delivery requires a separate answer or quotation requirement");
        assert!(response(vec![json!({"kind":"answer","through_word":3}),delivery]).requirements_for_review(&query).is_ok());
    }

    #[test]
    fn indexed_acceptance_keeps_delivery_scope_and_filename_rules(){
        let native=AcceptanceQuery{intent:"Write to Receiving note.".into(),surface:AcceptanceSurface::Native};
        let proposal=json!({"requirements_by_word":[{"kind":"native_delivery",
            "through_word":4,"destination":"Receiving note"}]});
        assert!(serde_json::from_value::<AcceptanceProposal>(proposal.clone()).unwrap().validate(&native).is_err());
        let research=AcceptanceQuery{surface:AcceptanceSurface::Research,..native};
        assert!(serde_json::from_value::<AcceptanceProposal>(proposal).unwrap().validate(&research).is_ok());
        let query=AcceptanceQuery{intent:"Save this to report.txt.".into(),surface:AcceptanceSurface::Research};
        let proposal=|destination|json!({"requirements_by_word":[{"kind":"workspace_delivery",
            "through_word":4,"destination":destination}]});
        assert!(serde_json::from_value::<AcceptanceProposal>(proposal("report.txt.")).unwrap().validate(&query).is_err());
        assert!(serde_json::from_value::<AcceptanceProposal>(proposal("report.txt")).unwrap().validate(&query).is_ok());
    }

    #[test]
    fn acceptance_rejects_omitted_original_text_and_unbound_output(){
        let query=AcceptanceQuery{
            intent:"Identify the carrier and state the date. Put the result in dispatch notes.txt.".into(),
            surface:AcceptanceSurface::Research,
        };
        let proposal=|excerpt:&str,destination:&str|serde_json::from_value::<AcceptanceProposal>(json!({
            "requirements":[{"kind":"answer","excerpt":excerpt},{"kind":"workspace_delivery",
                "excerpt":"Put the result in dispatch notes.txt.","destination":destination}]
        })).unwrap();
        assert!(proposal("Identify the carrier and state the date.","dispatch notes.txt").validate(&query).is_ok());
        assert!(proposal("Identify the carrier","dispatch notes.txt").validate(&query).is_err());
        assert!(proposal("Identify the carrier and state the date.","other.txt").validate(&query).is_err());
    }

    #[test]
    fn evidence_must_discharge_all_contract_slots_to_accept_parent(){
        let cancel=Cancel::default();
        let state=Coordinator::new("Read two properties".into(),vec!["desktop"],&cancel).unwrap();
        let contract=Acceptance{parent:0,requirements:Vec::new(),
            slots:vec![state.require(Criterion::Answer),state.require(Criterion::Delivery)]};
        state.accept_evidence(&contract,&[1]).unwrap();
        assert!(!state.intent_verified());
        assert!(state.accept_evidence(&contract,&[3]).is_err());
        state.accept_evidence(&contract,&[2]).unwrap();
        assert!(state.intent_verified());
    }

    #[test]
    fn planning_limit_is_shared_by_cloned_stage_contexts(){
        let cancel=Cancel::default().with_planning_limit(1).unwrap();
        let stage=cancel.clone();
        assert!(stage.charge_planning(false).is_ok());
        assert!(!cancel.planning_available(None));
        assert!(cancel.charge_planning(false).is_err());
        assert_eq!(stage.planning_attempts(),1);
    }
    #[test]
    fn discovery_contract_cannot_rephrase_skip_or_reorder_requirements(){
        let query=DiscoveryQuery{intent:"Inspect the workspace. Read an Example window.".into(),
            capabilities:vec![DiscoveryCapability::Workspace,DiscoveryCapability::InstalledApplication]};
        let plan=|left:&str,right:&str|DiscoveryPlan::Contract{stages:vec![
            DiscoveredStage::Workspace{requirement:left.into()},
            DiscoveredStage::InstalledApplication{requirement:right.into(),application:"Example".into()},
        ]};
        assert!(plan("Inspect the workspace.","Read an Example window.").into_contract(&query).is_ok());
        assert!(plan("Inspect the workspace.","Read a window").into_contract(&query).is_err());
        assert!(plan("Inspect the workspace.","Read its window.").into_contract(&query).is_err());
        assert!(plan("Read an Example window.","Inspect the workspace.").into_contract(&query).is_err());
        let wrong=DiscoveryPlan::Contract{stages:vec![
            DiscoveredStage::Workspace{requirement:"Inspect the workspace.".into()},
            DiscoveredStage::InstalledApplication{requirement:"Read an Example window.".into(),application:"Unrelated".into()},
        ]};
        assert!(wrong.into_contract(&query).is_err());
    }

    #[test]
    fn a_stage_cannot_complete_the_parent_or_an_unrun_stage(){
        let cancel=Cancel::default();
        let state=Coordinator::new("Two approved actions".into(),vec!["workspace"],&cancel).unwrap();
        let schedule=Schedule::new(Some(&state),2);
        let stages=[ScheduledStage{id:"first",dependencies:&[],condition:None,after:None,exact_effect:false},
            ScheduledStage{id:"second",dependencies:&[],condition:None,after:None,exact_effect:false}];
        assert!(schedule.run(&stages,&cancel,|index,_,_|{
            if index==1{anyhow::bail!("provider stopped");}
            state.accept_original();
            Ok((0,None))
        },|_,_,_|{}).is_err());
        let requirements=state.requirements.borrow();
        assert!(!requirements[0].satisfied&&requirements[1].satisfied&&!requirements[2].satisfied);
        assert!(matches!(state.result(false,&requirements,&[]).status,Status::PartiallySatisfied));
    }

    #[test]
    fn a_dependent_mutation_waits_for_stage_acceptance(){
        let cancel=Cancel::default();
        let state=Coordinator::new("Open and transfer".into(),vec!["desktop"],&cancel).unwrap();
        let depends=["first".to_owned()];
        let stages=[ScheduledStage{id:"first",dependencies:&[],condition:None,after:None,exact_effect:false},
            ScheduledStage{id:"second",dependencies:&depends,condition:None,after:None,exact_effect:true}];
        let schedule=Schedule::new(Some(&state),2);
        let result=schedule.run(&stages,&cancel,|index,_,_|{
            assert_eq!(index,0,"dependent action must not be dispatched");
            Ok((0,None))
        },|_,_,_|{}).unwrap();
        assert_eq!(result,(1,1,0));
        let requirements=state.requirements.borrow();
        assert!(!requirements[2].satisfied&&!requirements[2].skipped);
    }

    #[test]
    fn action_receipts_cannot_complete_intent_and_uncertain_effects_stop(){
        let cancel=Cancel::default();
        let objective=Coordinator::new("Read mode and copy it".into(),vec!["desktop"],&cancel).unwrap();
        let read=objective.require(Criterion::Answer);
        let delivery=objective.require(Criterion::Delivery);
        objective.verify(read);
        assert!(matches!(objective.result(true,&objective.requirements.borrow(),&[]).status,Status::PartiallySatisfied));
        objective.dispatch_mutation().unwrap();
        assert!(objective.dispatch_mutation().is_err());
        assert!(matches!(objective.result(false,&objective.requirements.borrow(),&[]).status,Status::EffectUncertain));
        objective.verify_mutation();
        objective.verify(delivery);
        assert!(!objective.result(true,&objective.requirements.borrow(),&[]).objective_verified);
        objective.accept_original();
        assert!(objective.result(true,&objective.requirements.borrow(),&[]).objective_verified);
        assert!(!objective.result(false,&objective.requirements.borrow(),&[]).objective_verified);
    }
}
