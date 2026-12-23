//! Native adapter for the Workbench objective broker.
use super::*;
#[cfg(windows)]
use super::{planning::limiter,read_review::{Observation,ReadReview}};
#[cfg(windows)]
use std::collections::BTreeMap;
#[cfg(windows)]
use crate::semantic::{HostedScope,NativeDocumentTarget,Snapshot,UiaTarget,Window};
#[cfg(windows)]
use crate::browser::Action as BrowserAction;

#[derive(Clone,Debug,Deserialize,Serialize)]
#[serde(tag="kind",rename_all="snake_case",deny_unknown_fields)]
pub(crate) enum NativeSource{
    Literal{value:String},
    Workspace{path:String},
    BrowserText{label:String},
    DesktopText{label:String},
    PublicResearch{},
}

#[derive(Clone,Debug,Deserialize,Serialize)]
#[serde(tag="kind",rename_all="snake_case",deny_unknown_fields)]
pub(crate) enum NativeGoal{
    Fill{label:String,source:NativeSource},
    Checkbox{label:String,checked:bool},
    Select{label:String},
    Read{label:String,#[serde(default,skip_serializing_if="Option::is_none")] output:Option<String>},
    EditDocument{label:String,edit:DocumentEdit,#[serde(default,skip_serializing_if="Option::is_none")] output:Option<String>},
}
#[derive(Clone,Debug,Deserialize,Serialize)]
#[serde(tag="kind",rename_all="snake_case",deny_unknown_fields)]
pub(crate) enum DocumentEdit{
    Replace{old:String,new:String},
    Append{text:String},
}

impl DocumentEdit{
    fn validate(&self)->Result<()>{
        let valid=|text:&str|text.encode_utf16().count()<=1024&&
            !text.chars().any(|c|c.is_control()&&!matches!(c,'\r'|'\n'|'\t'));
        match self{
            Self::Replace{old,new}=>ensure!(!old.is_empty()&&old!=new&&valid(old)&&valid(new),"invalid document replacement"),
            Self::Append{text}=>ensure!(!text.is_empty()&&valid(text),"invalid document append"),
        }
        Ok(())
    }

    #[cfg(any(windows,test))]
    fn apply(&self,before:&str)->Result<String>{
        self.validate()?;
        let after=match self{
            Self::Replace{old,new}=>{
                let mut matches=before.match_indices(old);
                let (index,_)=matches.next().context("requested document fragment is absent")?;
                ensure!(matches.next().is_none()&&!before[index+old.chars().next().unwrap().len_utf8()..].contains(old),
                    "requested document fragment is ambiguous");
                let mut after=before.to_owned();
                after.replace_range(index..index+old.len(),new);
                after
            }
            Self::Append{text}=>[before,text.as_str()].concat(),
        };
        ensure!(after.encode_utf16().count()<=2048,"edited document exceeds provider limit");
        Ok(after)
    }
}

impl NativeGoal{
    fn label(&self)->&str{
        match self{Self::Fill{label,..}|Self::Checkbox{label,..}|Self::Select{label}|Self::Read{label,..}|Self::EditDocument{label,..}=>label}
    }
    fn output(&self)->Option<&str>{
        match self{
            Self::Read{output,..}|Self::EditDocument{output,..}=>output.as_deref(),
            _=>None,
        }
    }
    /// The text the instruction must contain for this change, if it has one.
    #[cfg(windows)]
    fn literal(&self)->Option<&str>{
        match self{
            Self::Fill{source:NativeSource::Literal{value},..}=>Some(value),
            Self::Fill{source:NativeSource::Workspace{path},..}=>Some(path),
            Self::Fill{source:NativeSource::BrowserText{label}|NativeSource::DesktopText{label},..}=>Some(label),
            _=>None,
        }
    }
    fn capability(&self)->Capability{
        match self{Self::Fill{..}|Self::EditDocument{..}=>Capability::Edit,Self::Checkbox{..}=>Capability::Toggle,
            Self::Select{..}=>Capability::Select,Self::Read{..}=>Capability::Read}
    }
}

#[derive(Clone,Debug,Deserialize,Serialize)]
#[serde(tag="kind",rename_all="snake_case",deny_unknown_fields)]
pub(crate) enum NativeObjective{
    Controls{goals:Vec<NativeGoal>,follow_up:bool},
    Visual{query:String,witness:String,remote:bool,#[serde(default)] row_label:Option<String>},
    Satisfied{},
    Abstain{},
}
impl NativeObjective{
    #[cfg(any(windows,test))]
    pub(crate) fn coalesce_document_output(&mut self){
        let Self::Controls{goals,..}=self else{return};
        let [NativeGoal::EditDocument{label,edit,output:edited},NativeGoal::Read{label:read,output:copied}]
            =goals.as_slice() else{return};
        if label!="Document text"||read!=label||
            edited.as_ref().zip(copied.as_ref()).is_some_and(|(a,b)|a!=b){
            return;
        }
        let Some(path)=edited.as_ref().or(copied.as_ref()) else{return};
        *goals=vec![NativeGoal::EditDocument{label:label.clone(),edit:edit.clone(),output:Some(path.clone())}];
    }

    pub(crate) fn validate(&self)->Result<()>{
        match self{
            Self::Controls{goals,..}=>{
                ensure!((1..=4).contains(&goals.len()),"native objective control budget");
                let mut labels=BTreeSet::new();
                for goal in goals{
                    ensure!(valid_label(goal.label())&&labels.insert(goal.label()),"invalid or repeated native label");
                    if let NativeGoal::EditDocument{label,edit,..}=goal{
                        ensure!(label=="Document text","document edit requires the document capability");
                        edit.validate()?;
                    }
                    if let Some(path)=goal.output(){goal_agent::validate_output_name(path)?;}
                    if let NativeGoal::Fill{source,..}=goal{
                        match source{
                            NativeSource::Literal{value}=>ensure!(value.len()<=1024&&!value.chars().any(char::is_control),
                                "invalid native objective text"),
                            NativeSource::BrowserText{label}|NativeSource::DesktopText{label}=>ensure!(valid_label(label),"invalid source label"),
                            NativeSource::PublicResearch{}=>{},
                            NativeSource::Workspace{path}=>{
                                crate::workspace::validate_path(path)?;
                                ensure!(path!="."&&!path.contains(['/', '\\']),"objective source must be a workspace root file");
                            }
                        }
                    }
                }
            }
            Self::Visual{query,witness,remote,row_label}=>{
                crate::visual_model::validate_query(query)?;
                validate_locate_query(witness)?;
                ensure!(query!=witness,"visual objective requires a distinct outcome witness");
                if let Some(label)=row_label{
                    ensure!(!remote&&label!=query&&label!=witness,"spatial labels require local visual grounding");
                    validate_locate_query(label)?;
                }
            }
            _=>{}
        }
        Ok(())
    }
}

fn valid_label(value:&str)->bool{
    !value.is_empty()&&value.trim()==value&&value.len()<=160&&!value.chars().any(char::is_control)
}

#[derive(Clone,Copy,Debug,Deserialize,Serialize,Eq,PartialEq)]
#[serde(rename_all="snake_case")]
enum Capability{Edit,Toggle,Select,Read}

#[derive(Clone,Debug,Deserialize,Serialize)]
#[serde(deny_unknown_fields)]
struct Offer{
    label:String,
    capability:Capability,
    #[serde(default,skip_serializing_if="Option::is_none")]
    semantics:Option<ControlSemantics>,
}

#[derive(Clone,Debug,Deserialize,Serialize)]
#[serde(deny_unknown_fields)]
struct ControlSemantics{
    automation_id:String,
    role:i32,
    #[serde(default,skip_serializing_if="Option::is_none")]
    hierarchy:Option<Vec<u32>>,
    #[serde(default,skip_serializing_if="Option::is_none")]
    active:Option<bool>,
}

#[derive(Clone,Debug,Deserialize,Serialize)]
#[serde(deny_unknown_fields)]
struct DesktopReadOffer{application:String,labels:Vec<String>}

#[derive(Clone,Debug,Deserialize,Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct NativeObjectiveQuery{
    intent:String,
    application:String,
    #[serde(default,skip_serializing_if="std::ops::Not::not")]
    application_ready:bool,
    #[serde(default,skip_serializing_if="std::ops::Not::not")]
    read_only:bool,
    controls:Vec<Offer>,
    browser_text_labels:Vec<String>,
    #[serde(default,skip_serializing_if="Option::is_none")]
    desktop_source:Option<DesktopReadOffer>,
    #[serde(default,skip_serializing_if="std::ops::Not::not")]
    public_research_ready:bool,
    verified_requirements:Vec<NativeGoal>,
}
impl NativeObjectiveQuery{
    pub(crate) fn read_only(&self)->bool{self.read_only}
    pub(crate) fn has_verified_requirements(&self)->bool{!self.verified_requirements.is_empty()}
    pub(crate) fn application_ready(&self)->bool{self.application_ready}
    pub(crate) fn allows_output(&self)->bool{goal_agent::names_text_output(&self.intent)}
    pub(crate) fn has_public_research(&self)->bool{self.public_research_ready}
    pub(crate) fn has_desktop_source(&self)->bool{self.desktop_source.is_some()}
    pub(crate) fn has_document(&self)->bool{self.controls.iter().any(|offer|offer.label=="Document text")}
    pub(crate) fn needs_visual(&self)->bool{self.controls.is_empty()}
    pub(crate) fn names_mutable_control(&self)->bool{
        let intent=self.intent.to_lowercase();
        self.controls.iter().any(|control|control.capability!=Capability::Read&&
            goal_agent::names_output(&intent,&control.label.to_lowercase()))
    }

    pub(crate) fn validate(&self)->Result<()>{
        ensure!(!self.intent.trim().is_empty()&&self.intent.len()<=4096&&!self.intent.chars().any(char::is_control),
            "invalid native objective intent");
        ensure!(!self.application.is_empty()&&self.application.len()<=512&&!self.application.chars().any(char::is_control),
            "invalid native application label");
        ensure!(self.controls.len()<=64&&self.controls.iter().all(|c|valid_label(&c.label)&&c.semantics.as_ref().is_none_or(|meta|
                meta.automation_id.len()<=160&&!meta.automation_id.chars().any(char::is_control)
                &&meta.hierarchy.as_ref().is_none_or(|path|path.len()<=24)))
            &&self.browser_text_labels.len()<=64&&self.browser_text_labels.iter().all(|label|valid_label(label))
            &&self.verified_requirements.len()<=4&&serde_json::to_vec(self)?.len()<=32768,"native objective metadata budget");
        if let Some(source)=&self.desktop_source{
            ensure!(!source.application.trim().is_empty()&&source.application.len()<=512&&
                !source.application.chars().any(char::is_control)&&source.labels.len()<=64&&
                source.labels.iter().all(|label|valid_label(label)),"invalid desktop source metadata");
        }
        Ok(())
    }
}

#[cfg(feature="model")]
pub(crate) fn research_destination(label:Option<String>)->NativeObjective{
    match label{
        Some(label)=>NativeObjective::Controls{follow_up:false,goals:vec![
            NativeGoal::Fill{label,source:NativeSource::PublicResearch{}}]},
        None=>NativeObjective::Abstain{},
    }
}

#[cfg(windows)]
#[derive(Clone,PartialEq,Eq)]
enum Target{Uia(UiaTarget),Document(NativeDocumentTarget),DocumentValue(UiaTarget)}

#[derive(Debug)]
pub(crate) struct NativeContractRejected(pub(crate) anyhow::Error);
impl std::fmt::Display for NativeContractRejected{
    fn fmt(&self,f:&mut std::fmt::Formatter<'_>)->std::fmt::Result{write!(f,"native action contract rejected: {}",self.0)}
}
impl std::error::Error for NativeContractRejected{}

#[cfg(windows)]
struct Control{offer:Offer,target:Target,value:Option<String>}

#[cfg(windows)]
fn inventory(exec:&mut impl FnMut(&Action)->Result<Value>,window:&Window,epoch:u64,hosted:Option<&HostedScope>,documents:bool)->Result<Vec<Control>>{
    let (root,created,action)=match hosted{
        Some(scope)=>(&scope.child,scope.child_created,Action::DesktopHostedObserve{scope:scope.clone()}),
        None=>(window,epoch,Action::DesktopUiaObserve{window:window.clone()}),
    };
    let observed=exec(&action).context("failed to observe the approved native control provider")?;
    let mut controls=Vec::new();
    {
        ensure!(observed["verified"]==true&&observed["process_created"].as_u64()==Some(created),
            "native window process changed");
        let rows=observed["controls"].as_array().context("missing native controls")?;
        for row in rows{
            let target:UiaTarget=serde_json::from_value(row["target"].clone())?;
            target.validate()?;
            ensure!(target.root==*root&&target.process_created==created&&target.hosted.as_ref()==hosted,
                "foreign native control");
            let (capability,value)=if row["set_value"]==true&&target.role==50004{
                (Capability::Edit,row["value"].as_str())
            }else if row["toggle"]==true&&target.role==50002{
                (Capability::Toggle,row["value"].as_str())
            }else if row["select"]==true{
                (Capability::Select,row["value"].as_str())
            }else if target.role==50020&&(row["content_kind"]=="label"||
                row["content_kind"]=="value"&&valid_label(&target.automation_id)){
                (Capability::Read,row["content"].as_str())
            }else{continue};
            // A hosted text provider can expose the current value in Name.
            // Offer the stable semantic identifier and retain the value locally.
            let label=if capability==Capability::Read&&(hosted.is_some()||row["content_kind"]=="value"){
                &target.automation_id
            }else{
                &target.name
            };
            if !valid_label(label)||value.is_none(){continue;}
            let semantics=(target.automation_id.len()<=160&&!target.automation_id.chars().any(char::is_control))
                .then(||ControlSemantics{automation_id:target.automation_id.clone(),role:target.role,
                    hierarchy:target.tree_path.clone(),active:match capability{
                        Capability::Toggle|Capability::Select=>match value{Some("0")=>Some(false),Some("1")=>Some(true),_=>None},
                        _=>None,
                    }});
            let offer=Offer{label:label.clone(),capability,semantics};
            controls.push(Control{offer,target:Target::Uia(target),value:value.map(str::to_owned)});
        }
    }
    if hosted.is_none()&&!controls.iter().any(|control|control.offer.capability==Capability::Edit){
        if let Ok(observed)=exec(&Action::DesktopNativeDocumentControls{window:window.clone()}){
            ensure!(observed["verified"]==true,"unverified native document observation");
            let documents:Vec<NativeDocumentTarget>=serde_json::from_value(observed["controls"].clone())?;
            if let [target]=documents.as_slice(){
                target.validate()?;
                ensure!(target.root==*window&&target.process_created==epoch,"foreign native document target");
                controls.push(Control{offer:Offer{label:"Document text".into(),capability:Capability::Read,semantics:None},
                    target:Target::Document(target.clone()),value:None});
                if !target.read_only{
                    controls.push(Control{offer:Offer{label:"Document text".into(),capability:Capability::Edit,semantics:None},
                        target:Target::Document(target.clone()),value:None});
                }
            }
        }
    }
    if hosted.is_none()&&documents&&!controls.iter().any(|c|c.offer.label=="Document text"){
        append_document_value(exec,window,epoch,&mut controls)?;
    }
    ensure!(controls.len()<=64,"native control inventory budget");
    Ok(controls)
}

#[cfg(windows)]
fn append_document_value(
    execute:&mut impl FnMut(&Action)->Result<Value>,window:&Window,epoch:u64,controls:&mut Vec<Control>,
)->Result<()>{
    // Role-scoped observation keeps the provider's document out of
    // generic inventories and requires a real UIA runtime ID and HWND.
    const DOCUMENT_ROLE:i32=50030;
    let observed=execute(&Action::DesktopUiaObserveRole{window:window.clone(),role:DOCUMENT_ROLE})?;
    ensure!(observed["verified"]==true&&observed["process_created"].as_u64()==Some(epoch),
        "unverified document role observation");
    let controls_for_role=observed["controls"].as_array().context("missing document controls")?;
    let [row]=controls_for_role.as_slice() else{return Ok(())};
    let target:UiaTarget=serde_json::from_value(row["target"].clone())?;
    target.validate()?;
    ensure!(target.root==*window&&target.process_created==epoch&&target.role==DOCUMENT_ROLE&&target.hosted.is_none(),
        "document target outside approved scope");
    if target.native_handle.is_none()||row["content_kind"]!="value"{return Ok(());}
    let Some(value)=row["content"].as_str() else{return Ok(())};
    controls.push(Control{offer:Offer{label:"Document text".into(),capability:Capability::Read,semantics:None},
        target:Target::DocumentValue(target.clone()),value:Some(value.to_owned())});
    if row["set_value"]==true{
        controls.push(Control{offer:Offer{label:"Document text".into(),capability:Capability::Edit,semantics:None},
            target:Target::DocumentValue(target),value:Some(value.to_owned())});
    }
    Ok(())
}


#[cfg(any(windows,test))]
fn local_document_replacement(intent:&str)->Option<NativeObjective>{
    fn strip_prefix<'a>(text:&'a str,prefix:&str)->Option<&'a str>{
        text.get(..prefix.len()).filter(|head|head.eq_ignore_ascii_case(prefix))?;
        text.get(prefix.len()..)
    }
    let intent=intent.trim();
    let front=["in the open document ","in the current document ","in this document "]
        .into_iter().find_map(|prefix|strip_prefix(intent,prefix));
    let rest=strip_prefix(front.unwrap_or(intent),"replace ")?;
    let (old,rest)=quoted_literal(rest)?;
    let (new,rest)=quoted_literal(strip_prefix(rest,"with ")?)?;
    let tail=if front.is_some(){rest}else{
        ["in the document","in this document","in the current document","in the open document"].into_iter()
            .find_map(|prefix|strip_prefix(rest,prefix))?.trim_start()
    };
    let tail=tail.strip_prefix('.').unwrap_or(tail).trim_start();
    let output=if tail.is_empty(){None}else{
        let tail=strip_prefix(tail,"and ").unwrap_or(tail);
        let copy=["export ","save "].into_iter().find_map(|verb|strip_prefix(tail,verb))?;
        let copy=strip_prefix(copy,"the revised document as ").unwrap_or(copy);
        let copy=strip_prefix(copy,"a new ")?;
        let in_prefix=strip_prefix(copy,"workspace ");
        let copy=strip_prefix(in_prefix.unwrap_or(copy),"copy ")?;
        let copy=strip_prefix(copy,"of the result ").unwrap_or(copy);
        let filename=["named ","as "].into_iter().find_map(|prefix|strip_prefix(copy,prefix))?;
        let filename=if in_prefix.is_some(){filename}else{
            let text=filename.strip_suffix('.').unwrap_or(filename);
            let suffix=" in the workspace";
            let split=text.len().checked_sub(suffix.len())?;
            text.get(split..).filter(|end|end.eq_ignore_ascii_case(suffix))?;
            text.get(..split)?
        };
        let filename=if filename.starts_with('"'){
            let (name,rest)=quoted_literal(filename)?;
            if !matches!(rest,""|"."){return None;}
            name
        }else{
            let name=filename.strip_suffix('.').unwrap_or(filename);
            if name.chars().any(char::is_whitespace){return None;}
            name.to_owned()
        };
        goal_agent::validate_output_name(&filename).ok()?;
        Some(filename)
    };
    let proposed=NativeObjective::Controls{goals:vec![NativeGoal::EditDocument{
        label:"Document text".into(),edit:DocumentEdit::Replace{old,new},output,
    }],follow_up:false};
    proposed.validate().ok()?;
    Some(proposed)
}

#[cfg(windows)]
fn needs_document_observation(intent:&str)->bool{
    intent.split(|c:char|!c.is_alphabetic()).any(|word|
        ["document","editor","paragraph","draft"].iter().any(|term|word.eq_ignore_ascii_case(term)))
}

#[cfg(windows)]
fn resolve<'a>(controls:&'a [Control],goal:&NativeGoal)->Result<&'a Control>{
    let mut matches=controls.iter().filter(|c|c.offer.label==goal.label()&&c.offer.capability==goal.capability());
    let found=matches.next().context("approved native control absent or unsupported")?;
    ensure!(matches.next().is_none(),"approved native control is ambiguous");
    Ok(found)
}

