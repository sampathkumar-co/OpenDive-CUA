//! Bounded observation-driven goal compiler. No app names, stored paths,
//! learned task sequences, model calls or implicit approvals.
//! Every emitted action must pass the ordinary broker approval and policy.
use anyhow::{ensure,Result,Context};
use serde::{Deserialize,Serialize};
use serde_json::{json,Value};
use crate::{engine::{Action,Plan},semantic::{UiaPageRequest,UiaTarget,UiaTransition,UiaNumber,UiaReadPattern,DocumentCandidatesRequest,NativeDocumentTarget},uep_resolver::{Query,Capability,SearchRequest}};
#[derive(Debug,Clone,Serialize,Deserialize)]
#[serde(tag="kind",rename_all="snake_case",deny_unknown_fields)]
pub enum Desired{
    Text{value:String},
    Toggle{value:bool},
    Select,
    Expand{value:bool},
    Range{value:UiaNumber},
    Invoke{witness:Query,value:String},
    ReadText,
    ReadGrid,
    ReadTable,
}
impl Desired{
    fn capability(&self)->Capability{match self{
        Self::Text{..}=>Capability::SetValue,Self::Toggle{..}=>Capability::Toggle,Self::Select=>Capability::Select,Self::Expand{..}=>Capability::ExpandCollapse,Self::Range{..}=>Capability::RangeValue,
        Self::Invoke{..}=>Capability::Invoke,
        Self::ReadText=>Capability::ReadText,Self::ReadGrid=>Capability::ReadGrid,Self::ReadTable=>Capability::ReadTable,
    }}
}
#[derive(Debug,Clone,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Goal{pub scope:UiaPageRequest,pub query:Query,pub desired:Desired,#[serde(default,skip_serializing_if="Option::is_none")]pub batch_discovery:Option<bool>}
impl Goal{
    pub fn validate(&self)->Result<()>{
        self.scope.validate()?;self.query.validate()?;
        ensure!(self.scope.path.is_empty()&&self.scope.offset==0&&self.scope.limit==16,"goal requires approved root scope");
        ensure!(self.query.capability==self.desired.capability(),"goal capability mismatch");
        if let Desired::Text{value}|Desired::Invoke{value,..}=&self.desired{ensure!(value.encode_utf16().count()<=2048&&!value.contains('\0'),"goal text budget");}
        if let Desired::Invoke{witness,..}=&self.desired{witness.validate()?;ensure!(witness.capability==Capability::Read,"invoke witness must be a readable exact selector");}
        if self.batch_discovery.unwrap_or(false){ensure!(matches!(&self.desired,Desired::Invoke{witness,..} if self.query.automation_id.is_some()&&witness.automation_id.is_some()),"batch goal requires exact-ID invoke and witness");}
        Ok(())
    }
}
fn checked(a:Action,execute:&mut impl FnMut(&Action)->Result<Value>)->Result<Value>{
    Plan{version:1,steps:vec![a.clone()]}.validate()?;
    let v=execute(&a)?;ensure!(v["verified"]==true,"unverified goal observation");Ok(v)
}
fn exact_candidate(v:&Value,g:&Goal)->Result<Value>{
    ensure!(v["authorization"]=="proposal_only"&&v["visible_traversal_exhausted"]==true,"goal discovery incomplete");
    let list=v["candidates"].as_array().context("candidate array")?;
    ensure!(v["candidate_count"].as_u64()==Some(list.len() as u64),"goal candidates truncated");
    // Do not automatically act on fuzzy ranking. All explicitly supplied
    // constraints must match, and exactly one candidate must remain.
    let hits:Vec<_>=list.iter().filter(|n|
        g.query.automation_id.as_ref().is_none_or(|id|n["automation_id"].as_str()==Some(id))&&
        g.query.name.as_ref().is_none_or(|name|n["name"].as_str()==Some(name))&&
        g.query.role_hint.is_none_or(|role|n["role"].as_i64()==Some(role as i64))
    ).collect();
    ensure!(hits.len()==1,"goal has no unique exact candidate");
    Ok(hits[0].clone())
}
pub fn run(g:&Goal,mut execute:impl FnMut(&Action)->Result<Value>)->Result<Value>{
    g.validate()?;
    let search=|q:&Query|Action::DesktopUiaSearch{request:SearchRequest{root:g.scope.clone(),query:q.clone(),max_pages:24,max_depth:12,cached:false,exact_prefilter:q.automation_id.as_ref().map(|_|true),exact_name:q.name.as_ref().map(|_|true)}};
    let (discovery,witness_observation)=if g.batch_discovery.unwrap_or(false){
        let Desired::Invoke{witness,..}=&g.desired else{unreachable!()};
        let v=checked(Action::DesktopUiaSearchBatch{request:crate::uep_resolver::BatchRequest{root:g.scope.clone(),queries:vec![g.query.clone(),witness.clone()],max_pages:24,max_depth:12}},&mut execute)?;
        ensure!(v["authorization"]=="proposal_only"&&v["shared_traversal"]==true,"batch observation scope");
        let r=v["results"].as_array().context("missing batch results")?;ensure!(r.len()==2,"batch result count");(r[0].clone(),Some(r[1].clone()))
    }else{(checked(search(&g.query),&mut execute)?,None)};
    let n=exact_candidate(&discovery,g)?;
    let t:UiaTarget=serde_json::from_value(n["target"].clone())?;
    t.validate()?;ensure!(t.root==g.scope.window&&t.hosted==g.scope.hosted&&t.process_created==g.scope.process_created,"goal target outside scope");
    ensure!(n["name"].as_str()==Some(t.name.as_str())&&n["automation_id"].as_str()==Some(t.automation_id.as_str())&&n["role"].as_i64()==Some(t.role as i64),"goal proposal identity mismatch");
    let bool_state=|k:&str|n["observed_patterns"][k].as_bool().context("missing boolean precondition");
    let action=match &g.desired{
        Desired::Text{value}=>{
            ensure!(n["value_omitted"]==false,"goal value omitted");
            let old=n["observed_value"].as_str().context("missing text precondition")?;
            ensure!(old!=value,"goal already has requested state; no mutation");
            Action::DesktopUiaSetValue{target:t,expected:old.into(),value:value.clone(),expected_after:None}
        },
        Desired::Toggle{value}=>Action::DesktopUiaTransition{target:t,change:UiaTransition::Toggle{expected:bool_state("toggle")?,value:*value}},
        Desired::Select=>Action::DesktopUiaTransition{target:t,change:UiaTransition::SelectItem{expected:bool_state("select_item")?,value:true}},
        Desired::Expand{value}=>Action::DesktopUiaTransition{target:t,change:UiaTransition::ExpandCollapse{expected:bool_state("expand_collapse")?,value:*value}},
        Desired::Range{value}=>Action::DesktopUiaTransition{target:t,change:UiaTransition::RangeValue{expected:UiaNumber::try_from(n["observed_patterns"]["range_value"]["value"].as_f64().context("missing range precondition")?).map_err(anyhow::Error::msg)?,value:*value}},
        Desired::Invoke{witness,value}=>{
            let wobs=match witness_observation{Some(v)=>v,None=>checked(search(witness),&mut execute)?};
            // The witness is independently resolved against the same scope.
            let wg=Goal{scope:g.scope.clone(),query:witness.clone(),desired:Desired::ReadText,batch_discovery:None};
            let w=exact_candidate(&wobs,&wg)?;
            let target:UiaTarget=serde_json::from_value(w["target"].clone())?;
            target.validate()?;ensure!(target.root==g.scope.window&&target.hosted==g.scope.hosted&&target.process_created==g.scope.process_created,"goal witness outside scope");
            ensure!(w["name"].as_str()==Some(target.name.as_str())&&w["automation_id"].as_str()==Some(target.automation_id.as_str())&&w["role"].as_i64()==Some(target.role as i64),"goal witness identity mismatch");
            ensure!(w["value_omitted"]==false,"witness value omitted");
            let old=w["observed_value"].as_str().context("missing invoke witness precondition")?;
            Action::DesktopUiaInvoke{target:t,witness:target,expected:old.into(),value:value.clone()}
        },
        Desired::ReadText=>Action::DesktopUiaReadPattern{target:t,pattern:UiaReadPattern::Text},
        Desired::ReadGrid=>Action::DesktopUiaReadPattern{target:t,pattern:UiaReadPattern::Grid},
        Desired::ReadTable=>Action::DesktopUiaReadPattern{target:t,pattern:UiaReadPattern::Table},
    };
    let result=checked(action,&mut execute)?;
    Ok(json!({"verified":true,"goal_kind":"structured","discovery_pages":discovery["pages"],"discovery_us":discovery["observation_us"],"result":result,"model_calls":0,"automatic_approval":false,"shared_traversal":g.batch_discovery.unwrap_or(false)}))
}
// Generic document route: native and semantic provider alternatives;
// scope and identity are checked before separately approved read.
pub fn read_document(req:&DocumentCandidatesRequest,mut execute:impl FnMut(&Action)->Result<Value>)->Result<Value>{
    req.validate()?;
    let proposal=checked(Action::DesktopDocumentCandidates{request:req.clone()},&mut execute)?;
    ensure!(proposal["authorization"]=="proposal_only"&&proposal["candidate_count"]==1,"document candidate ambiguous");
    let list=proposal["candidates"].as_array().context("document candidates")?;ensure!(list.len()==1,"document candidates incomplete");
    let n=&list[0];
    let a=match n["route"].as_str(){
        Some("native_document")=>{let t:NativeDocumentTarget=serde_json::from_value(n["target"].clone())?;
            ensure!(t.root==req.window&&t.process_created==req.process_created&&(!req.multiline||t.multiline),"document target outside scope");
            Action::DesktopNativeDocumentRead{target:t}},
        Some("uia_text")=>{ensure!(proposal["details"]["visible_traversal_exhausted"]==true&&!req.multiline,"UIA document completeness or multiline unverified");
            let t:UiaTarget=serde_json::from_value(n["target"].clone())?;ensure!(t.root==req.window&&t.process_created==req.process_created&&t.hosted.is_none(),"document target outside scope");
            Action::DesktopUiaReadPattern{target:t,pattern:UiaReadPattern::Text}},
        _=>anyhow::bail!("unsupported document route")
    };
    let result=checked(a,&mut execute)?;
    let truncated=result.get("truncated").or_else(||result.pointer("/state/truncated")).and_then(Value::as_bool).context("missing document completeness flag")?;
    Ok(json!({"verified":true,"goal_kind":"document_read","complete_document":!truncated,"result":result,"model_calls":0,"automatic_approval":false}))
}
// A complete document goal is distinct from an arbitrary control mutation.
// Explicit format-loss authority, complete current text, and exact consent
// to the compiled replacement are mandatory.
pub fn replace_document(req:&DocumentCandidatesRequest,value:&str,allow_format_loss:bool,mut execute:impl FnMut(&Action)->Result<Value>)->Result<Value>{
    req.validate()?;ensure!(value.encode_utf16().count()<=2048&&!value.contains('\0'),"document goal text budget");
    let proposal=checked(Action::DesktopDocumentCandidates{request:req.clone()},&mut execute)?;
    ensure!(proposal["authorization"]=="proposal_only"&&proposal["candidate_count"]==1,"document candidate ambiguous");
    let list=proposal["candidates"].as_array().context("document candidates")?;ensure!(list.len()==1,"document candidates incomplete");
    let n=&list[0];ensure!(n["route"]=="native_document","document replacement route unsupported; use explicit semantic value goal where available");
    let t:NativeDocumentTarget=serde_json::from_value(n["target"].clone())?;
    ensure!(t.root==req.window&&t.process_created==req.process_created&&(!req.multiline||t.multiline),"document target outside scope");
    t.validate()?;ensure!(!t.read_only,"read-only document denied");
    ensure!(t.class.eq_ignore_ascii_case("Edit")||allow_format_loss,"RichEdit replacement requires explicit format-loss consent");
    let before=checked(Action::DesktopNativeDocumentRead{target:t.clone()},&mut execute)?;
    ensure!(before["truncated"]==false,"cannot replace truncated document");
    let old=before["text"].as_str().context("missing current document text")?;
    let result=checked(Action::DesktopNativeDocumentReplace{target:t,expected:old.into(),value:value.into(),allow_format_loss},&mut execute)?;
    ensure!(result["text"].as_str()==Some(value)&&result["save_dispatched"]==false,"document goal postcondition not established");
    Ok(json!({"verified":true,"goal_kind":"document_replace","result":result,"model_calls":0,"automatic_approval":false}))
}
#[cfg(test)]
mod tests{
    use super::*;
    fn goal()->Goal{serde_json::from_value(json!({"scope":{"window":{"handle":1,"pid":2,"name":"arbitrary","class":"test"},"process_created":3,"path":[],"parent_runtime":[],"offset":0,"limit":16},"query":{"capability":"set_value","automation_id":"42"},"desired":{"kind":"text","value":"new"}})).unwrap()}
    fn candidate()->Value{json!({"automation_id":"42","name":"Field","role":50004,"value_omitted":false,"observed_value":"old","target":{"root":{"handle":1,"pid":2,"name":"arbitrary","class":"test"},"process_created":3,"runtime":[42,4],"role":50004,"name":"Field","automation_id":"42","tree_path":[0]}})}
    fn obs(c:Vec<Value>,complete:bool)->Value{json!({"verified":true,"authorization":"proposal_only","visible_traversal_exhausted":complete,"candidate_count":c.len(),"candidates":c})}
    #[test]fn observed_precondition_compiles(){let mut calls=0;let r=run(&goal(),|a|{calls+=1;match a{Action::DesktopUiaSearch{..}=>Ok(obs(vec![candidate()],true)),Action::DesktopUiaSetValue{expected,value,..}=>{assert_eq!(expected,"old");assert_eq!(value,"new");Ok(json!({"verified":true}))},_=>panic!()}}).unwrap();assert_eq!(calls,2);assert_eq!(r["automatic_approval"],false);}
    #[test]fn refuse_ambiguity_and_incomplete(){for (c,complete) in [(vec![candidate(),candidate()],true),(vec![candidate()],false),(vec![],true)]{let mut calls=0;assert!(run(&goal(),|_|{calls+=1;Ok(obs(c.clone(),complete))}).is_err());assert_eq!(calls,1);}}
    #[test]fn refuse_foreign_target(){let mut c=candidate();c["target"]["process_created"]=json!(7);let mut calls=0;assert!(run(&goal(),|_|{calls+=1;Ok(obs(vec![c.clone()],true))}).is_err());assert_eq!(calls,1);}
}
