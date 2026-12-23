//! The one bounded planning exchange used by every surface: disclose, ask,
//! classify a failure, repeat at most once after a fresh review, then escalate
//! only if configured. No reply from here authorizes an action.
use super::{goal_agent::ObjectiveSession,json,native_objective,plan_memory::PlanMemory,worker,Cancel,Value};
use crate::planner::{escalation::{Budget,Profile},repairable_reply};
use anyhow::{ensure,Context,Result};
use serde::{de::DeserializeOwned,Serialize};
use std::time::{Duration,Instant};

pub(super) fn limiter()->Result<u8>{
    limiter_with_default(3)
}

/// Model calls one Live instruction may use.
pub(super) fn live_limit()->Result<u8>{
    let raw=std::env::var("OPENDIVE_LIVE_CALL_LIMIT").unwrap_or_else(|_|"30".into());
    let count:u8=raw.parse().context("invalid Live call limit")?;
    ensure!((1..=100).contains(&count),"the Live call limit must be between 1 and 100");
    Ok(count)
}
pub(super) fn limiter_with_default(default:u8)->Result<u8>{
    match std::env::var("OPENDIVE_OBJECTIVE_CALL_LIMIT"){
        Ok(value)=>{
            let limit:u8=value.parse().context("invalid objective planning budget")?;
            ensure!(limit<=3,"objective planning budget exceeds three calls");
            Ok(limit)
        }
        Err(std::env::VarError::NotPresent)=>Ok(default),
        Err(error)=>Err(error.into()),
    }
}

/// Longest pause taken on a provider's behalf. A longer one ends the task with
/// its verified work kept, so it can be run again later.
const LONGEST_WAIT:u64=10;
/// Brief outages one exchange may wait out. Each still spends an objective call.
const TRANSIENT_RETRIES:u8=2;

/// How long to wait out a brief provider fault: a rate limit, an overloaded or
/// failing server, or a lost connection. An exhausted quota is not one.
pub(super) fn recovery_delay(error:&anyhow::Error)->Option<Duration>{transient_delay(error,0)}
fn transient_delay(error:&anyhow::Error,attempt:u8)->Option<Duration>{
    let backoff=Duration::from_millis(500<<(2*u32::from(attempt.min(2))));
    if error.is::<crate::planner::PlanningTransport>(){return Some(backoff);}
    let status=error.downcast_ref::<crate::planner::PlanningHttp>()?;
    if status.quota||!matches!(status.code,408|429|500|502|503|504|529){return None;}
    match status.retry_after_secs{
        None=>Some(backoff),
        Some(seconds) if seconds<=LONGEST_WAIT=>Some(Duration::from_secs(seconds).max(Duration::from_millis(100))),
        Some(_)=>None,
    }
}

fn rejected_contract(error:&anyhow::Error)->bool{
    repairable_reply(error)||error.is::<worker::BrowserObjectiveRejected>()
        ||error.is::<native_objective::NativeContractRejected>()
}

pub(super) fn planning_retry_delay(error:&anyhow::Error)->Option<Duration>{
    recovery_delay(error).or_else(||rejected_contract(error).then_some(Duration::ZERO))
}

pub(super) fn wait_for_planning_retry(cancel:&Cancel,delay:Duration)->Result<()>{
    let start=Instant::now();
    while start.elapsed()<delay{
        cancel.check()?;
        std::thread::sleep(delay.saturating_sub(start.elapsed()).min(Duration::from_millis(20)));
    }
    cancel.check()
}

pub(super) fn approve_escalation(task:&ObjectiveSession<'_>,budget:&mut Budget,
    failures:u8,phase:&str,payload:&impl Serialize)->Result<Option<Profile>>{
    if !task.cancel().planning_available(Some(failures)){return Ok(None);}
    let Some((profile,reserve))=budget.available(failures) else{return Ok(None)};
    task.approve(&format!("Allow one reasoning escalation for {phase} to {} using {}? Estimated cost ceiling {reserve} microdollars. {}",
        profile.endpoint,crate::approval::display_json(&profile.model)?,crate::approval::display_json(payload)?))?;
    let selected=budget.reserve(failures).context("reasoning escalation budget changed")?;
    println!("{}",json!({"event":"model_call_attempt","phase":phase,"escalated":true,"reserved_microusd":reserve}));
    Ok(Some(selected))
}