#[cfg(windows)]
fn value_of(exec:&mut impl FnMut(&Action)->Result<Value>,control:&Control)->Result<String>{
    match &control.target{
        Target::Uia(_)|Target::DocumentValue(_)=>control.value.clone().context("missing native value"),
        Target::Document(target)=>{
            let value=exec(&Action::DesktopNativeDocumentRead{target:target.clone()})?;
            ensure!(value["verified"]==true&&value["truncated"]==false,"unverified or truncated native document read");
            value["text"].as_str().map(str::to_owned).context("missing native document text")
        }
    }
}

#[cfg(windows)]
struct DesktopReadScope{window:Window,epoch:u64,hosted:Option<HostedScope>}

#[cfg(windows)]
impl DesktopReadScope{
    fn controls(&self,exec:&mut impl FnMut(&Action)->Result<Value>,documents:bool)->Result<Vec<Control>>{
        let identity=exec(&Action::DesktopWindowIdentity{window:self.window.clone()})
            .context("approved Windows source is no longer available")?;
        ensure!(identity["verified"]==true&&identity["window"]==json!(self.window)&&
            identity["root_process_created"].as_u64()==Some(self.epoch)&&identity["hosted"]==json!(self.hosted),
            "approved Windows source identity changed");
        inventory(exec,&self.window,self.epoch,self.hosted.as_ref(),documents)
    }
}

