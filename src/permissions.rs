//! Broker-local consent. Never deserialize permissions from plans or observations.
//! Call only after policy preflight. Workers still validate every operation.
use crate::{engine::{Action, Cancel, ScopedApp}, semantic::{Window, UiaTransition}};
use anyhow::{ensure, Result};
use serde::Serialize;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag="permission", rename_all="snake_case")]
pub(crate) enum Scope {
    ObserveWindow { window: Window, process_created: u64 },
    ScrollWindow { window: Window, process_created: u64 },
    LaunchScoped { app: ScopedApp },
    ClickCheckbox { target: Box<crate::semantic::UiaTarget> },
    TypeExact { target: Box<crate::semantic::UiaTarget>, value: String },
    SetSlider { target: Box<crate::semantic::UiaTarget>, value: crate::semantic::UiaNumber },
    BrowserRead { origin: String },
    BrowserControl { origin: String, contract: serde_json::Value },
    BrowserNavigation { origin: String },
}

pub(crate) fn desktop(a: &Action) -> Option<Scope> {
    use Action::*;
    let observe = |w: &Window, t: u64| (t != 0).then(|| Scope::ObserveWindow {
        window: w.clone(), process_created: t
    });
    let page = |r: &crate::semantic::UiaPageRequest| {
        if r.hosted.is_some() { None } else { observe(&r.window, r.process_created) }
    };
    // Bind input to the full provider identity, never just the app or label.
    let pinned = |t: &crate::semantic::UiaTarget| t.validate().is_ok()
        && t.hosted.is_none() && t.tree_path.is_some() && !t.automation_id.trim().is_empty()
        && !t.automation_id.chars().any(char::is_control) && !t.name.chars().any(char::is_control);
    match a {
        DesktopUiaTransition { target, change: UiaTransition::Toggle { .. } }
            if target.role == 50002 && pinned(target) && !target.name.trim().is_empty() =>
            Some(Scope::ClickCheckbox { target: Box::new(target.clone()) }),
        DesktopUiaSetValue { target, value, expected_after: None, .. }
            if target.role == 50004 && pinned(target) && !value.is_empty()
                && value.len() <= 256 && !value.chars().any(char::is_control) =>
            Some(Scope::TypeExact { target: Box::new(target.clone()), value: value.clone() }),
        DesktopUiaTransition { target, change: UiaTransition::RangeValue { value, .. } }
            if target.role == 50015 && pinned(target) =>
            Some(Scope::SetSlider { target: Box::new(target.clone()), value: *value }),
        DesktopLaunchScoped { app } => Some(Scope::LaunchScoped { app: *app }),
        DesktopUiaSearch { request } | DesktopUiaIndexedSearch { request } => page(&request.root),
        DesktopUiaSearchBatch { request } => page(&request.root),
        DesktopUiaPage { request } | DesktopUiaCachedPage { request }
        | DesktopUiaFindPage { request, .. } | DesktopScopedSelectionObserve { scope: request, .. } => page(request),
        DesktopUiaWatch { request } if request.hosted.is_none() => observe(&request.window, request.process_created),
        DesktopUiaReadPattern { target, .. } | DesktopUiaGridCell { target, .. }
            if target.hosted.is_none() => observe(&target.root, target.process_created),
        DesktopDocumentCandidates { request } => observe(&request.window, request.process_created),
        DesktopNativeDocumentRead { target } => observe(&target.root, target.process_created),
        DesktopWindowPreview { request } | DesktopVisualDelta { request } => observe(&request.window, request.process_created),
        DesktopVisualFrame { request } => observe(&request.window, request.process_created),
        DesktopVisualGround { request } if request.native_target.as_ref().is_none_or(|t| t.hosted.is_none()) =>
            observe(&request.window, request.process_created),
        DesktopVisualResolve { request } if request.targets.iter().all(|t| t.hosted.is_none()) =>
            observe(&request.window, request.process_created),
        DesktopUiaTransition { target, change } | DesktopUiaObservedTransition { target, change }
            if target.hosted.is_none() && target.process_created != 0 &&
                matches!(change, UiaTransition::HorizontalScroll { .. } | UiaTransition::VerticalScroll { .. }) =>
            Some(Scope::ScrollWindow { window: target.root.clone(), process_created: target.process_created }),
        // A click, wheel event or text edit can submit, execute, or change a value.
        // Unknown effects, model images and unpinned targets require exact consent.
        _ => None,
    }
}

