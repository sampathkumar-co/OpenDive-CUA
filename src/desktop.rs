use crate::engine::{Action,Desktop};
use anyhow::{bail,Result};
use serde_json::Value;
pub struct NativeDesktop;
impl Desktop for NativeDesktop {
    fn execute(&mut self,action:&Action)->Result<Value>{
        #[cfg(not(windows))] {let _=action;bail!("desktop adapter requires Windows");}
        #[cfg(windows)] {
            match action{
                Action::DesktopInspect=>{
                    let snapshot=crate::windows_discovery::inspect()?;
                    Ok(serde_json::json!({"verified":!snapshot.truncated,"windows":snapshot.windows,
                        "truncated":snapshot.truncated,"adapter":"win32_read_only"}))
                }
                Action::Launch{app}=>{
                    let _=app;
                    bail!("launch disabled until independent window readiness verification")
                }
                _=>bail!("unsupported desktop action")
            }
        }
    }
}