/// What the operator sees, and what the runtime checks, around one exchange.
pub(super) struct Exchange<'r,Q,P>{
    /// Review before sending `Q`. Repeated only when a refresh changed it.
    pub(super) disclose:&'r dyn Fn(&Q)->Result<()>,
    /// Review before the single retry.
    pub(super) retry:&'r dyn Fn()->Result<()>,
    /// Observe the surface again before a retry, where one has been observed.
    pub(super) refresh:Option<&'r mut dyn FnMut()->Result<Q>>,
    pub(super) ask:&'r mut dyn FnMut(&Q,bool,Option<Profile>)->Result<P>,
    pub(super) abstained:&'r dyn Fn(&P)->bool,
    /// Observed structure a remembered proposal must match. None is never stored.
    pub(super) shape:Option<&'r dyn Fn(&Q)->Value>,
    /// The validation a live reply passes in the worker.
    pub(super) valid:&'r dyn Fn(&Q,&P)->Result<()>,
}

/// A well-formed reply that does not do what the request asks. It earns the one
/// corrected attempt, like a malformed reply.
pub(super) fn rejected(message:impl std::fmt::Display)->anyhow::Error{
    crate::planner::InvalidPlanningReply{message:message.to_string(),usage:json!({})}.into()
}

pub(super) struct Planning<'a>{
    cancel:&'a Cancel,
    phase:&'static str,
    budget:u8,
    calls:u8,
    retried:bool,
    transient:u8,
    failures:u8,
    memory:Option<&'a PlanMemory>,
    escalation:Option<(Budget,&'a ObjectiveSession<'a>)>,
}

impl<'a> Planning<'a>{
    /// One reply and at most one retry, for phases that observe nothing.
    pub(super) fn single(cancel:&'a Cancel,phase:&'static str,memory:Option<&'a PlanMemory>)->Self{
        Self{cancel,phase,budget:2,calls:0,retried:false,transient:0,failures:0,memory,escalation:None}
    }
    pub(super) fn surface(cancel:&'a Cancel,phase:&'static str,budget:u8,memory:Option<&'a PlanMemory>,
        escalation:Budget,task:&'a ObjectiveSession<'a>)->Self{
        Self{escalation:Some((escalation,task)),budget,..Self::single(cancel,phase,memory)}
    }
    pub(super) fn escalations(&self)->usize{self.escalation.as_ref().map_or(0,|(budget,_)|budget.calls())}
    pub(super) fn calls(&self)->usize{usize::from(self.calls)+self.escalations()}
    pub(super) fn exhausted(&self)->bool{self.calls>=self.budget}
    /// Account for a specialized call made outside `propose`.
    pub(super) fn charge(&mut self,phase:&str)->Result<()>{
        ensure!(!self.exhausted(),"{phase} planning budget exhausted");
        self.calls+=1;
        println!("{}",json!({"event":"model_call_attempt","phase":phase,"call":self.calls}));
        Ok(())
    }

    pub(super) fn propose<Q:Serialize,P:Serialize+DeserializeOwned>(&mut self,mut query:Q,mut exchange:Exchange<'_,Q,P>)->Result<(Q,P)>{
        if let Some((memory,shape))=self.memory.zip(exchange.shape){
            if let Some(proposal)=memory.recall::<P>(self.phase,&shape(&query),|proposal|(exchange.valid)(&query,proposal))?{
                return Ok((query,proposal));
            }
        }
        ensure!(!self.exhausted(),"{} planning budget exhausted",self.phase);
        let destination=crate::planner::planning_destination()?;
        (exchange.disclose)(&query)?;
        let mut repair=false;
        let proposal=loop{
            self.cancel.check()?;
            ensure!(!self.exhausted(),"{} planning budget exhausted",self.phase);
            self.calls+=1;
            println!("{}",json!({"event":"model_call_attempt","phase":self.phase,"call":self.calls,"repair":repair}));
            let reply=(exchange.ask)(&query,repair,None);
            let failed_contract=match &reply{Ok(proposal)=>(exchange.abstained)(proposal),Err(error)=>rejected_contract(error)};
            if failed_contract{self.failures=self.failures.saturating_add(1);}
            let fault=reply.as_ref().err().and_then(|error|transient_delay(error,self.transient)).filter(|_|self.transient<TRANSIENT_RETRIES);
            let delay=fault.or_else(||(failed_contract&&reply.is_err()&&!self.retried&&!self.exhausted()).then_some(Duration::ZERO))
                .filter(|_|self.cancel.planning_retry_available());
            if let Some(delay)=delay{
                (exchange.retry)()?;
                wait_for_planning_retry(self.cancel,delay)?;
                ensure!(crate::planner::planning_destination()?==destination,"planning destination changed");
                repair=failed_contract;
                if fault.is_some(){
                    // The provider planned nothing, so the surface keeps its budget.
                    self.transient+=1;
                    self.budget=self.budget.saturating_add(1);
                }else{self.retried=true;}
                if let Some(refresh)=exchange.refresh.as_mut(){
                    query=refresh()?;
                    (exchange.disclose)(&query)?;
                }
                println!("{}",json!({"event":"planning_retry","phase":self.phase,"repair":repair,"provider_fault":fault.is_some(),
                    "waited_ms":delay.as_millis(),"effect_dispatched":false}));
                continue;
            }
            if let Some((budget,task))=self.escalation.as_mut().filter(|_|failed_contract){
                if let Some(profile)=approve_escalation(task,budget,self.failures,self.phase,&query)?{
                    break (exchange.ask)(&query,false,Some(profile))?;
                }
            }
            break reply?;
        };
        self.cancel.check()?;
        if let Some(memory)=self.memory.filter(|_|!(exchange.abstained)(&proposal)){
            match exchange.shape{
                Some(shape)=>memory.record(self.phase,&shape(&query),&proposal)?,
                None=>memory.forget(),
            }
        }
        Ok((query,proposal))
    }
}

