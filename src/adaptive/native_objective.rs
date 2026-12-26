//! Native adapter for the Workbench objective broker.
use super::*;
#[cfg(any(windows,test))]
use super::wording::{self,Act,Kind};
#[cfg(windows)]
use super::wording::Reading;
#[cfg(windows)]
use super::{planning::{limiter,rejected},read_review::{in_request_order,Observation,ReadReview},coordinator::AcceptanceRequirement};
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
    /// `expect` is the visible outcome the user stated, if any.
    Press{label:String,#[serde(default,skip_serializing_if="Option::is_none")] expect:Option<String>},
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

/// Changes and reads one window may take part in.
const MAX_GOALS:usize=8;

impl NativeGoal{
    fn label(&self)->&str{
        match self{Self::Fill{label,..}|Self::Checkbox{label,..}|Self::Select{label}|Self::Press{label,..}|Self::Read{label,..}|Self::EditDocument{label,..}=>label}
    }
    fn output(&self)->Option<&str>{
        match self{
            Self::Read{output,..}|Self::EditDocument{output,..}=>output.as_deref(),
            _=>None,
        }
    }
    /// What this change is, in the words the instruction would use.
    #[cfg(any(windows,test))]
    fn act<'g>(&'g self,intent:&'g str)->Option<Act<'g>>{
        let (kind,value)=match self{
            Self::Fill{source,..}=>match source{
                NativeSource::Literal{value}=>(Kind::Put,Some(value.as_str())),
                NativeSource::Workspace{path:name}|NativeSource::BrowserText{label:name}|NativeSource::DesktopText{label:name}=>(Kind::Copy,Some(name.as_str())),
                NativeSource::PublicResearch{}=>return None,
            },
            Self::Checkbox{checked,..}=>(Kind::State(*checked),None),
            Self::Select{..}=>(Kind::State(true),None),
            Self::Press{expect,..}=>(Kind::Press,expect.as_deref()),
            Self::EditDocument{edit:DocumentEdit::Replace{old,new},..}=>return Some(Act{kind:Kind::Edit,label:old,value:Some(new)}),
            Self::EditDocument{edit:DocumentEdit::Append{text},..}=>return Some(Act{kind:Kind::Edit,label:wording::document_word(intent)?,value:Some(text)}),
            Self::Read{..}=>return None,
        };
        Some(Act{kind,label:self.label(),value})
    }
    fn capability(&self)->Capability{
        match self{Self::Fill{..}|Self::EditDocument{..}=>Capability::Edit,Self::Checkbox{..}=>Capability::Toggle,
            Self::Select{..}=>Capability::Select,Self::Press{..}=>Capability::Press,Self::Read{..}=>Capability::Read}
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
                ensure!((1..=MAX_GOALS).contains(&goals.len()),"native objective control budget");
                let mut labels=BTreeSet::new();
                for goal in goals{
                    ensure!(valid_label(goal.label())&&labels.insert(goal.label()),"invalid or repeated native label");
                    if let NativeGoal::EditDocument{label,edit,..}=goal{
                        ensure!(label=="Document text","document edit requires the document capability");
                        edit.validate()?;
                    }
                    if let Some(path)=goal.output(){goal_agent::validate_output_name(path)?;}
                    if let NativeGoal::Press{expect:Some(text),..}=goal{ensure!(super::read_review::presentable(text,256),"invalid press outcome");}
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

#[derive(Clone,Copy,Debug,Deserialize,Serialize,Eq,PartialEq,Ord,PartialOrd)]
#[serde(rename_all="snake_case")]
enum Capability{Edit,Toggle,Select,Press,Read}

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
    /// Why the runtime refused the previous plan for this same window.
    #[serde(default,skip_serializing_if="Option::is_none")]
    rejected:Option<String>,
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
            &&self.verified_requirements.len()<=MAX_GOALS&&serde_json::to_vec(self)?.len()<=32768,"native objective metadata budget");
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
enum Target{Uia(UiaTarget),Document(NativeDocumentTarget),DocumentValue(UiaTarget),
    /// Words in a picture of the window. They are looked for again when they are used.
    Picture}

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
            }else if row["invoke"]==true&&target.role==50000{
                // The frame's own buttons close or resize the window. They are not the application's.
                if matches!(target.automation_id.as_str(),"Minimize"|"Maximize"|"Restore"|"Close"|"Minimize-Restore"|"Maximize-Restore"){continue;}
                (Capability::Press,Some(""))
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
    let mut matches=controls.iter().filter(|c|super::same_label(&c.offer.label,goal.label())&&c.offer.capability==goal.capability());
    let found=matches.next().context("approved native control absent or unsupported")?;
    ensure!(matches.next().is_none(),"approved native control is ambiguous");
    Ok(found)
}

/// A native outcome checked once and rechecked before completion.
#[cfg(windows)]
struct Checked{goal:NativeGoal,value:String,target:Target,slot:usize,
    /// Confirmed right before a press, which may have replaced the control.
    sealed:bool}

#[cfg(windows)]
fn labels_of(controls:&[Control],text:bool)->Vec<&str>{
    controls.iter().filter(|control|(control.offer.capability==Capability::Read)==text).map(|control|control.offer.label.as_str()).collect()
}

/// Everything the window shows, to tell whether a press changed anything.
#[cfg(windows)]
fn shown(controls:&[Control])->Vec<(&str,Capability,Option<&str>)>{
    controls.iter().map(|control|(control.offer.label.as_str(),control.offer.capability,control.value.as_deref())).collect()
}

/// Offer at most 64 controls, keeping those the instruction could mean.
#[cfg(windows)]
fn offered<'a>(controls:&'a [Control],intent:&str)->Vec<&'a Control>{
    let words:BTreeSet<String>=intent.split(|c:char|!c.is_alphanumeric()).filter(|word|word.len()>2).map(str::to_lowercase).collect();
    let related=|control:&Control|control.offer.label.to_lowercase().split(|c:char|!c.is_alphanumeric()).any(|word|words.contains(word));
    let mut order:Vec<usize>=(0..controls.len()).collect();
    if controls.len()>64{
        order.sort_by_key(|&at|(!related(&controls[at]),controls[at].offer.capability==Capability::Read));
        order.truncate(64);
        order.sort_unstable();
    }
    order.into_iter().map(|at|&controls[at]).collect()
}

/// Wait until a press has shown its result and the window is quiet again.
#[cfg(windows)]
fn await_press(observe:&mut dyn FnMut()->Result<Vec<Control>>,before:&[Control],expect:Option<&str>,cancel:&Cancel)->Result<Vec<Control>>{
    let states=|controls:&[Control],text:&str|controls.iter().any(|control|[Some(control.offer.label.as_str()),control.value.as_deref()]
        .into_iter().flatten().any(|shown|shown.trim()==text||wording::states(shown,text)));
    ensure!(!expect.is_some_and(|text|states(before,text)),"the stated outcome was already shown before the press");
    let started=Instant::now();
    let mut last=observe()?;
    loop{
        cancel.check()?;
        std::thread::sleep(std::time::Duration::from_millis(120));
        let now=observe()?;
        let quiet=shown(&now)==shown(&last);
        last=now;
        let changed=shown(&last)!=shown(before);
        if quiet&&changed&&expect.is_none_or(|text|states(&last,text)){return Ok(last);}
        if started.elapsed()>=std::time::Duration::from_secs(5){
            match expect{
                Some(text)=>anyhow::bail!("the window does not show {text:?} as a result of the press"),
                None=>anyhow::bail!("the press changed nothing visible, so its outcome is unknown"),
            }
        }
    }
}

#[cfg(windows)]
fn delivery_of(contract:&super::coordinator::Acceptance)->Option<&str>{contract.delivery().and_then(|(_,requirement)|requirement.destination.as_deref())}

/// Compare every outcome that is still open against a fresh observation.
#[cfg(windows)]
fn confirm(verified:&mut [Checked],seal:bool,controls:&[Control],exec:&mut impl FnMut(&Action)->Result<Value>,objective:&Coordinator<'_>)->Result<()>{
    for done in verified.iter_mut().filter(|done|!done.sealed){
        let control=resolve(controls,&done.goal)?;
        ensure!(control.target==done.target&&value_of(exec,control)?==done.value,"final native outcome or target changed");
        done.sealed=seal;
        objective.verify(done.slot);
    }
    Ok(())
}

