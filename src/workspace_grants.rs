use anyhow::{ensure, Result};
use opendive::engine::{Action, Cancel};

/// One immutable plan and one already-open workspace per invocation.
/// Grant only the displayed subset. Large payloads keep two-stage review.
#[derive(Default)]
pub struct WorkspaceGrants {
    read: bool,
    creates: Vec<Action>,
}

impl WorkspaceGrants {
    pub fn review(plan: &opendive::engine::Plan, workspace: &opendive::workspace::Workspace,
                  read: bool, create: bool, cancel: &Cancel) -> Result<Self> {
        use opendive::approval::{display_json, consent};
        let mut grants = Self::default();
        if !read && !create { return Ok(grants); }
        let root = display_json(workspace.root())?;
        let identity = workspace.identity()?;
        if read && plan.steps.iter().any(Self::is_read) {
            ensure!(consent(&format!("Allow list, exists and read in {root} {identity:?} for this plan? Ctrl+C stops execution."), cancel)?, "workspace read declined");
            grants.read = true;
        }
        if create {
            for a in &plan.steps {
                if matches!(a, Action::Mkdir{..}) || matches!(a, Action::Create{text,..} if text.chars().count() <= 200) {
                    grants.creates.push(a.clone());
                }
            }
            if !grants.creates.is_empty() {
                ensure!(consent(&format!("Allow these exact creates in {root} {identity:?} once each, in order, for this plan? {}",
                    display_json(&grants.creates)?), cancel)?, "workspace create declined");
                grants.creates.reverse();
            }
        }
        Ok(grants)
    }

    fn is_read(a: &Action) -> bool {
        matches!(a, Action::List{..} | Action::Read{..} | Action::Exists{..})
    }

    pub fn approve(&mut self, a: &Action, cancel: &Cancel) -> Result<bool> {
        cancel.check()?;
        if self.read && Self::is_read(a) { return Ok(true); }
        if self.creates.last() == Some(a) {
            self.creates.pop();
            return Ok(true);
        }
        opendive::approval::consent_action(a, cancel)
    }
}
