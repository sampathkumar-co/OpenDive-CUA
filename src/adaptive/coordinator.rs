//! Shared Workbench objective lifecycle. Execution authority stays with scoped brokers.
use super::*;
use std::{cell::{Cell,RefCell},collections::BTreeMap};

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
    reason:Option<&'static str>,
    read_results:&'a [Value],
}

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
    reads:RefCell<Vec<Value>>,
}

impl<'a> Coordinator<'a>{
    pub(super) fn new(intent:String,scopes:Vec<&'static str>,cancel:&'a Cancel)->Result<Self>{
        ensure!(!intent.trim().is_empty()&&intent.len()<=4096&&!intent.chars().any(char::is_control),
            "invalid Workbench objective intent");
        let state=Self{intent,scopes,task:goal_agent::ObjectiveSession::start(cancel)?,cancel,
            requirements:RefCell::new(vec![Requirement{criterion:Criterion::OriginalIntent,satisfied:false,stage:None,skipped:false}]),
            acceptance_slot:Cell::new(0),in_flight:Cell::new(false),effects:Cell::new(0),observations:Cell::new(0),
            reason:Cell::new(None),reads:RefCell::new(Vec::new())};
        println!("{}",json!({"event":"objective_started","intent_sha256":hash(&json!(state.intent))?,
            "authorized_scope_kinds":state.scopes}));
        Ok(state)
    }
    pub(super) fn session(&self)->&goal_agent::ObjectiveSession<'a>{&self.task}
    pub(super) fn intent(&self)->&str{&self.intent}
    pub(super) fn require(&self,criterion:Criterion)->usize{
        let mut requirements=self.requirements.borrow_mut();
        let slot=requirements.len();
        requirements.push(Requirement{criterion,satisfied:false,stage:None,skipped:false});
        slot
    }
    pub(super) fn verify(&self,requirement:usize){
        self.requirements.borrow_mut()[requirement].satisfied=true;
    }
    pub(super) fn accept_original(&self){self.verify(self.acceptance_slot.get());}
    pub(super) fn intent_verified(&self)->bool{self.requirements.borrow().iter().all(|r|r.satisfied)}
    pub(super) fn observe(&self){self.observations.set(self.observations.get()+1);}
    pub(super) fn progress(&self,phase:Progress){
        println!("{}",json!({"event":"objective_progress","phase":phase}));
    }
    pub(super) fn read(&self,value:Value){
        let mut reads=self.reads.borrow_mut();
        if reads.len()<32{reads.push(value);}
    }
    pub(super) fn dispatch_mutation(&self)->Result<()>{
        self.cancel.check()?;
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
            requirements,observation_count:self.observations.get(),reason:self.reason.get(),read_results:reads}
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
        println!("{}",serde_json::to_string(&event)?);
        result
    }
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

pub(super) struct ScheduledStage<'a>{
    pub(super) id:&'a str,
    pub(super) dependencies:&'a [String],
    pub(super) condition:Option<(&'a str,bool)>,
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

    pub(super) fn run(&self,stages:&[ScheduledStage<'_>],cancel:&Cancel,
        mut execute:impl FnMut(usize,usize)->Result<(usize,Option<bool>)>,
        mut report:impl FnMut(usize,usize,StageEvent),
    )->Result<(usize,usize,usize)>{
        let mut completed=BTreeMap::new();
        let (mut skipped,mut calls,mut observed)=(0,0,0);
        for (index,stage) in stages.iter().enumerate(){
            cancel.check()?;
            let slot=self.slots.get(index).copied();
            let dependency_missing=stage.dependencies.iter().any(|id|!completed.contains_key(id.as_str()));
            let branch_inactive=stage.condition.is_some_and(|(id,value)|matches!(completed.get(id),Some(Some(actual)) if *actual!=value));
            let condition_missing=stage.condition.is_some_and(|(id,_)|!matches!(completed.get(id),Some(Some(_))));
            if dependency_missing||branch_inactive||condition_missing{
                skipped+=1;
                if let Some((state,slot))=self.objective.zip(slot).filter(|_|branch_inactive){
                    state.requirements.borrow_mut()[slot].skipped=true;
                }
                report(index,observed,StageEvent::Skipped);
                continue;
            }
            report(index,observed,StageEvent::Started);
            let mut start=||execute(index,observed);
            let result=if let Some((state,slot))=self.objective.zip(slot){state.in_stage(slot,start)}else{start()};
            match result.and_then(|value|{cancel.check()?;Ok(value)}){
                Ok((used,probe))=>{
                    calls+=used;
                    observed+=1;
                    let verified=if let Some((state,slot))=self.objective.zip(slot){
                        if stage.exact_effect{state.verify(slot);}
                        if let Some(matched)=probe{state.read(json!({"node":stage.id,"matched":matched}));}
                        state.requirements.borrow()[slot].satisfied
                    }else{true};
                    if verified{completed.insert(stage.id,probe);}
                    report(index,observed,StageEvent::Observed{used,probe,verified});
                }
                Err(error)=>{
                    report(index,observed,StageEvent::Stopped);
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
    #[test]
    fn a_stage_cannot_complete_the_parent_or_an_unrun_stage(){
        let cancel=Cancel::default();
        let state=Coordinator::new("Two approved actions".into(),vec!["workspace"],&cancel).unwrap();
        let schedule=Schedule::new(Some(&state),2);
        let stages=[ScheduledStage{id:"first",dependencies:&[],condition:None,exact_effect:false},
            ScheduledStage{id:"second",dependencies:&[],condition:None,exact_effect:false}];
        assert!(schedule.run(&stages,&cancel,|index,_|{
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
        let stages=[ScheduledStage{id:"first",dependencies:&[],condition:None,exact_effect:false},
            ScheduledStage{id:"second",dependencies:&depends,condition:None,exact_effect:true}];
        let schedule=Schedule::new(Some(&state),2);
        let result=schedule.run(&stages,&cancel,|index,_|{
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