#[cfg(windows)]
fn value_of(exec:&mut impl FnMut(&Action)->Result<Value>,control:&Control)->Result<String>{
    match &control.target{
        Target::Picture=>anyhow::bail!("words in a picture are used only by Live"),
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
        let application=request.desktop.as_ref().context("desktop scope missing")?.label.clone();
        let context=[application.as_str(),window.name.as_str(),"window","app","application","document"];
        let intent=request.intent.as_str();
        let page_texts=|page:&mut super::Page<'_>|->Result<Vec<BrowserControl>>{
            Ok(serde_json::from_value((page.dispatch)(&BrowserAction::InspectControls{terms:vec![],values:false})?["controls"].clone())?)
        };
        let mut labels=Vec::new();
        if let Some(scope)=&request.browser{
            let page=page.as_deref_mut().context("no approved browser source")?;
            goal_agent::open_page(scope,page,&|prompt|objective.review(Permission::Observe,prompt))?;
            objective.review(Permission::Observe,"Inspect this approved browser source for visible text and verify it before any transfer?")?;
            labels=page_texts(page)?.into_iter().filter(|c|matches!(c.kind,ControlKind::Text)&&valid_label(&c.label))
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
        let mut verified:Vec<Checked>=Vec::new();
        let mut output=None;
        let mut acceptance=None;
        // What a plan amounts to, together with everything already done.
        let check=|contract:Option<&super::coordinator::Acceptance>,observed:&[Control],verified:&[Checked],goals:&[NativeGoal],follow_up:bool|->Result<()>{
            ensure!(verified.len()+goals.len()<=MAX_GOALS,"native objective total control budget");
            for goal in goals{
                if verified.iter().any(|prior|super::same_label(prior.goal.label(),goal.label())&&prior.goal.capability()==goal.capability()){
                    return Err(rejected(format!("{} was already handled",goal.label())));
                }
                let shown=observed.iter().any(|control|super::same_label(&control.offer.label,goal.label()));
                if !matches!(goal,NativeGoal::Read{..})&&(shown||!follow_up){resolve(observed,goal).map_err(rejected)?;}
            }
            let Some(contract)=contract else{return Ok(());};
            let all:Vec<&NativeGoal>=verified.iter().map(|done|&done.goal).chain(goals).collect();
            let acts:Vec<Act<'_>>=all.iter().filter_map(|goal|goal.act(intent)).collect();
            contract.check_plan(&acts,&labels_of(observed,false),&context,!follow_up&&contract.has_other())
        };
        loop{
            let document=observed.iter().filter(|c|c.offer.label=="Document text"&&c.offer.capability==Capability::Edit).count()==1;
            let local=(document&&verified.is_empty()&&request.browser.is_none()&&desktop_source.is_none()&&research.is_none())
                .then(||local_document_replacement(intent)).flatten();
            let local_destination=if let Some(transfer)=&research{
                let mut labels=observed.iter().filter(|control|control.offer.capability==Capability::Edit
                    &&if let Some(label)=transfer.approved_label{control.offer.label==label}
                       else if transfer.exact_label{goal_agent::names_output(intent,&control.offer.label)}
                       else{explicit_research_destination(intent,&control.offer.label)});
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
                    let contract=objective.semantic_contract(intent,super::coordinator::AcceptanceSurface::Native)?;
                    if objective.is_read_only(){
                        ensure!(contract.read_only(),"discovered stage requires more than an installed application read");
                    }
                    acceptance=Some(contract);
                }
                let read_only=acceptance.as_ref().is_some_and(|contract|contract.read_only());
                let rejection=std::cell::RefCell::new(None::<String>);
                let query_from=|observed:&[Control]|{
                    let document_only=documents&&observed.iter().any(|c|c.offer.label=="Document text")&&
                        request.browser.is_none()&&desktop_source.is_none();
                    NativeObjectiveQuery{intent:request.intent.clone(),application:application.clone(),
                        application_ready:bound.is_some(),read_only,
                        controls:offered(observed,intent).into_iter().filter(|c|!document_only||c.offer.label=="Document text")
                            .map(|c|c.offer.clone()).collect(),browser_text_labels:labels.clone(),desktop_source:source_offers.clone(),
                        public_research_ready:research.is_some(),verified_requirements:verified.iter().map(|done|done.goal.clone()).collect(),
                        rejected:rejection.borrow_mut().take()}
                };
                let seen=std::cell::RefCell::new(std::mem::take(&mut observed));
                let first=query_from(&seen.borrow());
                let fits=|plan:&NativeObjective|->Result<()>{
                    match plan{
                        NativeObjective::Controls{goals,follow_up} if research.is_none()=>check(acceptance.as_ref(),&seen.borrow(),&verified,goals,*follow_up),
                        NativeObjective::Satisfied{} if !verified.is_empty()=>check(acceptance.as_ref(),&seen.borrow(),&verified,&[],false),
                        _=>Ok(()),
                    }
                };
                let mut refresh=||->Result<NativeObjectiveQuery>{
                    let fresh=inventory(&mut exec,&window,epoch,hosted.as_ref(),documents)?;
                    println!("{}",json!({"event":"native_objective_replan","verified_requirements":verified.len(),
                        "reason":"pre_dispatch_planning_failure"}));
                    let query=query_from(&fresh);
                    seen.replace(fresh);
                    Ok(query)
                };
                let (_,plan)=planning.propose(first,Exchange{
                    disclose:&|query|objective.review(Permission::Disclose,&format!("Send the approved instruction and control labels to {}? {}",
                        crate::planner::planning_destination()?,crate::approval::display_json(query)?)),
                    retry:&||objective.review(Permission::Disclose,"No proposed native action was dispatched. Refresh the approved application and request one corrected plan?"),
                    refresh:Some(&mut refresh),
                    ask:&mut |query,_,profile|{
                        let plan=worker::native_objective_cloud(query,cancel,profile)?;
                        fits(&plan).inspect_err(|error|{
                            println!("{}",json!({"event":"objective_plan_rejected","reason":error.to_string()}));
                            *rejection.borrow_mut()=Some(error.to_string());
                        })?;
                        Ok(plan)
                    },
                    abstained:&|plan|matches!(plan,NativeObjective::Abstain{}),
                    // Structure only. A static label is named by its own text, so
                    // only controls that can change identify the application.
                    shape:Some(&|query|json!([query.controls.iter().filter(|offer|offer.capability!=Capability::Read)
                            .map(|offer|(offer.capability,&offer.label)).collect::<Vec<_>>(),
                        &query.browser_text_labels,query.desktop_source.as_ref().map(|source|&source.labels),
                        query.verified_requirements.iter().map(NativeGoal::label).collect::<Vec<_>>()])),
                    valid:&|_,plan|{plan.validate()?;fits(plan)},
                })?;
                observed=seen.into_inner();
                plan
            };
            if objective.is_read_only()||acceptance.as_ref().is_some_and(|contract|contract.read_only()){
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
            let answers=acceptance.as_ref().map(|contract|contract.answer_requirements()).unwrap_or_default();
            let delivery=acceptance.as_ref().and_then(|contract|contract.delivery().and_then(|(_,r)|r.destination.clone()));
            let (mut goals,follow_up)=match plan{
                NativeObjective::Controls{goals,follow_up}=>(goals,follow_up),
                NativeObjective::Satisfied{} if !verified.is_empty()=>{
                    objective.review(Permission::Observe,"Check the previously approved native outcomes and finish?")?;
                    break;
                }
                NativeObjective::Visual{query,witness,remote,row_label}=>{
                    ensure!(verified.is_empty()&&request.browser.is_none()&&desktop_source.is_none(),"visual objective requires its own single application effect");
                    ensure!(!observed.iter().any(|c|super::same_label(&c.offer.label,&query)&&c.offer.capability!=Capability::Read),
                        "native control exists; visual fallback refused");
                    if remote{
                        ensure!(std::env::var_os("OPENDIVE_BLOCK_VISUAL_UPLOAD").is_none(),"visual uploads disabled");
                    }
                    let binding=acceptance.as_ref().and_then(|contract|contract.effect_binding(&query,Some(&witness)));
                    // A click that covers its clause is accepted only if every word of the clause is explained.
                    let settled=if let Some((contract,_))=acceptance.as_ref().zip(binding){
                        let anchors=[context.as_slice(),row_label.as_deref().as_slice()].concat();
                        objective.settle(contract,&[Act{kind:Kind::Press,label:&query,value:Some(&witness)}],&labels_of(&observed,false),&anchors,true)?
                    }else{vec![]};
                    objective.progress(Progress::ActionProposed);
                    task.approve(&format!("Approve visual target and independent outcome witness? Confirm coverage of any displayed original requirement. {}",crate::approval::display_json(
                        &json!({"instruction":intent,"target":query,"witness":witness,"remote":remote,"row_label":row_label,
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
                    if let Some(contract)=&acceptance{objective.accept_evidence(contract,&settled)?;}
                    actions=1;
                    first_effect=Some(start.elapsed().as_micros());
                    return Ok(());
                }
                // Nothing in the window has the answer's name. Its text may still hold it.
                NativeObjective::Abstain{} if verified.is_empty()&&!planning.exhausted()&&!answers.is_empty()
                    &&acceptance.as_ref().is_some_and(|contract|!contract.has_other())
                    &&request.browser.is_none()&&desktop_source.is_none()&&research.is_none()=>(Vec::new(),false),
                _=>{
                    objective.unsupported();
                    anyhow::bail!("planner abstained; objective unsupported or ambiguous");
                },
            };
            // A read the planner named but the window does not is left to the final review.
            goals.retain(|goal|!matches!(goal,NativeGoal::Read{..})||resolve(&observed,goal).is_ok());
            if let Some(path)=delivery.as_deref().filter(|_|output.is_none()){
                // The approved delivery applies whether or not the planner repeated it.
                let mut sources=goals.iter_mut().filter_map(|goal|match goal{
                    NativeGoal::Read{output,..}|NativeGoal::EditDocument{output,..}=>Some(output),_=>None});
                if let (Some(only),None)=(sources.next(),sources.next()){only.get_or_insert_with(||path.to_owned());}
            }
            for (index,goal) in goals.iter().enumerate(){
                let Some(path)=goal.output() else{continue;};
                ensure!(output.is_none()&&goal_agent::names_output(intent,path),"invalid or repeated native objective output");
                ensure!(acceptance.is_none()||delivery.as_deref()==Some(path),"native objective output is outside its approved delivery requirement");
                output=Some((path.to_owned(),verified.len()+index));
            }
            objective.progress(Progress::ActionProposed);
            // Every word of the governing clauses is explained before anything changes.
            let changes:Vec<&NativeGoal>=goals.iter().filter(|goal|!matches!(goal,NativeGoal::Read{..})).collect();
            let acts:Vec<Act<'_>>=changes.iter().filter_map(|goal|goal.act(intent)).collect();
            let mut requirements=vec![None;changes.len()];
            if let Some(contract)=acceptance.as_ref().filter(|_|!changes.is_empty()){
                let all:Vec<Act<'_>>=verified.iter().map(|done|&done.goal).chain(&goals).filter_map(|goal|goal.act(intent)).collect();
                objective.settle(contract,&all,&labels_of(&observed,false),&context,!follow_up)?;
                requirements=contract.bind_effects(&acts).context("a change no longer matches the request")?.into_iter().map(|(_,requirement)|Some(requirement)).collect();
            }
            let targets:Option<Vec<Target>>=changes.iter().map(|goal|resolve(&observed,goal).ok().map(|control|control.target.clone())).collect();
            let detail:Vec<Value>=changes.iter().zip(&requirements).enumerate().map(|(index,(goal,requirement))|json!({"requirement":requirement,"effect":goal,
                "target":targets.as_ref().and_then(|all|match &all[index]{Target::Uia(target)|Target::DocumentValue(target)=>Some(target),_=>None})})).collect();
            // Text from a file, page or window is read later, so without the
            // instruction's own authority its exact write keeps a separate review.
            let stated=changes.iter().all(|goal|matches!(goal,NativeGoal::Fill{source:NativeSource::Literal{..},..}
                |NativeGoal::Checkbox{..}|NativeGoal::Select{..}|NativeGoal::Press{..}));
            let instructed=acceptance.is_some()&&targets.is_some()&&acts.len()==changes.len()&&objective.instructed(&acts,true)?;
            let batch=instructed||native_review&&acceptance.is_some()&&!changes.is_empty()&&targets.is_some()&&stated;
            if batch{
                if !instructed{task.approve(&format!("Authorize these exact changes in the selected Windows application? {}Review each action and its matching original requirement. {}",
                    objective.repeat_warning(&acts),crate::approval::display_json(&json!({"instruction":intent,"window":window,"process_created":epoch,"actions":detail}))?))?;}
            }else{
                let prompt=format!("Approve these Windows outcome requirements? {}Each exact mutation still needs approval. {}",
                    if changes.is_empty(){""}else{"Confirm that the listed changes together fully satisfy each matching original requirement. "},
                    crate::approval::display_json(&json!({"instruction":intent,"window":window,"process_created":epoch,"requirements":goals,"actions":detail}))?);
                if changes.is_empty(){objective.review(Permission::Interpret,&prompt)?;}else{task.approve(&prompt)?;}
            }
            for goal in &goals{
                let slot=objective.require(if matches!(goal,NativeGoal::Read{..}){Criterion::Answer}else{Criterion::ObservedOutcome});
                let reviewed=batch.then(||changes.iter().position(|change|std::ptr::eq(*change,goal))).flatten()
                    .and_then(|index|targets.as_ref().map(|all|&all[index]));
                let fresh=inventory(&mut exec,&window,epoch,hosted.as_ref(),documents)?;
                let control=resolve(&fresh,goal)?;
                ensure!(reviewed.is_none_or(|target|*target==control.target),"reviewed native target changed before dispatch");
                objective.progress(Progress::TargetIdentified);
                if matches!(control.target,Target::Document(_)|Target::DocumentValue(_)){
                    objective.review(Permission::Observe,"Read the selected native document for exact before-and-after verification?")?;
                }
                let before=value_of(&mut exec,control)?;
                let mut source_witness=None;
                let mut file_witness=None;
                let mut native_witness=None;
                let expected=match goal{
                    NativeGoal::Fill{source:NativeSource::PublicResearch{},..}=>{
                        let source=research.as_ref().context("no verified public research source")?;
                        source.expected.to_owned()
                    }
                    NativeGoal::Fill{source:NativeSource::Literal{value},..}=>value.clone(),
                    NativeGoal::Fill{source:NativeSource::Workspace{path},..}=>{
                        let scope=Workspace::open(workspace)?;
                        let read=Action::Read{path:path.clone()};
                        let file_policy=Policy{mode:Mode::TrustedWorkspace,desktop:false,cloud:false,cache:false};
                        ensure!(goal_agent::names_output(intent,path),"native source file is not named in the objective");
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
                        let page=page.as_deref_mut().context("no approved browser source")?;
                        let current=page_texts(page)?;
                        let mut found=current.iter().filter(|c|matches!(c.kind,ControlKind::Text)&&c.label==*label);
                        let element=found.next().context("approved browser source disappeared")?;
                        ensure!(found.next().is_none(),"approved browser source is ambiguous");
                        transfer_value(&element.text)?;
                        let read=BrowserAction::Read{id:element.selector.clone(),expected:element.text.clone()};
                        objective.review(Permission::Observe,&format!("Read exact browser text for the approved native destination? {}",
                            crate::approval::display_json(&json!({"label":label,"operation":read}))?))?;
                        (page.dispatch)(&read)?;
                        source_witness=Some(read);
                        element.text.clone()
                    }
                    NativeGoal::Fill{source:NativeSource::DesktopText{label},..}=>{
                        let scope=desktop_source.as_ref().context("no approved Windows source")?;
                        ensure!(source_offers.as_ref().is_some_and(|offer|offer.labels.iter().filter(|s|*s==label).count()==1),
                            "Windows source label was absent or ambiguous at planning");
                        let probe=NativeGoal::Read{label:label.clone(),output:None};
                        let controls=scope.controls(&mut exec,documents)?;
                        let source=resolve(&controls,&probe)?;
                        objective.review(Permission::Observe,&format!("Read this exact Windows source control for the approved destination? {}",
                            crate::approval::display_json(&json!({"source":scope.window,"label":label,"destination":window}))?))?;
                        let current=scope.controls(&mut exec,documents)?;
                        let live=resolve(&current,&probe)?;
                        ensure!(live.target==source.target,"Windows source control changed during approval");
                        let text=value_of(&mut exec,live)?;
                        transfer_value(&text)?;
                        native_witness=Some((scope,probe,live.target.clone()));
                        text
                    }
                    NativeGoal::EditDocument{edit,..}=>{
                        ensure!(matches!(control.target,Target::Document(_)|Target::DocumentValue(_)),
                            "requested edit is not bound to a document provider");
                        edit.apply(&before)?
                    }
                    NativeGoal::Checkbox{checked,..}=>if *checked{"1".into()}else{"0".into()},
                    NativeGoal::Select{..}=>"1".into(),
                    NativeGoal::Press{expect,..}=>expect.clone().unwrap_or_default(),
                    NativeGoal::Read{label,..}=>{
                        reads.push(json!({"label":label,"text":before}));
                        first_effect.get_or_insert_with(||start.elapsed().as_micros());
                        before.clone()
                    }
                };
                let press=matches!(goal,NativeGoal::Press{..});
                let adding=changes.iter().position(|change|std::ptr::eq(*change,goal)).and_then(|at|requirements[at])
                    .is_some_and(|requirement|matches!(goal,NativeGoal::Fill{..})&&wording::adds(&requirement.excerpt,goal.label()));
                ensure!(!adding||before.trim().is_empty()||before==expected,"{} already has text; say whether to replace it",goal.label());
                if press||before!=expected{
                    let action=match (goal,&control.target){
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
                        (NativeGoal::Press{..},Target::Uia(target))=>Action::DesktopUiaPress{target:target.clone(),how:Default::default()},
                        _=>anyhow::bail!("unsupported native mutation"),
                    };
                    let approval=if matches!(control.target,Target::DocumentValue(_)){
                        "Approve exact native action using the document text provider (formatting may change)?"
                    }else{"Approve exact native action?"};
                    if !batch{
                        task.approve(&format!("{approval} {}{}",goal.act(intent).as_ref().map_or("",|act|objective.repeat_warning(std::slice::from_ref(act))),
                            crate::approval::display_json(&action)?))?;
                    }else{
                        println!("{}",json!({"event":"native_action_authorized","action_sha256":hash(&serde_json::to_value(&action)?)?}));
                    }
                    objective.progress(Progress::ActionApproved);
                    let after_review=inventory(&mut exec,&window,epoch,hosted.as_ref(),documents)?;
                    let rechecked=resolve(&after_review,goal)?;
                    ensure!(rechecked.target==control.target&&value_of(&mut exec,rechecked)?==before,
                        "native control changed while approval was pending");
                    if let Some(read)=source_witness{(page.as_deref_mut().context("no approved browser source")?.dispatch)(&read)?;}
                    if let Some((scope,policy,read))=file_witness{
                        ensure!(worker::action(&scope,policy,&read,cancel)?["text"].as_str()==Some(expected.as_str()),
                            "approved source file changed before native dispatch");
                    }
                    if let Some((scope,probe,target))=native_witness{
                        let current=scope.controls(&mut exec,documents)?;
                        let live=resolve(&current,&probe)?;
                        ensure!(live.target==target&&value_of(&mut exec,live)?==expected,
                            "approved Windows source changed before native dispatch");
                    }
                    if let Some(source)=research.as_mut(){
                        ensure!((source.reread)()?==source.expected,
                            "public research changed before native dispatch");
                    }
                    if press{
                        // The press may replace what was filled in, so confirm that first.
                        confirm(&mut verified,true,&after_review,&mut exec,objective)?;
                        if let Some(act)=goal.act(intent){objective.note_press(&act)?;}
                    }
                    objective.recheck(page.as_deref_mut().map(|page|&mut *page.dispatch))?;
                    Coordinator::verified_mutation(Some(objective),||{
                        ensure!(exec(&action)?["verified"]==true,"native dispatch was not verified");
                        if let NativeGoal::Press{expect,label}=goal{
                            let after=await_press(&mut ||inventory(&mut exec,&window,epoch,hosted.as_ref(),documents),&after_review,expect.as_deref(),cancel)?;
                            let old:BTreeSet<_>=shown(&after_review).into_iter().collect();
                            let news:Vec<&str>=shown(&after).into_iter().filter(|item|!old.contains(item)).filter_map(|(label,_,value)|value.filter(|v|!v.is_empty()).or(Some(label))).take(8).collect();
                            println!("{}",json!({"event":"native_press_observed","label":label,"changed":true}));
                            let failure=news.iter().find(|text|goal_agent::reports_failure(text));
                            ensure!(expect.is_some()||failure.is_none(),"after pressing {label} the window reports a problem: {}",failure.unwrap_or(&""));
                            reads.push(json!({"pressed":label,"window_now_shows":news}));
                        }
                        Ok(())
                    })?;
                    actions+=1;
                    if request.learn{reusable.push(reusable_edit(&action));}
                    first_effect.get_or_insert_with(||start.elapsed().as_micros());
                }
                if press{objective.verify(slot);}
                verified.push(Checked{goal:goal.clone(),value:expected,target:control.target.clone(),slot,sealed:press});
                println!("{}",json!({"event":"native_objective_step_checked","requirements_checked":verified.len(),"verified_actions":actions}));
            }
            if research.is_some(){break;}
            observed=inventory(&mut exec,&window,epoch,hosted.as_ref(),documents)?;
            // The plan accounts for the whole request, or says that more must follow.
            if !follow_up{break;}
            println!("{}",json!({"event":"native_objective_replan","verified_requirements":verified.len()}));
        }
        // Give the application time to react before its outcome counts.
        if actions>0{
            let mut last=inventory(&mut exec,&window,epoch,hosted.as_ref(),documents)?;
            for _ in 0..8{
                cancel.check()?;
                std::thread::sleep(std::time::Duration::from_millis(150));
                let now=inventory(&mut exec,&window,epoch,hosted.as_ref(),documents)?;
                let quiet=shown(&now)==shown(&last);
                last=now;
                if quiet{break;}
            }
        }
        let final_state=inventory(&mut exec,&window,epoch,hosted.as_ref(),documents)?;
        confirm(&mut verified,false,&final_state,&mut exec,objective)?;
        if actions==0{
            if let Some(source)=research.as_mut(){
                ensure!((source.reread)()?==source.expected,"public research changed before final verification");
            }
        }
        reusable_complete=verified.len()==reusable.len();
        if let Some(contract)=acceptance.as_ref().filter(|_|research.is_none()&&!exact_local_objective){
            let done:Vec<Act<'_>>=verified.iter().filter_map(|done|done.goal.act(intent)).collect();
            let settled=objective.settle(contract,&done,&labels_of(&final_state,false),&context,contract.has_other())?;
            if !settled.is_empty(){objective.accept_evidence(contract,&settled)?;}
            let answers=contract.answer_requirements();
            if !answers.is_empty(){
                let read=|done:&&Checked|matches!(done.goal,NativeGoal::Read{..});
                let names:Vec<&str>=verified.iter().filter(read).map(|done|done.goal.label()).collect();
                let document=verified.iter().any(|done|read(&done)&&done.goal.label()=="Document text");
                let named=labels_of(&final_state,true);
                let mut accepted=Vec::new();
                let mut open:Vec<(u8,AcceptanceRequirement)>=Vec::new();
                for (id,requirement) in &answers{
                    let mut acts:Vec<Act<'_>>=names.iter().filter(|label|wording::names(&requirement.excerpt,label)).map(|label|Act{kind:Kind::Read,label,value:None}).collect();
                    if let Some(word)=document.then(||wording::document_word(&requirement.excerpt)).flatten(){acts.push(Act{kind:Kind::Read,label:word,value:None});}
                    match wording::account(&requirement.excerpt,&acts,&named,&context){
                        Reading::Full if !acts.is_empty()=>accepted.push(*id),
                        Reading::Missing(name) if !names.is_empty()=>anyhow::bail!("part of the question is not answered: {name}"),
                        _=>open.push((*id,requirement.clone())),
                    }
                }
                let mut extra:Option<Checked>=None;
                if !open.is_empty(){
                    // The wording is not fully explained by what was read. Ask for exact
                    // proof in the observed text instead of assuming the plan was right.
                    let mut observations=Vec::new();
                    for control in final_state.iter().filter(|c|c.offer.capability==Capability::Read){
                        let (Target::Uia(target),Some(text))=(&control.target,&control.value) else{continue;};
                        if !valid_label(text)||final_state.iter().filter(|other|other.offer.capability==Capability::Read
                            &&other.offer.label==control.offer.label).count()!=1{continue;}
                        let observation=Observation{role:Some(target.role),accessible_name:target.name.clone(),
                            automation_id:target.automation_id.clone(),..Observation::text(observations.len()+1,&control.offer.label,text)};
                        if [&observation.accessible_name,&observation.automation_id].iter()
                            .any(|value|value.len()>160||value.chars().any(char::is_control)){continue;}
                        observations.push(observation);
                        if observations.len()==32{break;}
                    }
                    let review=ReadReview{intent:intent.to_owned(),source:application.clone(),
                        proposed_labels:names.iter().filter(|label|**label!="Document text").take(4).map(|label|label.to_string()).collect(),
                        observations,requirements:open.clone()};
                    if review.validate().is_err()||planning.exhausted(){
                        objective.unsupported();
                        anyhow::bail!("the observed native controls do not establish the requested answer");
                    }
                    objective.review(Permission::Answer,&format!("Send the approved instruction and control labels with the exact short read-only observations to {}? {}",
                        crate::planner::planning_destination()?,crate::approval::display_json(&review)?))?;
                    planning.charge("read_review")?;
                    let reply=worker::read_review(&review,cancel)?;
                    let proven=review.resolve(&reply)?;
                    if proven.is_empty(){
                        objective.unsupported();
                        anyhow::bail!("the observed native controls do not establish the requested answer");
                    }
                    for (id,_) in &proven{
                        // Every value the question names must be part of its answer.
                        let clause=&open.iter().find(|(answer,_)|answer==id).context("unknown answer requirement")?.1.excerpt;
                        if let Some(missed)=named.iter().find(|name|wording::names(clause,name)&&!names.contains(name)&&!proven.values().any(|label|label==*name)){
                            anyhow::bail!("the answer does not cover {missed}");
                        }
                    }
                    // Only what proves an answer is reported, freshly reread.
                    let current=inventory(&mut exec,&window,epoch,hosted.as_ref(),documents)?;
                    for label in in_request_order(&proven){
                        let goal=NativeGoal::Read{label:label.to_owned(),output:None};
                        let (old,new)=(resolve(&final_state,&goal)?,resolve(&current,&goal)?);
                        ensure!(old.target==new.target&&old.value==new.value,"native read identity or text changed after semantic review");
                        let text=new.value.clone().context("missing native value")?;
                        if !reads.iter().any(|read:&Value|read["label"]==*label){reads.push(json!({"label":label,"text":text}));}
                        extra=Some(Checked{goal,value:text,target:new.target.clone(),slot:0,sealed:false});
                    }
                    if delivery_of(contract).is_some()&&output.is_none(){ensure!(proven.values().collect::<BTreeSet<_>>().len()==1,"a native text export requires one reviewed factual read");}
                    accepted.extend(proven.keys().copied());
                    // The proof rests on observed text, so it is never learned.
                    if let Some(memory)=objective.memory(){memory.forget();}
                }
                if let (Some(path),None,Some(extra))=(delivery_of(contract),&output,extra){
                    output=Some((path.to_owned(),verified.len()));
                    verified.push(extra);
                }
                if !accepted.is_empty(){
                    objective.review(Permission::Interpret,&format!("Confirm that these freshly reread values answer every approved Windows requirement? {}",
                        crate::approval::display_json(&json!({"requirements":answers,"matched_requirement_ids":accepted,"reads":reads}))?))?;
                    objective.accept_evidence(contract,&accepted)?;
                }
            }
        }
        if let Some((path,index))=output{
            let Checked{goal,value,target,..}=&verified[index];
            let slot=objective.require(Criterion::Delivery);
            goal_agent::save_verified_output(workspace,intent,&path,value,objective,||{
                let fresh=inventory(&mut exec,&window,epoch,hosted.as_ref(),documents)?;
                let control=resolve(&fresh,goal)?;
                ensure!(control.target==*target,"output source control changed");
                let text=value_of(&mut exec,control)?;
                objective.recheck(page.as_deref_mut().map(|page|&mut *page.dispatch))?;
                Ok(text)
            })?;
            objective.verify(slot);
            if let Some((contract,(id,_)))=acceptance.as_ref().and_then(|contract|contract.delivery().map(|delivery|(contract,delivery))){
                objective.accept_evidence(contract,&[id])?;
            }
        }
        if research.is_none(){
            for read in &reads{objective.read(read.clone());}
            if exact_local_objective{objective.accept_original();}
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
pub(super) fn observe_text(offer:&DesktopOffer,label:&str,cancel:&Cancel)->Result<String>{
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
        let mut matches=controls.iter().filter(|control|super::same_label(&control.offer.label,label)&&control.offer.capability!=Capability::Press);
        let control=matches.next().context("condition label is absent from the selected application")?;
        ensure!(matches.next().is_none()&&control.offer.capability!=Capability::Select,
            "condition label is ambiguous or has no text to compare");
        value_of(&mut exec,control)
    };
    let text=observe()?;
    ensure!(observe()?==text,"condition value changed while it was read");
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
    let activated=activate_application(&app_name,&|prompt|task.approve(prompt),cancel)?;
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
pub(super) fn activate_application(app_name:&str,approve:&dyn Fn(&str)->Result<()>,cancel:&Cancel)->Result<ActivatedApplication>{
    crate::app_identity::query_valid(app_name)?;
    let policy=Policy{mode:Mode::TrustedWorkspace,desktop:true,cloud:false,cache:false};
    let mut worker=worker::PersistentDesktop::start(policy,cancel)?;
    approve(&format!("Discover installed Windows applications matching this approved name? {}",
        crate::approval::display_json(&app_name)?))?;
    let observed=worker.action(&Action::DesktopAppCatalog{query:app_name.to_owned()},policy,cancel)?;
    ensure!(observed["verified"]==true&&observed["truncated"]==false,"incomplete installed application catalogue");
    let inventory:Vec<crate::app_identity::AppIdentity>=serde_json::from_value(observed["apps"].clone())?;
    let mut matches=inventory.into_iter().filter(|app|app.name.eq_ignore_ascii_case(app_name));
    let app=matches.next().context("no installed application has the exact requested name")?;
    ensure!(matches.next().is_none(),"installed application name is ambiguous");
    let (window,epoch,launched)=if let Some(scoped)=app.scoped_system_app(){
        let action=Action::DesktopLaunchScoped{app:scoped};
        approve(&format!("Launch this exact supervised Windows system application? {}",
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
        approve(&format!("Activate this exact Windows application? Windows may reuse an existing instance. {}",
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

/// The windows of one application, for Live. It follows a changed title and any
/// new window of the same process, and nothing else.
#[cfg(windows)]
pub(super) struct WindowSurface{
    cancel:Cancel,worker:Option<worker::PersistentDesktop>,
    place:Option<(Window,u64)>,known:BTreeSet<u64>,hosted:Option<HostedScope>,
    spots:Vec<Spot>,system:bool,
    /// Controls of the window that have no name, so that nobody can ask for them.
    nameless:usize,
    /// When Live last pressed something here. A window that comes up on its own is not followed.
    acted:Option<std::time::Instant>,
    /// The last step was watched to its end.
    settled:bool,
    /// The window that had the keyboard before a menu was opened.
    menu_from:Option<u64>,
    /// The window that had the keyboard before Live began, to give it back.
    keyboard:Option<u64>,
    /// The program behind the window, and the one that Live itself is run from.
    app:Option<super::app_access::App>,operator:Option<u32>,
    /// Choices of drop-downs that were opened, by control.
    loose:Option<String>,choices:std::collections::BTreeMap<String,Vec<String>>,_launched:Vec<ActivatedApplication>,
    /// Windows this session worked in, with the names they went by, oldest first.
    visited:Vec<(Window,u64,Vec<String>)>,said:String,
    /// Words found in a picture of a window, and what was seen after they were pressed.
    pictured:Vec<Pictured>,
    /// Windows of which pictures were allowed, and whether they may be sent.
    looked:std::collections::BTreeMap<(u64,u64),Option<super::picture::MaySend>>,
}
#[cfg(windows)]
struct Pictured{handle:u64,words:String,outcome:Option<String>,
    /// Found by how it looks. Words are simply read again when they are used.
    guess:Option<super::picture::Found>}
/// One control as Live sees it, and how to reach it.
#[cfg(windows)]
struct Spot{element:live::Element,target:Target,press:crate::semantic::UiaPress}
#[cfg(windows)]
impl WindowSurface{
    const POLICY:Policy=Policy{mode:Mode::TrustedWorkspace,desktop:true,cloud:false,cache:false};
    pub(super) fn new(selected:Option<crate::skills::DesktopWindow>,operator:Option<u32>,cancel:&Cancel)->Result<Self>{
        let mut surface=Self{app:None,operator,cancel:cancel.clone(),worker:None,place:None,known:BTreeSet::new(),hosted:None,spots:vec![],system:false,nameless:0,acted:None,settled:false,menu_from:None,keyboard:None,loose:None,choices:Default::default(),_launched:vec![],visited:vec![],said:String::new(),pictured:vec![],looked:Default::default()};
        if let Some(selected)=selected{
            let windows=surface.windows()?;
            let mut matching=windows.iter().filter(|w|w.pid==selected.pid&&w.class==selected.class&&w.name==selected.name);
            let window=matching.next().context("the selected window is no longer open")?.clone();
            ensure!(matching.next().is_none(),"the selected window is ambiguous");
            surface.enter(window,&windows)?;
        }
        Ok(surface)
    }
    fn run(&mut self,action:&Action)->Result<Value>{
        if self.worker.is_none(){self.worker=Some(worker::PersistentDesktop::start_live(Self::POLICY,&self.cancel)?);}
        let result=self.worker.as_mut().context("desktop worker missing")?.action(action,Self::POLICY,&self.cancel);
        // A failed worker is never reused, so a request cannot be replayed.
        if result.is_err(){self.worker=None;}
        result
    }
    fn windows(&mut self)->Result<Vec<Window>>{
        let observed=self.run(&Action::DesktopInspect)?;
        let snapshot:Snapshot=serde_json::from_value(json!({"windows":observed["windows"],"truncated":observed["truncated"]}))?;
        ensure!(!snapshot.truncated,"too many open windows to identify the application");
        Ok(snapshot.windows)
    }
    fn identify(&mut self,window:&Window)->Result<(u64,Option<HostedScope>)>{
        // Its own questions are answered by the user alone.
        ensure!(self.operator!=Some(window.pid),"Live does not use the window of OpenDive itself");
        let identity=self.run(&Action::DesktopWindowIdentity{window:window.clone()})?;
        ensure!(identity["verified"]==true&&identity["window"]==json!(window),"window identity changed");
        let epoch=identity["root_process_created"].as_u64().filter(|created|*created>0).context("missing window identity")?;
        // Programs that set up the computer itself. A change there always asks.
        let app=super::app_access::App::new(identity["app_id"].as_str(),identity["image_path"].as_str().context("missing program path")?,&window.name,&window.class);
        self.system=app.system();
        self.app=Some(app);
        // Windows shows nothing of such a program to others, and takes no steps from them.
        ensure!(identity["elevated"]!=true,"{:?} runs as administrator, and Windows does not let OpenDive use it",window.name);
        Ok((epoch,serde_json::from_value(identity["hosted"].clone())?))
    }
    fn enter(&mut self,window:Window,windows:&[Window])->Result<()>{
        // A minimised Store program has nothing in its frame until it is shown.
        let framed=window.class=="ApplicationFrameWindow";
        if framed{
            let created=crate::windows_edit::process(window.pid)?.1;
            let _=self.run(&Action::DesktopWindowRaise{window:window.clone(),process_created:created});
        }
        let started=std::time::Instant::now();
        let (epoch,hosted)=loop{
            match self.identify(&window){
                Err(_) if framed&&started.elapsed()<std::time::Duration::from_millis(2500)=>{self.cancel.check()?;std::thread::sleep(std::time::Duration::from_millis(100));}
                found=>break found?,
            }
        };
        self.known=windows.iter().map(|w|w.handle).filter(|handle|*handle!=window.handle).collect();
        self.note(&window,epoch,None);
        // What is covered may not be described. If this fails, the look itself decides.
        if !framed{let _=self.run(&Action::DesktopWindowRaise{window:window.clone(),process_created:epoch});}
        self.cancel.check()?;
        (self.place,self.hosted)=(Some((window,epoch)),hosted);
        Ok(())
    }
    /// Remember a window, and what it is called.
    fn note(&mut self,window:&Window,epoch:u64,name:Option<&str>){
        let mut names=self.visited.iter().position(|(known,created,_)|known.handle==window.handle&&known.pid==window.pid&&*created==epoch).map(|at|self.visited.remove(at).2).unwrap_or_default();
        // The title is chosen by whatever is open there, so it does not count as a name.
        for name in [self.app.as_ref().map(|app|app.name.as_str()),name].into_iter().flatten(){if !names.iter().any(|known|known==name){names.push(name.to_owned());}}
        self.visited.push((window.clone(),epoch,names));
        if self.visited.len()>16{self.visited.remove(0);}
    }
    /// The windows this session used that go by this name: those with exactly this name first,
    /// and the newest first of equals. Not the current one.
    fn recall(&self,name:&str)->Vec<(Window,u64,bool)>{
        let here=self.place.as_ref().map(|(window,_)|window.handle);
        let mut found:Vec<_>=self.visited.iter().rev().filter(|(window,_,_)|Some(window.handle)!=here).filter_map(|(window,epoch,names)|{
            let exact=names.iter().any(|known|known.eq_ignore_ascii_case(name));
            (exact||names.iter().any(|known|known.len()>name.len()&&wording::names(known,name))).then(||(window.clone(),*epoch,exact))
        }).collect();
        found.sort_by_key(|(_,_,exact)|!exact);
        found
    }
    /// The same by title. That is chosen by whatever is open there, so an installed program of this name comes first.
    fn recall_title(&mut self,name:&str)->Result<Vec<(Window,u64)>>{
        let here=self.place.as_ref().map(|(window,_)|window.handle);
        let found:Vec<_>=self.visited.iter().rev().filter(|(window,_,_)|Some(window.handle)!=here&&(titled(window,name)||wording::names(&window.name,name))).map(|(window,epoch,_)|(window.clone(),*epoch)).collect();
        if found.is_empty()||crate::app_identity::query_valid(name).is_err(){return Ok(found);}
        let observed=self.run(&Action::DesktopAppCatalog{query:name.to_owned()})?;
        let apps:Vec<crate::app_identity::AppIdentity>=serde_json::from_value(observed["apps"].clone())?;
        Ok(if observed["truncated"]!=true&&!apps.iter().any(|app|app.name.eq_ignore_ascii_case(name)||wording::names(&app.name,name)&&app.name.split_whitespace().count()<=name.split_whitespace().count()+1){found}else{vec![]})
    }
    /// Continue in a window that is open already. False if it is gone.
    fn turn_to(&mut self,wanted:&Window,epoch:Option<u64>)->Result<bool>{
        let windows=self.windows()?;
        let Some(window)=windows.iter().find(|w|w.handle==wanted.handle&&w.pid==wanted.pid&&w.class==wanted.class).cloned() else{return Ok(false);};
        self.enter(window,&windows)?;
        ensure!(epoch.is_none_or(|epoch|self.place.as_ref().is_some_and(|(_,created)|*created==epoch)),"the window now belongs to another program");
        Ok(true)
    }
    /// Of several windows, the one whose title the user said.
    fn meant(&self,name:&str,found:Vec<Window>)->Result<Window>{
        if let [only]=found.as_slice(){return Ok(only.clone());}
        // What every one of them is called tells none of them apart.
        let said:Vec<&Window>=found.iter().filter(|window|window.name.split(" - ").next().is_some_and(|title|!title.eq_ignore_ascii_case(name)&&wording::heard(&self.said,title.trim_end_matches(['*',' '])))).collect();
        if let [only]=said.as_slice(){return Ok((*only).clone());}
        Err(live::Several(name.to_owned()).into())
    }
    fn look(&mut self)->Result<()>{
        let Some((window,epoch))=self.place.clone() else{self.spots.clear();return Ok(());};
        let windows=self.windows()?;
        // Windows are listed front to back, so a dialog comes before its owner.
        let mut front=None;
        for one in &windows{
            if one.handle==window.handle{front=Some(one.clone());break;}
            // A hint that pops up is no window to work in.
            if one.pid!=window.pid||self.known.contains(&one.handle)||one.name.is_empty()||one.class.to_lowercase().contains("tooltip"){continue;}
            // The user may open another window of the same program meanwhile. Only a dialog, or what
            // a step of Live brought up, is where the work goes on.
            // A second main window of the same kind comes up while the step is watched, if it opened it.
            if !self.acted.is_some_and(|at|at.elapsed()<std::time::Duration::from_secs(4)&&!(self.settled&&(one.class==window.class||crate::windows_apps::idle_for()+std::time::Duration::from_millis(400)<at.elapsed())))&&!popup(one)&&!crate::windows_apps::belongs(one.handle,window.handle){self.known.insert(one.handle);continue;}
            // All Store programs share the process of their frames.
            if one.class=="ApplicationFrameWindow"{
                let used=self.app.as_ref().map(|app|app.id.clone());
                let other=self.run(&Action::DesktopWindowIdentity{window:one.clone()}).ok()
                    .and_then(|identity|Some(super::app_access::App::new(identity["app_id"].as_str(),identity["image_path"].as_str()?,"","").id));
                if other.is_none()||other!=used{self.known.insert(one.handle);continue;}
            }
            front=Some(one.clone());break;
        }
        let Some(front)=front else{
            // That can be the result of a step. Nothing is in use then.
            (self.place,self.hosted,self.app)=(None,None,None);
            self.spots.clear();
            return Err(live::Closed.into());
        };
        if front!=window{
            let (created,hosted)=self.identify(&front)?;
            ensure!(created==epoch,"the application was replaced by another process");
            (self.place,self.hosted)=(Some((front.clone(),epoch)),hosted);
        }
        let hosted=self.hosted.clone();
        self.spots=self.survey(&front,epoch,hosted)?;
        for Pictured{handle,words,outcome,..} in &self.pictured{
            if *handle!=front.handle||self.spots.iter().any(|spot|spot.element.sort!=live::Sort::Text&&spot.element.name.eq_ignore_ascii_case(words)){continue;}
            self.spots.push(Spot{element:live::Element{key:format!("{handle}|picture|{words}"),at:self.spots.len(),sort:live::Sort::Button,name:words.clone(),group:String::new(),value:outcome.clone(),
                on:None,options:vec![],open:None,partial:false,twin:false,technical:false,private:false,web:false,tab:false,home:String::new(),mark:String::new()},target:Target::Picture,press:Default::default()});
        }
        Ok(())
    }
    fn survey(&mut self,window:&Window,epoch:u64,hosted:Option<HostedScope>)->Result<Vec<Spot>>{
        use crate::semantic::UiaPress as Press;
        use live::Sort;
        let (root,created)=hosted.as_ref().map_or((window,epoch),|scope|(&scope.child,scope.child_created));
        let seen=self.run(&Action::DesktopUiaSurvey{window:root.clone(),hosted:hosted.clone()})?;
        ensure!(seen["verified"]==true&&seen["process_created"].as_u64()==Some(created),"native window process changed");
        let rows=seen["controls"].as_array().context("missing native controls")?.iter()
            .map(|row|{let target:UiaTarget=serde_json::from_value(row["target"].clone())?;target.validate()?;
                ensure!(target.root==*root&&target.process_created==created&&target.hosted==hosted,"foreign native control");Ok((target,row))}).collect::<Result<Vec<_>>>()?;
        // What a control is inside of, nearest first.
        let around=|target:&UiaTarget|{
            let path=target.tree_path.clone().unwrap_or_default();
            let mut outer:Vec<&UiaTarget>=rows.iter().map(|(other,_)|other).filter(|other|other.tree_path.as_ref().is_some_and(|other|other.len()<path.len()&&path.starts_with(other))).collect();
            outer.sort_by_key(|other|std::cmp::Reverse(other.tree_path.as_ref().map_or(0,Vec::len)));
            outer
        };
        let worded=|text:&str|text.chars().any(char::is_alphabetic)&&valid_label(text);
        self.nameless=0;
        let labelled:BTreeSet<&str>=rows.iter().filter(|(target,_)|target.role!=50020).map(|(target,_)|target.name.as_str()).collect();
        let framed=rows.iter().any(|(target,_)|target.role==50000&&target.name=="Minimize");
        let fields=rows.iter().filter(|(target,_)|matches!(target.role,50004|50030)).count();
        // Pages of sites. One that does not say where it comes from counts as one.
        let browser=window.class.starts_with("Chrome_")||window.class.starts_with("Mozilla");
        let sites:BTreeSet<Vec<i32>>=rows.iter().filter(|(target,row)|target.role==50030&&match row["text"].as_str().map(str::trim){Some(text) if text.contains(':')=>elsewhere(text)||["blob:","data:","about:blank","about:srcdoc","chrome-extension:","moz-extension:","extension:"].iter().any(|scheme|text.to_lowercase().starts_with(scheme)),_=>browser}).map(|(target,_)|target.runtime.clone()).collect();
        let (mut spots,mut nth)=(Vec::new(),std::collections::BTreeMap::new());
        let mut unread=vec![];
        for (target,row) in &rows{
            let outer=around(target);
            // What stands in the columns of an entry describes that entry. Its own name is
            // not a field: writing there would rename the thing itself.
            if matches!(target.role,50004|50020){if let Some(entry)=outer.iter().find(|other|matches!(other.role,50007|50024|50029)&&!other.name.is_empty()){
                let text=row["text"].as_str().unwrap_or_default();
                // Unless its name is being typed right now.
                if row["focused"]!=true&&(text==entry.name||row["writable"]!=true){
                    let entry=entry.tree_path.clone();
                    if text.is_empty()||rows.iter().any(|(other,_)|other.tree_path==entry&&other.name.contains(text)){continue;}
                    if let Some(spot)=spots.iter_mut().find(|spot:&&mut Spot|matches!(&spot.target,Target::Uia(target) if target.tree_path==entry)){
                        let details=spot.element.value.get_or_insert_with(String::new);
                        if details.chars().count()+text.chars().count()<160{if !details.is_empty(){details.push_str(", ");}details.extend(text.chars().filter(|c|!c.is_control()&&!matches!(c,'\u{200e}'|'\u{200f}'|'\u{202a}'..='\u{202e}')));}
                    }
                    continue;
                }
            }}
            let yes=|name:&str|row[name]==true;
            let mut open=row["open"].as_bool();
            // A command may show its shortcut behind a tab.
            let mut name=target.name.split('\t').next().unwrap_or_default().split(|c:char|c.is_control()).collect::<Vec<_>>().join(" ").trim().to_owned();
            let mut value=row["text"].as_str().map(str::to_owned);
            let (mut on,mut press)=(None,Press::Invoke);
            let mut technical=false;
            // The arrow and the open list belong to their drop-down, which reads them itself.
            if !matches!(target.role,50004|50020)&&outer.iter().any(|other|other.role==50003){continue;}
            let sort=match target.role{
                50004|50030 if yes("writable")=>Sort::Field,
                50004|50030 if yes("readable")=>{open=None;Sort::Text}
                50003=>{open=None;Sort::Choice}
                50002 if row["toggle"].is_boolean()=>{open=None;on=row["toggle"].as_bool();Sort::Switch}
                50013|50019 if row["selected"].is_boolean()=>{open=None;on=row["selected"].as_bool();Sort::Switch}
                50007|50024|50029 if row["selected"].is_boolean()||yes("invoke")=>{
                    on=row["selected"].as_bool();
                    if yes("invoke"){open=None;}else if let Some(open)=open{press=if open{Press::Close}else{Press::Open};}else{press=Press::Select;}
                    Sort::Item
                }
                50000 if row["toggle"].is_boolean()&&!yes("invoke")=>{open=None;on=row["toggle"].as_bool();press=Press::Toggle;Sort::Switch}
                50000 if open.is_some()&&!yes("invoke")=>{press=Press::Open;Sort::Button}
                50000|50031 if yes("invoke")=>{open=None;Sort::Button}
                50011 if open.is_some()=>{press=Press::Open;Sort::Menu}
                // A command with a check mark is a switch.
                50011 if row["toggle"].is_boolean()=>{on=row["toggle"].as_bool();press=if yes("invoke"){Press::Invoke}else{Press::Toggle};Sort::Switch}
                50011 if yes("invoke")=>Sort::Menu,
                50005 if yes("invoke")=>{open=None;Sort::Link}
                50020=>{
                    // Text inside a control repeats its name, and a caption repeats its field's.
                    if name.is_empty()||outer.iter().any(|other|other.name==target.name)||!worded(&target.automation_id)&&labelled.contains(target.name.as_str()){continue;}
                    name=if worded(&target.automation_id){technical=true;target.automation_id.clone()}else{String::new()};
                    Sort::Text
                }
                _ if row["scroll"].is_number()=>Sort::Area,
                _=>continue,
            };
            // The frame's own buttons close or resize the window. They are not the application's.
            if target.role==50000&&(matches!(target.automation_id.as_str(),"Minimize"|"Maximize"|"Restore"|"Close"|"Minimize-Restore"|"Maximize-Restore")
                ||framed&&matches!(name.as_str(),"Minimize"|"Maximize"|"Restore"|"Close")){continue;}
            let group=outer.iter().find(|other|!other.name.trim().is_empty()&&other.name!=target.name&&matches!(other.role,50008|50009|50018|50023|50026|50028|50036)).map(|other|other.name.trim().to_owned()).unwrap_or_default();
            if sort==Sort::Area{
                if name.is_empty(){name=group.clone();}
                let at=row["scroll"].as_f64().unwrap_or(-1.0);
                value=Some(if at<0.0{"more".into()}else{format!("{at:.1}% down")});
            }else if name.is_empty()&&matches!(target.role,50004|50030){name=if let Some(list)=outer.first().filter(|other|other.role==50003&&worded(&other.name)){list.name.clone()}else if row["focused"]==true&&outer.first().is_some_and(|other|matches!(other.role,50007|50008|50023|50024|50028|50029)){"Name being typed".into()}else if fields==1{"Document text".into()}else if worded(&target.automation_id){technical=true;target.automation_id.clone()}else{String::new()};}
            if name.is_empty()&&!matches!(sort,Sort::Text|Sort::Area|Sort::Field){self.nameless+=1;continue;}
            // Another tab or page may look the same. The page that holds a control is part of what it is.
            let page=outer.iter().rev().find(|other|other.role==50030).map(|page|format!("@{}",page.runtime.iter().map(i32::to_string).collect::<Vec<_>>().join("."))).unwrap_or_default();
            let base=format!("{}|{}|{}|{group}{page}|{name}",root.handle,target.role,target.automation_id);
            let count=nth.entry(base.clone()).or_insert(0usize);*count+=1;
            let key=format!("{base}|{count}");
            let options=self.choices.get(&key).cloned().unwrap_or_default();
            if yes("unread"){unread.push(spots.len());}
            let (web,tab)=(sites.contains(&target.runtime)||outer.iter().any(|other|sites.contains(&other.runtime)),target.role==50019&&sort==Sort::Switch);
            let target=target.clone();
            spots.push(Spot{element:live::Element{key,at:spots.len(),sort,name,group,value:value.filter(|_|matches!(sort,Sort::Field|Sort::Text|Sort::Choice|Sort::Area)),on,options,open,partial:false,twin:yes("twin"),technical,private:false,web,tab,home:String::new(),mark:String::new()},target:Target::Uia(target),press});
        }
        // Text beyond the length of one observation is read by itself.
        for at in unread{
            let Target::Uia(target)=spots[at].target.clone() else{continue;};
            let read=self.run(&Action::DesktopUiaReadText{target})?;
            ensure!(read["verified"]==true,"unverified document text");
            spots[at].element.value=Some(read["text"].as_str().context("missing document text")?.to_owned());
            spots[at].element.partial=read["complete"]!=true;
        }
        if hosted.is_none()&&!spots.iter().any(|spot|spot.element.sort==Sort::Field){self.native_document(window,epoch,&mut spots)?;}
        Ok(spots)
    }
    /// An editor that Windows reports only as a plain window.
    fn native_document(&mut self,window:&Window,epoch:u64,spots:&mut Vec<Spot>)->Result<()>{
        let Ok(observed)=self.run(&Action::DesktopNativeDocumentControls{window:window.clone()}) else{return Ok(());};
        ensure!(observed["verified"]==true,"unverified native document observation");
        let documents:Vec<NativeDocumentTarget>=serde_json::from_value(observed["controls"].clone())?;
        let [target]=documents.as_slice() else{return Ok(());};
        target.validate()?;
        ensure!(target.root==*window&&target.process_created==epoch,"foreign native document target");
        let read=self.run(&Action::DesktopNativeDocumentRead{target:target.clone()})?;
        ensure!(read["verified"]==true,"unverified document text");
        let sort=if target.read_only{live::Sort::Text}else{live::Sort::Field};
        spots.push(Spot{element:live::Element{key:format!("{}|document|{}",window.handle,target.handle),at:spots.len(),sort,name:"Document text".into(),group:String::new(),
            value:Some(read["text"].as_str().context("missing document text")?.to_owned()),on:None,options:vec![],open:None,twin:false,partial:read["truncated"]!=false,technical:false,private:false,web:false,tab:false,home:String::new(),mark:String::new()},
            target:Target::Document(target.clone()),press:Default::default()});
        Ok(())
    }
    /// Whether the window in use speaks of banking, payments or passwords right now.
    fn sensitive(&mut self)->Result<bool>{
        let handle=self.place.as_ref().map(|(window,_)|window.handle);
        let now=self.windows()?.into_iter().find(|window|Some(window.handle)==handle).context("the window was closed")?;
        self.identify(&now)?;
        Ok(self.app.as_ref().is_none_or(|app|app.delicate))
    }
    /// The current window as pictures need it: in front.
    fn framed(&mut self)->Result<(crate::visual_model::ImageRequest,u64)>{
        ensure!(self.hosted.is_none(),"pictures of this kind of application are not used");
        let (window,created)=self.place.clone().context("no window is open")?;
        let scope=crate::visual_model::ImageRequest{process_created:created,window,region:None};
        ensure!(self.run(&Action::DesktopVisualFront{request:scope.clone()})?["verified"]==true,"the window is not in front");
        let handle=scope.window.handle;
        Ok((scope,handle))
    }
    fn called(&mut self,name:&str){if let Some((window,epoch))=self.place.clone(){self.note(&window,epoch,Some(name));}}
    fn spot(&self,element:&live::Element)->Result<&Spot>{self.spots.get(element.at).filter(|spot|spot.element.key==element.key).context("stale control")}
}
#[cfg(windows)]
impl live::Surface for WindowSurface{
    fn place(&self)->String{self.place.as_ref().map_or_else(||"no application is open yet".into(),|(window,_)|format!("window {:?}",window.name))}
    fn loosely(&self)->Option<String>{self.loose.clone()}
    fn hidden(&self)->usize{self.nameless}
    fn title(&self)->Option<(u64,String)>{self.place.as_ref().map(|(window,_)|(window.handle,window.name.clone()))}
    fn can_open(&self)->bool{true}
    fn settled(&mut self){self.settled=true;}
    fn focus(&mut self,said:&str){self.said=said.to_owned();self.keyboard=self.keyboard.or_else(crate::windows_apps::keyboard);}
    fn can_spot(&self)->bool{self.place.is_some()&&self.hosted.is_none()}
    fn spot_words(&mut self,words:&str,ask:&dyn Fn(&str)->Result<()>)->Result<Result<()>>{
        use super::picture;
        let words=words.trim();
        let (window,created)=self.place.clone().context("no window is open")?;
        let handle=window.handle;
        let place=(handle,created);
        if !self.looked.contains_key(&place){
            let scope=crate::visual_model::ImageRequest{process_created:created,window,region:None};
            let first=format!("Live wants to look at a picture of this window to find {words:?}. Allow it? Reason for asking: Windows does not name this control. The picture is not saved and is first searched on this computer");
            let send=match picture::online_model().filter(|_|self.app.as_ref().is_some_and(|app|!app.delicate)){
                Some(model)=>{
                    let refused=std::cell::RefCell::new(None);
                    let answer=picture::MaySend::ask(&scope,&model,&|text|ask(&format!("{first}. {text}")).map_err(|error|{let text=error.to_string();*refused.borrow_mut()=Some(error);anyhow::anyhow!(text)}));
                    if let Some(error)=refused.into_inner(){return Err(error);}
                    Some(answer?)
                }
                None=>{ask(&format!("{first}. It does not leave it. {}",crate::approval::display_json(&json!({"where":live::Surface::place(self)}))?))?;None}
            };
            self.looked.insert(place,send);
        }
        Ok((||{
            let (scope,_)=self.framed()?;
            let guess=match picture::find(&mut |action|self.run(action),&picture::read_here,&scope,words){
                Ok(_)=>None,
                // A browser can have moved on to a page about money since it was allowed.
                Err(picture::Refusal::Missing) if self.looked.get(&place).is_some_and(Option::is_some)&&!self.sensitive()?=>{
                    self.cancel.check()?;
                    // Taken out for the time of the request, as both sides need this window.
                    let permission=self.looked.insert(place,None).flatten().context("missing permission")?;
                    let cancel=self.cancel.clone();
                    let found=picture::find_with_model(&mut |action|self.run(action),&mut |permission,frame,query|picture::send_to_model(permission,frame,query,&cancel),&permission,&scope,words);
                    self.looked.insert(place,Some(permission));
                    Some(found?)
                }
                Err(refusal)=>return Err(refusal.into()),
            };
            self.pictured.retain(|one|one.handle!=handle||one.words!=words);
            self.pictured.push(Pictured{handle,words:words.to_owned(),outcome:None,guess});
            Ok(())
        })())
    }
    fn doubtful(&self,element:&live::Element)->Option<String>{
        let one=self.pictured.iter().find(|one|element.key==format!("{}|picture|{}",one.handle,one.words))?;
        one.guess.as_ref().filter(|found|found.must_ask()).map(|found|match &found.name{
            Some(seen)=>format!("it was found only by how it looks, as {:?}",seen.untrusted().chars().take(80).collect::<String>()),
            None=>"it was found only by how it looks".into(),
        })
    }
    fn knows(&mut self,name:&str)->bool{!self.recall(name).is_empty()||self.recall_title(name).is_ok_and(|found|!found.is_empty())}
    fn revisit(&mut self,element:&live::Element)->Result<bool>{
        let handle=element.key.split('|').next().and_then(|handle|handle.parse::<u64>().ok());
        let here=|place:&Option<(Window,u64)>,hosted:&Option<HostedScope>|place.as_ref().is_some_and(|(window,_)|Some(window.handle)==handle)||hosted.as_ref().is_some_and(|scope|Some(scope.child.handle)==handle);
        if here(&self.place,&self.hosted){return Ok(true);}
        // A hosted program is listed by its frame, so each used window is tried.
        for (window,epoch,_) in self.visited.clone().into_iter().rev(){
            if Some(window.handle)!=handle&&window.class!="ApplicationFrameWindow"{continue;}
            if self.turn_to(&window,Some(epoch))?&&here(&self.place,&self.hosted){return Ok(true);}
        }
        Ok(false)
    }
    fn open(&mut self,name:&str,ask:&dyn Fn(&str)->Result<()>)->Result<()>{
        self.loose=None;
        // "Budget" is the window of that name, also if "Budget holidays" was used before.
        let named:BTreeSet<u64>=self.windows()?.iter().filter(|window|titled(window,name)&&self.operator!=Some(window.pid)).map(|window|window.handle).collect();
        let fits=|window:&Window|named.is_empty()||named.contains(&window.handle);
        for (window,epoch,exact) in self.recall(name){if (exact||fits(&window))&&self.turn_to(&window,Some(epoch))?{return Ok(());}}
        for (window,epoch) in self.recall_title(name)?{if fits(&window)&&self.turn_to(&window,Some(epoch))?{return Ok(());}}
        crate::app_identity::query_valid(name)?;
        ask(&format!("Look for this application among the open windows and in the Start menu? {}",crate::approval::display_json(&name)?))?;
        let observed=self.run(&Action::DesktopAppCatalog{query:name.to_owned()})?;
        ensure!(observed["verified"]==true,"the Start menu could not be read");
        let apps:Vec<crate::app_identity::AppIdentity>=serde_json::from_value(observed["apps"].clone())?;
        let programs:Vec<Option<String>>=serde_json::from_value(observed["programs"].clone())?;
        // "Chrome" is how people call Google Chrome, as long as nothing else fits.
        let exact:Vec<usize>=(0..apps.len()).filter(|&at|apps[at].name.eq_ignore_ascii_case(name)).collect();
        let close:Vec<usize>=(0..apps.len()).filter(|&at|programs[at].is_some()&&wording::names(&apps[at].name,name)&&apps[at].name.split_whitespace().count()<=name.split_whitespace().count()+1).collect();
        let chosen=match (exact.as_slice(),close.as_slice()){([only],_)|([],[only])=>Some(*only),([],_)=>None,_=>anyhow::bail!("more than one installed application is called {name}")};
        let program=chosen.and_then(|at|programs[at].clone());
        {
            let windows=self.windows()?;
            let here=self.place.as_ref().map(|(window,_)|window.handle);
            let mut found=vec![];
            let operator=self.operator;
            for window in windows.iter().filter(|w|!w.name.is_empty()&&w.class!="Windows.UI.Core.CoreWindow"&&Some(w.handle)!=here&&operator!=Some(w.pid)){
                let fits=match (&program,chosen){
                    (Some(path),_)=>self.run(&Action::DesktopWindowIdentity{window:window.clone()}).is_ok_and(|identity|identity["image_path"].as_str()==Some(path.as_str())),
                    (None,Some(at))=>self.run(&Action::DesktopWindowIdentity{window:window.clone()}).is_ok_and(|identity|identity["app_id"].as_str()==Some(apps[at].app_id.as_str())),
                    // Not an application: part of the title of an open window.
                    (None,None)=>titled(window,name)||wording::names(&window.name,name),
                }||window.class=="ApplicationFrameWindow"&&chosen.is_some_and(|at|apps[at].name==window.name)&&self.run(&Action::DesktopWindowIdentity{window:window.clone()}).is_err();
                if fits{found.push(window.clone());}
            }
            if chosen.is_none()&&found.iter().any(|window|titled(window,name)){found.retain(|window|titled(window,name));}
            // The window in use has exactly this name, and the others only contain it.
            else if chosen.is_none()&&self.place.as_ref().is_some_and(|(window,_)|titled(window,name)){return Ok(());}
            if !found.is_empty(){
                let window=self.meant(name,found)?;
                ensure!(self.turn_to(&window,None)?,"that window was closed");
                // A minimised Store program was known only by its title until now.
                ensure!(window.class!="ApplicationFrameWindow"||chosen.is_none_or(|at|self.app.as_ref().is_some_and(|app|app.id==format!("package:{}",apps[at].app_id))),"this window belongs to another program");
                self.loose=(chosen.is_none()&&!nearly_titled(&window,name)).then(||window.name.clone());
                self.called(name);return Ok(());
            }
        }
        if let (Some(at),Some(_))=(chosen,&program){
            let action=Action::DesktopAppOpen{app:apps[at].clone()};
            ask(&format!("Open this program from the Start menu? {}",crate::approval::display_json(&action)?))?;
            let opened=self.run(&action)?;
            ensure!(opened["verified"]==true,"the program did not open");
            let window:Window=serde_json::from_value(opened["scope_proposal"]["window"].clone())?;
            ensure!(self.turn_to(&window,opened["scope_proposal"]["root_process_created"].as_u64())?,"the opened window is no longer there");
            self.called(name);
            return Ok(());
        }
        let app=activate_application(name,ask,&self.cancel)?;
        let windows=self.windows()?;
        let window=windows.iter().find(|w|w.handle==app.window.handle&&w.pid==app.window.pid&&w.class==app.window.class)
            .context("the opened window is no longer there")?.clone();
        self.enter(window,&windows)?;
        ensure!(self.place.as_ref().is_some_and(|(_,epoch)|*epoch==app.epoch),"the opened application changed");
        self._launched.push(app);
        self.called(name);
        Ok(())
    }
    fn observe(&mut self)->Result<Vec<live::Element>>{
        // A title or dialog can change between two of the reads.
        let mut tries=0;
        while let Err(error)=self.look(){
            self.cancel.check()?;
            tries+=1;
            // A Store program lets go of its frame while it is minimised.
            if self.hosted.is_some()&&!error.is::<live::Closed>(){if let Some((window,epoch))=self.place.clone(){let _=self.turn_to(&window,Some(epoch));}}
            if tries>=4{return Err(error);}
            std::thread::sleep(std::time::Duration::from_millis(60));
        }
        Ok(self.spots.iter().map(|spot|spot.element.clone()).collect())
    }
    fn act(&mut self,element:&live::Element,what:&live::Do)->Result<()>{
        let spot=self.spot(element)?;
        if matches!(spot.target,Target::Picture){
            ensure!(*what==live::Do::Press,"this control cannot do that");
            // It is found again now. What was seen before the question may have moved.
            let (scope,handle)=self.framed()?;
            let at=self.pictured.iter().position(|one|one.handle==handle&&one.words==element.name).context("stale control")?;
            let mut one=self.pictured.remove(at);
            let guessed=one.guess.is_some();
            let found=match one.guess.take(){
                Some(found)=>found,
                None=>super::picture::find(&mut |action|self.run(action),&super::picture::read_here,&scope,&element.name)?,
            };
            // Finding it takes a while. What was said meanwhile comes first.
            ensure!(!crate::approval::inbox::waiting(),"you said something before it was pressed");
            let found=super::picture::press(&mut |action|self.run(action),&scope,found)?;
            let mut seen=super::picture::Difference::None;
            for _ in 0..8{
                self.cancel.check()?;
                std::thread::sleep(std::time::Duration::from_millis(80));
                seen=super::picture::difference(&mut |action|self.run(action),&scope,&found);
                if seen!=super::picture::Difference::None{break;}
            }
            // A window that opened or closed is seen by the next look itself.
            if matches!(seen,super::picture::Difference::Near|super::picture::Difference::Elsewhere){
                one.outcome=Some(format!("pressed {}. {}",if one.outcome.is_some(){"again"}else{"once"},seen.say()));
            }
            one.guess=guessed.then_some(found);
            self.pictured.push(one);
            return Ok(());
        }
        let before=element.value.clone().unwrap_or_default();
        let text=match what{live::Do::Set(text)=>text.clone(),live::Do::Append(text)=>live::joined(&before,text),live::Do::Swap(old,new)=>live::swapped(&before,old,new)?,_=>String::new()};
        // Windows text boxes break lines only at this pair.
        let text=if text.contains(['\n','\r']){text.replace("\r\n","\n").replace('\r',"\n").replace('\n',"\r\n")}else{text};
        let short=|text:&str|text.encode_utf16().count()<=2048&&!text.contains(['\n','\r']);
        let action=match (what,&spot.target){
            (live::Do::Set(_)|live::Do::Append(_)|live::Do::Swap(..),Target::Uia(target)|Target::DocumentValue(target))=>if target.role==50004&&target.native_handle.is_none()&&short(&before)&&short(&text){
                Action::DesktopUiaSetValue{target:target.clone(),expected:before,value:text,expected_after:None}
            }else{Action::DesktopUiaWriteText{target:target.clone(),expected:before,value:text}},
            (live::Do::Set(_)|live::Do::Append(_)|live::Do::Swap(..),Target::Document(target))=>Action::DesktopNativeDocumentReplace{target:target.clone(),expected:before,value:text,allow_format_loss:false},
            (live::Do::Turn(on),Target::Uia(target)) if target.role==50002=>Action::DesktopUiaToggle{target:target.clone(),expected:element.on==Some(true),value:*on},
            (live::Do::Turn(true),Target::Uia(target)) if matches!(target.role,50013|50019)=>Action::DesktopUiaSelect{target:target.clone()},
            (live::Do::Turn(true),Target::Uia(target)) if element.sort==live::Sort::Item=>Action::DesktopUiaPress{target:target.clone(),how:crate::semantic::UiaPress::Select},
            (live::Do::Turn(_),Target::Uia(target)) if spot.press==crate::semantic::UiaPress::Toggle||target.role==50011=>Action::DesktopUiaPress{target:target.clone(),how:spot.press},
            (live::Do::Choose(choice),Target::Uia(target))=>Action::DesktopUiaChoose{target:target.clone(),value:Some(choice.clone())},
            (live::Do::Enter,Target::Uia(target))=>Action::DesktopUiaPress{target:target.clone(),how:crate::semantic::UiaPress::Enter},
            (live::Do::Press,Target::Uia(target))=>Action::DesktopUiaPress{target:target.clone(),how:spot.press},
            _=>anyhow::bail!("this control cannot do that"),
        };
        let pid=self.place.as_ref().map(|(window,_)|window.pid);
        // An open menu takes every key, and closes when the keyboard goes elsewhere. So it waits
        // for a pause while the user types in another program, and the keyboard goes back after it.
        let menu=matches!(what,live::Do::Press)&&element.open.is_some();
        if menu&&crate::windows_apps::keyboard_of()!=pid{
            let started=std::time::Instant::now();
            while crate::windows_apps::idle_for()<std::time::Duration::from_millis(900){
                self.cancel.check()?;
                ensure!(!crate::approval::inbox::waiting(),"you said something before it was pressed");
                ensure!(started.elapsed()<std::time::Duration::from_secs(20),"you were typing in another program, so the menu was not opened");
                std::thread::sleep(std::time::Duration::from_millis(50));
            }
        }
        let now=crate::windows_apps::before_step();
        let chosen=!menu&&self.menu_from.is_some();
        let had=if menu{self.menu_from=self.menu_from.or(now);None}else{self.menu_from.take().or(now)};
        let done=self.run(&action);
        // Filling a box opens no window. One that comes up then is not the work of Live.
        (self.acted,self.settled)=(matches!(what,live::Do::Press|live::Do::Enter).then(std::time::Instant::now),false);
        if let Some(pid)=pid{crate::windows_apps::after_step(had,pid,self.operator,chosen);}
        done?;
        Ok(())
    }
    fn choices(&mut self,element:&live::Element)->Result<Vec<String>>{
        let Target::Uia(target)=self.spot(element)?.target.clone() else{anyhow::bail!("this control has no choices")};
        let read=self.run(&Action::DesktopUiaChoose{target,value:None})?;
        ensure!(read["verified"]==true,"unverified choices");
        let choices:Vec<String>=serde_json::from_value(read["choices"].clone())?;
        self.choices.insert(element.key.clone(),choices.clone());
        Ok(choices)
    }
    fn page(&mut self,area:&live::Element,to:live::Turn)->Result<()>{
        let Target::Uia(target)=self.spot(area)?.target.clone() else{anyhow::bail!("this place cannot be scrolled")};
        self.run(&Action::DesktopUiaPress{target,how:match to{live::Turn::Down=>crate::semantic::UiaPress::PageDown,live::Turn::Up=>crate::semantic::UiaPress::PageUp}})?;
        Ok(())
    }
    fn tidy(&mut self){
        // The outermost menu closes everything it opened.
        let open=|spot:&&Spot|spot.element.open==Some(true)&&spot.element.sort==live::Sort::Menu;
        // After a stop this still has a moment of its own.
        let stopped=self.cancel.check().is_err().then(||{self.worker=None;std::mem::take(&mut self.cancel)});
        if stopped.is_some()||self.spots.iter().any(|spot|open(&spot))||self.place.as_ref().is_some_and(|(window,_)|popup(window)){self.close_menus();}
        if let Some(stopped)=stopped{self.cancel=stopped;self.worker=None;}
        // The keyboard goes back to the program the user was in.
        if let (Some(before),Some((window,_)))=(self.keyboard.take(),&self.place){crate::windows_apps::give_back(before,window.pid);}
    }
    /// A page of a site that others run can read what is typed as it is typed.
    fn public(&self)->bool{
        self.spots.iter().any(|spot|matches!(&spot.target,Target::Uia(target)|Target::DocumentValue(target) if target.role==50030)&&spot.element.value.as_deref().is_some_and(elsewhere))
    }
    fn system(&self)->bool{self.system}
    fn app(&self)->Option<super::app_access::App>{self.app.clone()}
}
/// An address of a site that others run.
#[cfg(windows)]
fn elsewhere(value:&str)->bool{
    let value=value.trim().to_lowercase();
    value.strip_prefix("https://").or_else(||value.strip_prefix("http://")).is_some_and(|rest|{
        let host=rest.split(['/','?','#']).next().unwrap_or_default().rsplit('@').next().unwrap_or_default();
        let name=if host.starts_with('['){host}else{host.split(':').next().unwrap_or_default()};
        !matches!(name,"localhost"|"127.0.0.1")&&!name.starts_with("[::1]")&&!name.ends_with(".localhost")&&!name.ends_with(".test")
    })
}
/// Whether the title says exactly this, apart from the kind of file, the program and the mark for unsaved changes.
#[cfg(windows)]
fn titled(window:&Window,name:&str)->bool{
    let name=name.trim();
    let is=|title:&str|{let title=title.trim().trim_matches('*').trim();title.eq_ignore_ascii_case(name)||title.rsplit_once('.').is_some_and(|(title,kind)|kind.len()<=5&&!kind.contains(' ')&&title.eq_ignore_ascii_case(name))};
    if is(&window.name){return true;}
    let Some((title,program))=window.name.rsplit_once(" - ") else{return false;};
    // A folder shows its name alone, or before "File Explorer". "Budget - old" is no "Budget".
    if window.class=="CabinetWClass"&&!program.contains("Explorer"){return false;}
    // Edge names the profile as well.
    is(title)||program.contains("Edge")&&title.rsplit_once(" - ").is_some_and(|(title,_)|is(title))
}
/// "Budget 2026.xlsx - Excel" for "Budget", and a page that names its site: nothing else is meant by it.
/// "Budget holidays" may well be another document.
#[cfg(windows)]
fn nearly_titled(window:&Window,name:&str)->bool{
    if titled(window,name){return true;}
    let words=|text:&str|text.split(|c:char|!c.is_alphanumeric()).filter(|word|!word.is_empty()&&!word.chars().any(|c|c.is_ascii_digit())).map(str::to_lowercase).collect::<Vec<_>>();
    let title=window.name.rsplit_once(" - ").map_or(window.name.as_str(),|(title,_)|title);
    let stem=title.rsplit_once('.').filter(|(_,kind)|kind.len()<=5&&!kind.contains(' ')).map_or(title,|(stem,_)|stem);
    let page=window.class.starts_with("Chrome_WidgetWin")||window.class=="MozillaWindowClass";
    words(stem)==words(name)||page&&window.name.split([':','|','\u{2022}','\u{b7}']).flat_map(|part|part.split(" - ")).any(|part|words(part)==words(name))
}
#[cfg(windows)]
fn popup(window:&Window)->bool{let class=window.class.to_lowercase();class.contains("popup")||class.contains("flyout")||class=="#32768"}
#[cfg(windows)]
impl WindowSurface{
    fn close_menus(&mut self){
        let open=|spot:&&Spot|spot.element.open==Some(true)&&spot.element.sort==live::Sort::Menu;
        // The command that opened a menu may be in the window under it.
        if let Some((window,_))=self.place.clone().filter(|(window,_)|popup(window)){
            let under=self.visited.iter().rev().find(|(other,_,_)|other.pid==window.pid&&other.handle!=window.handle).map(|(other,epoch,_)|(other.clone(),*epoch));
            if let Some(under)=under{self.known.insert(window.handle);self.place=Some(under);}
        }
        if self.look().is_err(){return;}
        let first=self.spots.iter().filter(open).filter_map(|spot|match &spot.target{Target::Uia(target)=>Some(target.clone()),_=>None}).min_by_key(|target|target.tree_path.as_ref().map_or(0,Vec::len));
        if let Some(target)=first{let _=self.run(&Action::DesktopUiaPress{target,how:crate::semantic::UiaPress::Close});}
    }
}

#[cfg(test)]
mod tests{
    /// Prints what Live would show the model of one open window. It only reads.
    /// `OPENDIVE_LOOK_AT="title" cargo test looks_at_one_window -- --ignored --nocapture`
    #[cfg(windows)]
    #[test]
    #[ignore="needs an open window"]
    fn looks_at_one_window(){
        let title=std::env::var("OPENDIVE_LOOK_AT").unwrap();
        let window=crate::windows_discovery::inspect().unwrap().windows.into_iter().find(|window|window.name.contains(&title)).unwrap();
        let identity=crate::windows_apps::window_identity(&window).unwrap();
        let hosted:Option<HostedScope>=serde_json::from_value(identity["hosted"].clone()).unwrap();
        let started=std::time::Instant::now();
        let seen=crate::windows_uia::survey(hosted.as_ref().map_or(&window,|scope|&scope.child),hosted.as_ref()).unwrap();
        println!("omitted {} in {} ms",seen["omitted"],started.elapsed().as_millis());
        for row in seen["controls"].as_array().unwrap(){
            let target=&row["target"];
            println!("{} {:?} id={:?} {:?} {}",target["role"],target["name"].as_str().unwrap_or_default(),target["automation_id"].as_str().unwrap_or_default(),
                row["text"].as_str().unwrap_or_default().chars().take(30).collect::<String>(),
                ["unread","twin","writable","readable","toggle","selected","invoke","open","scroll"].iter().filter(|key|!row[**key].is_null()&&row[**key]!=false).map(|key|format!("{key}={}",row[*key])).collect::<Vec<_>>().join(" "));
        }
    }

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
            browser_text_labels:vec![],desktop_source:None,public_research_ready:false,verified_requirements:vec![],read_only:false,rejected:None,
        };
        let wire=serde_json::to_value(&request).unwrap();
        assert!(serde_json::from_value::<NativeObjectiveQuery>(wire).unwrap().application_ready());
        request.application_ready=false;
        assert!(serde_json::to_value(&request).unwrap().get("application_ready").is_none());
    }
}
