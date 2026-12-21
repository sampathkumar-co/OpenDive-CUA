//! Typed, independently checked objectives for one approved browser document.
use super::*;
use crate::browser::Action as BrowserAction;
use std::{cell::Cell,time::Duration};

#[derive(Clone,Debug,Deserialize,Serialize)]
#[serde(tag="kind",rename_all="snake_case",deny_unknown_fields)]
pub(crate) enum BrowserObjective{
    Form{goals:Vec<FieldGoal>,follow_up:bool},
    Satisfied{},
    Abstain{},
}

#[derive(Clone,Debug,Deserialize,Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ObjectiveQuery{
    observation:BrowserQuery,
    verified_requirements:Vec<FieldGoal>,
}

impl ObjectiveQuery{
    pub(crate) fn validate(&self)->Result<()>{
        self.observation.validate()?;
        ensure!(self.verified_requirements.len()<=4,"verified requirement budget");
        Ok(())
    }
}

#[derive(Clone,Debug,Deserialize,Serialize)]
#[serde(tag="kind",rename_all="snake_case",deny_unknown_fields)]
pub(crate) enum FieldGoal{
    Fill{label:String,value:String},
    FillFromFile{label:String,path:String},
    Select{label:String,value:String},
    Checkbox{label:String,checked:bool},
    Read{label:String},
}

impl FieldGoal{
    fn label(&self)->&str{
        match self{
            Self::Fill{label,..}|Self::FillFromFile{label,..}|Self::Select{label,..}
                |Self::Checkbox{label,..}|Self::Read{label}=>label,
        }
    }

    fn resolve<'a>(&self,controls:&'a [BrowserControl])->Result<&'a BrowserControl>{
        let mut matches=controls.iter().filter(|control|control.label==self.label());
        let control=matches.next().context("approved objective label is absent in the current document")?;
        ensure!(matches.next().is_none(),"approved objective label is ambiguous in the current document");
        let compatible=match(self,&control.kind){
            (Self::Fill{..}|Self::FillFromFile{..},ControlKind::Edit)=>true,
            (Self::Select{value,..},ControlKind::Select)=>control.options.iter().filter(|option|*option==value).count()==1,
            (Self::Checkbox{..},ControlKind::Checkbox)|(Self::Read{..},ControlKind::Text)=>true,
            _=>false,
        };
        ensure!(compatible,"approved field capability or option changed");
        Ok(control)
    }
}

impl BrowserObjective{
    pub(crate) fn validate(&self)->Result<()>{
        let Self::Form{goals,..}=self else{return Ok(())};
        ensure!((1..=4).contains(&goals.len()),"browser objective field budget");
        let mut seen=BTreeSet::new();
        for goal in goals{
            let label=goal.label();
            ensure!(label.trim()==label&&!label.is_empty()&&label.len()<=160&&!label.chars().any(char::is_control)
                &&seen.insert(label),"invalid or repeated objective label");
            match goal{
                FieldGoal::Fill{value,..}|FieldGoal::Select{value,..}=>{
                    ensure!(!value.is_empty()&&value.len()<=1024&&!value.chars().any(char::is_control),
                        "invalid objective value");
                }
                FieldGoal::FillFromFile{path,..}=>{
                    crate::workspace::validate_path(path)?;
                    ensure!(path!="."&&!path.contains(['/', '\\']),"objective source must be a workspace root file");
                }
                _=>{}
            }
        }
        Ok(())
    }
}

pub(super) fn limiter()->Result<u8>{
    match std::env::var("OPENDIVE_OBJECTIVE_CALL_LIMIT"){
        Ok(value)=>{
            let limit:u8=value.parse().context("invalid objective planning budget")?;
            ensure!(limit<=3,"objective planning budget exceeds three calls");
            Ok(limit)
        }
        Err(std::env::VarError::NotPresent)=>Ok(2),
        Err(error)=>Err(error.into()),
    }
}

pub(super) struct ObjectiveSession<'a>{
    cancel:&'a Cancel,
    started:Instant,
    approval:Cell<u128>,
    _deadline:std::sync::mpsc::Sender<()>,
}

