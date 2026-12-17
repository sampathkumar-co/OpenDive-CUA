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
    ProbeText{expected:String},
    ProbeToggle{expected:bool},
    ProbeExpanded{expected:bool},
    ProbeSelected{expected:bool},
    Toggle{value:bool},
    Select,
    Expand{value:bool},
    ExpandObserved{value:bool},
    ToggleObserved{value:bool},
    Range{value:UiaNumber},
    HorizontalScroll{value:UiaNumber},
    VerticalScroll{value:UiaNumber},
    Invoke{witness:Query,value:String},
    InvokeAppear{witness_id:String,expected_name:String},
    InvokeDisappear{witness_id:String,expected_name:String},
    ReadText,
    ReadGrid,
    ReadGridCell{row:u32,column:u32},
    ReadTable,
}
impl Desired{
    pub fn is_probe(&self)->bool {
        matches!(self,Self::ProbeText{..}|Self::ProbeToggle{..}|Self::ProbeExpanded{..}|Self::ProbeSelected{..})
    }
    fn capability(&self)->Capability{match self{
        Self::ProbeToggle{..}=>Capability::Toggle,
        Self::ProbeExpanded{..}=>Capability::ExpandCollapse,
        Self::ProbeSelected{..}=>Capability::Select,
        Self::ProbeText{..}=>Capability::Read,Self::Text{..}=>Capability::SetValue,Self::Toggle{..}|Self::ToggleObserved{..}=>Capability::Toggle,Self::Select=>Capability::Select,Self::Expand{..}|Self::ExpandObserved{..}=>Capability::ExpandCollapse,Self::Range{..}=>Capability::RangeValue,Self::HorizontalScroll{..}=>Capability::HorizontalScroll,Self::VerticalScroll{..}=>Capability::VerticalScroll,
        Self::Invoke{..}|Self::InvokeAppear{..}|Self::InvokeDisappear{..}=>Capability::Invoke,
        Self::ReadText=>Capability::ReadText,Self::ReadGrid|Self::ReadGridCell{..}=>Capability::ReadGrid,Self::ReadTable=>Capability::ReadTable,
    }}
}
#[derive(Debug,Clone,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Goal{pub scope:UiaPageRequest,pub query:Query,pub desired:Desired,#[serde(default,skip_serializing_if="Option::is_none")]pub batch_discovery:Option<bool>}
impl Goal{
    pub fn validate(&self)->Result<()>{
        self.scope.validate()?;self.query.validate()?;
        ensure!(self.scope.offset==0&&self.scope.limit==16,"goal requires full first page of approved scope");
        // A non-root page carries an observed runtime identity; native discovery rechecks it.
        ensure!(self.query.capability==self.desired.capability(),"goal capability mismatch");
        if let Desired::Text{value}|Desired::ProbeText{expected:value}|Desired::Invoke{value,..}=&self.desired{ensure!(value.encode_utf16().count()<=2048&&!value.contains('\0'),"goal text budget");}
        if let Desired::HorizontalScroll{value}|Desired::VerticalScroll{value}=&self.desired{ensure!((0.0..=100.0).contains(&f64::from(*value)),"scroll goal outside percentage bounds");}
        if let Desired::ReadGridCell{row,column}=&self.desired{
            ensure!(*row<=i32::MAX as u32&&*column<=i32::MAX as u32,"grid coordinate overflow");
        }
        if let Desired::Invoke{witness,..}=&self.desired{witness.validate()?;ensure!(witness.capability==Capability::Read,"invoke witness must be a readable exact selector");}
        if let Desired::InvokeAppear{witness_id,expected_name}|Desired::InvokeDisappear{witness_id,expected_name}=&self.desired{
            // Witness lookup is window-wide, not subtree-scoped.
            ensure!(self.scope.path.is_empty(),"appearance goal requires approved window scope");
            ensure!(!witness_id.is_empty()&&witness_id.len()<=64&&witness_id.bytes().all(|b|b.is_ascii_alphanumeric()||b==b'_'||b==b'-'),"invalid appearance witness ID");
            ensure!(!expected_name.is_empty()&&expected_name.encode_utf16().count()<=256&&!expected_name.contains('\0'),"invalid appearance witness label");
        }
        if matches!(&self.desired,Desired::ExpandObserved{..}|Desired::ToggleObserved{..}){
            ensure!(self.scope.path.is_empty()&&self.scope.parent_runtime.is_empty()&&self.scope.hosted.is_none()&&self.query.parent_name.is_none()&&self.query.name.is_some()&&self.query.role_hint.is_some(),"observed state goal requires explicit exact role/name and whole unhosted window scope");
        }
        if self.batch_discovery.unwrap_or(false){ensure!(matches!(&self.desired,Desired::Invoke{witness,..} if self.query.automation_id.is_some()&&witness.automation_id.is_some()),"batch goal requires exact-ID invoke and witness");}
        Ok(())
    }
}
fn checked(a:Action,execute:&mut impl FnMut(&Action)->Result<Value>)->Result<Value>{
    Plan{version:1,steps:vec![a.clone()]}.validate()?;
    let v=execute(&a)?;ensure!(v["verified"]==true,"unverified goal observation");Ok(v)
}
fn exact_candidates(v:&Value,g:&Goal)->Result<Vec<Value>>{
    ensure!(v["authorization"]=="proposal_only","goal discovery authorization mismatch");
    ensure!(v["visible_traversal_exhausted"]==true,
        "goal discovery incomplete (pages={}, pending={}, identity_skipped={}, depth_limited={}, sibling_limited={})",
        v["pages"],v["pending_pages"],v["identity_skipped"],v["depth_limited"],v["sibling_limited"]);
    let list=v["candidates"].as_array().context("candidate array")?;
    ensure!(v["candidate_count"].as_u64()==Some(list.len() as u64),"goal candidates truncated");
    // Do not automatically act on fuzzy ranking. All explicitly supplied
    // constraints must match, and exactly one candidate must remain.
    let hits:Vec<_>=list.iter().filter(|n|
        g.query.automation_id.as_ref().is_none_or(|id|n["automation_id"].as_str()==Some(id))&&
        g.query.name.as_ref().is_none_or(|name|n["name"].as_str()==Some(name))&&
        g.query.role_hint.is_none_or(|role|n["role"].as_i64()==Some(role as i64))&&
        g.query.parent_name.as_ref().is_none_or(|name|n["observed_parent_name"].as_str()==Some(name))
    ).collect();
    Ok(hits.into_iter().cloned().collect())
}
fn exact_candidate(v:&Value,g:&Goal)->Result<Value>{
    let hits=exact_candidates(v,g)?;
    ensure!(hits.len()==1,"goal has no unique exact candidate");
    Ok(hits[0].clone())
}
fn verify_scope(t:&UiaTarget,scope:&UiaPageRequest)->Result<()>{
    t.validate()?;
    ensure!(t.root==scope.window&&t.hosted==scope.hosted&&t.process_created==scope.process_created,"goal target outside scope");
    let path=t.tree_path.as_ref().context("structured goal target missing observed tree path")?;
    ensure!(path.starts_with(&scope.path)&&path.len()>scope.path.len(),"goal target outside approved container subtree");
    Ok(())
}
pub fn run(g:&Goal,execute:impl FnMut(&Action)->Result<Value>)->Result<Value>{
    run_inner(g,None,false,execute)
}
// Explicit cross-gate route: semantic discovery -> fresh local visual
// confirmation -> separately approved native action. Never coordinates-only.
pub(crate) fn validate_visual(g:&Goal,phrase:&str)->Result<()>{
    g.validate()?;
    ensure!(g.scope.hosted.is_none()&&!g.batch_discovery.unwrap_or(false),"visual goal requires unhosted scope and single discovery");
    ensure!(matches!(&g.desired,Desired::Text{..}|Desired::Toggle{..}|Desired::Select|Desired::Expand{..}|Desired::InvokeAppear{..}),"unsupported visual goal operation");
    crate::visual_grounding::VisualGroundRequest{window:g.scope.window.clone(),process_created:g.scope.process_created,query:phrase.into(),native_target:None,region:None}.validate()?;
    Ok(())
}
pub fn run_visual(g:&Goal,phrase:&str,execute:impl FnMut(&Action)->Result<Value>)->Result<Value>{
    validate_visual(g,phrase)?;
    run_inner(g,Some(phrase),true,execute)
}
/// Native-first, caller-authorized visual assistance for ambiguous exact
/// native candidates only. Never call vision after an uncertain write.
pub(crate) fn validate_assisted(g:&Goal,phrase:&str)->Result<()>{
    g.validate()?;
    ensure!(g.scope.hosted.is_none()&&!g.batch_discovery.unwrap_or(false),"assisted goal requires unhosted scope and single discovery");
    ensure!(matches!(&g.desired,Desired::Text{..}|Desired::Toggle{..}|Desired::Select|Desired::Expand{..}|Desired::InvokeAppear{..}|Desired::ExpandObserved{..}|Desired::ToggleObserved{..}|Desired::InvokeDisappear{..}),"unsupported assisted goal operation");
    crate::visual_grounding::VisualGroundRequest{window:g.scope.window.clone(),process_created:g.scope.process_created,query:phrase.into(),native_target:None,region:None}.validate()?;
    Ok(())
}
pub fn run_assisted(g:&Goal,phrase:&str,execute:impl FnMut(&Action)->Result<Value>)->Result<Value>{
    validate_assisted(g,phrase)?;
    run_inner(g,Some(phrase),false,execute)
}
// Only the compiler can produce this typed absence, and only from a
// completed observation, before any mutation has been proposed.
#[derive(Debug)]
struct NativeTargetAbsent;
impl std::fmt::Display for NativeTargetAbsent{
    fn fmt(&self,f:&mut std::fmt::Formatter<'_>)->std::fmt::Result{
        f.write_str("goal has no unique exact candidate")
    }
}
impl std::error::Error for NativeTargetAbsent{}
pub(crate) fn validate_auto_invoke(g:&Goal,phrase:&str)->Result<()>{
    validate_assisted(g,phrase)?;
    let Desired::InvokeAppear{expected_name,..}=&g.desired else{
        anyhow::bail!("independent visual fallback supports explicit appearance-witness invocation only");
    };
    // Do not silently discard semantic constraints that OCR cannot establish.
    ensure!(g.scope.path.is_empty()&&g.scope.parent_runtime.is_empty()
        &&g.query.automation_id.is_none()&&g.query.parent_name.is_none()
        &&g.query.role_hint.is_none()&&g.query.name.as_deref()==Some(phrase),
        "visual fallback requires a whole-window exact-name goal");
    ensure!(phrase!=expected_name,"visual target and appearance witness must differ");
    crate::visual_grounding::VisualGroundRequest{window:g.scope.window.clone(),
        process_created:g.scope.process_created,query:expected_name.clone(),native_target:None,region:None}.validate()
}
/// An opt-in native-first invocation with a single independent local OCR fallback.
/// No mutation is repeated, even if the first executor returns an error.
pub(crate) fn run_auto_invoke(g:&Goal,phrase:&str,mut execute:impl FnMut(&Action)->Result<Value>)->Result<Value>{
    use crate::visual_grounding::{VisualGroundRequest,VisualClickRequest};
    validate_auto_invoke(g,phrase)?;
    let mut mutation_attempted=false;
    let native=run_assisted(g,phrase,|a|{
        if a.writes(){mutation_attempted=true;}
        execute(a)
    });
    match native{
        Ok(mut v)=>{
            v["independent_visual"]=json!(false);
            v["auto_route"]=json!(if v["visual_confirmed"]==true{"G2+G4"}else{"G2"});
            return Ok(v);
        },
        Err(e) if !mutation_attempted&&e.downcast_ref::<NativeTargetAbsent>().is_some()=>{},
        Err(e)=>return Err(e),
    }
    let Desired::InvokeAppear{expected_name,..}=&g.desired else{unreachable!()};
    let observed=checked(Action::DesktopVisualGround{request:VisualGroundRequest{
        window:g.scope.window.clone(),process_created:g.scope.process_created,
        query:phrase.to_owned(),native_target:None,region:None}},&mut execute)?;
    ensure!(observed["authorization"]=="proposal_only"&&observed["input_dispatched"]==false
        &&observed["executable_target"]==false&&observed["whole_frame_examined"]==true
        &&observed["status"]=="unique_proposal_requires_review","no unique fresh visual proposal");
    let candidates=observed["candidates"].as_array().context("missing visual candidate array")?;
    ensure!(candidates.len()==1,"ambiguous visual proposal");
    let request=VisualClickRequest{
        window:g.scope.window.clone(),process_created:g.scope.process_created,
        source:serde_json::from_value(observed["source"].clone())?,
        frame_sha256_base64:observed["frame_sha256_base64"].as_str().context("missing frame binding")?.to_owned(),
        target:serde_json::from_value(candidates[0].clone())?,
        witness:expected_name.clone(),
    };
    request.validate()?;
    // Broker displays exact coordinates and the witness for separate approval.
    // Worker recaptures frame and verifies the previously absent visible witness.
    let result=checked(Action::DesktopVisualClick{request},&mut execute)?;
    ensure!(result["visible_witness_verified"]==true&&result["input_dispatched"]==true,
        "visual outcome uncertain; no replay");
    Ok(json!({"verified":true,"goal_kind":"auto_invoke","auto_route":"G4","independent_visual":true,
        "visual_confirmed":false,"native_identity_verified":false,"task_outcome_verified":false,
        "model_calls":0,"automatic_approval":false,"result":result}))
}
fn run_inner(g:&Goal,visual:Option<&str>,mandatory_visual:bool,mut execute:impl FnMut(&Action)->Result<Value>)->Result<Value>{
    g.validate()?;
    // Negotiate only when the exact role and label fully express the query
    // and the approved scope is the ordinary unhosted window. Never discard
    // a parent, automation ID, hosted scope or pinned subtree constraint.
    if !mandatory_visual&&matches!(&g.desired,Desired::Select)&&g.scope.path.is_empty()&&g.scope.parent_runtime.is_empty()&&g.scope.hosted.is_none()&&g.query.automation_id.is_none()&&g.query.parent_name.is_none(){
        if let (Some(role),Some(name))=(g.query.role_hint,g.query.name.as_ref()){
            if matches!(role,50007|50013|50019|50024|50029){
                let v=checked(Action::DesktopScopedSelectionObserve{scope:g.scope.clone(),role,name:name.clone()},&mut execute)?;
                ensure!(v["authorization"]=="proposal_only"&&v["input_dispatched"]==false&&v["task_outcome_verified"]==false,"invalid selection proposal");
                let action:Action=serde_json::from_value(v["action"].clone())?;
                match &action{
                    Action::DesktopUiaSelect{target}=>{
                        target.validate()?;
                        ensure!(target.root==g.scope.window&&target.hosted.is_none()&&target.process_created==g.scope.process_created&&target.role==role&&target.name==*name,"selection proposal outside goal");
                    },
                    Action::DesktopLegacySelect{target}=>{
                        target.validate()?;
                        ensure!(target.root==g.scope.window&&target.process_created==g.scope.process_created&&target.role==role&&target.name==*name,"legacy proposal outside goal");
                    },
                    _=>anyhow::bail!("invalid selection proposal action"),
                }
                let result=checked(action,&mut execute).context("structured selection operation")?;
                return Ok(json!({"verified":true,"goal_kind":"structured","discovery_scope":"window","selection_negotiated":true,"visual_confirmed":false,"visually_disambiguated":false,"result":result,"model_calls":0,"automatic_approval":false,"shared_traversal":false}));
            }
        }
    }
    let depth=(crate::semantic::UIA_MAX_PATH-g.scope.path.len()).min(12) as u8;
    let search=|q:&Query|{
        let mut request=SearchRequest{root:g.scope.clone(),query:q.clone(),max_pages:24,max_depth:depth,cached:false,exact_prefilter:q.automation_id.as_ref().map(|_|true),exact_name:q.name.as_ref().map(|_|true)};
        request.max_pages=request.page_ceiling();
        Action::DesktopUiaSearch{request}
    };
    let (discovery,witness_observation)=if g.batch_discovery.unwrap_or(false){
        let Desired::Invoke{witness,..}=&g.desired else{unreachable!()};
        let v=checked(Action::DesktopUiaSearchBatch{request:crate::uep_resolver::BatchRequest{root:g.scope.clone(),queries:vec![g.query.clone(),witness.clone()],max_pages:24,max_depth:depth}},&mut execute)?;
        ensure!(v["authorization"]=="proposal_only"&&v["shared_traversal"]==true,"batch observation scope");
        let r=v["results"].as_array().context("missing batch results")?;ensure!(r.len()==2,"batch result count");(r[0].clone(),Some(r[1].clone()))
    }else{(checked(search(&g.query),&mut execute)?,None)};
    let hits=exact_candidates(&discovery,g).context("structured target discovery")?;
    if hits.is_empty()&&discovery["candidate_count"]==0&&discovery["identity_skipped"]==0
        &&discovery["pending_pages"]==0&&discovery["depth_limited"]==false
        &&discovery["sibling_limited"]==false&&discovery["status"]=="no_candidate_in_observed_scope"{
        return Err(NativeTargetAbsent.into());
    }
    let mut visually_resolved=false;
    let n=if hits.len()==1{hits[0].clone()}else if let Some(phrase)=visual{
        ensure!((2..=8).contains(&hits.len()),"visual disambiguation candidate count");
        let mut targets=Vec::new();
        for n in &hits{
            let t:UiaTarget=serde_json::from_value(n["target"].clone())?;
            verify_scope(&t,&g.scope)?;
            ensure!(n["name"].as_str()==Some(t.name.as_str())&&n["automation_id"].as_str()==Some(t.automation_id.as_str())&&n["role"].as_i64()==Some(t.role as i64),"candidate identity mismatch");
            targets.push(t);
        }
        let v=checked(Action::DesktopVisualResolve{request:crate::visual_grounding::VisualResolveRequest{
            window:g.scope.window.clone(),process_created:g.scope.process_created,query:phrase.into(),targets:targets.clone()}},&mut execute)?;
        ensure!(v["authorization"]=="proposal_only"&&v["input_dispatched"]==false&&v["native_hit_verified"]==true&&v["whole_frame_examined"]==true&&v["executable_target"]==false&&v["candidate_count"].as_u64()==Some(targets.len() as u64),"invalid visual disambiguation proposal");
        let selected:UiaTarget=serde_json::from_value(v["target"].clone())?;
        let mut matching=targets.iter().enumerate().filter(|(_,t)|**t==selected);
        let (idx,_)=matching.next().context("visual proposal outside native candidate set")?;
        ensure!(matching.next().is_none(),"ambiguous visual proposal identity");
        visually_resolved=true;
        hits[idx].clone()
    }else{anyhow::bail!("goal has no unique exact candidate")};
    let t:UiaTarget=serde_json::from_value(n["target"].clone())?;
    verify_scope(&t,&g.scope)?;
    ensure!(n["name"].as_str()==Some(t.name.as_str())&&n["automation_id"].as_str()==Some(t.automation_id.as_str())&&n["role"].as_i64()==Some(t.role as i64),"goal proposal identity mismatch");
    // The phrase is independently supplied by the caller, not guessed from
    // a provider's name. A unique OCR proposal must physically hit the exact
    // scoped native target. Failure stops before action approval.
    if let Some(phrase)=visual.filter(|_|mandatory_visual&&!visually_resolved){
        let v=checked(Action::DesktopVisualGround{request:crate::visual_grounding::VisualGroundRequest{
            window:g.scope.window.clone(),process_created:g.scope.process_created,query:phrase.into(),native_target:Some(t.clone()),region:None}},&mut execute)?;
        ensure!(v["authorization"]=="proposal_only"&&v["input_dispatched"]==false&&(v["native_hit_verified"]==true||(matches!(g.desired,Desired::Select)&&t.name==phrase&&v["selection_label_verified"]==true&&v["physical_point"].is_null()))&&v["whole_frame_examined"]==true&&v["executable_target"]==false&&v["candidates"].as_array().is_some_and(|a|a.len()==1),"visual/native goal confirmation failed");
    }
    let bool_state=|k:&str|n["observed_patterns"][k].as_bool().context("missing boolean precondition");
    let action=match &g.desired{
        Desired::ProbeToggle{expected}|Desired::ProbeExpanded{expected}|Desired::ProbeSelected{expected}=>{
            let key=match &g.desired {
                Desired::ProbeToggle{..}=>"toggle",
                Desired::ProbeExpanded{..}=>"expand_collapse",
                Desired::ProbeSelected{..}=>"select_item",
                _=>unreachable!(),
            };
            let observed=bool_state(key)?;
            return Ok(json!({"verified":true,"matched":observed==*expected,"discovery_us":discovery["observation_us"],
                "visual_confirmed":false,"task_outcome_verified":false,"input_dispatched":false,"model_calls":0}));
        },
        Desired::ProbeText{expected}=>{
            ensure!(n["value_omitted"]==false,"probe value omitted");
            let observed=n["observed_value"].as_str().context("missing probe value")?;
            return Ok(json!({"verified":true,"matched":observed==expected,"discovery_us":discovery["observation_us"],"visual_confirmed":false,
                "task_outcome_verified":false,"input_dispatched":false,"model_calls":0}));
        },
        Desired::Text{value}=>{
            ensure!(n["value_omitted"]==false,"goal value omitted");
            let old=n["observed_value"].as_str().context("missing text precondition")?;
            ensure!(old!=value,"goal already has requested state; no mutation");
            Action::DesktopUiaSetValue{target:t,expected:old.into(),value:value.clone(),expected_after:None}
        },
        Desired::Toggle{value}=>Action::DesktopUiaTransition{target:t,change:UiaTransition::Toggle{expected:bool_state("toggle")?,value:*value}},
        Desired::Select=>Action::DesktopUiaTransition{target:t,change:UiaTransition::SelectItem{expected:bool_state("select_item")?,value:true}},
        Desired::Expand{value}=>Action::DesktopUiaTransition{target:t,change:UiaTransition::ExpandCollapse{expected:bool_state("expand_collapse")?,value:*value}},
        Desired::ExpandObserved{value}=>Action::DesktopUiaObservedTransition{target:t,change:UiaTransition::ExpandCollapse{expected:bool_state("expand_collapse")?,value:*value}},
        Desired::ToggleObserved{value}=>Action::DesktopUiaObservedTransition{target:t,change:UiaTransition::Toggle{expected:bool_state("toggle")?,value:*value}},
        Desired::Range{value}=>Action::DesktopUiaTransition{target:t,change:UiaTransition::RangeValue{expected:UiaNumber::try_from(n["observed_patterns"]["range_value"]["value"].as_f64().context("missing range precondition")?).map_err(anyhow::Error::msg)?,value:*value}},
        Desired::HorizontalScroll{value}=>Action::DesktopUiaTransition{target:t,change:UiaTransition::HorizontalScroll{expected:UiaNumber::try_from(n["observed_patterns"]["horizontal_scroll"].as_f64().context("missing horizontal scroll precondition")?).map_err(anyhow::Error::msg)?,value:*value}},
        Desired::VerticalScroll{value}=>Action::DesktopUiaTransition{target:t,change:UiaTransition::VerticalScroll{expected:UiaNumber::try_from(n["observed_patterns"]["vertical_scroll"].as_f64().context("missing vertical scroll precondition")?).map_err(anyhow::Error::msg)?,value:*value}},
        Desired::Invoke{witness,value}=>{
            let wobs=match witness_observation{Some(v)=>v,None=>checked(search(witness),&mut execute)?};
            // The witness is independently resolved against the same scope.
            let wg=Goal{scope:g.scope.clone(),query:witness.clone(),desired:Desired::ReadText,batch_discovery:None};
            let w=exact_candidate(&wobs,&wg)?;
            let target:UiaTarget=serde_json::from_value(w["target"].clone())?;
            verify_scope(&target,&g.scope)?;
            ensure!(w["name"].as_str()==Some(target.name.as_str())&&w["automation_id"].as_str()==Some(target.automation_id.as_str())&&w["role"].as_i64()==Some(target.role as i64),"goal witness identity mismatch");
            ensure!(w["value_omitted"]==false,"witness value omitted");
            let old=w["observed_value"].as_str().context("missing invoke witness precondition")?;
            Action::DesktopUiaInvoke{target:t,witness:target,expected:old.into(),value:value.clone()}
        },
        Desired::InvokeAppear{witness_id,expected_name}=>{
            crate::semantic::validate_appearance(&t,witness_id,expected_name)?;
            Action::DesktopUiaInvokeAppear{target:t,witness_id:witness_id.clone(),expected_name:expected_name.clone()}
        },
        Desired::InvokeDisappear{witness_id,expected_name}=>{
            crate::semantic::validate_disappearance(&t,witness_id,expected_name)?;
            Action::DesktopUiaInvokeDisappear{target:t,witness_id:witness_id.clone(),expected_name:expected_name.clone()}
        },
        Desired::ReadText=>Action::DesktopUiaReadPattern{target:t,pattern:UiaReadPattern::Text},
        Desired::ReadGrid=>Action::DesktopUiaReadPattern{target:t,pattern:UiaReadPattern::Grid},
        Desired::ReadGridCell{row,column}=>{
            // A native list-view dimensions fallback does not implement
            // the semantic UIA GridPattern coordinate contract.
            ensure!(n["observed_patterns"]["grid_available"]==true,"grid cell requires a genuine GridPattern provider");
            Action::DesktopUiaGridCell{target:t,row:*row,column:*column}
        },
        Desired::ReadTable=>Action::DesktopUiaReadPattern{target:t,pattern:UiaReadPattern::Table},
    };
    let result=checked(action,&mut execute).context("structured target operation")?;
    if let Desired::ReadGridCell{row,column}=&g.desired {
        validate_cell_result(&result,*row,*column)?;
    }
    Ok(json!({"verified":true,"goal_kind":"structured","discovery_scope":if g.scope.path.is_empty(){"window"}else{"pinned_container_descendants"},"discovery_pages":discovery["pages"],"discovery_us":discovery["observation_us"],"result":result,"model_calls":0,"automatic_approval":false,"shared_traversal":g.batch_discovery.unwrap_or(false),"visual_confirmed":mandatory_visual||visually_resolved,"visually_disambiguated":visually_resolved}))
}

