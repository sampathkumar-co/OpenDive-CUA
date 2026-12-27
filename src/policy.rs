use anyhow::{ensure, Result};
use crate::engine::{Action,Plan};

/// Deployment mode is chosen by the human, never by a model-generated plan.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode { Isolated, TrustedWorkspace }
#[derive(Clone, Copy, Debug)]
pub struct Policy { pub mode: Mode, pub desktop: bool, pub cloud: bool, pub cache: bool }
impl Policy {
    pub fn validate(&self) -> Result<()> {
        if self.mode == Mode::Isolated {
            ensure!(!self.desktop && !self.cloud && !self.cache, "isolated mode forbids desktop, model and cache");
        }
        Ok(())
    }
    pub fn preflight(&self, plan:&Plan) -> Result<()> {
        self.validate()?;
        plan.validate()?;
        for a in &plan.steps {
            ensure!(!a.desktop() || self.desktop, "desktop permission missing");
            // Nested mutations can follow a concurrently relocated parent. Fail closed
            // until the hostile parent-rename contract is independently qualified.
            if self.mode==Mode::Isolated && a.writes(){ensure!(!a.path().is_some_and(|p|p.contains('/')),"nested mutations unavailable in isolated mode");}
            // A spawned process is not independent evidence of a ready window.
            ensure!(!matches!(a, Action::Launch{..}), "launch disabled until window readiness verification is implemented");
        }
        Ok(())
    }
}