#[cfg(windows)]
fn reusable_edit(action:&Action)->Option<crate::skills::DesktopRequest>{
    use crate::skills::{DesktopRequest,DesktopSelector};
    let target=match action{
        Action::DesktopUiaSetValue{target,expected_after:None,..}|Action::DesktopUiaToggle{target,..}=>target,
        _=>return None,
    };
    if target.hosted.is_some()||target.automation_id.trim().is_empty(){return None;}
    let selector=DesktopSelector{role:target.role,automation_id:target.automation_id.clone(),name:target.name.clone()};
    match action{
        Action::DesktopUiaSetValue{expected,value,..}=>Some(DesktopRequest::SetValue{
            selector,expected:expected.clone(),value:value.clone(),
        }),
        Action::DesktopUiaToggle{expected,value,..}=>Some(DesktopRequest::Toggle{
            selector,expected:*expected,value:*value,
        }),
        _=>None,
    }
}

#[cfg(windows)]
pub(super) fn run(workspace:&Path,cache:&Path,request:&RoutedRequest,cancel:&Cancel,
    objective:&Coordinator<'_>,page:Option<&mut super::Page<'_>>)->Result<()>{
    run_bound(workspace,cache,request,None,None,limiter()?,cancel,objective,page).map(|_|())
}

#[cfg(windows)]
pub(super) struct ResearchTransfer<'a>{
    pub(super) expected:&'a str,
    pub(super) reread:&'a mut dyn FnMut()->Result<String>,
    pub(super) exact_label:bool,
    pub(super) approved_label:Option<&'a str>,
}

#[cfg(windows)]
pub(super) fn research_transfer(workspace:&Path,cache:&Path,intent:String,
    desktop:DesktopOffer,bound:Option<(&Window,u64)>,source:ResearchTransfer<'_>,cancel:&Cancel,
    objective:&Coordinator<'_>)->Result<usize>{
    transfer_value(source.expected)?;
    let request=RoutedRequest{intent,learn:false,use_skills:false,filesystem:None,browser:None,
        desktop:Some(desktop),desktop_source:None,stages:None,graph:None};
    request.query()?;
    let budget=u8::from(!source.exact_label&&source.approved_label.is_none());
    run_bound(workspace,cache,&request,bound,Some(source),budget,cancel,objective,None)
}

#[cfg(windows)]
fn explicit_research_destination(intent:&str,label:&str)->bool{
    [" to "," into "].iter().any(|separator|intent.match_indices(separator).any(|(index,_)|{
        let tail=intent[index+separator.len()..].trim_start();
        let tail=tail.strip_prefix("the ").unwrap_or(tail);
        let tail=tail.trim_start_matches(['"','\'','`']);
        tail.starts_with(label)&&goal_agent::names_output(tail,label)
    }))
}

