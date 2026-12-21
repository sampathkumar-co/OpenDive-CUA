//! Shared Workbench objective lifecycle. Execution authority stays with scoped brokers.
use super::*;
use std::cell::{Cell,RefCell};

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
struct Requirement{criterion:Criterion,satisfied:bool}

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
            requirements:RefCell::new(vec![Requirement{criterion:Criterion::OriginalIntent,satisfied:false}]),
            in_flight:Cell::new(false),effects:Cell::new(0),observations:Cell::new(0),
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
        requirements.push(Requirement{criterion,satisfied:false});
        slot
    }
    pub(super) fn verify(&self,requirement:usize){
        self.requirements.borrow_mut()[requirement].satisfied=true;
    }
    pub(super) fn accept_original(&self){self.verify(0);}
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
        let outstanding=requirements.len()-satisfied;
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
    pub(super) fn finish<T>(&self,result:Result<T>)->Result<T>{
        let requirements=self.requirements.borrow();
        let reads=self.reads.borrow();
        let event=self.result(result.is_ok(),&requirements,&reads);
        println!("{}",serde_json::to_string(&event)?);
        result
    }
}

#[cfg(test)]
mod tests{
    use super::*;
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
