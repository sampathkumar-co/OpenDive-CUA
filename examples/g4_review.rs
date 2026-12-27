//! Offline cross-check of Kaggle measurement rows. No desktop or inference access.
use anyhow::{ensure, Context, Result};
use opendive::{visual_grounding::RegionInput, visual_local::{Detections, GuiPoint, PointProposal}};
use serde_json::{json, Value};
use std::io::{self, BufRead};

fn review(row: &Value) -> Result<Value> {
    let [x, y]: [u32; 2] = serde_json::from_value(row["offset"].clone())?;
    let [width, height]: [u32; 2] = serde_json::from_value(row["size"].clone())?;
    let region=RegionInput{x,y,width,height};
    let digest=row["png_sha256"].as_str().context("missing digest")?;
    let model=row["model"].as_str().context("missing model")?;
    if row.get("detections").is_some(){
        let proposal:Detections=serde_json::from_value(json!({
            "detections":row["detections"],"model":model,"revision":row["revision"],
            "side":row["side"].as_u64().unwrap_or(1280),"png_sha256":digest,
        }))?;
        let boxes=proposal.project(digest,region)?;
        return Ok(json!({"candidate_frame_boxes":boxes.len(),"semantic_identity_verified":false,"input_dispatched":false}));
    }
    if row.get("xy").is_some(){
        let proposal:GuiPoint=serde_json::from_value(json!({
            "xy":row["xy"],"model":model,"revision":row["revision"],"png_sha256":digest,
        }))?;
        let point=proposal.map(model,digest,region)?;
        ensure!(json!(point)==row["point"],"coordinate projection differs");
        return Ok(json!({"candidate_frame_point":point,"semantic_identity_verified":false,"input_dispatched":false}));
    }
    let proposal: PointProposal = serde_json::from_value(row["proposal"].clone())?;
    ensure!(
        row["revision"] == row["proposal"]["revision"],
        "revision mismatch"
    );
    let point = proposal.map(
        row["model"].as_str().context("missing model")?,
        row["png_sha256"].as_str().context("missing digest")?,
        RegionInput {
            x,
            y,
            width,
            height,
        },
    )?;
    let inside = if let Some([x, y]) = point {
        if row["expected"] == "target" {
            let [l, t, r, b]: [u32; 4] = serde_json::from_value(row["box"].clone())?;
            Some(l <= x && x < r && t <= y && y < b)
        } else {
            Some(false)
        }
    } else {
        None
    };
    Ok(
        json!({"candidate_frame_point":point,"inside_expected_target":inside,"input_dispatched":false}),
    )
}
fn main() -> Result<()> {
    let mut rows = 0;
    let mut invalid = 0;
    for line in io::stdin().lock().lines() {
        rows += 1;
        let line = line?;
        let verdict = match serde_json::from_str(&line)
            .map_err(anyhow::Error::from)
            .and_then(|v| review(&v))
        {
            Ok(v) => v,
            Err(_) => {
                invalid += 1;
                json!({"invalid_or_missing_proposal":true})
            }
        };
        println!("{}", json!({"line":rows,"review":verdict}));
    }
    ensure!(
        rows > 0 && invalid == 0,
        "{invalid} invalid or missing proposals from {rows} records"
    );
    Ok(())
}
