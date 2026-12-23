//! Presses made by an objective that has not finished.
//!
//! Filling a field again is harmless, but pressing "Submit" twice is not. Each
//! press is written down before it happens and forgotten once the objective is
//! verified. A rerun of the same objective can then say what already happened,
//! instead of silently repeating it.
use super::{hash,json,Value};
use anyhow::{Context,Result};
use std::{io::Write,path::{Path,PathBuf}};

pub(super) struct Journal{path:PathBuf,earlier:Vec<String>}

impl Journal{
    pub(super) fn open(cache:&Path,objective:&Value)->Result<Self>{
        // The skill store ignores names with our prefix.
        let path=cache.join(format!(".opendive-run-{}.json",hash(objective)?));
        let earlier=match crate::memory::open_entry(&path){
            Ok(file)=>serde_json::from_reader(file).unwrap_or_default(),
            Err(_)=>Vec::new(),
        };
        Ok(Self{path,earlier})
    }
    /// Whether an earlier, unfinished run of this objective already did this.
    pub(super) fn repeats(&self,act:&str)->bool{self.earlier.iter().any(|known|known==act)}
    /// Write an act down before it is dispatched.
    pub(super) fn note(&self,act:&str)->Result<()>{
        let mut acts=match crate::memory::open_entry(&self.path){
            Ok(file)=>serde_json::from_reader(file).unwrap_or_else(|_|self.earlier.clone()),
            Err(_)=>Vec::new(),
        };
        acts.push(act.to_owned());
        let directory=self.path.parent().context("journal directory missing")?;
        let mut file=tempfile::Builder::new().prefix(".opendive-run-").tempfile_in(directory)?;
        file.write_all(json!(acts).to_string().as_bytes())?;
        file.as_file().sync_all()?;
        file.persist(&self.path).map_err(|error|error.error).context("the press could not be recorded, so it was not made")?;
        Ok(())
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
        again.finish();
        assert!(!open("submit it").repeats("press \"Submit\""));
    }
}