// A bounded ordered workflow, not an autonomous natural-language planner.
// Recompile each goal from fresh observations after the previous goal
// verifies. No cached selectors, automatic approval, replay or rollback.
#[derive(Debug,Clone,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Workflow {
    pub goals: Vec<Goal>,
}
impl Workflow {
    pub fn validate(&self) -> Result<()> {
        ensure!((2..=8).contains(&self.goals.len()), "workflow requires 2 to 8 goals");
        let root = &self.goals[0].scope;
        for g in &self.goals {
            g.validate()?;
            ensure!(&g.scope == root, "workflow requires one pinned root scope");
        }
        Ok(())
    }
    // Worst case: two discovery operations and one verified action per goal.
    pub fn max_actions(&self) -> usize {
        self.goals.len().saturating_mul(3)
    }
}
pub fn run_workflow(w: &Workflow, mut execute: impl FnMut(&Action) -> Result<Value>) -> Result<Value> {
    w.validate()?;
    let mut results = Vec::with_capacity(w.goals.len());
    for (i, goal) in w.goals.iter().enumerate() {
        // No retry: after a failure a native action might already have
        // mutated state. Earlier verified operations are not rolled back.
        let result = run(goal, &mut execute).with_context(|| format!(
            "workflow stopped at goal {}; {} earlier goals verified; state may have changed; no rollback or replay",
            i + 1, i
        ))?;
        results.push(result);
    }
    Ok(json!({
        "verified": true,
        "goal_kind": "ordered_workflow",
        "verified_goals": results.len(),
        "verification_scope": "each_goal_at_completion_not_simultaneous_final_state",
        "automatic_approval": false,
        "atomic": false,
        "model_calls": 0,
        "results": results,
    }))
}

