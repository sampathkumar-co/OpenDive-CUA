//! Development-only plan oracle. Uses the exact existing voice parser and offline planner.
//! Does not launch a helper, open a workspace, grant approval or execute actions.
pub use opendive::{approval,engine,workspace};
#[path="../src/voice.rs"]
#[allow(dead_code)]
mod voice;
use std::io::{self,BufRead};
fn main()->anyhow::Result<()> {
    for line in io::stdin().lock().lines() {
        let line=line?;
        let text:String=serde_json::from_str(&line)?;
        let plan=voice::spoken_intent(&text).and_then(|i|opendive::planner::offline(&i));
        println!("{}",serde_json::to_string(&plan)?);
    }
    Ok(())
}
