use anyhow::{ensure, bail, Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{sync::{Arc, atomic::{AtomicBool, Ordering}}, time::Instant};
use crate::workspace::Workspace;

pub const MAX_STEPS: usize = 32;
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag="type", rename_all="snake_case", deny_unknown_fields)]
pub enum Action {
    List { path: String },
    Read { path: String },
    Exists { path: String },
    Mkdir { path: String },
    Create { path: String, text: String },
    DesktopInspect,
    DesktopAppCatalog { query:String },
    DesktopClassicAppCatalog { query:String },
    DesktopWindowIdentity { window:crate::semantic::Window },
    /// An ordinary program from the Start menu, opened the way a click there does.
    DesktopWindowRaise { window:crate::semantic::Window,process_created:u64 },
    DesktopAppOpen { app:crate::app_identity::AppIdentity },
    DesktopAppActivate { app:crate::app_identity::AppIdentity, allow_existing:bool },
    DesktopWindowGraph,
    DesktopObserve { pid:u32, samples:u8 },
    DesktopEditControls { window:crate::semantic::Window },
    DesktopEditSelection { target:crate::semantic::EditTarget, expected:String, before:[u16;2], selection:crate::semantic::EditSelection },
    DesktopSetText { target:crate::semantic::EditTarget, expected:String, value:String },
    DesktopScopedSelectionObserve { scope:crate::semantic::UiaPageRequest, role:i32, name:String },
    DesktopSelectionObserve { window:crate::semantic::Window, role:i32, name:String },
    DesktopLegacyObserve { window:crate::semantic::Window, role:i32, name:String },
    DesktopLegacySelect { target:crate::semantic::LegacySelectionTarget },
    DesktopUiaObserveNamed { window:crate::semantic::Window, role:i32, name:String },
    DesktopUiaObserveRole { window:crate::semantic::Window, role:i32 },
    DesktopUiaObserve { window:crate::semantic::Window },
    DesktopUiaPage { request:crate::semantic::UiaPageRequest },
    DesktopUiaCachedPage { request:crate::semantic::UiaPageRequest },
    DesktopNativeDocumentControls { window:crate::semantic::Window },
    DesktopNativeDocumentRead { target:crate::semantic::NativeDocumentTarget },
    DesktopNativeDocumentReplace { target:crate::semantic::NativeDocumentTarget, expected:String, value:String, allow_format_loss:bool },
    DesktopDocumentCandidates { request:crate::semantic::DocumentCandidatesRequest },
    DesktopUiaVisualBounds { target:crate::semantic::UiaTarget },
    DesktopUiaHit { target:crate::semantic::UiaTarget, x:i32, y:i32 },
    DesktopWindowPreview { request:crate::semantic::WindowPreviewRequest },
    DesktopVisualDelta { request:crate::semantic::WindowPreviewRequest },
    DesktopVisualResolve { request:crate::visual_grounding::VisualResolveRequest },
    DesktopVisualGround { request:crate::visual_grounding::VisualGroundRequest },
    DesktopVisualGroundBatch { requests:Vec<crate::visual_grounding::VisualGroundRequest> },
    DesktopVisualReference { request:crate::visual_reference::ReferenceRequest },
    DesktopVisualModelImage { request:crate::visual_model::ImageRequest },
    DesktopVisualFrame { request:crate::visual_model::ImageRequest },
    DesktopVisualFront { request:crate::visual_model::ImageRequest },
    DesktopVisualPress { request:crate::visual_grounding::VisualPressRequest },
    DesktopVisualClick { request:crate::visual_grounding::VisualClickRequest },
    DesktopVisualScroll { request:crate::visual_grounding::VisualScrollRequest },
    DesktopVisualDrag { request:crate::visual_grounding::VisualDragRequest },
    DesktopVisualType { request:crate::visual_grounding::VisualTypeRequest },
    DesktopVisualFeatureWatch { request:crate::visual_features::WatchRequest },
    DesktopVisualWatch { request:crate::visual_delta::VisualWatchRequest },
    DesktopVisualPrepare,
    DesktopUiaFindPage { request:crate::semantic::UiaPageRequest, query:crate::uep_resolver::Query },
    DesktopUiaSearch { request:crate::uep_resolver::SearchRequest },
    DesktopUiaIndexedSearch { request:crate::uep_resolver::SearchRequest },
    DesktopUiaSearchBatch { request:crate::uep_resolver::BatchRequest },
    DesktopUiaWatch { request:crate::semantic::UiaWatchRequest },
    DesktopUiaReadPattern { target:crate::semantic::UiaTarget, pattern:crate::semantic::UiaReadPattern },
    DesktopUiaRevealGridCell { target:crate::semantic::UiaTarget, row:u32, column:u32 },
    DesktopUiaGridCell { target:crate::semantic::UiaTarget, row:u32, column:u32 },
    DesktopUiaTransition { target:crate::semantic::UiaTarget, change:crate::semantic::UiaTransition },
    DesktopUiaObservedTransition { target:crate::semantic::UiaTarget, change:crate::semantic::UiaTransition },
    DesktopHostedDiscover { host:crate::semantic::Window },
    DesktopHostedObserve { scope:crate::semantic::HostedScope },
    DesktopUiaSetValue { target:crate::semantic::UiaTarget, expected:String, value:String, #[serde(default,skip_serializing_if="Option::is_none")] expected_after:Option<String> },
    DesktopUiaToggle { target:crate::semantic::UiaTarget, expected:bool, value:bool },
    DesktopUiaInvoke { target:crate::semantic::UiaTarget, witness:crate::semantic::UiaTarget, expected:String, value:String },
    DesktopUiaInvokeAppear { target:crate::semantic::UiaTarget, witness_id:String, expected_name:String },
    DesktopUiaInvokeDisappear { target:crate::semantic::UiaTarget, witness_id:String, expected_name:String },
    DesktopUiaSelect { target:crate::semantic::UiaTarget },
    /// Activate one button. The caller must observe the outcome itself.
    DesktopUiaPress { target:crate::semantic::UiaTarget, #[serde(default)] how:crate::semantic::UiaPress },
    DesktopUiaSurvey { window:crate::semantic::Window, #[serde(default,skip_serializing_if="Option::is_none")] hosted:Option<crate::semantic::HostedScope> },
    DesktopUiaChoose { target:crate::semantic::UiaTarget, #[serde(default,skip_serializing_if="Option::is_none")] value:Option<String> },
    DesktopUiaReadText { target:crate::semantic::UiaTarget },
    DesktopUiaWriteText { target:crate::semantic::UiaTarget, expected:String, value:String },
    DesktopUiaExpand { target:crate::semantic::UiaTarget, expected:bool, value:bool, #[serde(default,skip_serializing_if="Option::is_none")] native_fast:Option<bool> },
    DesktopLaunchRegistered { app:crate::app_identity::ClassicRegistration, sha256:String },
    DesktopLaunchScoped { app:ScopedApp },
    Launch { app: App },
}
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all="snake_case")]
pub enum App { Notepad, Calculator }
#[derive(Clone,Copy,Debug,Serialize,Deserialize,PartialEq,Eq)]
#[serde(rename_all="snake_case")]
pub enum ScopedApp{CharacterMap,WindowsVersion,Notepad,Calculator,Paint}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Plan { pub version: u8, pub steps: Vec<Action> }
enum ActionClass{
    WorkspaceObservation,
    WorkspaceMutation,
    PortableDesktopObservation,
    WindowsDesktopObservation,
    WindowsDesktopMutation,
    DisabledDesktopMutation,
}
impl Action {
    fn class(&self)->ActionClass{
        match self{
            Self::List{..}
            |Self::Read{..}
            |Self::Exists{..}=>ActionClass::WorkspaceObservation,
            Self::Mkdir{..}
            |Self::Create{..}=>ActionClass::WorkspaceMutation,
            Self::DesktopInspect
            |Self::DesktopObserve{..}=>ActionClass::PortableDesktopObservation,
            Self::DesktopAppCatalog{..}
            |Self::DesktopClassicAppCatalog{..}
            |Self::DesktopWindowIdentity{..}
            |Self::DesktopWindowGraph
            |Self::DesktopEditControls{..}
            |Self::DesktopScopedSelectionObserve{..}
            |Self::DesktopSelectionObserve{..}
            |Self::DesktopLegacyObserve{..}
            |Self::DesktopUiaObserveNamed{..}
            |Self::DesktopUiaObserveRole{..}
            |Self::DesktopUiaObserve{..}
            |Self::DesktopUiaSurvey{..}
            |Self::DesktopUiaReadText{..}
            |Self::DesktopUiaPage{..}
            |Self::DesktopUiaCachedPage{..}
            |Self::DesktopNativeDocumentControls{..}
            |Self::DesktopNativeDocumentRead{..}
            |Self::DesktopDocumentCandidates{..}
            |Self::DesktopUiaVisualBounds{..}
            |Self::DesktopUiaHit{..}
            |Self::DesktopWindowPreview{..}
            |Self::DesktopVisualDelta{..}
            |Self::DesktopVisualResolve{..}
            |Self::DesktopVisualGround{..}
            |Self::DesktopVisualGroundBatch{..}
            |Self::DesktopVisualReference{..}
            |Self::DesktopVisualModelImage{..}
            |Self::DesktopVisualFrame{..}
            |Self::DesktopVisualFeatureWatch{..}
            |Self::DesktopVisualWatch{..}
            |Self::DesktopVisualPrepare
            |Self::DesktopUiaFindPage{..}
            |Self::DesktopUiaSearch{..}
            |Self::DesktopUiaIndexedSearch{..}
            |Self::DesktopUiaSearchBatch{..}
            |Self::DesktopUiaWatch{..}
            |Self::DesktopUiaReadPattern{..}
            |Self::DesktopUiaGridCell{..}
            |Self::DesktopHostedDiscover{..}
            |Self::DesktopHostedObserve{..}=>ActionClass::WindowsDesktopObservation,
            Self::DesktopAppActivate{..}|Self::DesktopAppOpen{..}|Self::DesktopWindowRaise{..}
            |Self::DesktopEditSelection{..}
            |Self::DesktopSetText{..}
            |Self::DesktopLegacySelect{..}
            |Self::DesktopNativeDocumentReplace{..}
            |Self::DesktopVisualFront{..}
            |Self::DesktopVisualPress{..}
            |Self::DesktopVisualClick{..}
            |Self::DesktopVisualScroll{..}
            |Self::DesktopVisualDrag{..}
            |Self::DesktopVisualType{..}
            |Self::DesktopUiaRevealGridCell{..}
            |Self::DesktopUiaTransition{..}
            |Self::DesktopUiaObservedTransition{..}
            |Self::DesktopUiaSetValue{..}
            |Self::DesktopUiaToggle{..}
            |Self::DesktopUiaInvoke{..}
            |Self::DesktopUiaInvokeAppear{..}
            |Self::DesktopUiaInvokeDisappear{..}
            |Self::DesktopUiaSelect{..}
            |Self::DesktopUiaPress{..}
            |Self::DesktopUiaChoose{..}
            |Self::DesktopUiaWriteText{..}
            |Self::DesktopUiaExpand{..}
            |Self::DesktopLaunchRegistered{..}
            |Self::DesktopLaunchScoped{..}=>ActionClass::WindowsDesktopMutation,
            Self::Launch{..}=>ActionClass::DisabledDesktopMutation,
        }
    }
    pub(crate) fn verify_desktop_receipt(&self,value:&Value)->Result<()>{
        if matches!(self,Self::DesktopInspect){
            ensure!(value["observation_complete"]==true&&value["effect_verified"]==false
                &&value["window_identity_verified"]==false,"incomplete or invalid desktop inventory");
        }else{
            ensure!(value["verified"]==true,"desktop did not verify outcome");
        }
        Ok(())
    }
    pub fn writes(&self)->bool{
        matches!(self.class(),ActionClass::WorkspaceMutation|ActionClass::WindowsDesktopMutation|ActionClass::DisabledDesktopMutation)
    }
    pub fn desktop(&self)->bool{
        !matches!(self.class(),ActionClass::WorkspaceObservation|ActionClass::WorkspaceMutation)
    }
    pub(crate) fn persistent_desktop(&self)->bool{
        match self.class(){
            ActionClass::PortableDesktopObservation=>true,
            ActionClass::WindowsDesktopObservation|ActionClass::WindowsDesktopMutation=>cfg!(windows),
            _=>false,
        }
    }
    pub fn reusable(&self) -> bool { matches!(self, Self::List{..}|Self::Exists{..}) }
    pub fn path(&self) -> Option<&str> {
        match self {
            Self::List{path}|Self::Read{path}|Self::Exists{path}|Self::Mkdir{path}|Self::Create{path,..} => Some(path),
            _ => None,
        }
    }
}
impl Plan {
    pub fn validate(&self) -> Result<()> {
        ensure!(self.version == 1, "unsupported version");
        ensure!((1..=MAX_STEPS).contains(&self.steps.len()), "invalid action count");
        for a in &self.steps {
            if let Some(path) = a.path() { crate::workspace::validate_path(path)?; }
            if let Action::Create{text,..} = a { ensure!(text.len() <= crate::workspace::MAX_FILE_BYTES, "payload exceeds limit"); }
            if let Action::DesktopObserve{pid,samples}=a {ensure!(*pid>0&&(1..=crate::controls::MAX_SAMPLES).contains(samples),"invalid desktop observation scope");}
            if let Action::DesktopEditControls{window}=a {crate::semantic::Snapshot{windows:vec![window.clone()],truncated:false}.validate()?;}
            if let Action::DesktopEditSelection{target,expected,before,selection}=a {
                target.validate()?;
                let (x,y)=selection.from_selection(expected,*before)?;
                ensure!(before[0]<=before[1] && usize::from(before[1])<=expected.encode_utf16().count() && *before!=[x,y],"invalid or unchanged selection");
            }
            if let Action::DesktopSetText{target,expected,value}=a {target.validate()?;ensure!(expected!=value && [expected,value].iter().all(|s|s.encode_utf16().count()<=2048&&!s.contains('\0')),"invalid or unchanged text");}
            match a {
                Action::DesktopAppCatalog{query}|Action::DesktopClassicAppCatalog{query}=>crate::app_identity::query_valid(query)?,
                Action::DesktopWindowIdentity{window}=>crate::semantic::Snapshot{windows:vec![window.clone()],truncated:false}.validate()?,
                Action::DesktopLaunchRegistered{app,sha256}=>app.validate_launch(sha256)?,
                Action::DesktopWindowRaise{window,..}=>crate::semantic::Snapshot{windows:vec![window.clone()],truncated:false}.validate()?,
                Action::DesktopAppOpen{app}=>app.validate()?,
                Action::DesktopAppActivate{app,allow_existing}=>{app.packaged_id()?;ensure!(*allow_existing,"explicit reuse acknowledgement required");},
                Action::DesktopNativeDocumentControls{window}=>crate::semantic::Snapshot{windows:vec![window.clone()],truncated:false}.validate()?,
                Action::DesktopNativeDocumentRead{target}=>target.validate()?,
                Action::DesktopNativeDocumentReplace{target,expected,value,allow_format_loss}=>crate::semantic::validate_native_document_replace(target,expected,value,*allow_format_loss)?,
                Action::DesktopDocumentCandidates{request}=>request.validate()?,
                Action::DesktopHostedDiscover{host}=>{crate::semantic::Snapshot{windows:vec![host.clone()],truncated:false}.validate()?;ensure!(host.class=="ApplicationFrameWindow","not a supported host");},
                Action::DesktopHostedObserve{scope}=>scope.validate()?,
                Action::DesktopWindowPreview{request}|Action::DesktopVisualDelta{request}=>request.validate()?,
                Action::DesktopVisualResolve{request}=>request.validate()?,
                Action::DesktopVisualGround{request}=>request.validate()?,
                Action::DesktopVisualGroundBatch{requests}=>crate::visual_grounding::validate_ground_batch(requests)?,
                Action::DesktopVisualReference{request}=>request.validate()?,
                Action::DesktopVisualModelImage{request}=>request.validate()?,
                Action::DesktopVisualFrame{request}=>{request.validate()?;ensure!(request.region.is_none(),"visual click frame requires complete window");},
                Action::DesktopVisualFront{request}=>request.validate()?,
                Action::DesktopVisualPress{request}=>request.validate()?,
                Action::DesktopVisualClick{request}=>request.validate()?,
                Action::DesktopVisualScroll{request}=>request.validate()?,
                Action::DesktopVisualDrag{request}=>request.validate()?,
                Action::DesktopVisualType{request}=>request.validate()?,
                Action::DesktopVisualFeatureWatch{request}=>request.validate()?,
                Action::DesktopVisualWatch{request}=>request.validate()?,
                Action::DesktopUiaVisualBounds{target}=>crate::semantic::validate_hit(target,0,0)?,
                Action::DesktopUiaHit{target,x,y}=>crate::semantic::validate_hit(target,*x,*y)?,
                Action::DesktopUiaPage{request}|Action::DesktopUiaCachedPage{request}=>request.validate()?,
                Action::DesktopUiaSearch{request}=>request.validate()?,
                Action::DesktopUiaIndexedSearch{request}=>request.validate_indexed()?,
                Action::DesktopUiaSearchBatch{request}=>{request.requests()?;},
                Action::DesktopUiaFindPage{request,query}=>{request.validate()?;query.validate()?;},
                Action::DesktopUiaWatch{request}=>request.validate()?,
                Action::DesktopUiaRevealGridCell{target,row,column}|Action::DesktopUiaGridCell{target,row,column}=>crate::semantic::validate_grid_query(target,*row,*column)?,
                Action::DesktopUiaReadPattern{target,..}=>{target.validate()?;ensure!(target.tree_path.is_some(),"pattern read requires discovered path");},
                Action::DesktopUiaTransition{target,change}=>change.validate(target)?,
                Action::DesktopUiaObservedTransition{target,change}=>change.validate_observed(target)?,
                Action::DesktopScopedSelectionObserve{scope,role,name}=>{
                    scope.validate()?;
                    ensure!(scope.path.is_empty()&&scope.parent_runtime.is_empty()&&scope.hosted.is_none()&&scope.offset==0&&scope.limit==16,"selection negotiation requires exact unhosted window scope");
                    ensure!(matches!(*role,50007|50013|50019|50024|50029)&&!name.trim().is_empty()&&name.encode_utf16().count()<=256&&!name.chars().any(char::is_control),"invalid exact selection query");
                },
                Action::DesktopSelectionObserve{window,role,name}=>{
                    crate::semantic::Snapshot{windows:vec![window.clone()],truncated:false}.validate()?;
                    ensure!(matches!(*role,0|50007|50013|50019|50024|50029)&&!name.trim().is_empty()&&name.encode_utf16().count()<=256&&!name.chars().any(char::is_control),"invalid exact selection query");
                },
                Action::DesktopLegacyObserve{window,role,name}=>crate::semantic::LegacySelectionTarget::query(window,*role,name)?,
                Action::DesktopLegacySelect{target}=>target.validate()?,
                Action::DesktopUiaObserveNamed{window,role,name}=>{
                    ensure!(!name.trim().is_empty()&&name.encode_utf16().count()<=256&&!name.chars().any(char::is_control),"invalid exact label");
                    ensure!(matches!(*role,50000|50002|50003|50004|50007|50011|50013|50019|50020|50024|50029),"unsupported observation role");
                    crate::semantic::Snapshot{windows:vec![window.clone()],truncated:false}.validate()?;
                },
                Action::DesktopUiaObserveRole{window,role}=>{
                    ensure!(matches!(*role,50000|50002|50003|50004|50007|50011|50013|50019|50020|50024|50029|50030),"unsupported observation role");
                    crate::semantic::Snapshot{windows:vec![window.clone()],truncated:false}.validate()?;
                },
                Action::DesktopUiaObserve{window}=>crate::semantic::Snapshot{windows:vec![window.clone()],truncated:false}.validate()?,
                Action::DesktopUiaSetValue{target,expected,value,expected_after}=>{target.validate()?;crate::semantic::validate_uia_change(expected,expected_after.as_deref().unwrap_or(value))?;ensure!(value.encode_utf16().count()<=2048&&!value.contains('\0'),"invalid UIA input");},
                Action::DesktopUiaExpand{target,expected,value,native_fast}=>{
                    target.validate()?;
                    ensure!(expected!=value,"unchanged expansion");
                    let native_combo=target.role==50003&&target.native_handle.is_some();
                    ensure!(native_combo || (matches!(target.role,50003|50011)&&!native_fast.unwrap_or(false)),
                            "invalid provider expansion or native mode");
                },
                Action::DesktopUiaSelect{target}=>{target.validate()?;ensure!(matches!(target.role,50007|50013|50019|50024|50029),"not a selection item");},
                Action::DesktopUiaPress{target,how}=>how.validate(target)?,
                Action::DesktopUiaSurvey{window,hosted}=>{
                    crate::semantic::Snapshot{windows:vec![window.clone()],truncated:false}.validate()?;
                    if let Some(scope)=hosted{scope.validate()?;ensure!(scope.child==*window,"hosted survey root mismatch");}
                },
                Action::DesktopUiaChoose{target,value}=>{target.validate()?;ensure!(target.role==50003&&value.as_ref().is_none_or(|value|!value.is_empty()&&value.encode_utf16().count()<=256&&!value.contains('\0')),"invalid choice");},
                Action::DesktopUiaReadText{target}=>{target.validate()?;ensure!(matches!(target.role,50004|50030),"not a text field");},
                Action::DesktopUiaWriteText{target,expected,value}=>{target.validate()?;ensure!(matches!(target.role,50004|50030),"not a text field");crate::semantic::validate_long_text(expected,value)?;},
                Action::DesktopUiaToggle{target,expected,value}=>{target.validate()?;ensure!(expected!=value,"unchanged toggle");},
                Action::DesktopUiaInvokeAppear{target,witness_id,expected_name}=>{target.validate()?;crate::semantic::validate_appearance(target,witness_id,expected_name)?;},
                Action::DesktopUiaInvokeDisappear{target,witness_id,expected_name}=>{target.validate()?;crate::semantic::validate_disappearance(target,witness_id,expected_name)?;},
                Action::DesktopUiaInvoke{target,witness,expected,value}=>{target.validate()?;witness.validate()?;ensure!(target.root==witness.root&&target.hosted==witness.hosted&&target.process_created==witness.process_created&&target.runtime!=witness.runtime,"invalid witness scope");crate::semantic::validate_uia_change(expected,value)?;},
                _=>{}
            }
        }
        ensure!(serde_json::to_vec(self)?.len() <= 262144, "plan exceeds limit");
        Ok(())
    }
    pub fn reusable(&self) -> bool { self.steps.iter().all(Action::reusable) }
}
// A manual-reset event gives Windows supervisors a cancellation wakeup
// without changing the terminal atomic flag or the Linux signal handler.
#[cfg(windows)]
mod cancel_event {
    use std::{ffi::c_void,os::windows::io::{AsRawHandle,FromRawHandle,OwnedHandle}};
    use anyhow::{ensure,Result,Context};
    type H=*mut c_void;
    #[link(name="kernel32")] extern "system"{
        fn CreateEventW(attributes:*mut c_void,manual:i32,initial:i32,name:*const u16)->H;
        fn SetEvent(event:H)->i32;
        fn WaitForMultipleObjects(count:u32,handles:*const H,all:i32,ms:u32)->u32;
    }
    pub fn create()->Option<OwnedHandle>{
        let h=unsafe{CreateEventW(std::ptr::null_mut(),1,0,std::ptr::null())};
        if h.is_null(){None}else{Some(unsafe{OwnedHandle::from_raw_handle(h)})}
    }
    pub fn signal(event:&Option<OwnedHandle>){
        if let Some(h)=event{unsafe{SetEvent(h.as_raw_handle());}}
    }
    pub fn wait(event:&Option<OwnedHandle>,process:H,left:std::time::Duration)->Result<bool>{
        let event=event.as_ref().context("Windows cancellation event unavailable")?;
        // Cancellation wins if both handles are signalled.
        let handles=[event.as_raw_handle(),process];
        let ms=left.as_millis().max(1).min(u32::MAX as u128-1) as u32;
        match unsafe{WaitForMultipleObjects(2,handles.as_ptr(),0,ms)}{
            0=>anyhow::bail!("active worker cancelled; outcome uncertain"),
            1=>Ok(true),
            258=>Ok(false),
            _=>{ensure!(false,"worker/cancel wait failed: {}",std::io::Error::last_os_error());unreachable!()}
        }
    }
}
#[derive(Clone)]
pub struct Cancel {
    stopped:Arc<AtomicBool>,
    #[cfg(windows)]
    event:Arc<Option<std::os::windows::io::OwnedHandle>>,
    planning:Option<Arc<std::sync::Mutex<PlanningBudget>>>,
    // Finished operator waits, and the start of the current one.
    reviews:Arc<std::sync::Mutex<(std::time::Duration,Option<std::time::Instant>)>>,
}

pub(crate) struct Reviewing<'a>(&'a Cancel);
impl Drop for Reviewing<'_>{
    fn drop(&mut self){
        if let Ok(mut reviews)=self.0.reviews.lock(){
            if let Some(started)=reviews.1.take(){reviews.0+=started.elapsed();}
        }
    }
}