#[cfg(test)]
mod tests{
    use super::*;
    use crate::planner::{InvalidPlanningReply,PlanningHttp};
    use std::cell::Cell;

    fn invalid()->anyhow::Error{InvalidPlanningReply{message:"bad".into(),usage:json!({})}.into()}
    fn http(code:u16,retry_after_secs:Option<u64>)->anyhow::Error{PlanningHttp{code,retry_after_secs,quota:false}.into()}

    fn attempt(mut failures:Vec<anyhow::Error>,refuse_retry:bool,limit:u8)->(Result<String>,u8,Vec<bool>){
        let cancel=Cancel::default().with_planning_limit(limit).unwrap();
        let mut repairs=Vec::new();
        failures.reverse();
        let mut planning=Planning::single(&cancel,"test",None);
        let result=planning.propose("query",Exchange{disclose:&|_|Ok(()),
            retry:&||{ensure!(!refuse_retry,"declined");Ok(())},refresh:None,
            ask:&mut |_,repair,_|{
                cancel.charge_planning(false)?;
                repairs.push(repair);
                failures.pop().map_or_else(||Ok("plan".to_owned()),Err)
            },abstained:&|_|false,shape:None,valid:&|_,_|Ok(())}).map(|(_,plan)|plan);
        let calls=planning.calls;
        (result,calls,repairs)
    }

    #[test]
    fn brief_faults_and_one_malformed_reply_recover_within_bounds(){
        assert_eq!(attempt(vec![invalid()],false,9).2,[false,true]);
        for fault in [http(503,Some(0)),http(429,Some(0)),http(500,Some(0)),http(504,Some(0))]{assert_eq!(attempt(vec![fault],false,9).2,[false,false]);}
        // A fault does not use up the one correction, and neither is unlimited.
        assert_eq!(attempt(vec![http(502,Some(0)),invalid()],false,9).2,[false,false,true]);
        let (result,calls,_)=attempt(vec![invalid(),invalid()],false,9);
        assert!(result.is_err()&&calls==2);
        let (result,calls,_)=attempt(vec![http(503,Some(0)),http(503,Some(0)),http(503,Some(0)),http(503,Some(0))],false,9);
        assert!(result.is_err()&&calls==3);
    }

    #[test]
    fn long_waits_denials_and_exhausted_budgets_never_retry(){
        for (failure,refuse,limit) in [(http(503,Some(30)),false,9),(http(401,None),false,9),
            (PlanningHttp{code:429,retry_after_secs:None,quota:true}.into(),false,9),(invalid(),true,9),(invalid(),false,1),(http(503,None),false,1)]{
            let (result,calls,_)=attempt(vec![failure],refuse,limit);
            assert!(result.is_err()&&calls==1);
        }
    }

    #[test]
    fn a_refresh_replaces_the_query_and_is_reviewed_again(){
        let cancel=Cancel::default();
        let disclosed=Cell::new(0);
        let mut planning=Planning::single(&cancel,"test",None);
        let (query,_)=planning.propose(1,Exchange{disclose:&|_|{disclosed.set(disclosed.get()+1);Ok(())},retry:&||Ok(()),
            refresh:Some(&mut ||Ok(2)),ask:&mut |query,_,_|if *query==1{Err(invalid())}else{Ok(true)},
            abstained:&|_|false,shape:None,valid:&|_,_|Ok(())}).unwrap();
        assert_eq!((query,disclosed.get()),(2,2));
    }
}
