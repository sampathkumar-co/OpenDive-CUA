use super::{hash, Action, Cancel, Coordinator, Plan, Workspace};
use anyhow::{ensure, Result};
use serde_json::json;
use std::{cell::Cell, path::Path, time::{Duration, Instant}};

/// Capability receipts are local to one broker process. The Workbench review
/// channel issues authorization; model responses can only propose a plan.
pub(super) struct WorkspaceAuthorization<'a> {
    objective: &'a Coordinator<'a>,
    root: &'a Workspace,
    identity: [u64; 2],
    destination: Option<String>,
    granted: Instant,
    reviewed: Duration,
    cancel: &'a Cancel,
}

impl<'a> WorkspaceAuthorization<'a> {
    pub(super) fn review(
        objective: &'a Coordinator<'a>, root: &'a Workspace, cache: &Path, cloud: bool, cancel: &'a Cancel,
    ) -> Result<Self> {
        let identity=root.identity()?;
        let destination=if cloud{Some(crate::planner::planning_destination()?)}else{None};
        let scope=json!({
            "instruction":objective.intent(),
            "workspace":root.root(),
            "skill_cache":cache,
            "planning_destination_if_needed":destination,
        });
        objective.review(super::Permission::Observe,&format!(
            "Authorize this workspace objective? Open the dedicated skill cache and inspect root names locally. If planning is needed, send the original instruction, root names and structural skill metadata only to the listed destination. Any model-planned file access or effects need one exact plan review. {}",
            crate::approval::display_json(&scope)?))?;
        let authority=Self{objective,root,identity,destination,granted:Instant::now(),reviewed:cancel.review_time(),cancel};
        authority.check()?;
        println!("{}",json!({"event":"workspace_authorization_granted","scope_sha256":hash(&scope)?,
            "expires_after_secs":120,"allows_metadata_disclosure":authority.destination.is_some()}));
        Ok(authority)
    }

    pub(super) fn check(&self) -> Result<()> {
        self.cancel.check()?;
        // Waiting for the operator is not time the authorization was used.
        let waited=self.cancel.review_time().saturating_sub(self.reviewed);
        ensure!(self.granted.elapsed().saturating_sub(waited)<Duration::from_secs(120),"workspace authorization expired");
        ensure!(Workspace::open(self.root.root())?.identity()?==self.identity,"authorized workspace identity changed");
        Ok(())
    }

    pub(super) fn check_disclosure(&self, objective: &Coordinator<'_>, intent: &str) -> Result<()> {
        self.check()?;
        // A workflow stage carries its own exact part of the reviewed instruction.
        ensure!(std::ptr::eq(self.objective,objective)&&!intent.is_empty()&&self.objective.intent().contains(intent),
            "workspace disclosure is outside the reviewed objective");
        let current=crate::planner::planning_destination()?;
        ensure!(self.destination.as_deref()==Some(current.as_str()),"workspace planning destination changed or was not authorized");
        Ok(())
    }

    pub(super) fn authorize_plan<'p>(
        &'p self, plan: &'p Plan, requirements: Option<(&[super::coordinator::AcceptanceRequirement],&[usize])>,
    ) -> Result<WorkspacePlan<'p,'a>> {
        self.check()?;
        plan.validate()?;
        if let Some((requirements,owners))=requirements{
            ensure!(owners.len()==plan.steps.len(),"incomplete workspace plan");
            let bindings=owners.iter().map(|owner|&requirements[*owner]).zip(&plan.steps).collect::<Vec<_>>();
            let acts=plan.steps.iter().map(super::workspace_act).collect::<Result<Vec<_>>>()?;
            if !self.objective.instructed(&acts,true)?{self.objective.session().approve(&format!(
                "Authorize this exact workspace plan for the reviewed objective? Every listed action and its local verification will use the selected workspace. Review each requirement, file and exact write. {}",
                crate::approval::display_json(&bindings)?))?;}
        }else{
            ensure!(plan.steps.iter().all(|action|matches!(action,Action::List{..}|Action::Exists{..})),
                "unreviewed workspace plan can only list or check existence");
        }
        self.check()?;
        let digest=hash(&serde_json::to_value(plan)?)?;
        println!("{}",json!({"event":"workspace_plan_authorized","plan_sha256":digest,"actions":plan.steps.len()}));
        Ok(WorkspacePlan{authority:self,plan,next:Cell::new(0)})
    }
}

pub(super) struct WorkspacePlan<'p,'a>{
    authority:&'p WorkspaceAuthorization<'a>,
    plan:&'p Plan,
    next:Cell<usize>,
}

impl WorkspacePlan<'_,'_>{
    pub(super) fn consume(&self,action:&Action)->Result<()>{
        self.authority.check()?;
        let index=self.next.get();
        ensure!(self.plan.steps.get(index)==Some(action),"workspace action is outside the reviewed plan or is being replayed");
        self.next.set(index+1);
        println!("{}",json!({"event":"workspace_action_authorized","step":index+1,
            "action_sha256":hash(&serde_json::to_value(action)?)?}));
        Ok(())
    }
}