#[cfg(windows)]
fn run_bound(workspace:&Path,cache:&Path,request:&RoutedRequest,bound:Option<(&Window,u64)>,
    mut research:Option<ResearchTransfer<'_>>,budget:u8,cancel:&Cancel,objective:&Coordinator<'_>,
    page:Option<&mut super::Page<'_>>)->Result<usize>{
    ensure!(budget>0||research.as_ref().is_some_and(|transfer|transfer.exact_label||transfer.approved_label.is_some()),
        "objective planning budget is zero");
    let task=objective.session();
    let escalation=if research.is_some(){crate::planner::escalation::Budget::default()}
        else{crate::planner::escalation::Budget::load()?};
    let mut planning=Planning::surface(cancel,"native_objective",budget,objective.memory(),escalation,task);
    let start=Instant::now();
    let selected=&request.desktop.as_ref().context("desktop scope missing")?.window;
    let native_review=objective.scoped_review();
    let review_prompt=if native_review{
        "Inspect the selected Windows application and its live controls for this objective and readback?"
    }else{"Inspect the selected Windows application for this objective?"};
    objective.review(Permission::Observe,&format!("{review_prompt} {}",crate::approval::display_json(selected)?))?;
    let policy=Policy{mode:Mode::TrustedWorkspace,desktop:true,cloud:false,cache:false};
    let mut worker=worker::PersistentDesktop::start(policy,cancel)?;
    let mut exec=|action:&Action|{
        cancel.check()?;
        let result=worker.action(action,policy,cancel)?;
        if matches!(action,Action::DesktopUiaObserve{..}|Action::DesktopHostedObserve{..}){objective.observe();}
        Ok(result)
    };
    let observed=exec(&Action::DesktopInspect)?;
    ensure!(observed["observation_complete"]==true,"incomplete window inventory");
    let snapshot:Snapshot=serde_json::from_value(json!({"windows":observed["windows"],"truncated":observed["truncated"]}))?;
    let window=if let Some((expected,_))=bound{
        snapshot.validate()?;
        ensure!(!snapshot.truncated&&snapshot.windows.iter().any(|window|window==expected),
            "the activated window is no longer present");
        expected.clone()
    }else{
        crate::skills::exact_window(&snapshot,selected)?
    };
    let identity=exec(&Action::DesktopWindowIdentity{window:window.clone()})?;
    ensure!(identity["verified"]==true&&identity["window"]==json!(window),"native window identity mismatch");
    let epoch=identity["root_process_created"].as_u64().filter(|n|*n>0).context("missing native process identity")?;
    if let Some((expected,stamp))=bound{ensure!(window==*expected&&epoch==stamp,"activated application identity changed");}
    let hosted:Option<HostedScope>=serde_json::from_value(identity["hosted"].clone())?;
    if let Some(scope)=&hosted{
        scope.validate()?;
        ensure!(scope.host==window&&scope.host_created==epoch,"hosted application identity changed");
    }
    if !native_review{
        task.approve("Inspect live controls in this application for the objective and its final verification?")?;
    }
    let mut vision_calls=0;
    let mut actions=0;
    let mut reads=Vec::new();
    let mut first_effect=None;
    let documents=needs_document_observation(&request.intent);
    let mut reusable=Vec::new();
    let mut reusable_complete=false;
    let mut requirements=Vec::new();
    let mut non_document_semantic_reads=0usize;
    let mut exact_local_objective=false;
    let desktop_source=if let Some(source)=&request.desktop_source{
        task.approve(&format!("Inspect this separate Windows source for read-only transfer? {}",
            crate::approval::display_json(&source.window)?))?;
        let root=crate::skills::exact_window(&snapshot,&source.window)?;
        ensure!(root.handle!=window.handle,"source and destination are the same Windows window");
        let identity=exec(&Action::DesktopWindowIdentity{window:root.clone()})?;
        ensure!(identity["verified"]==true&&identity["window"]==json!(root),"Windows source identity mismatch");
        let epoch=identity["root_process_created"].as_u64().filter(|stamp|*stamp>0).context("missing source process identity")?;
        let hosted:Option<HostedScope>=serde_json::from_value(identity["hosted"].clone())?;
        if let Some(scope)=&hosted{
            scope.validate()?;
            ensure!(scope.host==root&&scope.host_created==epoch,"hosted source identity changed");
        }
        Some(DesktopReadScope{window:root,epoch,hosted})
    }else{None};
    let mut drive=|mut page:Option<&mut super::Page<'_>>|->Result<()>{
        let mut labels=Vec::new();
        if let Some(scope)=&request.browser{
            let page=page.as_deref_mut().context("no approved browser source")?;
            goal_agent::open_page(scope,page,&|prompt|objective.review(Permission::Observe,prompt))?;
            objective.review(Permission::Observe,"Inspect this approved browser source for visible text and verify it before any transfer?")?;
            let browser=&mut *page.dispatch;
            let controls:Vec<BrowserControl>=serde_json::from_value(browser(&BrowserAction::InspectControls{})?["controls"].clone())?;
            labels=controls.into_iter().filter(|c|matches!(c.kind,ControlKind::Text)&&valid_label(&c.label))
                .map(|c|c.label).collect();
        }
        let source_offers=if let Some(source)=&desktop_source{
            let controls=source.controls(&mut exec,documents)?;
            let mut counts=BTreeMap::new();
            for control in controls.into_iter().filter(|c|c.offer.capability==Capability::Read){
                *counts.entry(control.offer.label).or_insert(0)+=1;
            }
            let labels=counts.into_iter().filter_map(|(label,count)|(count==1).then_some(label)).collect();
            Some(DesktopReadOffer{application:request.desktop_source.as_ref().unwrap().label.clone(),labels})
        }else{None};
        let mut observed=inventory(&mut exec,&window,epoch,hosted.as_ref(),documents)?;
        let mut verified:Vec<(NativeGoal,String,Target)>=Vec::new();
        let mut output=None;
        let mut output_verified=false;
        let mut acceptance=None;
        let mut effects=BTreeSet::new();
        let mut unbound=false;
        loop{
            let document=observed.iter().filter(|c|c.offer.label=="Document text"&&c.offer.capability==Capability::Edit).count()==1;
            let local=(document&&verified.is_empty()&&request.browser.is_none()&&desktop_source.is_none()&&research.is_none())
                .then(||local_document_replacement(&request.intent)).flatten();
            let local_destination=if let Some(transfer)=&research{
                let mut labels=observed.iter().filter(|control|control.offer.capability==Capability::Edit
                    &&if let Some(label)=transfer.approved_label{control.offer.label==label}
                       else if transfer.exact_label{goal_agent::names_output(&request.intent,&control.offer.label)}
                       else{explicit_research_destination(&request.intent,&control.offer.label)});
                let matched=labels.next().map(|control|control.offer.label.clone());
                ensure!(labels.next().is_none(),"the named editable destination is ambiguous");
                ensure!(!(transfer.exact_label||transfer.approved_label.is_some())||matched.is_some(),
                    "the approved editable destination is unavailable in the selected Windows application");
                matched
            }else{None};
            let plan=if let Some(label)=local_destination{
                println!("{}",json!({"event":"local_research_handoff_target","model_calls":0}));
                NativeObjective::Controls{follow_up:false,goals:vec![
                    NativeGoal::Fill{label,source:NativeSource::PublicResearch{}}]}
            }else if let Some(plan)=local{
                println!("{}",json!({"event":"local_document_replacement","model_calls":0}));
                exact_local_objective=true;
                plan
            }else{
                if research.is_none()&&acceptance.is_none(){
                    let contract=objective.semantic_contract(&request.intent,super::coordinator::AcceptanceSurface::Native)?;
                    if objective.is_read_only(){
                        ensure!(contract.read_only(),"discovered stage requires more than an installed application read");
                    }
                    acceptance=Some(contract);
                }
                let read_only=acceptance.as_ref().is_some_and(|contract|contract.read_only());
                let query_from=|observed:&[Control]|{
                    let document_only=documents&&observed.iter().any(|c|c.offer.label=="Document text")&&
                        request.browser.is_none()&&desktop_source.is_none();
                    NativeObjectiveQuery{intent:request.intent.clone(),application:request.desktop.as_ref().unwrap().label.clone(),
                        application_ready:bound.is_some(),read_only,
                        controls:observed.iter().filter(|c|!document_only||c.offer.label=="Document text")
                            .map(|c|c.offer.clone()).collect(),browser_text_labels:labels.clone(),desktop_source:source_offers.clone(),
                        public_research_ready:research.is_some(),verified_requirements:verified.iter().map(|(goal,..)|goal.clone()).collect()}
                };
                let mut refreshed=None;
                let mut refresh=||->Result<NativeObjectiveQuery>{
                    let fresh=inventory(&mut exec,&window,epoch,hosted.as_ref(),documents)?;
                    println!("{}",json!({"event":"native_objective_replan","verified_requirements":verified.len(),
                        "reason":"pre_dispatch_planning_failure"}));
                    let query=query_from(&fresh);
                    refreshed=Some(fresh);
                    Ok(query)
                };
                let (_,plan)=planning.propose(query_from(&observed),Exchange{
                    disclose:&|query|objective.review(Permission::Disclose,&format!("Send the approved instruction and control labels to {}? {}",
                        crate::planner::planning_destination()?,crate::approval::display_json(query)?)),
                    retry:&||objective.review(Permission::Disclose,"No proposed native action was dispatched. Refresh the approved application and request one corrected plan?"),
                    refresh:Some(&mut refresh),
                    ask:&mut |query,_,profile|worker::native_objective_cloud(query,cancel,profile),
                    abstained:&|plan|matches!(plan,NativeObjective::Abstain{}),
                    // Structure only. A static label is named by its own text, so
                    // only controls that can change identify the application.
                    shape:Some(&|query|json!([query.controls.iter().filter(|offer|offer.capability!=Capability::Read)
                            .map(|offer|(offer.capability,&offer.label)).collect::<Vec<_>>(),
                        &query.browser_text_labels,query.desktop_source.as_ref().map(|source|&source.labels),
                        query.verified_requirements.iter().map(NativeGoal::label).collect::<Vec<_>>()])),
                    valid:&|_,plan|plan.validate(),
                })?;
                if let Some(fresh)=refreshed{observed=fresh;}
                plan
            };
            if objective.is_read_only(){
                ensure!(matches!(&plan,NativeObjective::Controls{goals,..} if goals.iter().all(|g|
                    matches!(g,NativeGoal::Read{output:None,..})))
                    ||matches!(&plan,NativeObjective::Satisfied{}|NativeObjective::Abstain{}),
                    "the discovered application scope grants read-only observations");
            }
            if acceptance.as_ref().is_some_and(|contract|contract.read_only()){
                ensure!(matches!(&plan,NativeObjective::Controls{goals,..} if goals.iter().all(|g|
                    matches!(g,NativeGoal::Read{output:None,..})))||
                    matches!(&plan,NativeObjective::Satisfied{}|NativeObjective::Abstain{}),
                    "approved read-only requirements do not authorize native mutations");
            }
            if research.is_some(){
                ensure!(matches!(&plan,NativeObjective::Controls{goals,follow_up:false}
                    if matches!(goals.as_slice(),[NativeGoal::Fill{source:NativeSource::PublicResearch{},..}])),
                    "public research requires one exact native destination field");
            }
            let (mut goals,follow_up)=match plan{
                NativeObjective::Controls{goals,follow_up}=>(goals,follow_up),
                NativeObjective::Satisfied{} if !verified.is_empty()=>{
                    objective.review(Permission::Observe,"Check the previously approved native outcomes and finish?")?;
                    break;
                }
                NativeObjective::Visual{query,witness,remote,row_label}=>{
                    ensure!(verified.is_empty()&&request.browser.is_none()&&desktop_source.is_none(),"visual objective requires its own single application effect");
                    ensure!(!observed.iter().any(|c|c.offer.label==query&&c.offer.capability!=Capability::Read),
                        "native control exists; visual fallback refused");
                    if remote{
                        ensure!(std::env::var_os("OPENDIVE_BLOCK_VISUAL_UPLOAD").is_none(),"visual uploads disabled");
                    }
                    let binding=acceptance.as_ref().and_then(|contract|contract.effect_binding(&query,Some(&witness)));
                    objective.progress(Progress::ActionProposed);
                    task.approve(&format!("Approve visual target and independent outcome witness? Confirm coverage of any displayed original requirement. {}",crate::approval::display_json(
                        &json!({"instruction":request.intent,"target":query,"witness":witness,"remote":remote,"row_label":row_label,
                            "requirement":binding.map(|(_,requirement)|requirement)}))?))?;
                    objective.progress(Progress::ActionApproved);
                    let stages=[ScheduledStage{id:"visual-effect",dependencies:&[],condition:None,after:None,exact_effect:true}];
                    let schedule=Schedule::new(Some(objective),stages.len());
                    let (completed,skipped,calls)=schedule.run(&stages,cancel,|_,_,_|{
                        run_visual_click(workspace,cache,request,&query,&witness,
                            if remote{VisualProvider::Remote}else{VisualProvider::Hybrid},false,row_label.as_deref(),Some((&window,epoch)),cancel,objective)
                            .map(|calls|(calls,None))
                    },|_,_,_|{})?;
                    ensure!(skipped==0&&completed==1&&schedule.verified_stages(completed)==1,
                        "approved visual effect did not verify");
                    vision_calls=calls;
                    if let Some((contract,(id,_)))=acceptance.as_ref().zip(binding){objective.accept_evidence(contract,&[id])?;}
                    actions=1;
                    first_effect=Some(start.elapsed().as_micros());
                    return Ok(());
                }
                NativeObjective::Abstain{} if verified.is_empty()&&!planning.exhausted()
                    &&request.browser.is_none()&&desktop_source.is_none()&&research.is_none()
                    &&!goal_agent::names_text_output(&request.intent)&&observed.iter().any(|control|
                        control.offer.capability==Capability::Read&&control.offer.label!="Document text")=>(Vec::new(),false),
                _=>{
                    objective.unsupported();
                    anyhow::bail!("planner abstained; objective unsupported or ambiguous");
                },
            };
            let mut read_witnesses=BTreeMap::new();
            if goals.is_empty()||goals.iter().any(|goal|matches!(goal,NativeGoal::Read{label,..} if label!="Document text")){
                ensure!(!follow_up&&goals.iter().all(|goal|matches!(goal,NativeGoal::Read{..})),
                    "semantic reads require a complete read-only objective");
                ensure!(!planning.exhausted(),"native semantic review planning budget exhausted");
                let fresh=inventory(&mut exec,&window,epoch,hosted.as_ref(),documents)?;
                let mut observations=Vec::new();
                for control in fresh.iter().filter(|c|c.offer.capability==Capability::Read){
                    let (Target::Uia(target),Some(text))=(&control.target,&control.value) else{continue;};
                    if !valid_label(text)||fresh.iter().filter(|other|other.offer.capability==Capability::Read
                        &&other.offer.label==control.offer.label).count()!=1{continue;}
                    let observation=Observation{role:Some(target.role),accessible_name:target.name.clone(),
                        automation_id:target.automation_id.clone(),..Observation::text(observations.len()+1,&control.offer.label,text)};
                    if [&observation.accessible_name,&observation.automation_id].iter()
                        .any(|value|value.len()>160||value.chars().any(char::is_control)){continue;}
                    read_witnesses.insert(observation.label.clone(),(control.target.clone(),text.clone()));
                    observations.push(observation);
                    if observations.len()==32{break;}
                }
                let contract=acceptance.as_ref().context("native reads require reviewed requirements")?;
                let requirements=contract.answer_requirements();
                ensure!(!requirements.is_empty(),"no approved factual requirements for native read");
                for (_,requirement) in &requirements{
                    let labels:Vec<_>=goals.iter().map(NativeGoal::label).collect();
                    if let Some(operation)=super::wording::unsupported_operation(&requirement.excerpt,&labels){
                        anyhow::bail!("the requirement also asks for an unsupported operation: {operation}");
                    }
                }
                // Only one read can be exported by this adapter. The approved
                // output applies whether or not the planner repeated it.
                let output=contract.delivery().and_then(|(_,r)|r.destination.as_deref());
                ensure!(goals.iter().filter_map(NativeGoal::output).all(|path|Some(path)==output),
                    "native read proposed a destination outside the approved objective");
                ensure!(output.is_none()||goals.len()<=1,"native export requires one factual read");
                let review=ReadReview{intent:request.intent.clone(),source:request.desktop.as_ref().unwrap().label.clone(),
                    proposed_labels:goals.iter().map(|goal|goal.label().to_owned()).collect(),observations,requirements};
                review.validate()?;
                task.approve(&format!("Send the approved instruction and control labels with the exact short read-only observations to {}? {}",
                    crate::planner::planning_destination()?,crate::approval::display_json(&review)?))?;
                planning.charge("read_review")?;
                let reply=worker::read_review(&review,cancel)?;
                let labels=review.resolve(&reply)?.into_values().collect::<BTreeSet<_>>();
                if labels.is_empty(){
                    objective.unsupported();
                    anyhow::bail!("the observed native controls do not establish the requested answer");
                }
                ensure!(output.is_none()||labels.len()==1,"a native text export requires one reviewed factual read");
                // The proof rests on observed text, so it is never learned.
                if let Some(memory)=objective.memory(){memory.forget();}
                non_document_semantic_reads+=labels.len();
                goals=labels.into_iter().map(|label|NativeGoal::Read{label:label.to_owned(),output:output.map(str::to_owned)}).collect();
            }
            ensure!(verified.len()+goals.len()<=4,"native objective total control budget");
            let mut outputs=goals.iter().filter_map(NativeGoal::output);
            if let Some(path)=outputs.next(){
                ensure!(output.is_none()&&outputs.next().is_none()&&goal_agent::names_output(&request.intent,path),
                    "invalid or repeated native objective output");
                if let Some(contract)=&acceptance{
                    ensure!(contract.delivery().and_then(|(_,r)|r.destination.as_deref())==Some(path),
                        "native objective output is outside its approved delivery requirement");
                }
            }
            objective.progress(Progress::ActionProposed);
            // Tie each change to the clause that asked for it, in every review mode.
            let changes=goals.iter().filter(|goal|!matches!(goal,NativeGoal::Read{..})).count();
            let bound=acceptance.as_ref().filter(|_|changes==goals.len()&&changes>0).and_then(|contract|{
                let bound=contract.bind_effects(goals.iter().map(|goal|match goal{
                    NativeGoal::Fill{source:NativeSource::PublicResearch{},..}|NativeGoal::EditDocument{..}=>None,
                    goal=>Some((goal.label(),goal.literal())),
                }))?;
                goals.iter().zip(bound).map(|(goal,(id,requirement))|{
                    let control=resolve(&observed,goal).ok()?;
                    let Target::Uia(target)=&control.target else{return None;};
                    Some((id,control.target.clone(),json!({"requirement":requirement,"effect":goal,"target":target})))
                }).collect::<Option<Vec<_>>>()
            });
            if let Some((contract,bound))=acceptance.as_ref().zip(bound.as_ref()){
                effects.extend(bound.iter().map(|(id,..)|*id));
                if !follow_up{
                    let done:Vec<_>=verified.iter().map(|(goal,..)|goal).chain(&goals).map(|goal|(goal.label(),goal.literal())).collect();
                    let missed=contract.unfinished(&effects,&done,observed.iter()
                        .filter(|control|control.offer.capability!=Capability::Read).map(|control|control.offer.label.as_str()));
                    ensure!(missed.is_none(),"the plan leaves part of its requirement undone: {}",missed.unwrap_or_default());
                }
            }else if changes>0{unbound=true;}
            // File, page or window values are read later, so their exact write
            // keeps its own review.
            let batch=native_review&&bound.is_some()&&goals.iter().all(|goal|matches!(goal,
                NativeGoal::Fill{source:NativeSource::Literal{..},..}|NativeGoal::Checkbox{..}|NativeGoal::Select{..}));
            if let Some(bound)=&bound{
                let prompt=if batch{
                    "Authorize these exact changes in the selected Windows application? Confirm that the listed changes together fully satisfy each matching original requirement."
                }else{
                    "Approve these Windows outcome requirements? Confirm that the listed changes together fully satisfy each matching original requirement. Each exact mutation still needs approval."
                };
                task.approve(&format!("{prompt} {}",crate::approval::display_json(&json!({
                    "instruction":request.intent,"window":window,"process_created":epoch,
                    "actions":bound.iter().map(|(_,_,detail)|detail).collect::<Vec<_>>() }))?))?;
            }else{
                let prompt=format!("Approve these Windows outcome requirements? Each exact mutation still needs approval. {}",
                    crate::approval::display_json(&json!({"instruction":request.intent,"requirements":goals}))?);
                if changes==0{objective.review(Permission::Interpret,&prompt)?;}else{task.approve(&prompt)?;}
            }
            for (index,goal) in goals.into_iter().enumerate(){
                let slot=objective.require(if matches!(goal,NativeGoal::Read{..}){Criterion::Answer}else{Criterion::ObservedOutcome});
                if let Some(path)=goal.output(){
                    ensure!(output.is_none(),"native objective supports one output");
                    output=Some((path.to_owned(),verified.len()));
                }
                ensure!(!verified.iter().any(|(prior,..)|prior.label()==goal.label()),"planner repeated a verified target");
                let fresh=inventory(&mut exec,&window,epoch,hosted.as_ref(),documents)?;
                let control=resolve(&fresh,&goal)?;
                if let Some(bound)=&bound{
                    ensure!(control.target==bound[index].1,"reviewed native target changed before dispatch");
                }
                objective.progress(Progress::TargetIdentified);
                if matches!(control.target,Target::Document(_)|Target::DocumentValue(_)){
                    task.approve("Read the selected native document for exact before-and-after verification?")?;
                }
                let before=value_of(&mut exec,control)?;
                if let Some((reviewed_target,reviewed_text))=read_witnesses.get(goal.label()){
                    ensure!(&control.target==reviewed_target&&&before==reviewed_text,
                        "native read identity or text changed after semantic review");
                }
                let mut source_witness=None;
                let mut file_witness=None;
                let mut native_witness=None;
                let expected=match &goal{
                    NativeGoal::Fill{source:NativeSource::PublicResearch{},..}=>{
                        let source=research.as_ref().context("no verified public research source")?;
                        source.expected.to_owned()
                    }
                    NativeGoal::Fill{source:NativeSource::Literal{value},..}=>value.clone(),
                    NativeGoal::Fill{source:NativeSource::Workspace{path},..}=>{
                        let scope=Workspace::open(workspace)?;
                        let read=Action::Read{path:path.clone()};
                        let file_policy=Policy{mode:Mode::TrustedWorkspace,desktop:false,cloud:false,cache:false};
                        ensure!(goal_agent::names_output(&request.intent,path),"native source file is not named in the objective");
                        objective.review(Permission::Source(path),&format!("Read this approved source file for the native destination? {}",
                            crate::approval::display_json(&json!({"workspace":scope.root(),"path":path}))?))?;
                        let text=worker::action(&scope,file_policy,&read,cancel)?["text"].as_str()
                            .context("missing workspace source text")?.to_owned();
                        transfer_value(&text)?;
                        file_witness=Some((scope,file_policy,read));
                        text
                    }
                    NativeGoal::Fill{source:NativeSource::BrowserText{label},..}=>{
                        ensure!(labels.iter().filter(|item|*item==label).count()==1,"browser source label absent or ambiguous");
                        let browser=&mut *page.as_deref_mut().context("no approved browser source")?.dispatch;
                        let current:Vec<BrowserControl>=serde_json::from_value(browser(&BrowserAction::InspectControls{})?["controls"].clone())?;
                        let mut found=current.iter().filter(|c|matches!(c.kind,ControlKind::Text)&&c.label==*label);
                        let element=found.next().context("approved browser source disappeared")?;
                        ensure!(found.next().is_none(),"approved browser source is ambiguous");
                        transfer_value(&element.text)?;
                        let read=BrowserAction::Read{id:element.selector.clone(),expected:element.text.clone()};
                        objective.review(Permission::Observe,&format!("Read exact browser text for the approved native destination? {}",
                            crate::approval::display_json(&json!({"label":label,"operation":read}))?))?;
                        browser(&read)?;
                        source_witness=Some(read);
                        element.text.clone()
                    }
                    NativeGoal::Fill{source:NativeSource::DesktopText{label},..}=>{
                        let scope=desktop_source.as_ref().context("no approved Windows source")?;
                        ensure!(source_offers.as_ref().is_some_and(|offer|offer.labels.iter().filter(|s|*s==label).count()==1),
                            "Windows source label was absent or ambiguous at planning");
                        let check=NativeGoal::Read{label:label.clone(),output:None};
                        let controls=scope.controls(&mut exec,documents)?;
                        let source=resolve(&controls,&check)?;
                        task.approve(&format!("Read this exact Windows source control for the approved destination? {}",
                            crate::approval::display_json(&json!({"source":scope.window,"label":label,"destination":window}))?))?;
                        let current=scope.controls(&mut exec,documents)?;
                        let live=resolve(&current,&check)?;
                        ensure!(live.target==source.target,"Windows source control changed during approval");
                        let text=value_of(&mut exec,live)?;
                        transfer_value(&text)?;
                        native_witness=Some((scope,check,live.target.clone()));
                        text
                    }
                    NativeGoal::EditDocument{edit,..}=>{
                        ensure!(matches!(control.target,Target::Document(_)|Target::DocumentValue(_)),
                            "requested edit is not bound to a document provider");
                        edit.apply(&before)?
                    }
                    NativeGoal::Checkbox{checked,..}=>if *checked{"1".into()}else{"0".into()},
                    NativeGoal::Select{..}=>"1".into(),
                    NativeGoal::Read{label,..}=>{
                        reads.push(json!({"label":label,"text":before}));
                        first_effect.get_or_insert_with(||start.elapsed().as_micros());
                        before.clone()
                    }
                };
                if before!=expected{
                    let action=match (&goal,&control.target){
                        (NativeGoal::Fill{..},Target::Uia(target)|Target::DocumentValue(target))|
                        (NativeGoal::EditDocument{..},Target::DocumentValue(target))=>Action::DesktopUiaSetValue{
                            target:target.clone(),expected:before.clone(),value:expected.clone(),expected_after:None},
                        (NativeGoal::Fill{..}|NativeGoal::EditDocument{..},Target::Document(target))=>Action::DesktopNativeDocumentReplace{
                            target:target.clone(),expected:before.clone(),value:expected.clone(),allow_format_loss:false},
                        (NativeGoal::Checkbox{checked,..},Target::Uia(target))=>{
                            ensure!(matches!(before.as_str(),"0"|"1"),"native toggle state unsupported");
                            Action::DesktopUiaToggle{target:target.clone(),expected:before=="1",value:*checked}
                        }
                        (NativeGoal::Select{..},Target::Uia(target))=>Action::DesktopUiaSelect{target:target.clone()},
                        _=>anyhow::bail!("unsupported native mutation"),
                    };
                    let approval=if matches!(control.target,Target::DocumentValue(_)){
                        "Approve exact native action using the document text provider (formatting may change)?"
                    }else{"Approve exact native action?"};
                    if !batch{
                        task.approve(&format!("{approval} {}",crate::approval::display_json(&action)?))?;
                    }else{
                        println!("{}",json!({"event":"native_action_authorized","action_sha256":hash(&serde_json::to_value(&action)?)?}));
                    }
                    objective.progress(Progress::ActionApproved);
                    let after_review=inventory(&mut exec,&window,epoch,hosted.as_ref(),documents)?;
                    let rechecked=resolve(&after_review,&goal)?;
                    ensure!(rechecked.target==control.target&&value_of(&mut exec,rechecked)?==before,
                        "native control changed while approval was pending");
                    if let Some(read)=source_witness{(page.as_deref_mut().context("no approved browser source")?.dispatch)(&read)?;}
                    if let Some((scope,policy,read))=file_witness{
                        ensure!(worker::action(&scope,policy,&read,cancel)?["text"].as_str()==Some(expected.as_str()),
                            "approved source file changed before native dispatch");
                    }
                    if let Some((scope,check,target))=native_witness{
                        let current=scope.controls(&mut exec,documents)?;
                        let live=resolve(&current,&check)?;
                        ensure!(live.target==target&&value_of(&mut exec,live)?==expected,
                            "approved Windows source changed before native dispatch");
                    }
                    if let Some(source)=research.as_mut(){
                        ensure!((source.reread)()?==source.expected,
                            "public research changed before native dispatch");
                    }
                    Coordinator::verified_mutation(Some(objective),||{
                        ensure!(exec(&action)?["verified"]==true,"native dispatch was not verified");
                        Ok(())
                    })?;
                    actions+=1;
                    if request.learn{reusable.push(reusable_edit(&action));}
                    first_effect.get_or_insert_with(||start.elapsed().as_micros());
                }
                requirements.push(slot);
                verified.push((goal,expected,control.target.clone()));
                println!("{}",json!({"event":"native_objective_step_checked","requirements_checked":verified.len(),"verified_actions":actions}));
            }
            if research.is_some(){break;}
            let current=inventory(&mut exec,&window,epoch,hosted.as_ref(),documents)?;
            let revealed=current.iter().any(|c|c.offer.capability!=Capability::Read
                &&!observed.iter().any(|prior|prior.offer.label==c.offer.label)
                &&!verified.iter().any(|(goal,..)|goal.label()==c.offer.label));
            observed=current;
            if !revealed&&!follow_up{break;}
            println!("{}",json!({"event":"native_objective_replan","verified_requirements":verified.len()}));
        }
        let final_state=inventory(&mut exec,&window,epoch,hosted.as_ref(),documents)?;
        for ((goal,witness,target),slot) in verified.iter().zip(&requirements){
            let control=resolve(&final_state,goal)?;
            ensure!(control.target==*target&&value_of(&mut exec,control)?==*witness,"final native outcome or target changed");
            objective.verify(*slot);
        }
        if let Some(contract)=acceptance.as_ref().filter(|_|!verified.is_empty()&&non_document_semantic_reads==verified.len()){
            task.approve(&format!("Confirm that these freshly reread values answer every approved Windows requirement? {}",
                crate::approval::display_json(&json!({"requirements":contract.answer_requirements(),"reads":reads}))?))?;
        }
        if actions==0{
            if let Some(source)=research.as_mut(){
                ensure!((source.reread)()?==source.expected,"public research changed before final verification");
            }
        }
        reusable_complete=verified.len()==reusable.len();
        if let Some((path,index))=output{
            let (goal,expected,target)=&verified[index];
            let delivery=objective.require(Criterion::Delivery);
            goal_agent::save_verified_output(workspace,&request.intent,&path,expected,objective,||{
                let fresh=inventory(&mut exec,&window,epoch,hosted.as_ref(),documents)?;
                let control=resolve(&fresh,goal)?;
                ensure!(control.target==*target,"output source control changed");
                value_of(&mut exec,control)
            })?;
            objective.verify(delivery);
            output_verified=true;
        }
        if research.is_none(){
            for read in &reads{objective.read(read.clone());}
            if exact_local_objective{
                objective.accept_original();
            }else if let Some(contract)=&acceptance{
                if !unbound&&!effects.is_empty(){
                    let done:Vec<_>=verified.iter().map(|(goal,..)|(goal.label(),goal.literal())).collect();
                    match contract.unfinished(&effects,&done,final_state.iter()
                        .filter(|control|control.offer.capability!=Capability::Read).map(|control|control.offer.label.as_str())){
                        None=>objective.accept_evidence(contract,&effects.iter().copied().collect::<Vec<_>>())?,
                        Some(label)=>println!("{}",json!({"event":"objective_requirement_unfinished","remaining":label})),
                    }
                }
                if !verified.is_empty()&&non_document_semantic_reads==verified.len(){
                    let mut accepted:Vec<_>=contract.answer_requirements().into_iter().map(|(id,_)|id).collect();
                    if let Some((id,_))=contract.delivery().filter(|_|output_verified){
                        accepted.push(id);
                    }
                    objective.accept_evidence(contract,&accepted)?;
                }
            }
        }
        Ok(())
    };
    let outcome=if let Some(scope)=&request.browser{
        goal_agent::with_page(&scope.python,&scope.origin,cancel,page,&mut |page|drive(Some(page)))
    }else{
        drive(None)
    };
    if let Err(error)=outcome{
        println!("{}",json!({"event":"native_objective_stopped","verified_actions":actions,
            "model_calls":planning.calls(),"escalation_calls":planning.escalations(),
            "approval_us":task.approval_us(),"task_completed":false}));
        return Err(error.context("native objective stopped; prior approved effects may persist"));
    }
    cancel.check()?;
    // Only an entirely verified, portable native edit recipe can train G6.
    // Concrete selectors and before/after values are passed as induction
    // bindings and never persisted by the skill store.
    let mut learned=false;
    if request.learn&&objective.intent_verified()&&reusable_complete&&bound.is_none()&&request.browser.is_none()&&desktop_source.is_none()&&reads.is_empty()&&!reusable.is_empty(){
        if let Some(steps)=reusable.into_iter().collect::<Option<Vec<_>>>(){
            if consent("Store a reusable verified native-edit recipe with parameter slots only?",cancel)?{
                cancel.check()?;
                let result=(||->Result<bool>{
                    let mut session=SkillSession::open_desktop(cache,&Workspace::open(workspace)?,selected)?;
                    session.learn_verified_desktop(&steps)
                })();
                match result{
                    Ok(saved)=>learned=saved,
                    Err(error)=>println!("{}",json!({"event":"objective_skill_storage_failed","reason":error.to_string()})),
                }
            }
        }
    }
    let event=if research.is_some(){"public_research_destination_verified"}else{"native_objective_verified"};
    println!("{}",json!({"event":event,"verified":true,"scope":"approved Windows objective",
        "verified_actions":actions,"reads":reads,"model_calls":planning.calls(),
        "escalation_calls":planning.escalations(),"vision_calls":vision_calls,"learned":learned,
        "approval_us":task.approval_us(),"first_useful_verified_us":first_effect,"elapsed_us":start.elapsed().as_micros()}));
    Ok(planning.calls()+vision_calls)
}