struct PlanningBudget {
    remaining:u8,
    attempts:u8,
    escalation:crate::planner::escalation::Budget,
    inference:Option<crate::planner::budget::Ledger>,
    inference_blocked:bool,
}

impl Default for Cancel{
    fn default()->Self{
        Self{stopped:Arc::new(AtomicBool::new(false)),#[cfg(windows)] event:Arc::new(cancel_event::create()),planning:None,reviews:Default::default()}
    }
}
// The Linux CLI signal handler performs only a lock-free atomic store.
// No background signal thread is needed, including during approval.
#[cfg(target_os="linux")]
static CLI_INTERRUPTED:AtomicBool=AtomicBool::new(false);
#[cfg(target_os="linux")]
extern "C" fn cli_interrupt(_:libc::c_int){CLI_INTERRUPTED.store(true,Ordering::SeqCst);}
#[cfg(windows)]
fn listen_operator_cancel(cancel:&Cancel)->Result<()>{
    use std::os::windows::{ffi::OsStrExt,io::{AsRawHandle,FromRawHandle,OwnedHandle}};
    let Some(name)=std::env::var_os("OPENDIVE_OPERATOR_CANCEL_EVENT") else{return Ok(())};
    let name=name.to_str().ok_or_else(||anyhow::anyhow!("invalid operator event encoding"))?;
    let nonce=name.strip_prefix(r"Local\OpenDiveOperator-").ok_or_else(||anyhow::anyhow!("invalid operator event name"))?;
    ensure!(nonce.len()==32&&nonce.bytes().all(|b|b.is_ascii_hexdigit()),"invalid operator event identifier");
    #[link(name="kernel32")]
    extern "system"{
        fn OpenEventW(access:u32,inherit:i32,name:*const u16)->*mut std::ffi::c_void;
        fn WaitForSingleObject(handle:*mut std::ffi::c_void,ms:u32)->u32;
    }
    let wide:Vec<_>=std::ffi::OsStr::new(name).encode_wide().chain(Some(0)).collect();
    let raw=unsafe{OpenEventW(0x00100000,0,wide.as_ptr())};
    ensure!(!raw.is_null(),"operator cancellation event unavailable");
    let event=unsafe{OwnedHandle::from_raw_handle(raw)};
    let cancel=cancel.clone();
    std::thread::Builder::new().name("operator-stop".into()).spawn(move||{
        let signal=unsafe{WaitForSingleObject(event.as_raw_handle(),u32::MAX)};
        if signal==0{cancel.stop();}
    })?;
    Ok(())
}

pub fn install_cli_signal_handler(cancel:&Cancel)->Result<()>{
    #[cfg(target_os="linux")]
    {
        let _=cancel;
        let mut sa:libc::sigaction=unsafe{std::mem::zeroed()};
        sa.sa_sigaction=cli_interrupt as *const () as usize;
        sa.sa_flags=0; // interrupt poll/read instead of restarting them
        ensure!(unsafe{libc::sigemptyset(&mut sa.sa_mask)}==0,"initialize signal mask");
        // An ordinary termination request stops like Ctrl+C, so workers are cleaned up.
        for signal in [libc::SIGINT,libc::SIGTERM]{
            ensure!(unsafe{libc::sigaction(signal,&sa,std::ptr::null_mut())}==0,"install signal handler: {}",std::io::Error::last_os_error());
        }
    }
    #[cfg(not(target_os="linux"))]
    {let signal=cancel.clone();ctrlc::set_handler(move||signal.stop())?;}
    #[cfg(windows)]
    listen_operator_cancel(cancel)?;
    Ok(())
}
impl Cancel {
    pub(crate) fn with_planning_limit(mut self,remaining:u8)->Result<Self>{
        self.planning=Some(Arc::new(std::sync::Mutex::new(PlanningBudget{
            remaining,attempts:0,inference_blocked:false,escalation:crate::planner::escalation::Budget::load()?,
            inference:crate::planner::budget::Limits::configured()?.map(crate::planner::budget::Ledger::new),
        })));
        Ok(self)
    }

