//! Presses made by an objective that has not finished.
//!
//! Filling a field again is harmless, but pressing "Submit" twice is not. Each
//! press is written down before it happens and forgotten once the objective is
//! verified. A rerun of the same objective can then say what already happened,
//! instead of silently repeating it.
use super::{hash,json,Value};
use anyhow::{Context,Result};
use std::path::{Path,PathBuf};

pub(super) struct Journal{path:PathBuf,earlier:Vec<String>,unreadable:bool}

impl Journal{
    pub(super) fn open(cache:&Path,objective:&Value)->Result<Self>{
        // The skill store ignores names with our prefix.
        let path=cache.join(format!(".opendive-run-{}.json",hash(objective)?));
        let found=match crate::memory::open_entry(&path){
            Ok(file)=>serde_json::from_reader(file).ok(),
            Err(_)=>Some(Vec::new()),
        };
        Ok(Self{path,unreadable:found.is_none(),earlier:found.unwrap_or_default()})
    }
    /// Whether an earlier, unfinished run of this objective already did this,
    /// or may have: a crash can cut the record short.
    pub(super) fn repeats(&self,act:&str)->bool{self.unreadable||self.earlier.iter().any(|known|known==act)}
    /// Write an act down before it is dispatched.
    pub(super) fn note(&self,act:&str)->Result<()>{
        let mut acts=match crate::memory::open_entry(&self.path){
            Ok(file)=>serde_json::from_reader(file).unwrap_or_else(|_|self.earlier.clone()),
            Err(_)=>Vec::new(),
        };
        acts.push(act.to_owned());
        crate::memory::write_entry(&self.path,json!(acts).to_string().as_bytes()).context("the press could not be recorded, so it was not made")
    }
    pub(super) fn finish(&self){let _=std::fs::remove_file(&self.path);}
}

#[cfg(test)]
mod tests{
    use super::*;
    #[test]
    fn an_unfinished_press_is_remembered_until_the_objective_is_verified(){
        let cache=tempfile::tempdir().unwrap();
        let open=|intent:&str|Journal::open(cache.path(),&json!([intent])).unwrap();
        let first=open("submit it");
        assert!(!first.repeats("press \"Submit\""));
        first.note("press \"Submit\"").unwrap();
        first.note("press \"Next\"").unwrap();
        let again=open("submit it");
        assert!(again.repeats("press \"Submit\"")&&again.repeats("press \"Next\"")&&!open("another").repeats("press \"Submit\""));
        std::fs::write(&first.path,"[\"pre").unwrap();
        assert!(open("submit it").repeats("press \"Submit\""));
        again.finish();
        assert!(!open("submit it").repeats("press \"Submit\""));
    }
}