/// Read one uniquely labelled text in the selected window, twice.
#[cfg(windows)]
pub(super) fn observe_text(offer:&DesktopOffer,label:&str,cancel:&Cancel,objective:&Coordinator<'_>)->Result<String>{
    objective.review(Permission::Observe,&format!("Read this one labelled control in the selected Windows application, to decide the condition? {}",
        crate::approval::display_json(&json!({"window":offer.window,"label":label}))?))?;
    let policy=Policy{mode:Mode::TrustedWorkspace,desktop:true,cloud:false,cache:false};
    let mut worker=worker::PersistentDesktop::start(policy,cancel)?;
    let mut exec=|action:&Action|{cancel.check()?;worker.action(action,policy,cancel)};
    let observed=exec(&Action::DesktopInspect)?;
    ensure!(observed["observation_complete"]==true,"incomplete window inventory");
    let snapshot:Snapshot=serde_json::from_value(json!({"windows":observed["windows"],"truncated":observed["truncated"]}))?;
    let window=crate::skills::exact_window(&snapshot,&offer.window)?;
    let identity=exec(&Action::DesktopWindowIdentity{window:window.clone()})?;
    ensure!(identity["verified"]==true&&identity["window"]==json!(window),"native window identity mismatch");
    let epoch=identity["root_process_created"].as_u64().filter(|n|*n>0).context("missing native process identity")?;
    let hosted:Option<HostedScope>=serde_json::from_value(identity["hosted"].clone())?;
    let scope=DesktopReadScope{window,epoch,hosted};
    let mut observe=||->Result<String>{
        let controls=scope.controls(&mut exec,false)?;
        let mut matches=controls.iter().filter(|control|control.offer.label==label);
        let control=matches.next().context("condition label is absent from the selected application")?;
        ensure!(matches.next().is_none()&&matches!(control.offer.capability,Capability::Read|Capability::Edit),
            "condition label is ambiguous or has no text to compare");
        value_of(&mut exec,control)
    };
    let text=observe()?;
    ensure!(observe()?==text,"condition value changed while it was read");
    objective.observe();
    Ok(text)
}