    /// Mark a wait for the operator until the guard drops.
    pub(crate) fn reviewing(&self)->Reviewing<'_>{
        if let Ok(mut reviews)=self.reviews.lock(){reviews.1=Some(std::time::Instant::now());}
        Reviewing(self)
    }
    pub(crate) fn review_time(&self)->std::time::Duration{
        self.reviews.lock().map_or_else(|_|Default::default(),|reviews|reviews.0+reviews.1.map_or_else(Default::default,|started|started.elapsed()))
    }

    pub(crate) fn planning_available(&self,escalation:Option<u8>)->bool{
        self.planning.as_ref().is_none_or(|budget|budget.lock().is_ok_and(|budget|
            !budget.inference_blocked&&budget.remaining>0&&escalation.is_none_or(|failures|budget.escalation.available(failures).is_some())))
    }

    pub(crate) fn charge_planning(&self,escalated:bool)->Result<()>{
        use crate::planner::budget::Surface;
        self.charge_inference(if escalated{Surface::Escalation}else{Surface::Text})
    }

    pub(crate) fn charge_inference(&self,surface:crate::planner::budget::Surface)->Result<()>{
        use crate::planner::budget::Surface;
        self.check()?;
        if let Some(budget)=&self.planning{
            let mut budget=budget.lock().map_err(|_|anyhow::anyhow!("objective planning budget unavailable"))?;
            ensure!(!budget.inference_blocked,"inference stopped after provider budget violation");
            ensure!(budget.remaining>0,"objective-wide planning call budget exhausted");
            let profile=if matches!(surface,Surface::Escalation){
                Some(budget.escalation.available(u8::MAX).context("objective-wide reasoning escalation budget exhausted")?.0.clone())
            }else{None};
            if let Some(ledger)=&mut budget.inference{ledger.charge(surface,profile.as_ref())?;}
            if profile.is_some(){budget.escalation.reserve(u8::MAX).context("objective-wide escalation reserve changed")?;}
            budget.remaining-=1;
            budget.attempts+=1;
        }
        Ok(())
    }