// Explicit same-container read series: resolve a unique grid once, then
// pin the exact target for subsequent separately approved native reads.
// Unlike ordinary workflow goals, later cells refer to that instance,
// not to whichever grid might currently match the query.
#[derive(Debug,Clone,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GridCoordinate{pub row:u32,pub column:u32}
#[derive(Debug,Clone,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GridReadSeries{pub scope:UiaPageRequest,pub query:Query,pub cells:Vec<GridCoordinate>}
impl GridReadSeries{
    pub fn validate(&self)->Result<()>{
        ensure!((2..=8).contains(&self.cells.len()),"grid read series requires 2 to 8 coordinates");
        ensure!(self.query.automation_id.is_some(),"grid series requires exact automation ID");
        for c in &self.cells{
            Goal{scope:self.scope.clone(),query:self.query.clone(),desired:Desired::ReadGridCell{row:c.row,column:c.column},batch_discovery:None}.validate()?;
        }
        Ok(())
    }
    pub fn max_actions(&self)->usize{1+self.cells.len()}
}
fn validate_cell_result(result:&Value,row:u32,column:u32)->Result<()>{
    ensure!(result["authorization"]=="observation_only"&&result["executable_target"]==false&&
        result["cell_identity"]=="logical_grid_coordinate"&&result["row"].as_u64()==Some(row as u64)&&
        result["column"].as_u64()==Some(column as u64)&&result["cell"].is_object()&&
        result["cell"]["value_omitted"]==false,"grid cell observation incomplete or outside requested coordinate");
    Ok(())
}
pub fn read_grid_series(series:&GridReadSeries,mut execute:impl FnMut(&Action)->Result<Value>)->Result<Value>{
    series.validate()?;
    let first=&series.cells[0];
    let g=Goal{scope:series.scope.clone(),query:series.query.clone(),desired:Desired::ReadGridCell{row:first.row,column:first.column},batch_discovery:None};
    let mut pinned=None;
    let result=run(&g,|action|{
        let result=execute(action)?;
        if let Action::DesktopUiaGridCell{target,..}=action{pinned=Some(target.clone());}
        Ok(result)
    }).context("grid series stopped at cell 1; no retry")?;
    let target=pinned.context("missing verified grid identity")?;
    let discovery_pages=result["discovery_pages"].clone();
    let discovery_us=result["discovery_us"].clone();
    let mut cells=vec![result["result"].clone()];
    for (i,c) in series.cells.iter().enumerate().skip(1){
        let value=(||->Result<Value>{
            // Native grid_cell resolves the exact path, process, runtime,
            // container and live coordinate twice. No stored cell contents.
            let v=checked(Action::DesktopUiaGridCell{target:target.clone(),row:c.row,column:c.column},&mut execute)?;
            validate_cell_result(&v,c.row,c.column)?;
            Ok(v)
        })().with_context(||format!("grid series stopped at cell {}; {} earlier cells verified; no retry",i+1,i))?;
        cells.push(value);
    }
    Ok(json!({"verified":true,"goal_kind":"pinned_grid_read_series","verified_cells":cells.len(),
        "discovery_pages":discovery_pages,"discovery_us":discovery_us,"discovery_count":1,
        "selector_semantics":"same_pinned_grid_instance","verification_scope":"each_cell_at_completion_not_atomic_snapshot",
        "global_uniqueness_rechecked_after_first_cell":false,"automatic_approval":false,"model_calls":0,"cells":cells}))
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
    #[test]fn pattern_probes_never_mutate_or_guess_missing_state(){
        for (desired,key) in [(Desired::ProbeToggle{expected:false},"toggle"),
            (Desired::ProbeSelected{expected:false},"select_item"),
            (Desired::ProbeExpanded{expected:false},"expand_collapse")] {
            let mut g=goal();g.query.capability=desired.capability();g.desired=desired;
            for value in [json!(false),json!(true),Value::Null,json!("false")] {
                let mut c=candidate();c["observed_patterns"][key]=value.clone();
                let result=run(&g,|a|{
                    assert!(matches!(a,Action::DesktopUiaSearch{..}));
                    Ok(obs(vec![c.clone()],true))
                });
                if let Some(v)=value.as_bool(){
                    let r=result.unwrap();assert_eq!(r["matched"],!v);
                    assert_eq!(r["input_dispatched"],false);
                }else{assert!(result.is_err());}
            }
        }
    }
    #[test]fn role_capability_goal_resolves_only_unique_exact_context(){
        let mut g=goal();g.query.automation_id=None;g.query.role_hint=Some(50004);g.query.parent_name=Some("Document".into());
        let mut c=candidate();c["observed_parent_name"]=json!("Document");
        let mut other=c.clone();other["observed_parent_name"]=json!("Toolbar");
        let mut calls=0;
        assert!(run(&g,|a|{calls+=1;match a{
            Action::DesktopUiaSearch{request}=>{assert_eq!(request.query,g.query);Ok(obs(vec![c.clone(),other.clone()],true))},
            Action::DesktopUiaSetValue{target,..}=>{assert_eq!(target.automation_id,"42");Ok(json!({"verified":true}))},
            _=>panic!("unexpected route"),
        }}).is_ok());assert_eq!(calls,2);
        calls=0;assert!(run(&g,|_|{calls+=1;Ok(obs(vec![c.clone(),c.clone()],true))}).is_err());assert_eq!(calls,1);
        calls=0;assert!(run(&g,|_|{calls+=1;Ok(obs(vec![c.clone()],false))}).is_err());assert_eq!(calls,1);
    }
    #[test]fn visual_goal_confirms_exact_native_target_before_action(){
        for valid in [true,false]{
            let g=goal();let mut calls=0;
            let result=run_visual(&g,"Field",|a|{calls+=1;match a{
                Action::DesktopUiaSearch{..}=>Ok(obs(vec![candidate()],true)),
                Action::DesktopVisualGround{request}=>{assert_eq!(request.query,"Field");assert_eq!(request.native_target.as_ref().unwrap().automation_id,"42");
                    Ok(json!({"verified":true,"authorization":"proposal_only","input_dispatched":false,"native_hit_verified":valid,"whole_frame_examined":true,"executable_target":false,"candidates":[{"x":1,"y":1,"width":3,"height":3}]}))},
                Action::DesktopUiaSetValue{..}=>{assert!(valid);Ok(json!({"verified":true}))},
                _=>panic!("unexpected action"),
            }});
            assert_eq!(result.is_ok(),valid);assert_eq!(calls,if valid{3}else{2});
        }
    }
    #[test]fn visual_goal_disambiguates_only_an_observed_native_candidate(){
        let mut g=goal();g.query.automation_id=None;g.query.role_hint=Some(50004);
        let a=candidate();let mut b=a.clone();b["target"]["runtime"]=json!([42,5]);b["target"]["tree_path"]=json!([1]);
        for valid in [true,false]{
            let mut calls=0;
            let result=run_visual(&g,"Field",|action|{calls+=1;match action{
                Action::DesktopUiaSearch{..}=>Ok(obs(vec![a.clone(),b.clone()],true)),
                Action::DesktopVisualResolve{request}=>{
                    assert_eq!(request.targets.len(),2);
                    let mut t=request.targets[1].clone();if !valid{t.runtime=vec![42,99];}
                    Ok(json!({"verified":true,"authorization":"proposal_only","input_dispatched":false,"native_hit_verified":true,"whole_frame_examined":true,"executable_target":false,"candidate_count":2,"target":t}))
                },
                Action::DesktopUiaSetValue{target,..}=>{assert!(valid);assert_eq!(target.runtime,vec![42,5]);Ok(json!({"verified":true}))},
                _=>panic!("unexpected action"),
            }});
            assert_eq!(result.is_ok(),valid);assert_eq!(calls,if valid{3}else{2});
        }
    }
    #[test]fn assisted_goal_uses_native_when_unique_and_vision_only_for_ambiguity(){
        let mut g=goal();g.query.automation_id=None;g.query.role_hint=Some(50004);
        let a=candidate();let mut b=a.clone();b["target"]["runtime"]=json!([42,5]);b["target"]["tree_path"]=json!([1]);
        for ambiguous in [false,true]{
            let mut calls=0;
            let result=run_assisted(&g,"Field",|action|{calls+=1;match action{
                Action::DesktopUiaSearch{..}=>Ok(obs(if ambiguous{vec![a.clone(),b.clone()]}else{vec![a.clone()]},true)),
                Action::DesktopVisualResolve{request}=>{assert!(ambiguous);
                    Ok(json!({"verified":true,"authorization":"proposal_only","input_dispatched":false,"native_hit_verified":true,"whole_frame_examined":true,"executable_target":false,"candidate_count":2,"target":request.targets[1]}))
                },
                Action::DesktopUiaSetValue{target,..}=>{assert_eq!(target.runtime,if ambiguous{vec![42,5]}else{vec![42,4]});Ok(json!({"verified":true}))},
                _=>panic!("unexpected action"),
            }}).unwrap();
            assert_eq!(calls,if ambiguous{3}else{2});assert_eq!(result["visual_confirmed"],ambiguous);
        }
        // No visual rescue after an incomplete search or a failed mutation.
        let mut calls=0;assert!(run_assisted(&g,"Field",|_|{calls+=1;Ok(obs(vec![a.clone()],false))}).is_err());assert_eq!(calls,1);
        calls=0;assert!(run_assisted(&g,"Field",|action|{calls+=1;match action{
            Action::DesktopUiaSearch{..}=>Ok(obs(vec![a.clone()],true)),
            Action::DesktopUiaSetValue{..}=>anyhow::bail!("outcome uncertain"),
            _=>panic!("must not retry")
        }}).is_err());assert_eq!(calls,2);
    }
    #[test]fn auto_invoke_routes_only_after_complete_absence_and_never_replays(){
        let mut g=goal();g.query.capability=Capability::Invoke;g.query.automation_id=None;
        g.query.name=Some("Apply".into());
        g.desired=Desired::InvokeAppear{witness_id:"status".into(),expected_name:"Completed".into()};
        let mut empty=obs(vec![],true);
        empty["identity_skipped"]=json!(0);empty["pending_pages"]=json!(0);
        empty["depth_limited"]=json!(false);empty["sibling_limited"]=json!(false);
        empty["status"]=json!("no_candidate_in_observed_scope");
        let visual=json!({"verified":true,"authorization":"proposal_only","input_dispatched":false,
            "executable_target":false,"whole_frame_examined":true,"status":"unique_proposal_requires_review",
            "source":{"x":0,"y":0,"width":640,"height":480},"frame_sha256_base64":"a".repeat(64),
            "candidates":[{"x":20,"y":40,"width":100,"height":50}]});
        for scenario in 0..6{
            let mut calls=vec![];
            let mut native=empty.clone();let mut pixels=visual.clone();
            if scenario==1{native["visible_traversal_exhausted"]=json!(false);}
            if scenario==2{native["identity_skipped"]=json!(1);}
            if scenario==3{pixels["status"]=json!("ambiguous");}
            if scenario==4{pixels["frame_sha256_base64"]=Value::Null;}
            let result=run_auto_invoke(&g,"Apply",|a|{
                calls.push(a.writes());
                match a{
                    Action::DesktopUiaSearch{..}=>Ok(native.clone()),
                    Action::DesktopVisualGround{..}=>Ok(pixels.clone()),
                    Action::DesktopVisualClick{request}=>{
                        assert_eq!(request.witness,"Completed");assert_eq!(request.window,g.scope.window);
                        if scenario==5{anyhow::bail!("uncertain");}
                        Ok(json!({"verified":true,"visible_witness_verified":true,"input_dispatched":true}))
                    },
                    _=>panic!("unexpected route"),
                }
            });
            assert_eq!(result.is_ok(),scenario==0);
            assert_eq!(calls,match scenario{0|5=>vec![false,false,true],1|2=>vec![false],_=>vec![false,false]});
            if scenario==0{assert_eq!(result.unwrap()["auto_route"],"G4");}
        }
        // A real native mutation failure is terminal, not visual eligibility.
        let mut c=candidate();c["name"]=json!("Apply");c["target"]["name"]=json!("Apply");
        c["role"]=json!(50000);c["target"]["role"]=json!(50000);c["target"]["native_handle"]=json!(9);
        let mut calls=0;
        assert!(run_auto_invoke(&g,"Apply",|a|{calls+=1;match a{
            Action::DesktopUiaSearch{..}=>Ok(obs(vec![c.clone()],true)),
            Action::DesktopUiaInvokeAppear{..}=>anyhow::bail!("uncertain"),
            _=>panic!("must not escalate after native mutation"),
        }}).is_err());assert_eq!(calls,2);
        g.query.automation_id=Some("42".into());
        assert!(validate_auto_invoke(&g,"Apply").is_err());
    }
    #[test]fn disappearance_goal_requires_native_identity_and_explicit_witness(){
        let mut g=goal();g.query.capability=Capability::Invoke;g.query.role_hint=Some(50000);
        g.desired=Desired::InvokeDisappear{witness_id:"status".into(),expected_name:"Ready".into()};
        let mut c=candidate();c["role"]=json!(50000);c["target"]["role"]=json!(50000);
        for native in [false,true]{
            if native{c["target"]["native_handle"]=json!(9);}
            let mut calls=0;
            let result=run(&g,|a|{calls+=1;match a{
                Action::DesktopUiaSearch{..}=>Ok(obs(vec![c.clone()],true)),
                Action::DesktopUiaInvokeDisappear{target,witness_id,expected_name}=>{
                    assert!(native);assert_eq!(target.native_handle,Some(9));assert_eq!(witness_id,"status");assert_eq!(expected_name,"Ready");
                    Ok(json!({"verified":true,"target_disappearance_verified":true}))
                },
                _=>panic!("unexpected action"),
            }});
            assert_eq!(result.is_ok(),native);assert_eq!(calls,if native{2}else{1});
        }
    }
    #[test]fn observed_state_goal_has_explicit_scope_and_distinct_action(){
        let mut g=goal();g.query.capability=Capability::Toggle;g.query.role_hint=Some(50002);g.query.name=Some("Field".into());g.desired=Desired::ToggleObserved{value:true};
        let mut c=candidate();c["role"]=json!(50002);c["target"]["role"]=json!(50002);c["name"]=json!("Field");c["target"]["name"]=json!("Field");c["observed_patterns"]["toggle"]=json!(false);
        let mut calls=0;
        let r=run(&g,|a|{calls+=1;match a{
            Action::DesktopUiaSearch{..}=>Ok(obs(vec![c.clone()],true)),
            Action::DesktopUiaObservedTransition{change,..}=>{assert_eq!(change,&UiaTransition::Toggle{expected:false,value:true});let wire=serde_json::to_value(a)?;assert_eq!(wire["change"],json!({"pattern":"toggle","expected":false,"value":true}));assert_eq!(wire["type"],"desktop_uia_observed_transition");Ok(json!({"verified":true,"scope_state_verified":true,"same_element_after_dispatch_proven":false}))},
            _=>panic!("unexpected route")
        }});assert!(r.is_ok());assert_eq!(calls,2);
        g.query.parent_name=Some("Narrow".into());calls=0;
        assert!(run(&g,|_|{calls+=1;anyhow::bail!("must reject before observation")}).is_err());assert_eq!(calls,0);
    }
    fn selection_goal()->Goal{
        let mut g=goal();g.query.capability=Capability::Select;g.query.automation_id=None;g.query.name=Some("Second".into());g.query.role_hint=Some(50007);g.desired=Desired::Select;g
    }
    fn legacy_proposal(g:&Goal)->Value{
        json!({"verified":true,"authorization":"proposal_only","input_dispatched":false,"task_outcome_verified":false,"action":{"type":"desktop_legacy_select","target":{"root":g.scope.window,"process_created":g.scope.process_created,"parent":4,"parent_runtime":[42,4],"role":50007,"name":"Second","child_id":2,"inventory":[{"id":1,"flags":2097154,"name":"First"},{"id":2,"flags":2097152,"name":"Second"}]}}})
    }
    #[test]fn selection_goal_negotiates_then_separately_executes(){
        let g=selection_goal();let mut calls=0;
        let v=run(&g,|a|{calls+=1;match a{
            Action::DesktopScopedSelectionObserve{scope,role,name}=>{assert_eq!(scope,&g.scope);assert_eq!(*role,50007);assert_eq!(name,"Second");Ok(legacy_proposal(&g))},
            Action::DesktopLegacySelect{target}=>{assert_eq!(target.child_id,2);Ok(json!({"verified":true}))},
            _=>panic!("unexpected action"),
        }}).unwrap();
        assert_eq!(calls,2);assert_eq!(v["selection_negotiated"],true);assert_eq!(v["automatic_approval"],false);
    }
    #[test]fn selection_goal_rejects_foreign_or_already_dispatched_proposal(){
        let g=selection_goal();
        for kind in 0..4{
            let mut p=legacy_proposal(&g);
            match kind{0=>p["action"]["target"]["process_created"]=json!(9),1=>p["action"]["target"]["name"]=json!("Other"),2=>p["input_dispatched"]=json!(true),_=>p["action"]=json!({"type":"desktop_inspect"})}
            let mut calls=0;assert!(run(&g,|_|{calls+=1;Ok(p.clone())}).is_err());assert_eq!(calls,1);
        }
    }
    #[test]fn selection_goal_does_not_widen_constraints(){
        for kind in 0..3{
            let mut g=selection_goal();
            match kind{0=>g.query.automation_id=Some("42".into()),1=>g.query.parent_name=Some("Pane".into()),_=>{g.scope.path=vec![1];g.scope.parent_runtime=vec![42,1];}}
            let mut calls=0;assert!(run(&g,|a|{calls+=1;assert!(matches!(a,Action::DesktopUiaSearch{..}));anyhow::bail!("stop after discovery")}).is_err());assert_eq!(calls,1);
        }
    }
    fn candidate()->Value{json!({"automation_id":"42","name":"Field","role":50004,"value_omitted":false,"observed_value":"old","target":{"root":{"handle":1,"pid":2,"name":"arbitrary","class":"test"},"process_created":3,"runtime":[42,4],"role":50004,"name":"Field","automation_id":"42","tree_path":[0]}})}
    fn obs(c:Vec<Value>,complete:bool)->Value{json!({"verified":true,"authorization":"proposal_only","visible_traversal_exhausted":complete,"candidate_count":c.len(),"candidates":c})}
    #[test]fn observed_precondition_compiles(){let mut calls=0;let r=run(&goal(),|a|{calls+=1;match a{Action::DesktopUiaSearch{..}=>Ok(obs(vec![candidate()],true)),Action::DesktopUiaSetValue{expected,value,..}=>{assert_eq!(expected,"old");assert_eq!(value,"new");Ok(json!({"verified":true}))},_=>panic!()}}).unwrap();assert_eq!(calls,2);assert_eq!(r["automatic_approval"],false);}
    #[test]fn refuse_ambiguity_and_incomplete(){for (c,complete) in [(vec![candidate(),candidate()],true),(vec![candidate()],false),(vec![],true)]{let mut calls=0;assert!(run(&goal(),|_|{calls+=1;Ok(obs(c.clone(),complete))}).is_err());assert_eq!(calls,1);}}
    #[test]fn scoped_goal_uses_pinned_container_and_refuses_outside_targets(){
        let mut g=goal();g.scope.path=vec![5];g.scope.parent_runtime=vec![42,7];
        let mut c=candidate();c["target"]["tree_path"]=json!([5,0]);
        let mut calls=0;
        let result=run(&g,|a|{
            calls+=1;
            match a{
                Action::DesktopUiaSearch{request}=>{assert_eq!(request.root,g.scope);Ok(obs(vec![c.clone()],true))},
                Action::DesktopUiaSetValue{target,..}=>{assert_eq!(target.tree_path.as_deref(),Some(&[5,0][..]));Ok(json!({"verified":true}))},
                _=>panic!("unexpected action"),
            }
        }).unwrap();
        assert_eq!(calls,2);assert_eq!(result["discovery_scope"],"pinned_container_descendants");
        for bad in [json!([6,0]),json!([5]),json!(null)]{
            c["target"]["tree_path"]=bad;let mut calls=0;
            assert!(run(&g,|_|{calls+=1;Ok(obs(vec![c.clone()],true))}).is_err());assert_eq!(calls,1);
        }
        g.scope.parent_runtime.clear();
        assert!(run(&g,|_|panic!("unidentified subtree must fail before dispatch")).is_err());
    }
    #[test]fn appearance_goal_compiles_nonhosted_exact_button(){
        let mut g=goal();g.query.capability=Capability::Invoke;
        g.desired=Desired::InvokeAppear{witness_id:"new_status".into(),expected_name:"Ready".into()};
        let mut c=candidate();c["role"]=json!(50000);c["target"]["role"]=json!(50000);
        let mut calls=0;
        assert!(run(&g,|a|{
            calls+=1;
            match a{
                Action::DesktopUiaSearch{..}=>Ok(obs(vec![c.clone()],true)),
                Action::DesktopUiaInvokeAppear{target,witness_id,expected_name}=>{
                    assert!(target.hosted.is_none());assert_eq!(witness_id,"new_status");assert_eq!(expected_name,"Ready");
                    Ok(json!({"verified":true}))
                }
                _=>panic!("unexpected action")
            }
        }).is_ok());assert_eq!(calls,2);
        g.scope.path=vec![0];g.scope.parent_runtime=vec![42,7];
        assert!(run(&g,|_|panic!("window-wide witness cannot use subtree approval")).is_err());
    }
    #[test]fn refuse_foreign_target(){let mut c=candidate();c["target"]["process_created"]=json!(7);let mut calls=0;assert!(run(&goal(),|_|{calls+=1;Ok(obs(vec![c.clone()],true))}).is_err());assert_eq!(calls,1);}

    #[test]
    fn workflow_rediscovers_after_every_mutation() {
        let mut next = goal();
        next.desired = Desired::Text { value: "final".into() };
        let w = Workflow { goals: vec![goal(), next] };
        let mut live = String::from("old");
        let mut calls = 0;
        let out = run_workflow(&w, |a| {
            calls += 1;
            match a {
                Action::DesktopUiaSearch { .. } => {
                    let mut c = candidate();
                    c["observed_value"] = json!(&live);
                    Ok(obs(vec![c], true))
                }
                Action::DesktopUiaSetValue { expected, value, .. } => {
                    assert_eq!(expected, &live);
                    live = value.clone();
                    Ok(json!({"verified":true}))
                }
                _ => panic!("unexpected action"),
            }
        }).unwrap();
        assert_eq!(calls, 4);
        assert_eq!(live, "final");
        assert_eq!(out["verified_goals"], 2);
        assert_eq!(out["atomic"], false);
    }
    #[test]
    fn workflow_prevalidates_all_goals_before_any_action() {
        let mut foreign = goal();
        foreign.scope.process_created += 1;
        let w = Workflow { goals: vec![goal(), foreign] };
        assert!(run_workflow(&w, |_| panic!("must not dispatch")).is_err());
        let mut invalid = goal();
        invalid.query.capability = Capability::Toggle;
        let w = Workflow { goals: vec![goal(), invalid] };
        assert!(run_workflow(&w, |_| panic!("must not dispatch")).is_err());
    }
    #[test]
    fn workflow_stops_on_unverified_action_without_retry() {
        let w = Workflow { goals: vec![goal(), goal(), goal()] };
        let mut calls = 0;
        let err = run_workflow(&w, |a| {
            calls += 1;
            match a {
                Action::DesktopUiaSearch { .. } => Ok(obs(vec![candidate()], true)),
                Action::DesktopUiaSetValue { .. } => Ok(json!({"verified":false})),
                _ => panic!("unexpected action"),
            }
        }).unwrap_err();
        assert_eq!(calls, 2);
        assert!(err.to_string().contains("stopped at goal 1"));
    }
    #[test]
    fn workflow_stops_on_later_ambiguity() {
        let w = Workflow { goals: vec![goal(), goal(), goal()] };
        let mut calls = 0;
        let err = run_workflow(&w, |a| {
            calls += 1;
            match a {
                Action::DesktopUiaSearch { .. } if calls == 1 => Ok(obs(vec![candidate()], true)),
                Action::DesktopUiaSetValue { .. } if calls == 2 => Ok(json!({"verified":true})),
                Action::DesktopUiaSearch { .. } if calls == 3 => Ok(obs(vec![candidate(), candidate()], true)),
                _ => panic!("must stop"),
            }
        }).unwrap_err();
        assert_eq!(calls, 3);
        assert!(err.to_string().contains("1 earlier goals verified"));
    }
    #[test]
    fn workflow_budget_is_bounded() {
        for n in [0, 1, 9] {
            let w = Workflow { goals: vec![goal(); n] };
            assert!(w.validate().is_err());
        }
        let w = Workflow { goals: vec![goal(); 8] };
        assert!(w.validate().is_ok());
        assert_eq!(w.max_actions(), 24);
    }

    #[test]
    fn exact_goal_parent_context_cannot_be_fuzzy_or_omitted() {
        let mut g=goal();
        g.query.parent_name=Some("Pane A".into());
        for parent in [None,Some("Pane-A"),Some("Pane B")] {
            let mut c=candidate();
            if let Some(p)=parent {c["observed_parent_name"]=json!(p);}
            let mut calls=0;
            assert!(run(&g, |_|{calls+=1;Ok(obs(vec![c.clone()],true))}).is_err());
            assert_eq!(calls,1);
        }
    }
    #[test]
    fn scroll_goals_compile_fresh_axis_preconditions() {
        for horizontal in [false,true] {
            let mut g=goal();
            let value=UiaNumber::try_from(75.0).unwrap();
            g.query.capability=if horizontal{Capability::HorizontalScroll}else{Capability::VerticalScroll};
            g.desired=if horizontal{Desired::HorizontalScroll{value}}else{Desired::VerticalScroll{value}};
            let mut c=candidate();
            c["observed_patterns"]=json!({"horizontal_scroll":10.0,"vertical_scroll":20.0});
            let mut calls=0;
            let result=run(&g,|a|{
                calls+=1;
                match a{
                    Action::DesktopUiaSearch{..}=>Ok(obs(vec![c.clone()],true)),
                    Action::DesktopUiaTransition{change,..}=>{
                        assert_eq!(change.native(),if horizontal{(2,10.0,75.0)}else{(3,20.0,75.0)});
                        Ok(json!({"verified":true}))
                    }
                    _=>panic!("unexpected action"),
                }
            }).unwrap();
            assert_eq!(calls,2);
            assert_eq!(result["verified"],true);
        }
        let mut g=goal();
        g.query.capability=Capability::VerticalScroll;
        g.desired=Desired::VerticalScroll{value:UiaNumber::try_from(101.0).unwrap()};
        assert!(run(&g, |_|panic!("invalid scroll must not dispatch")).is_err());
    }

    #[test]
    fn reveal_grid_requires_write_approval() {
        let target:crate::semantic::UiaTarget=serde_json::from_value(candidate()["target"].clone()).unwrap();
        let read=Action::DesktopUiaGridCell{target:target.clone(),row:1,column:0};
        let reveal=Action::DesktopUiaRevealGridCell{target,row:1,column:0};
        assert!(!read.writes());
        assert!(reveal.writes() && reveal.desktop() && !reveal.reusable());
    }
    #[test]
    fn grid_cell_goal_checks_native_provider_and_coordinate() {
        let mut g=goal();
        g.query.capability=Capability::ReadGrid;
        g.desired=Desired::ReadGridCell{row:2,column:1};
        let mut c=candidate();
        c["observed_patterns"]=json!({"grid_available":true});
        let mut calls=0;
        let good=json!({"verified":true,"authorization":"observation_only","executable_target":false,
            "cell_identity":"logical_grid_coordinate","row":2,"column":1,"cell":{"value":"12","value_omitted":false}});
        let result=run(&g,|a|{
            calls+=1;
            match a{
                Action::DesktopUiaSearch{..}=>Ok(obs(vec![c.clone()],true)),
                Action::DesktopUiaGridCell{row,column,..}=>{
                    assert_eq!((*row,*column),(2,1));Ok(good.clone())
                }
                _=>panic!("unexpected grid action")
            }
        }).unwrap();
        assert_eq!(calls,2);assert_eq!(result["result"]["cell"]["value"],"12");
        for (key,value) in [("row",json!(3)),("executable_target",json!(true)),("authorization",json!("mutation"))] {
            let mut bad=good.clone();bad[key]=value;
            assert!(run(&g,|a|match a{
                Action::DesktopUiaSearch{..}=>Ok(obs(vec![c.clone()],true)),
                Action::DesktopUiaGridCell{..}=>Ok(bad.clone()),
                _=>panic!()
            }).is_err());
        }
        c["observed_patterns"]=json!({"native_report_available":true,"grid_available":false});
        let mut denied_calls=0;
        assert!(run(&g,|_|{denied_calls+=1;Ok(obs(vec![c.clone()],true))}).is_err());
        assert_eq!(denied_calls,1);
        g.desired=Desired::ReadGridCell{row:u32::MAX,column:0};
        assert!(run(&g,|_|panic!("overflow must fail before discovery")).is_err());
    }

    #[test]
    fn pinned_grid_series_preserves_one_identity_and_stops_on_failure(){
        let mut g=goal();g.query.capability=Capability::ReadGrid;
        let mut c=candidate();c["observed_patterns"]=json!({"grid_available":true});
        let series=GridReadSeries{scope:g.scope.clone(),query:g.query.clone(),cells:vec![GridCoordinate{row:0,column:0},GridCoordinate{row:2,column:1},GridCoordinate{row:4,column:2}]};
        let pinned:UiaTarget=serde_json::from_value(c["target"].clone()).unwrap();
        for fail_at in [None,Some(2u32)]{
            let mut calls=0;
            let out=read_grid_series(&series,|a|{
                calls+=1;
                match a{
                    Action::DesktopUiaSearch{..}=>{assert_eq!(calls,1);Ok(obs(vec![c.clone()],true))},
                    Action::DesktopUiaGridCell{target,row,column}=>{
                        assert_eq!(target,&pinned);
                        if fail_at==Some(*row){anyhow::bail!("stale grid")}
                        Ok(json!({"verified":true,"authorization":"observation_only","executable_target":false,
                            "cell_identity":"logical_grid_coordinate","row":row,"column":column,"cell":{"value":"live","value_omitted":false}}))
                    }
                    _=>panic!("unexpected action"),
                }
            });
            if fail_at.is_some(){assert!(out.is_err());assert_eq!(calls,3)}
            else{let v=out.unwrap();assert_eq!(calls,4);assert_eq!(v["verified_cells"],3);assert_eq!(v["discovery_count"],1);}
        }
        let mut invalid=series.clone();invalid.query.capability=Capability::SetValue;
        assert!(read_grid_series(&invalid,|_|panic!("mutation not allowed")).is_err());
        let mut invalid=series.clone();invalid.cells[2].row=u32::MAX;
        assert!(read_grid_series(&invalid,|_|panic!("validate all coordinates first")).is_err());
        assert!(read_grid_series(&series,|a|{assert!(matches!(a,Action::DesktopUiaSearch{..}));Ok(obs(vec![c.clone(),c.clone()],true))}).is_err());
    }
}
