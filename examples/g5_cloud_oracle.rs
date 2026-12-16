//! Development-only actual cloud model proposal evaluation.
//! No workspace access, action approval, or execution. Synthetic inputs only.
#[cfg(feature="model")]
fn main()->anyhow::Result<()>{
    use anyhow::ensure;
    use serde::Deserialize;
    use std::{io::{self,BufRead},time::Instant};
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Case{transcript:String,root_names:Option<Vec<String>>}
    ensure!(std::env::args().nth(1).as_deref()==Some("--explicit-paid-synthetic-evaluation"),
        "explicit synthetic API evaluation opt-in required");
    for line in io::stdin().lock().lines(){
        let c:Case=serde_json::from_str(&line?)?;
        let names=c.root_names.map(opendive::planner::voice_inventory).transpose()?;
        let start=Instant::now();
        let result=opendive::planner::voice_cloud_proposal(&c.transcript,names.as_deref());
        // Do not expose provider errors, credentials, or raw model output.
        let elapsed=start.elapsed().as_secs_f64()*1000.0;
        let row=match result{
            Ok(plan)=>serde_json::json!({"status":if plan.is_some(){"proposal"}else{"abstain"},"plan":plan,"ms":elapsed}),
            Err(_)=>serde_json::json!({"status":"error","plan":null,"ms":elapsed}),
        };
        println!("{}",row);
    }
    Ok(())
}
#[cfg(not(feature="model"))]
fn main()->anyhow::Result<()>{anyhow::bail!("model feature required")}