#[cfg(windows)]
pub(super) fn launch(workspace:&Path,cache:&Path,raw:&[u8],cancel:&Cancel,
    objective:&Coordinator<'_>)->Result<()>{
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Request{
        intent:String,
        #[serde(default)] launch_app:Option<String>,
        #[serde(default)] discover_app:bool,
        #[serde(default)] learn:bool,
    }
    let launch:Request=serde_json::from_slice(raw)?;
    ensure!(!launch.intent.trim().is_empty()&&launch.intent.len()<=4096
        &&!launch.intent.chars().any(char::is_control),"invalid launch objective");
    ensure!(launch.discover_app==launch.launch_app.is_none(),"choose explicit app name or application discovery");
    let discovery_calls=u8::from(launch.discover_app);
    let budget=limiter()?;
    ensure!(budget>discovery_calls,"objective planning budget exhausted");
    ensure!(cancel.planning_available(None),"objective-wide planning call budget exhausted");
    let task=objective.session();
    let app_name=if let Some(name)=launch.launch_app{name}else{
        let (_,found)=Planning::single(cancel,"installed_application_discovery",None).propose(launch.intent.clone(),Exchange{
            disclose:&|intent|task.approve(&format!("Send this instruction to {} to propose one installed application name? {}",
                crate::planner::planning_destination()?,crate::approval::display_json(intent)?)),
            retry:&||task.approve("No application was opened. Request one corrected application name for the same instruction?"),
            refresh:None,
            ask:&mut |intent,_,_|worker::objective_discovery(intent,goal_agent::DiscoveryScope::InstalledApplication,false,cancel),
            abstained:&|_|false,shape:None,valid:&|_,_|Ok(()),
        })?;
        let mut names=found.terms;
        ensure!(names.len()==1,"planner did not identify one suitable application");
        names.pop().unwrap()
    };
    let activated=activate_application(&app_name,task,cancel)?;
    let (window,epoch)=(&activated.window,activated.epoch);
    let request=RoutedRequest{intent:launch.intent,learn:launch.learn,use_skills:true,filesystem:None,browser:None,desktop_source:None,
        desktop:Some(activated_offer(&app_name,window)),stages:None,graph:None};
    run_bound(workspace,cache,&request,Some((window,epoch)),None,budget-discovery_calls,cancel,objective,None).map(|_|())
}