impl<'a> ObjectiveSession<'a>{
    pub(super) fn start(cancel:&'a Cancel)->Result<Self>{
        let started=Instant::now();
        let (live,ended)=std::sync::mpsc::channel();
        let stop=cancel.clone();
        std::thread::Builder::new().name("objective-deadline".into()).spawn(move||{
            if ended.recv_timeout(Duration::from_secs(150))==Err(std::sync::mpsc::RecvTimeoutError::Timeout){
                stop.stop();
            }
        })?;
        Ok(Self{cancel,started,approval:Cell::new(0),_deadline:live})
    }
    fn check(&self)->Result<()>{
        self.cancel.check()?;
        ensure!(self.started.elapsed()<Duration::from_secs(150),"objective time limit exceeded");
        Ok(())
    }
    pub(super) fn approve(&self,prompt:&str)->Result<()>{
        self.check()?;
        let start=Instant::now();
        let allowed=consent(prompt,self.cancel)?;
        self.approval.set(self.approval.get()+start.elapsed().as_micros());
        ensure!(allowed,"objective approval declined");
        self.check()
    }
    pub(super) fn approval_us(&self)->u128{self.approval.get()}
}

#[cfg(any(windows,target_os="linux"))]
pub(super) fn run(workspace:&Path,request:RoutedRequest,cancel:&Cancel)->Result<()>{
    let budget=limiter()?;
    if budget==0{
        println!("{}",json!({"event":"browser_objective_stopped","reason":"planning_budget_zero",
            "verified_actions":0,"task_completed":false,"model_calls":0}));
        anyhow::bail!("objective planning requires one model call and the configured budget is zero");
    }
    let browser=request.browser.context("objective planning requires one selected local browser page")?;
    let start=Instant::now();
    let task=ObjectiveSession::start(cancel)?;
    let mut model_calls=0u8;
    let mut verified_actions=0usize;
    let mut first_useful=None;
    let mut reads=Vec::new();
    let within_budget=||task.check();
    let approve=|prompt:&str|task.approve(prompt);
    let attempt=crate::browser::workflow_session(&browser.python,&browser.origin,cancel,&mut |dispatch|{
        let navigate=BrowserAction::Navigate{url:browser.url.clone(),expected_title:browser.expected_title.clone()};
        approve(&format!("Open this exact isolated page for the objective? {}",crate::approval::display_json(&navigate)?))?;
        dispatch(&navigate)?;
        approve(&format!("Inspect live controls locally for this browser objective? {}",
            crate::approval::display_json(&json!({"origin":browser.origin,"maximum_observations":16}))?))?;
        let query_from=|value:&Value|->Result<BrowserQuery>{
            let query=BrowserQuery{intent:request.intent.clone(),origin:browser.origin.clone(),
                controls:serde_json::from_value(value["controls"].clone())?};
            query.validate()?;
            Ok(query)
        };
        let mut query=query_from(&dispatch(&BrowserAction::InspectControls{})?)?;
        let mut verified=Vec::new();
        let mut witness_values=Vec::new();
        loop{
            ensure!(model_calls<budget,"browser objective planning budget exhausted before the remaining goal could be verified");
            let planning=ObjectiveQuery{observation:query.clone(),verified_requirements:verified.clone()};
            approve(&format!("Send the instruction, verified requirements and current control metadata to {}? {}",
                crate::planner::planning_destination()?,crate::approval::display_json(&planning)?))?;
            model_calls+=1;
            println!("{}",json!({"event":"model_call_attempt","phase":"browser_objective","call":model_calls}));
            let proposal=worker::browser_objective_cloud(&planning,cancel)?;
            within_budget()?;
            let (goals,follow_up)=match proposal{
                BrowserObjective::Form{goals,follow_up}=>(goals,follow_up),
                BrowserObjective::Satisfied{} if !verified.is_empty()=>{
                    approve("The planner found no remaining supported requirements. Check the already-approved outcomes and finish?")?;
                    break;
                }
                _=>anyhow::bail!("planner abstained; objective unsupported or ambiguous"),
            };
            ensure!(verified.len()+goals.len()<=4,"total browser objective field budget");
            goals[0].resolve(&query.controls)?;
            for goal in &goals{
                ensure!(!verified.iter().any(|prior|prior.label()==goal.label()),"planner repeated a verified target");
                if query.controls.iter().any(|control|control.label==goal.label()){
                    goal.resolve(&query.controls)?;
                }
            }
            approve(&format!("Approve these exact outcome requirements for the original instruction? Each mutation and source file still needs approval. {}",
                crate::approval::display_json(&json!({"instruction":request.intent,"requirements":goals,"follow_up":follow_up}))?))?;
            for goal in &goals{
                within_budget()?;
                let current=query_from(&dispatch(&BrowserAction::InspectControls{})?)?;
                let control=goal.resolve(&current.controls)?;
                let id=control.selector.clone();
                let mut source=None;
                let (value,action)=match goal{
                    FieldGoal::Fill{value,..}=>(Some(value.clone()),Some(BrowserAction::Fill{id:id.clone(),value:value.clone()})),
                    FieldGoal::FillFromFile{path,..}=>{
                        let scope=Workspace::open(workspace)?;
                        let policy=Policy{mode:Mode::TrustedWorkspace,desktop:false,cloud:false,cache:false};
                        let read=Action::Read{path:path.clone()};
                        approve(&format!("Read this exact workspace file for the approved browser field? {}",
                            crate::approval::display_json(&json!({"workspace":scope.root(),"action":read,"field":goal.label()}))?))?;
                        let observed=worker::action(&scope,policy,&read,cancel)?;
                        let value=observed["text"].as_str().context("missing approved source text")?.to_owned();
                        transfer_value(&value)?;
                        source=Some((scope,policy,read));
                        (Some(value.clone()),Some(BrowserAction::Fill{id:id.clone(),value}))
                    }
                    FieldGoal::Select{value,..}=>(Some(value.clone()),Some(BrowserAction::Select{id:id.clone(),value:value.clone()})),
                    FieldGoal::Checkbox{checked,..}=>(None,Some(if *checked{BrowserAction::Check{id:id.clone()}}
                        else{BrowserAction::Uncheck{id:id.clone()}})),
                    FieldGoal::Read{..}=>(Some(control.text.clone()),None),
                };
                let matched=match goal{
                    FieldGoal::Checkbox{checked,..}=>control.checked==Some(*checked),
                    FieldGoal::Read{..}=>false,
                    _=>dispatch(&BrowserAction::ProbeValue{id:id.clone(),expected:value.clone().context("missing value witness")?})?["matched"]==true,
                };
                if !matched{
                    if let Some(action)=action{
                        approve(&format!("Approve exact browser action in this document? {}",crate::approval::display_json(&action)?))?;
                        let fresh=query_from(&dispatch(&BrowserAction::InspectControls{})?)?;
                        let fresh_control=goal.resolve(&fresh.controls)?;
                        ensure!(fresh_control.selector==id,"approved browser target changed before dispatch");
                        if let Some((scope,policy,read))=&source{
                            let latest=worker::action(scope,*policy,read,cancel)?;
                            ensure!(latest["text"].as_str()==value.as_deref(),"approved source changed before dispatch");
                        }
                        within_budget()?;
                        let now_matched=match goal{
                            FieldGoal::Checkbox{checked,..}=>fresh_control.checked==Some(*checked),
                            _=>dispatch(&BrowserAction::ProbeValue{id:id.clone(),expected:value.clone()
                                .context("missing pre-dispatch value witness")?})?["matched"]==true,
                        };
                        if !now_matched{
                            dispatch(&action)?;
                            verified_actions+=1;
                        }
                    }else{
                        dispatch(&BrowserAction::Read{id:id.clone(),expected:value.clone().context("missing read witness")?})?;
                        reads.push(json!({"label":goal.label(),"text":value}));
                    }
                    first_useful.get_or_insert_with(||start.elapsed().as_micros());
                }
                witness_values.push(value);
                verified.push(goal.clone());
                println!("{}",json!({"event":"browser_objective_step_checked","requirements_checked":witness_values.len(),
                    "verified_actions":verified_actions}));
            }
            let fresh=query_from(&dispatch(&BrowserAction::InspectControls{})?)?;
            let revealed=fresh.controls.iter().any(|control|{
                !matches!(control.kind,ControlKind::Text)
                    &&!control.label.is_empty()
                    &&!query.controls.iter().any(|prior|prior.label==control.label)
                    &&!verified.iter().any(|goal|goal.label()==control.label)
            });
            query=fresh;
            if !revealed&&!follow_up{break;}
            println!("{}",json!({"event":"browser_objective_replan","newly_visible_controls":revealed,
                "verified_requirements":verified.len()}));
        }
        let final_state=query_from(&dispatch(&BrowserAction::InspectControls{})?)?;
        for (goal,value) in verified.iter().zip(witness_values){
            within_budget()?;
            let field=goal.resolve(&final_state.controls)?;
            match goal{
                FieldGoal::Checkbox{checked,..}=>ensure!(field.checked==Some(*checked),"final checkbox outcome changed"),
                FieldGoal::Read{..}=>ensure!(Some(field.text.as_str())==value.as_deref(),"final text outcome changed"),
                _=>{
                    let result=dispatch(&BrowserAction::ProbeValue{id:field.selector.clone(),expected:value.context("missing outcome witness")?})?;
                    ensure!(result["matched"]==true,"final field outcome changed");
                }
            }
        }
        Ok(())
    });
    if let Err(error)=attempt{
        println!("{}",json!({"event":"browser_objective_stopped","verified_actions":verified_actions,
            "task_completed":false,"model_calls":model_calls,"approval_us":task.approval_us(),
            "elapsed_us":start.elapsed().as_micros()}));
        return Err(error.context("browser objective stopped; previously approved effects may persist"));
    }
    within_budget()?;
    println!("{}",json!({"event":"browser_objective_verified","verified":true,"scope":"approved document outcome",
        "verified_actions":verified_actions,"reads":reads,"model_calls":model_calls,"approval_us":task.approval_us(),
        "first_useful_verified_us":first_useful,"elapsed_us":start.elapsed().as_micros()}));
    Ok(())
}

