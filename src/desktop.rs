use crate::engine::{Action,Desktop};
use anyhow::{bail,Result};
use serde_json::Value;
pub struct NativeDesktop;
impl Desktop for NativeDesktop {
    fn execute(&mut self,action:&Action)->Result<Value>{
        #[cfg(target_os="linux")] {match action{
            Action::DesktopInspect=>crate::linux_atspi::inventory(),
            Action::DesktopObserve{pid,samples}=>crate::linux_atspi::observe(*pid,*samples),
            _=>bail!("desktop mutation or unsupported action disabled"),
        }}
        #[cfg(not(any(windows,target_os="linux")))] {let _=action;bail!("desktop adapter unavailable");}
        #[cfg(windows)] {
            if !matches!(action,Action::DesktopUiaIndexedSearch{..}){crate::windows_uia::invalidate_search_hint();}
            let write_scope=match action{
                Action::DesktopEditSelection{target,..}|Action::DesktopSetText{target,..}=>Some((&target.root,None)),
                Action::DesktopNativeDocumentReplace{target,..}=>Some((&target.root,None)),
                Action::DesktopLegacySelect{target}=>Some((&target.root,None)),
                Action::DesktopUiaTransition{target,..}|Action::DesktopUiaObservedTransition{target,..}|
                Action::DesktopUiaRevealGridCell{target,..}|Action::DesktopUiaSetValue{target,..}|
                Action::DesktopUiaToggle{target,..}|Action::DesktopUiaInvoke{target,..}|
                Action::DesktopUiaInvokeAppear{target,..}|Action::DesktopUiaInvokeDisappear{target,..}|
                Action::DesktopUiaSelect{target}|Action::DesktopUiaPress{target,..}|Action::DesktopUiaChoose{target,..}|
                Action::DesktopUiaWriteText{target,..}|Action::DesktopUiaExpand{target,..}=>Some((&target.root,target.hosted.as_ref())),
                _=>None,
            };
            if let Some((root,hosted))=write_scope{
                if let Some(scope)=hosted{
                    anyhow::ensure!(root==&scope.child,"hosted mutation root mismatch");
                    crate::windows_hosted::mutation_ready(scope)?;
                }else{
                    crate::windows_discovery::mutation_ready(root)?;
                }
            }
            match action{
                Action::DesktopInspect=>{
                    let snapshot=crate::windows_discovery::inspect()?;
                    Ok(serde_json::json!({"observation_complete":!snapshot.truncated,
                        "window_identity_verified":false,"effect_verified":false,"windows":snapshot.windows,
                        "truncated":snapshot.truncated,"adapter":"win32_read_only"}))
                }
                Action::DesktopClassicAppCatalog{query}=>crate::windows_classic::discover(query),
                Action::DesktopAppCatalog{query}=>crate::windows_apps::discover(query),
                Action::DesktopWindowIdentity{window}=>crate::windows_apps::window_identity(window),
                Action::DesktopAppActivate{app,allow_existing}=>crate::windows_apps::activate(app,*allow_existing),
                Action::DesktopWindowRaise{window,process_created}=>crate::windows_apps::raise(window,*process_created),
                Action::DesktopAppOpen{app}=>crate::windows_apps::open(app),
                Action::DesktopWindowGraph=>crate::windows_discovery::graph(),
                Action::DesktopEditControls{window}=>crate::windows_edit::observe(window),
                Action::DesktopEditSelection{target,expected,before,selection}=>crate::windows_edit::select_text(target,expected,*before,selection),
                Action::DesktopSetText{target,expected,value}=>crate::windows_edit::set_text(target,expected,value),
                Action::DesktopLaunchRegistered{app,sha256}=>crate::windows_launch::registered(app,sha256),
                Action::DesktopLaunchScoped{app}=>crate::windows_launch::launch(*app),
                Action::DesktopUiaExpand{target,expected,value,native_fast}=>crate::windows_uia::change(target,if native_fast.unwrap_or(false){6}else{5},if *expected{"1"}else{"0"},if *value{"1"}else{"0"},None),
                Action::DesktopScopedSelectionObserve{scope,role,name}=>crate::windows_uia::scoped_selection_observe(scope,*role,name),
                Action::DesktopSelectionObserve{window,role,name}=>crate::windows_uia::selection_observe(window,*role,name),
                Action::DesktopLegacyObserve{window,role,name}=>crate::windows_uia::legacy_observe(window,*role,name),
                Action::DesktopLegacySelect{target}=>crate::windows_uia::legacy_select(target),
                Action::DesktopUiaSelect{target}=>crate::windows_uia::change(target,4,"0","1",None),
                Action::DesktopUiaPress{target,how}=>crate::windows_uia::press(target,*how),
                Action::DesktopUiaSurvey{window,hosted}=>crate::windows_uia::survey(window,hosted.as_ref()),
                Action::DesktopUiaChoose{target,value}=>crate::windows_uia::choose(target,value.as_deref()),
                Action::DesktopUiaReadText{target}=>crate::windows_uia::read_text(target),
                Action::DesktopUiaWriteText{target,expected,value}=>crate::windows_uia::write_text(target,expected,value),
                Action::DesktopHostedDiscover{host}=>crate::windows_hosted::discover(host),
                Action::DesktopHostedObserve{scope}=>crate::windows_uia::observe_hosted(scope),
                Action::DesktopUiaTransition{target,change}=>crate::windows_uia::transition(target,change),
                Action::DesktopUiaObservedTransition{target,change}=>crate::windows_uia::observed_transition(target,change),
                Action::DesktopUiaRevealGridCell{target,row,column}=>crate::windows_uia::grid_cell(target,*row,*column,true),
                Action::DesktopUiaGridCell{target,row,column}=>crate::windows_uia::grid_cell(target,*row,*column,false),
                Action::DesktopUiaReadPattern{target,pattern}=>crate::windows_uia::read_pattern(target,*pattern),
                Action::DesktopUiaWatch{request}=>crate::windows_uia::watch(request),
                Action::DesktopUiaSearch{request}=>crate::windows_uia::search(request),
                Action::DesktopUiaIndexedSearch{request}=>crate::windows_uia::indexed_search(request),
                Action::DesktopUiaSearchBatch{request}=>crate::windows_uia::search_batch(request),
                Action::DesktopUiaFindPage{request,query}=>crate::uep_resolver::propose(&crate::windows_uia::page(request)?,query),
                Action::DesktopUiaPage{request}=>crate::windows_uia::page(request),
                Action::DesktopWindowPreview{request}=>crate::windows_uia::preview(request),
                Action::DesktopVisualDelta{request}=>crate::windows_uia::visual_delta(request),
                Action::DesktopVisualResolve{request}=>crate::windows_uia::visual_resolve(request),
                Action::DesktopVisualGround{request}=>crate::windows_uia::visual_ground(request),
                Action::DesktopVisualGroundBatch{requests}=>crate::windows_uia::visual_ground_batch(requests),
                Action::DesktopVisualReference{request}=>crate::windows_uia::visual_reference(request),
                Action::DesktopVisualModelImage{request}=>crate::windows_uia::visual_model_image(request),
                Action::DesktopVisualFrame{request}=>crate::windows_uia::visual_frame(request),
                Action::DesktopVisualFront{request}=>crate::windows_uia::visual_front(request),
                Action::DesktopVisualPress{request}=>crate::windows_uia::visual_press(request),
                Action::DesktopVisualClick{request}=>crate::windows_uia::visual_click(request),
                Action::DesktopVisualScroll{request}=>crate::windows_uia::visual_scroll(request),
                Action::DesktopVisualDrag{request}=>crate::windows_uia::visual_drag(request),
                Action::DesktopVisualType{request}=>crate::windows_uia::visual_type(request),
                Action::DesktopVisualFeatureWatch{request}=>crate::windows_uia::visual_feature_watch(request),
                Action::DesktopVisualWatch{request}=>crate::windows_uia::visual_watch(request),
                Action::DesktopVisualPrepare=>crate::windows_uia::visual_prepare(),
                Action::DesktopUiaVisualBounds{target}=>crate::windows_uia::visual_bounds(target),
                Action::DesktopUiaHit{target,x,y}=>crate::windows_uia::hit(target,*x,*y),
                Action::DesktopUiaCachedPage{request}=>crate::windows_uia::cached_page(request),
                Action::DesktopNativeDocumentControls{window}=>crate::windows_edit::document_controls(window),
                Action::DesktopNativeDocumentRead{target}=>crate::windows_edit::read_document(target),
                Action::DesktopNativeDocumentReplace{target,expected,value,allow_format_loss}=>crate::windows_edit::replace_document(target,expected,value,*allow_format_loss),
                Action::DesktopDocumentCandidates{request}=>crate::windows_uia::document_candidates(request),
                Action::DesktopUiaObserveNamed{window,role,name}=>crate::windows_uia::observe_named(window,*role,name),
                Action::DesktopUiaObserveRole{window,role}=>crate::windows_uia::observe_role(window,*role),
                Action::DesktopUiaObserve{window}=>crate::windows_uia::observe(window),
                Action::DesktopUiaSetValue{target,expected,value,expected_after}=>crate::windows_uia::change_verified(target,1,expected,value,expected_after.as_deref().unwrap_or(value),None),
                Action::DesktopUiaToggle{target,expected,value}=>crate::windows_uia::change(target,2,if *expected{"1"}else{"0"},if *value{"1"}else{"0"},None),
                Action::DesktopUiaInvokeAppear{target,witness_id,expected_name}=>crate::windows_uia::invoke_appear(target,witness_id,expected_name),
                Action::DesktopUiaInvokeDisappear{target,witness_id,expected_name}=>crate::windows_uia::invoke_disappear(target,witness_id,expected_name),
                Action::DesktopUiaInvoke{target,witness,expected,value}=>crate::windows_uia::change(target,3,expected,value,Some(witness)),
                Action::Launch{app}=>{
                    let _=app;
                    bail!("launch disabled until independent window readiness verification")
                }
                _=>bail!("unsupported desktop action")
            }
        }
    }
}
