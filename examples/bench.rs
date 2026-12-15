use opendive::{engine::{Action,Plan},memory::{Memory,BUDGET},planner,workspace::Workspace};
use std::time::Instant;
fn main()->anyhow::Result<()>{
    let d=tempfile::tempdir()?;let w=Workspace::open(d.path())?;
    let c=tempfile::tempdir()?;let m=Memory::open(c.path(),BUDGET)?;
    let p=Plan{version:1,steps:vec![Action::List{path:".".into()}]};
    m.remember_verified("list",w.root(),&p)?;
    let n=10000;
    let mut timings=Vec::new();
    for _ in 0..n{let t=Instant::now();std::hint::black_box(planner::offline("list"));timings.push(t.elapsed().as_nanos());}
    timings.sort_unstable();println!("offline planner p50={}ns p95={}ns",timings[n/2],timings[n*95/100]);
    timings.clear();
    for _ in 0..n{let t=Instant::now();std::hint::black_box(m.recall("list",w.root())?);timings.push(t.elapsed().as_nanos());}
    timings.sort_unstable();println!("disk cache p50={}ns p95={}ns",timings[n/2],timings[n*95/100]);
    Ok(())
}
