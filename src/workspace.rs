use anyhow::{ensure, Result};
use std::{fs::{self, OpenOptions}, io::{Read,Write}, path::{Path,PathBuf}};
const MAX_READ: u64=32768;
pub fn validate_path(s:&str)->Result<()> {
    ensure!(!s.is_empty() && s.len()<=512 && !s.contains(['\\',':']) && !s.chars().any(char::is_control), "invalid relative path");
    if s=="." {return Ok(());}
    for p in s.split('/') {
        ensure!(!p.is_empty() && p!="." && p!=".." && !p.ends_with(['.',' ']), "unsafe path component");
        ensure!(!p.contains(['<','>','"','|','?','*']), "invalid filename");
        let stem=p.split('.').next().unwrap_or("").trim_end_matches(' ').to_ascii_uppercase().replace('¹', "1").replace('²', "2").replace('³', "3");
        ensure!(!matches!(stem.as_str(),"CON"|"CONIN$"|"CONOUT$"|"PRN"|"AUX"|"NUL"|"COM1"|"COM2"|"COM3"|"COM4"|"COM5"|"COM6"|"COM7"|"COM8"|"COM9"|"LPT1"|"LPT2"|"LPT3"|"LPT4"|"LPT5"|"LPT6"|"LPT7"|"LPT8"|"LPT9"),"reserved filename");
    }
    Ok(())
}
fn ordinary(m:&fs::Metadata)->bool {
    if m.file_type().is_symlink(){return false;}
    #[cfg(windows)] { use std::os::windows::fs::MetadataExt; if m.file_attributes() & 0x400 !=0{return false;} }
    #[cfg(unix)] { use std::os::unix::fs::MetadataExt; if m.is_file() && m.nlink()!=1{return false;} }
    m.is_file()||m.is_dir()
}
pub struct Workspace { root: PathBuf }
impl Workspace {
    pub fn open(root:&Path)->Result<Self>{
        let m=fs::symlink_metadata(root)?;
        ensure!(ordinary(&m)&&m.is_dir(),"workspace must be a real directory");
        Ok(Self{root:fs::canonicalize(root)?})
    }
    pub fn root(&self)->&Path{&self.root}
    fn resolve(&self,s:&str,new:bool)->Result<PathBuf>{
        validate_path(s)?;
        if s=="."{ensure!(!new,"cannot create root");return Ok(self.root.clone());}
        let parts:Vec<_>=s.split('/').collect();
        let mut p=self.root.clone();
        for (i,part) in parts.iter().enumerate(){
            p.push(part);
            match fs::symlink_metadata(&p){
                Ok(m)=>{
                    ensure!(ordinary(&m),"links or special files not allowed");
                    ensure!(i+1==parts.len()||m.is_dir(),"parent is not directory");
                    ensure!(fs::canonicalize(&p)?.starts_with(&self.root),"workspace escape");
                    ensure!(!(new&&i+1==parts.len()),"target already exists");
                }
                Err(e) if e.kind()==std::io::ErrorKind::NotFound && new && i+1==parts.len()=>{},
                Err(e)=>return Err(e.into())
            }
        }
        Ok(p)
    }
    pub fn exists(&self,s:&str)->Result<()>{self.resolve(s,false)?;Ok(())}
    pub fn list(&self,s:&str)->Result<Vec<String>>{
        let p=self.resolve(s,false)?;
        let mut out=Vec::new();
        for e in fs::read_dir(p)? {
            ensure!(out.len()<1024,"directory exceeds entry limit");
            out.push(e?.file_name().to_string_lossy().into_owned());
        }
        out.sort();Ok(out)
    }
    pub fn read(&self,s:&str)->Result<String>{
        let p=self.resolve(s,false)?;
        ensure!(fs::metadata(&p)?.is_file(),"not a file");
        let mut b=Vec::new();
        let file=fs::File::open(p)?;
        let m=file.metadata()?;
        ensure!(ordinary(&m)&&m.is_file(),"unsafe opened file");
        file.take(MAX_READ+1).read_to_end(&mut b)?;
        ensure!(b.len() as u64<=MAX_READ,"file exceeds read limit");
        Ok(String::from_utf8(b)?)
    }
    pub fn mkdir(&self,s:&str)->Result<()>{
        let p=self.resolve(s,true)?;fs::create_dir(&p)?;
        ensure!(self.resolve(s,false)?.is_dir(),"directory verification failed");Ok(())
    }
    pub fn create(&self,s:&str,text:&str)->Result<()>{
        ensure!(text.len()<=65536,"payload exceeds limit");
        let p=self.resolve(s,true)?;
        let mut f=OpenOptions::new().write(true).create_new(true).open(&p)?;
        f.write_all(text.as_bytes())?;f.sync_all()?;drop(f);
        let mut b=Vec::new();
        fs::File::open(self.resolve(s,false)?)?.take(65537).read_to_end(&mut b)?;
        ensure!(b==text.as_bytes(),"content verification failed");
        Ok(())
    }
}