    pub(crate) fn block_inference(&self){
        if let Some(budget)=&self.planning{
            if let Ok(mut budget)=budget.lock(){budget.inference_blocked=true;}
        }
    }

    pub(crate) fn inference_budget_summary(&self)->Option<Value>{
        self.planning.as_ref()?.lock().ok()?.inference.as_ref().map(crate::planner::budget::Ledger::summary)
    }

    pub(crate) fn planning_retry_available(&self)->bool{
        self.check().is_ok()&&self.planning.as_ref().is_none_or(|budget|
            budget.lock().is_ok_and(|budget|budget.remaining>0&&!budget.inference_blocked))
    }

    pub(crate) fn planning_attempts(&self)->u8{
        self.planning.as_ref().and_then(|budget|budget.lock().ok().map(|budget|budget.attempts)).unwrap_or(0)
    }

    pub fn stop(&self) {
        self.stopped.store(true, Ordering::SeqCst);
        #[cfg(windows)] cancel_event::signal(&self.event);
    }
    #[cfg(windows)]
    pub(crate) fn wait_process(&self,process:&std::process::Child,left:std::time::Duration)->Result<bool>{
        use std::os::windows::io::AsRawHandle;
        self.check()?;
        let exited=cancel_event::wait(&self.event,process.as_raw_handle(),left)?;
        self.check()?;Ok(exited)
    }
    pub fn check(&self) -> Result<()> {
        #[cfg(target_os="linux")]
        ensure!(!CLI_INTERRUPTED.load(Ordering::SeqCst),"cancelled");
        ensure!(!self.stopped.load(Ordering::SeqCst), "cancelled"); Ok(())
    }
}
#[derive(Debug, Serialize)]
pub struct Event {
    pub step: usize,
    pub route: &'static str,
    pub micros: u128,
    pub ok: bool,
    pub observation: Value,
}
pub trait Desktop {
    fn execute(&mut self, action: &Action) -> Result<Value>;
}
pub struct Engine<D> { pub workspace: Workspace, pub desktop: D, pub allow_desktop: bool, pub cancel: Cancel }
impl<D: Desktop> Engine<D> {
    pub fn run(&mut self, plan: &Plan, approve: impl FnMut(&Action)->Result<bool>, emit: impl FnMut(Event)) -> Result<()> {
        self.run_using(plan,approve,emit,|engine,a|engine.dispatch(a))
    }
    pub fn run_using(&mut self, plan:&Plan, mut approve:impl FnMut(&Action)->Result<bool>,mut emit:impl FnMut(Event),mut dispatch:impl FnMut(&mut Self,&Action)->Result<Value>)->Result<()> {
        plan.validate()?;
        for a in &plan.steps {
            ensure!(!a.desktop() || self.allow_desktop, "desktop disabled");
            ensure!(!matches!(a, Action::Launch{..}), "launch is disabled pending independent window verification");
        }
        for (i,a) in plan.steps.iter().enumerate() {
            self.cancel.check()?;
            ensure!(approve(a)?, "action declined");
            self.cancel.check()?;
            let t = Instant::now();
            let result = dispatch(self,a).and_then(|v|{self.cancel.check().map_err(|_|anyhow::anyhow!("cancelled after dispatch; outcome uncertain"))?;Ok(v)});
            let route = if a.desktop() {"desktop"} else {"filesystem"};
            match result {
                Ok(v) => emit(Event{step:i+1,route,micros:t.elapsed().as_micros(),ok:true,observation:v}),
                Err(e) => {
                    emit(Event{step:i+1,route,micros:t.elapsed().as_micros(),ok:false,observation:json!({"error":format!("{e:#}")})});
                    bail!("step {} failed; no automatic replay: {:#}",i+1,e)
                }
            }
        }
        Ok(())
    }
    fn dispatch(&mut self, a:&Action) -> Result<Value> {
        Ok(match a {
            Action::List{path} => {let report=self.workspace.list_report(path)?;json!({"entries":report.entries,"unsupported":report.unsupported})},
            Action::Read{path} => json!({"text":self.workspace.read(path)?}),
            Action::Exists{path} => json!({"exists":self.workspace.probe(path)?}),
            Action::Mkdir{path} => {self.workspace.mkdir(path)?;json!({"created":path})},
            Action::Create{path,text} => {self.workspace.create(path,text)?;json!({"created":path,"bytes":text.len()})},
            _ => {
                let v = self.desktop.execute(a)?;
                a.verify_desktop_receipt(&v)?;
                v
            }
        })
    }
}
