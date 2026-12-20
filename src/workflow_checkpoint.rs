use anyhow::{ensure, Context, Result};
use serde::{Deserialize,Serialize};
use sha2::{Digest,Sha256};
use std::{ffi::{OsStr,OsString},fs::{self,File,OpenOptions},io::{Read,Write},path::{Path,PathBuf}};
use crate::{engine::Cancel,workspace::Workspace};

#[derive(Debug,PartialEq)]
pub(crate) enum Mode {
    PauseBefore { node:String, path:PathBuf },
    Resume { path:PathBuf },
}

pub(crate) fn parse(args:&[OsString])->Result<(bool,Option<Mode>)>{
    let cloud=args.first().is_some_and(|a|a=="--cloud");
    let rest=&args[usize::from(cloud)..];
    Ok((cloud,match rest{
        []=>None,
        [switch,node,path] if switch=="--pause-before"=>Some(Mode::PauseBefore{
            node:node.to_str().context("invalid checkpoint node encoding")?.into(),path:PathBuf::from(path),
        }),
        [switch,path] if switch=="--resume"=>Some(Mode::Resume{path:PathBuf::from(path)}),
        _=>anyhow::bail!("expected [--cloud] [--pause-before NODE CHECKPOINT | --resume CHECKPOINT]"),
    }))
}

#[derive(Deserialize,Serialize,PartialEq,Eq)]
#[serde(deny_unknown_fields)]
pub(crate) struct Checkpoint {
    version:u8,
    workflow:String,
    scope:String,
    boundary:String,
}

pub(crate) fn workflow_digest(request:&[u8])->String{
    format!("{:x}",Sha256::digest(request))
}

impl Checkpoint {
    pub(crate) fn for_scope(request:&str,workspace:&Path,cache:&Path)->Result<Self>{
        let workspace=Workspace::open(workspace)?;
        let cache=Workspace::open(cache)?;
        let scope=serde_json::to_vec(&(workspace.root(),workspace.identity()?,cache.root(),cache.identity()?))?;
        Ok(Self{version:1,workflow:request.into(),scope:workflow_digest(&scope),boundary:String::new()})
    }

    pub(crate) fn read(path:&Path,expected:&Self)->Result<Self>{
        let meta=fs::symlink_metadata(path)?;
        ensure!(meta.file_type().is_file()&&meta.len()<=1024,"invalid workflow checkpoint file");
        let mut raw=Vec::new();
        File::open(path)?.take(1025).read_to_end(&mut raw)?;
        ensure!(raw.len()<=1024&&raw.last()==Some(&b'\n'),"invalid workflow checkpoint frame");
        let record:Self=serde_json::from_slice(&raw)?;
        ensure!(record.version==expected.version&&record.workflow==expected.workflow&&record.scope==expected.scope,
            "checkpoint request or workspace/cache identity changed");
        Ok(record)
    }

    pub(crate) fn boundary(&self)->&str{&self.boundary}

    pub(crate) fn write(mut self,path:&Path,node:&str,cancel:&Cancel)->Result<()>{
        self.boundary=node.into();
        cancel.check()?;
        let mut file=OpenOptions::new().write(true).create_new(true).open(path)?;
        let mut data=serde_json::to_vec(&self)?;
        data.push(b'\n');
        file.write_all(&data)?;
        file.sync_all()?;
        Ok(())
    }
}

/// A durable, exclusive claim precedes all resume dispatches. Aborting after
/// the claim burns the checkpoint even if the process never reached a mutation.
/// This path is operator-selected local state, not a credential or authority.
pub(crate) fn claim(path:&Path,cancel:&Cancel)->Result<()>{
    let file=path.file_name().context("missing checkpoint file name")?;
    let mut marker=file.to_os_string();
    marker.push(OsStr::new(".claimed"));
    cancel.check()?;
    let claim=OpenOptions::new().write(true).create_new(true).open(path.with_file_name(marker))
        .context("workflow checkpoint already consumed or cannot be claimed")?;
    claim.sync_all()?;
    Ok(())
}

#[cfg(test)]
mod tests{
    use super::*;
    #[test]
    fn claim_is_exclusive_and_bound_to_cancel(){
        let temp=tempfile::tempdir().unwrap();
        let path=temp.path().join("state");
        let cancelled=Cancel::default();
        cancelled.stop();
        assert!(claim(&path,&cancelled).is_err());
        claim(&path,&Cancel::default()).unwrap();
        assert!(claim(&path,&Cancel::default()).is_err());
    }

    #[test]
    fn checkpoint_rejects_changes_and_truncated_write(){
        let temp=tempfile::tempdir().unwrap();
        let path=temp.path().join("state");
        let expected=Checkpoint{version:1,workflow:"expected".into(),scope:"scope".into(),boundary:String::new()};
        let original=Checkpoint{version:1,workflow:"expected".into(),scope:"scope".into(),boundary:String::new()};
        original.write(&path,"second",&Cancel::default()).unwrap();
        assert_eq!(Checkpoint::read(&path,&expected).unwrap().boundary(),"second");
        let changed=Checkpoint{version:1,workflow:"other".into(),scope:"scope".into(),boundary:String::new()};
        assert!(Checkpoint::read(&path,&changed).is_err());
        fs::write(&path,b"{").unwrap();
        assert!(Checkpoint::read(&path,&expected).is_err());
    }
}
