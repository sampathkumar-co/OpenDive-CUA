//! Bounded, observation-local accessibility identities. Never dispatch from a path alone.
use anyhow::{ensure,Result};
use serde::{Deserialize,Serialize};
use std::collections::HashSet;
pub const MAX_NODES:usize=64;
pub const MAX_DEPTH:usize=8;
pub const MAX_SAMPLES:u8=4;
#[derive(Clone,Debug,PartialEq,Eq,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Control {
    pub path:Vec<u32>, pub role:String, pub label:Option<String>,
}
#[derive(Clone,Debug,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ControlFrame{
    pub pid:u32,pub sequence:u32,pub complete:bool,pub nodes:Vec<Control>,
}
impl ControlFrame{
    pub fn validate(&self)->Result<()>{
        ensure!(self.pid>0&&self.sequence>0,"invalid frame identity");
        ensure!(self.nodes.len()<=MAX_NODES,"control budget exceeded");
        let mut seen=HashSet::new();
        for n in &self.nodes{
            ensure!(n.path.len()<=MAX_DEPTH&&n.role.len()<=128&&!n.role.is_empty(),"invalid control role or path");
            ensure!(n.label.as_ref().is_none_or(|s|s.len()<=512),"label budget exceeded");
            ensure!(seen.insert(n.path.clone()),"duplicate control path");
            if !n.path.is_empty(){ensure!(seen.contains(&n.path[..n.path.len()-1]),"missing parent");}
        }
        if self.complete {ensure!(seen.contains(&Vec::<u32>::new()),"complete frame missing root");}
        Ok(())
    }
    pub fn exact(&self,expected:&Control)->Result<&Control>{
        self.validate()?;ensure!(self.complete,"incomplete frame");
        self.nodes.iter().find(|n|*n==expected).ok_or_else(||anyhow::anyhow!("stale or absent control"))
    }
    pub fn revalidate(&self,expected:&Control,fresh:&ControlFrame)->Result<()>{
        ensure!(self.pid==fresh.pid&&fresh.sequence>self.sequence,"wrong process or non-fresh frame");
        self.exact(expected)?;fresh.exact(expected)?;Ok(())
    }
}