#[cfg(windows)]
pub(super) fn activated_offer(label:&str,window:&Window)->DesktopOffer{
    DesktopOffer{label:label.to_owned(),window:crate::skills::DesktopWindow{
        pid:window.pid,class:window.class.clone(),name:window.name.clone()}}
}

#[cfg(windows)]
pub(super) struct ActivatedApplication{
    pub(super) window:Window,
    pub(super) epoch:u64,
    // The worker owns the classic app's supervised lifetime.
    _launcher:worker::PersistentDesktop,
}

#[cfg(windows)]
pub(super) fn activate_application(app_name:&str,task:&goal_agent::ObjectiveSession<'_>,cancel:&Cancel)->Result<ActivatedApplication>{
    crate::app_identity::query_valid(app_name)?;
    let policy=Policy{mode:Mode::TrustedWorkspace,desktop:true,cloud:false,cache:false};
    let mut worker=worker::PersistentDesktop::start(policy,cancel)?;
    task.approve(&format!("Discover installed Windows applications matching this approved name? {}",
        crate::approval::display_json(&app_name)?))?;
    let observed=worker.action(&Action::DesktopAppCatalog{query:app_name.to_owned()},policy,cancel)?;
    ensure!(observed["verified"]==true&&observed["truncated"]==false,"incomplete installed application catalogue");
    let inventory:Vec<crate::app_identity::AppIdentity>=serde_json::from_value(observed["apps"].clone())?;
    let mut matches=inventory.into_iter().filter(|app|app.name.eq_ignore_ascii_case(app_name));
    let app=matches.next().context("no installed application has the exact requested name")?;
    ensure!(matches.next().is_none(),"installed application name is ambiguous");
    let (window,epoch,launched)=if let Some(scoped)=app.scoped_system_app(){
        let action=Action::DesktopLaunchScoped{app:scoped};
        task.approve(&format!("Launch this exact supervised Windows system application? {}",
            crate::approval::display_json(&json!({"identity":app,"action":action}))?))?;
        let launched=worker.action(&action,policy,cancel)?;
        ensure!(launched["verified"]==true&&launched["adapter"]=="scoped_system_launch"&&
            launched["owned_descendant"]==false,"supervised classic application readiness is unverified");
        let window:Window=serde_json::from_value(launched["window"].clone())?;
        let epoch=launched["process_created"].as_u64().filter(|n|*n>0).context("missing activated identity")?;
        (window,epoch,launched)
    }else{
        app.packaged_id().context("application has no approved activation adapter")?;
        let action=Action::DesktopAppActivate{app,allow_existing:true};
        task.approve(&format!("Activate this exact Windows application? Windows may reuse an existing instance. {}",
            crate::approval::display_json(&action)?))?;
        let launched=worker.action(&action,policy,cancel)?;
        ensure!(launched["verified"]==true&&launched["input_dispatched"]==false,"application readiness is unverified");
        let window:Window=serde_json::from_value(launched["scope_proposal"]["window"].clone())?;
        let epoch=launched["scope_proposal"]["root_process_created"].as_u64().filter(|n|*n>0).context("missing activated identity")?;
        (window,epoch,launched)
    };
    println!("{}",json!({"event":"native_objective_application_ready","name":app_name,"verified":true,
        "application_pid":window.pid,"ready_us":launched["ready_us"]}));
    Ok(ActivatedApplication{window,epoch,_launcher:worker})
}

