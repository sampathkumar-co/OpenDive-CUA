use crate::engine::{Action,Desktop};
use anyhow::{bail,Result};
use serde_json::Value;
pub struct NativeDesktop;
impl Desktop for NativeDesktop {
    fn execute(&mut self,action:&Action)->Result<Value>{
        #[cfg(not(windows))] {let _=action;bail!("desktop adapter requires Windows");}
        #[cfg(windows)] {
            use crate::engine::App;
            use anyhow::ensure;
            use std::process::Command;
            use serde_json::json;
            match action{
                Action::DesktopInspect=>{
                    // Fixed script, no user/model-controlled shell interpolation.
                    let script=r#"$ErrorActionPreference='Stop'; Add-Type -AssemblyName UIAutomationClient; $r=[System.Windows.Automation.AutomationElement]::RootElement; $c=$r.FindAll([System.Windows.Automation.TreeScope]::Children,[System.Windows.Automation.Condition]::TrueCondition); $o=@(); foreach($e in $c){if($o.Count -ge 128){break}; try{$o+=@{name=$e.Current.Name;pid=$e.Current.ProcessId;class=$e.Current.ClassName}}catch{}}; ConvertTo-Json -InputObject @{verified=$true;windows=$o} -Compress -Depth 4"#;
                    let out=Command::new("powershell.exe").args(["-NoProfile","-NonInteractive","-Command",script]).output()?;
                    ensure!(out.status.success(),"UI Automation inspection failed");
                    ensure!(out.stdout.len()<=262144,"desktop response too large");
                    Ok(serde_json::from_slice(&out.stdout)?)
                }
                Action::Launch{app}=>{
                    let exe=match app{App::Notepad=>"notepad.exe",App::Calculator=>"calc.exe"};
                    let child=Command::new(exe).spawn()?;
                    // Process creation is the only verified postcondition, not window readiness.
                    Ok(json!({"verified":true,"process_created":true,"pid":child.id()}))
                }
                _=>bail!("unsupported desktop action")
            }
        }
    }
}