// Private broker-to-worker instruction. No plan may supply a pin mode.
#[derive(Clone,Copy,Serialize)]
#[serde(rename_all="snake_case")]
pub(crate) enum PinMode { Exact, Bind, Reuse }

#[derive(Default)]
pub(crate) struct Session(Vec<Scope>);

#[derive(Debug)]
pub(crate) struct Declined;
impl std::fmt::Display for Declined {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("action declined")
    }
}
impl std::error::Error for Declined {}

impl Session {
    pub(crate) fn revoke(&mut self) { self.0.clear(); }

    pub(crate) fn authorize(
        &mut self, scope: Option<Scope>, step: usize, action: &impl Serialize, cancel: &Cancel,
        mut emit: impl FnMut(serde_json::Value) -> Result<()>,
        read: impl FnOnce() -> Result<Vec<u8>>,
    ) -> Result<PinMode> {
        use serde_json::json;
        let control=matches!(&scope,Some(Scope::BrowserControl{..}));
        let mut pin=PinMode::Exact;
        cancel.check()?;
        let mut event = json!({"approval_required":true,"step":step,"action":action});
        if let Some(s) = &scope {
            if self.0.contains(s) {
                emit(json!({"permission_used":s,"step":step,"action":action}))?;
                cancel.check()?;
                return Ok(if control {PinMode::Reuse} else {PinMode::Exact});
            }
            event["session_option"] = json!(s);
        }
        emit(event)?;
        let answer = read()?;
        cancel.check()?;
        match std::str::from_utf8(&answer)?.trim() {
            "y" => (),
            "session" => {
                let s = scope.ok_or_else(|| anyhow::anyhow!("exact action approval required"))?;
                ensure!(self.0.len() < crate::engine::MAX_STEPS, "permission budget exhausted");
                self.0.push(s);
                if control {pin=PinMode::Bind;}
            }
            _ => return Err(Declined.into()),
        }
        cancel.check()?;
        Ok(pin)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn page(pid:u32, created:u64) -> Action {
        Action::DesktopUiaPage { request: crate::semantic::UiaPageRequest {
            window: Window { handle:11, pid, class:"Editor".into(), name:"session".into() },
            process_created:created, hosted:None, path:vec![], parent_runtime:vec![], offset:0, limit:8
        }}
    }

    #[test]
    fn reuse_only_inside_granted_process_lifetime() {
        let mut grants = Session::default();
        let cancel = Cancel::default();
        let a = page(7, 10);
        let scope = desktop(&a).unwrap();
        grants.authorize(Some(scope.clone()),1,&a,&cancel,|v|{
            assert_eq!(v["session_option"]["permission"],"observe_window");
            Ok(())
        },|| Ok(b"session".to_vec())).unwrap();
        grants.authorize(Some(scope.clone()),2,&a,&cancel,|v|{
            assert!(v.get("permission_used").is_some());
            Ok(())
        },|| panic!("redundant approval")).unwrap();
        for other in [page(7,11),page(8,10),Action::DesktopInspect,
                      Action::DesktopLaunchScoped{app:ScopedApp::Paint}] {
            assert!(grants.authorize(desktop(&other),3,&other,&cancel,|_|Ok(()),||Ok(b"n".to_vec())).is_err());
        }
        grants.revoke();
        assert!(grants.authorize(Some(scope),4,&a,&cancel,|_|Ok(()),||Ok(vec![])).is_err());
    }

    #[test]
    fn exact_replies_and_cancellation_never_grant() {
        let mut grants=Session::default();
        let cancel=Cancel::default();
        let a=page(1,2);
        grants.authorize(desktop(&a),1,&a,&cancel,|_|Ok(()),||Ok(b"y".to_vec())).unwrap();
        assert!(grants.authorize(None,2,&a,&cancel,|_|Ok(()),||Ok(b"session".to_vec())).is_err());
        assert!(grants.authorize(desktop(&a),3,&a,&cancel,|_|Ok(()),||{
            cancel.stop();
            Ok(b"session".to_vec())
        }).is_err());
        assert!(grants.0.is_empty());
    }

    #[test]
    fn scroll_does_not_authorize_other_control_effects() {
        use crate::semantic::UiaTarget;
        let Action::DesktopUiaPage { request } = page(7,10) else { unreachable!() };
        let target = UiaTarget {
            root: request.window, process_created:10, runtime:vec![42], role:50003,
            tree_path:Some(vec![1]), hosted:None, native_handle:None,
            selection_container_handle:None, name:"Control".into(), automation_id:"control".into()
        };
        let expected=0.0.try_into().unwrap();
        let value=50.0.try_into().unwrap();
        let transition=|change| desktop(&Action::DesktopUiaTransition {target:target.clone(),change});
        assert!(matches!(transition(UiaTransition::VerticalScroll{expected,value}),Some(Scope::ScrollWindow{..})));
        assert!(transition(UiaTransition::RangeValue{expected,value}).is_none());
        assert!(transition(UiaTransition::Toggle{expected:false,value:true}).is_none());
        assert!(desktop(&Action::DesktopUiaSetValue{target,expected:"".into(),value:"text".into(),expected_after:None}).is_none());
    }

    #[test]
    fn control_permissions_bind_operation_value_and_provider_identity() {
        let Action::DesktopUiaPage { request } = page(7,10) else { unreachable!() };
        let mut t = crate::semantic::UiaTarget {
            root:request.window,process_created:10,runtime:vec![1],role:50004,tree_path:Some(vec![0]),
            hosted:None,native_handle:None,selection_container_handle:None,name:"Name".into(),automation_id:"21".into()
        };
        let text=|target,value:&str| desktop(&Action::DesktopUiaSetValue{
            target,expected:String::new(),value:value.into(),expected_after:None});
        let allowed=text(t.clone(),"draft");
        assert!(allowed.is_some());
        assert_ne!(allowed,text(t.clone(),"different"));
        assert!(text(t.clone(),"draft\n").is_none());
        t.runtime.push(2);
        assert_ne!(allowed,text(t.clone(),"draft"));
        t.role=50002;
        let toggle=|target| desktop(&Action::DesktopUiaTransition{target,change:UiaTransition::Toggle{expected:false,value:true}});
        assert!(matches!(toggle(t.clone()),Some(Scope::ClickCheckbox{..})));
        t.role=50000;
        assert!(toggle(t.clone()).is_none());
        t.role=50015;
        let slider=|v:f64| desktop(&Action::DesktopUiaTransition{target:t.clone(),change:UiaTransition::RangeValue{
            expected:0.0.try_into().unwrap(),value:v.try_into().unwrap()}});
        assert!(slider(5.).is_some());
        assert_ne!(slider(5.),slider(6.));
    }

    #[test]
    fn no_permissions_from_action_json() {
        assert!(serde_json::from_str::<Action>(r#"{"type":"read","path":"a","session":true}"#).is_err());
        assert!(desktop(&Action::DesktopVisualModelImage{request:crate::visual_model::ImageRequest{
            window:Window{handle:11,pid:7,class:"Editor".into(),name:"doc".into()},
            process_created:10,region:None
        }}).is_none());
    }
    #[test]
    fn generated_scope_confusion_and_revocation_cases(){
        // Component regression only; not an OS isolation qualification.
        // Each case obtains a real broker grant, then probes a different scope.
        let mut denied=0;
        for seed in 1u32..=40{
            let original=page(seed,u64::from(seed)+100);
            let original_scope=desktop(&original).unwrap();
            let Action::DesktopUiaPage{request}=original.clone() else{unreachable!()};
            let mut variants=vec![
                page(seed+1000,request.process_created),
                page(seed,request.process_created+1),
                Action::DesktopInspect,
                Action::DesktopLaunchScoped{app:ScopedApp::Paint},
            ];
            let mut other=request.clone();other.window.handle+=1;
            variants.push(Action::DesktopUiaPage{request:other});
            let mut other=request.clone();other.window.class.push('X');
            variants.push(Action::DesktopUiaPage{request:other});
            let cancel=Cancel::default();
            let mut session=Session::default();
            session.authorize(Some(original_scope.clone()),1,&original,&cancel,|_|Ok(()),||Ok(b"session".to_vec())).unwrap();
            for action in variants{
                assert!(session.authorize(desktop(&action),2,&action,&cancel,|v|{assert!(v.get("permission_used").is_none());Ok(())},||Ok(b"n".to_vec())).is_err());
                denied+=1;
            }
            session.revoke();
            assert!(session.authorize(Some(original_scope),3,&original,&cancel,|_|Ok(()),||Ok(b"n".to_vec())).is_err());
            denied+=1;
        }
        assert_eq!(denied,280);
        println!("G1_SCOPE_COMPONENT denied={denied} qualification=false os_effects_measured=false");
    }

}