#[cfg(test)]
mod tests{
    use super::*;

    #[test]
    fn edit_then_read_copy_uses_one_verified_document_target(){
        let original=json!({"kind":"controls","follow_up":false,"goals":[
            {"kind":"edit_document","label":"Document text","edit":{"kind":"append","text":"Extra"}},
            {"kind":"read","label":"Document text","output":"notes.txt"}
        ]});
        let mut proposed:NativeObjective=serde_json::from_value(original.clone()).unwrap();
        proposed.coalesce_document_output();
        proposed.validate().unwrap();
        assert_eq!(serde_json::to_value(proposed).unwrap()["goals"][0]["output"],"notes.txt");
        let mut conflict=original;
        conflict["goals"][0]["output"]=json!("other.txt");
        let mut proposed:NativeObjective=serde_json::from_value(conflict).unwrap();
        proposed.coalesce_document_output();
        assert!(proposed.validate().is_err());
    }

    #[test]
    fn local_document_parser_never_discards_other_requirements(){
        assert!(local_document_replacement(r#"Replace "old" with "new" in this document."#).is_some());
        assert!(local_document_replacement(r#"Replace "old" with "new" in this document and save."#).is_none());
        assert!(local_document_replacement(r#"Replace "old" with "new" and send it."#).is_none());
        let edit=local_document_replacement(r#"Replace "old" with "new" in this document and export a new workspace copy named "new file.txt"."#).unwrap();
        assert_eq!(serde_json::to_value(edit).unwrap()["goals"][0]["output"],"new file.txt");
        assert!(local_document_replacement(r#"Replace "old" with "new" in this document and export a new workspace copy named "../new.txt"."#).is_none());
        assert!(local_document_replacement(r#"Replace "old" with "new" in this document and export a new workspace copy named "new.txt" and email it."#).is_none());
        let plan=local_document_replacement(r#"Replace "amber" with "teal" in this document. Save a new copy as revised.txt in the workspace."#).unwrap();
        assert_eq!(serde_json::to_value(plan).unwrap()["goals"][0]["output"],"revised.txt");
        assert!(local_document_replacement(r#"Replace "amber" with "teal" in this document. Save a new copy as revised.txt."#).is_none());
        assert!(local_document_replacement(r#"Replace "amber" with "teal" in this document. Save a new copy as revised.txt in the workspace and submit it."#).is_none());
    }

    #[test]
    fn document_role_is_allowed_with_exact_physical_identity(){
        let root=crate::semantic::Window{handle:1,pid:2,name:"Document".into(),class:"Frame".into()};
        let observation=Action::DesktopUiaObserveRole{window:root.clone(),role:50030};
        assert!(Plan{version:1,steps:vec![observation]}.validate().is_ok());
        let mut target=crate::semantic::UiaTarget{
            tree_path:None,hosted:None,native_handle:Some(3),selection_container_handle:None,
            root,process_created:4,runtime:vec![42,3],role:50030,name:"Editor".into(),automation_id:String::new(),
        };
        assert!(target.validate().is_ok());
        target.native_handle=None;
        assert!(target.validate().is_err());
    }

    #[test]
    fn document_edits_require_one_exact_match(){
        let edit=DocumentEdit::Replace{old:"aha".into(),new:"yes".into()};
        assert_eq!(edit.apply("Start aha finish").unwrap(),"Start yes finish");
        assert!(edit.apply("ahaha").is_err());
        assert!(edit.apply("aha aha").is_err());
        assert!(edit.apply("Start finish").is_err());
        assert!(edit.apply(&format!("{}aha","!".repeat(2046))).is_err());
    }

    #[test]
    fn verified_launch_survives_planner_worker_protocol(){
        let mut request=NativeObjectiveQuery{
            intent:"Read the current total".into(),application:"Approved desktop".into(),application_ready:true,
            controls:vec![Offer{label:"CurrentTotal".into(),capability:Capability::Read,semantics:None}],
            browser_text_labels:vec![],desktop_source:None,public_research_ready:false,verified_requirements:vec![],read_only:false,
        };
        let wire=serde_json::to_value(&request).unwrap();
        assert!(serde_json::from_value::<NativeObjectiveQuery>(wire).unwrap().application_ready());
        request.application_ready=false;
        assert!(serde_json::to_value(&request).unwrap().get("application_ready").is_none());
    }
}
