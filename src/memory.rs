use crate::engine::Plan;
use anyhow::{ensure,Result};
use sha2::{Sha256,Digest};
use std::{fs::{self,OpenOptions},io::{Read,Write},path::{Path,PathBuf},time::SystemTime};
pub const BUDGET: u64=1024*1024;
const MAX_ENTRY:u64=16384;
const MAX_COUNT:usize=500;
pub struct Memory{root:PathBuf,budget:u64}
fn regular(m:&fs::Metadata)->bool{
    if !m.is_file()||m.file_type().is_symlink(){return false;}
    #[cfg(windows)] {use std::os::windows::fs::MetadataExt;if m.file_attributes() & 0x400!=0{return false;}}
    true
}
impl Memory{
    pub fn open(root:&Path,budget:u64)->Result<Self>{
        ensure!((1024..=BUDGET).contains(&budget),"invalid memory budget");
        fs::create_dir_all(root)?;
        let m=fs::symlink_metadata(root)?;
        ensure!(m.is_dir()&&!m.file_type().is_symlink(),"invalid cache directory");
        #[cfg(windows)] {use std::os::windows::fs::MetadataExt;ensure!(m.file_attributes() & 0x400==0,"reparse cache directory");}
        let v=Self{root:fs::canonicalize(root)?,budget};v.trim(0,0)?;Ok(v)
    }
    fn key(intent:&str,scope:&Path)->String{
        let mut h=Sha256::new();h.update(b"opendive/v1\0");h.update(scope.to_string_lossy().as_bytes());h.update(b"\0");h.update(intent.trim().as_bytes());
        format!("{:x}.skill",h.finalize())
    }
    fn entries(&self)->Result<Vec<(PathBuf,u64,SystemTime)>>{
        let mut v=Vec::new();
        for e in fs::read_dir(&self.root)?{
            let e=e?;let n=e.file_name().to_string_lossy().into_owned();
            if !n.strip_suffix(".skill").is_some_and(|s|s.len()==64&&s.bytes().all(|b|b.is_ascii_hexdigit())){continue;}
            let m=fs::symlink_metadata(e.path())?;ensure!(regular(&m),"invalid cache entry");
            v.push((e.path(),m.len(),m.modified().unwrap_or(SystemTime::UNIX_EPOCH)));
        }
        Ok(v)
    }
    fn trim(&self,incoming:u64,count:usize)->Result<()>{
        let mut e=self.entries()?;let mut bytes:u64=e.iter().map(|x|x.1).sum();let mut n=e.len();
        e.sort_by(|a,b|a.2.cmp(&b.2).then(a.0.cmp(&b.0)));
        for (p,s,_) in e{
            if bytes.saturating_add(incoming)<=self.budget&&n+count<=MAX_COUNT{break;}
            fs::remove_file(p)?;bytes-=s;n-=1;
        }
        Ok(())
    }
    pub fn recall(&self,intent:&str,scope:&Path)->Result<Option<Plan>>{
        let p=self.root.join(Self::key(intent,scope));
        let m=match fs::symlink_metadata(&p){Ok(m)=>m,Err(e) if e.kind()==std::io::ErrorKind::NotFound=>return Ok(None),Err(e)=>return Err(e.into())};
        ensure!(regular(&m)&&m.len()<=MAX_ENTRY,"invalid cache file");
        let mut b=Vec::new();fs::File::open(p)?.take(MAX_ENTRY+1).read_to_end(&mut b)?;
        ensure!(b.len() as u64<=MAX_ENTRY,"oversize cache entry");
        let plan:Plan=serde_json::from_slice(&b)?;plan.validate()?;ensure!(plan.reusable(),"unsafe cached plan");Ok(Some(plan))
    }
    pub fn remember_verified(&self,intent:&str,scope:&Path,plan:&Plan)->Result<bool>{
        plan.validate()?;if !plan.reusable(){return Ok(false);}
        let b=serde_json::to_vec(plan)?;let n=b.len() as u64;
        if n>MAX_ENTRY||n>self.budget{return Ok(false);}
        let p=self.root.join(Self::key(intent,scope));
        if p.exists(){return Ok(false);}
        self.trim(n,1)?;
        let mut f=OpenOptions::new().create_new(true).write(true).open(&p)?;
        if let Err(e)=f.write_all(&b).and_then(|_|f.sync_all()){drop(f);let _=fs::remove_file(p);return Err(e.into());}
        Ok(true)
    }
    pub fn stats(&self)->Result<(usize,u64)>{let e=self.entries()?;Ok((e.len(),e.iter().map(|x|x.1).sum()))}
}