#[cfg(test)]
mod tests{
    use super::*;

    #[test]
    fn objective_requires_bounded_distinct_labels_and_literal_root_sources(){
        let valid:BrowserObjective=serde_json::from_value(json!({"kind":"form","follow_up":false,"goals":[
            {"kind":"fill_from_file","label":"Description","path":"note.txt"},
            {"kind":"checkbox","label":"Ready","checked":true}
        ]})).unwrap();
        assert!(valid.validate().is_ok());
        for goals in [
            json!([{"kind":"fill_from_file","label":"Description","path":"nested/note.txt"}]),
            json!([{"kind":"fill","label":"Description","value":"ok"},{"kind":"read","label":"Description"}]),
            json!([]),
        ]{
            let objective:BrowserObjective=serde_json::from_value(json!({"kind":"form","follow_up":false,"goals":goals})).unwrap();
            assert!(objective.validate().is_err());
        }
        assert!(serde_json::from_value::<BrowserObjective>(json!({"kind":"form","follow_up":false,"goals":[
            {"kind":"read","label":"Description","selector":"invented"}
        ]})).is_err());
    }

    #[test]
    fn goal_uses_new_selector_only_for_a_unique_compatible_label(){
        let goal=FieldGoal::Select{label:"Priority".into(),value:"High".into()};
        let control=BrowserControl{selector:"dom_id:new".into(),kind:ControlKind::Select,label:"Priority".into(),
            text:String::new(),options:vec!["High".into()],checked:None};
        assert_eq!(goal.resolve(std::slice::from_ref(&control)).unwrap().selector,"dom_id:new");
        assert!(goal.resolve(&[control.clone(),control.clone()]).is_err());
        let mut changed=control;
        changed.options.clear();
        assert!(goal.resolve(&[changed]).is_err());
    }
}
