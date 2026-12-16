//! The production grounded resolver, with synthetic names only. No actions.
use std::io::{self,BufRead};
use serde::Deserialize;
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Case { transcript:String,root_names:Vec<String> }
fn main()->anyhow::Result<()>{
    for line in io::stdin().lock().lines(){
        let c:Case=serde_json::from_str(&line?)?;
        let names=opendive::planner::voice_inventory(c.root_names)?;
        let plan=opendive::planner::grounded_voice_literal(&c.transcript,&names)?;
        println!("{}",serde_json::to_string(&plan)?);
    }
    Ok(())
}
