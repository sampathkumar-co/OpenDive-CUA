use crate::engine::Plan;
use anyhow::{ensure,Result};
use sha2::{Sha256,Digest};
use std::{fs::{self,OpenOptions},io::{Read,Write},path::{Path,PathBuf},time::SystemTime};
pub const BUDGET: u64=1024*1024;
const MAX_ENTRY:u64=16384;
const MAX_COUNT:usize=500;
// The lock is retained for the complete cache lifetime, including recovery,
// recall, eviction and publication. Never unlink the lock file.
pub struct Memory{root:PathBuf,budget:u64,_lock:fs::File}
const LOCK_NAME:&str=".opendive-cache.lock";
fn regular(m:&fs::Metadata)->bool{
    if !m.is_file()||m.file_type().is_symlink(){return false;}
    #[cfg(unix)] {use std::os::unix::fs::MetadataExt;if m.nlink()!=1{return false;}}
    #[cfg(windows)] {use std::os::windows::fs::MetadataExt;if m.file_attributes() & 0x400!=0{return false;}}
    true
}
// This cache is a dedicated, trusted, single-writer directory. These checks
// defend against damaged entries and obvious links, not hostile concurrent
// replacement of the cache directory or a malicious same-user writer.
pub(crate) fn open_entry(p:&Path)->Result<fs::File>{open_cache_file(p,false)}
/// Write one whole entry in place. Windows refuses a rename into a directory
/// that another task has pinned, so a crash can leave an unfinished entry:
/// every reader must treat one as absent or unknown, never as valid.
pub(crate) fn write_entry(p:&Path,bytes:&[u8])->Result<()>{
    let mut file=open_cache_file(p,true)?;
    file.set_len(0)?;
    file.write_all(bytes)?;
    Ok(file.sync_all()?)
}
fn open_cache_file(p:&Path,create:bool)->Result<fs::File>{
    match fs::symlink_metadata(p){
        Ok(m)=>{ensure!(regular(&m),"unsafe cache object");check_owner(&m)?;},
        Err(e) if create&&e.kind()==std::io::ErrorKind::NotFound=>{},
        Err(e)=>return Err(e.into()),
    }
    let mut opts=OpenOptions::new();
    opts.read(true).write(true).create(create);
    #[cfg(target_os="linux")] {
        use std::os::unix::fs::OpenOptionsExt;
        opts.custom_flags(libc::O_NOFOLLOW|libc::O_NONBLOCK).mode(0o600);
    }
    #[cfg(windows)] {
        use std::os::windows::fs::OpenOptionsExt;
        opts.custom_flags(crate::windows_fs::OPEN_REPARSE).share_mode(1);
    }
    let file=opts.open(p)?;
    let metadata=file.metadata()?;
    ensure!(regular(&metadata),"invalid opened cache file");check_owner(&metadata)?;
    #[cfg(windows)] crate::windows_fs::check(&file,Some(false))?;
    Ok(file)
}
fn check_owner(m:&fs::Metadata)->Result<()>{
    #[cfg(target_os="linux")] {
        use std::os::unix::fs::MetadataExt;
        ensure!(m.uid()==unsafe{libc::geteuid()}&&m.mode()&0o022==0,
            "cache must be owned by the effective user and not group/world writable");
    }
    #[cfg(not(target_os="linux"))] let _=m;
    Ok(())
}
impl Memory{
    pub fn open(root:&Path,budget:u64)->Result<Self>{
        ensure!((1024..=BUDGET).contains(&budget),"invalid memory budget");
        fs::create_dir_all(root)?;
        let m=fs::symlink_metadata(root)?;
        ensure!(m.is_dir()&&!m.file_type().is_symlink(),"invalid cache directory");
        #[cfg(windows)] {use std::os::windows::fs::MetadataExt;ensure!(m.file_attributes() & 0x400==0,"reparse cache directory");}
        check_owner(&m)?;
        let root=fs::canonicalize(root)?;
        let lock=open_cache_file(&root.join(LOCK_NAME),true)?;
        lock.try_lock().map_err(|e|anyhow::anyhow!("cache already in use or cannot be locked: {e:?}"))?;
        ensure!(lock.metadata()?.len()==0,"invalid cache lock file");
        let v=Self{root,budget,_lock:lock};
        // A previous crash may have left an unpublished temporary file.
        // Only our reserved names in the dedicated cache are eligible.
        for e in fs::read_dir(&v.root)? {
            let e=e?;
            let name=e.file_name();
            if name.to_str().is_some_and(|n|n.starts_with(".opendive-cache-")&&n.ends_with(".tmp")){
                ensure!(regular(&fs::symlink_metadata(e.path())?),"unsafe temporary cache entry");
                let f=open_entry(&e.path())?;drop(f);
                fs::remove_file(e.path())?;
            }
        }
        v.trim(0,0)?;Ok(v)
    }
    fn key(intent:&str,scope:&Path)->String{
        let mut h=Sha256::new();h.update(b"opendive/v2\0");
        // Exact native path representation, not a lossy Unicode alias.
        #[cfg(unix)] let path_bytes={use std::os::unix::ffi::OsStrExt;scope.as_os_str().as_bytes().to_vec()};
        #[cfg(windows)] let path_bytes={use std::os::windows::ffi::OsStrExt;scope.as_os_str().encode_wide().flat_map(u16::to_le_bytes).collect::<Vec<_>>()};
        #[cfg(not(any(unix,windows)))] let path_bytes=scope.as_os_str().as_encoded_bytes().to_vec();
        h.update((path_bytes.len() as u64).to_le_bytes());h.update(&path_bytes);
        h.update(intent.trim().as_bytes());
        format!("{:x}.skill",h.finalize())
    }
    fn entries(&self)->Result<Vec<(PathBuf,u64,SystemTime)>>{
        let mut v=Vec::new();
        for e in fs::read_dir(&self.root)?{
            let e=e?;let n=e.file_name().to_string_lossy().into_owned();
            if !n.strip_suffix(".skill").is_some_and(|s|s.len()==64&&s.bytes().all(|b|b.is_ascii_hexdigit())){continue;}
            // Validate Windows link count as well as Unix metadata before
            // counting or evicting an entry. Use the checked handle metadata.
            let f=open_entry(&e.path())?;
            let m=f.metadata()?;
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
        ensure!(regular(&m),"invalid cache file");
        let mut f=open_entry(&p)?;
        let mut b=Vec::new();
        (&mut f).take(MAX_ENTRY+1).read_to_end(&mut b)?;
        let plan=if b.len() as u64<=MAX_ENTRY {
            serde_json::from_slice::<Plan>(&b).ok().filter(|p|p.validate().is_ok()&&p.reusable())
        } else {None};
        if let Some(plan)=plan{
            // Record successful recall on the already checked handle.
            f.set_modified(SystemTime::now())?;
            return Ok(Some(plan));
        }
        // Remove only a checked regular file in the trusted cache. Read or
        // permission errors and unsafe object types still fail closed.
        drop(f);
        fs::remove_file(&p)?;
        Ok(None)
    }
    pub fn remember_verified(&self,intent:&str,scope:&Path,plan:&Plan)->Result<bool>{
        plan.validate()?;if !plan.reusable(){return Ok(false);}
        let b=serde_json::to_vec(plan)?;let n=b.len() as u64;
        if n>MAX_ENTRY||n>self.budget{return Ok(false);}
        let p=self.root.join(Self::key(intent,scope));
        match fs::symlink_metadata(&p){
            Ok(_)=>{let _checked=open_entry(&p)?;return Ok(false);},
            Err(e) if e.kind()==std::io::ErrorKind::NotFound=>{},
            Err(e)=>return Err(e.into()),
        }
        self.trim(n,1)?;
        let mut f=tempfile::Builder::new().prefix(".opendive-cache-").suffix(".tmp").tempfile_in(&self.root)?;
        f.write_all(&b)?;
        f.as_file().sync_all()?;
        // Publish complete bytes without replacing an existing entry.
        match f.persist_noclobber(&p){
            Ok(_)=>Ok(true),
            Err(e) if e.error.kind()==std::io::ErrorKind::AlreadyExists=>Ok(false),
            Err(e)=>Err(e.error.into()),
        }
    }
    pub fn stats(&self)->Result<(usize,u64)>{let e=self.entries()?;Ok((e.len(),e.iter().map(|x|x.1).sum()))}
}


#[cfg(test)]
mod recovery_tests {
    use super::*;
    use crate::engine::Action;
    fn sample()->Plan{Plan{version:1,steps:vec![Action::List{path:".".into()}]}}
    #[test]
    fn cache_has_exclusive_lifetime_and_recovers_after_release(){
        let d=tempfile::tempdir().unwrap();
        let first=Memory::open(d.path(),BUDGET).unwrap();
        let pending=d.path().join(".opendive-cache-pending.tmp");
        fs::write(&pending,"partial").unwrap();
        assert!(Memory::open(d.path(),BUDGET).is_err());
        assert!(pending.exists(),"second opener ran cleanup without lock");
        assert!(first.remember_verified("q",d.path(),&sample()).unwrap());
        drop(first);
        let second=Memory::open(d.path(),BUDGET).unwrap();
        assert!(!pending.exists());
        assert_eq!(second.recall("q",d.path()).unwrap(),Some(sample()));
        assert!(d.path().join(LOCK_NAME).exists());
    }
    #[cfg(unix)]
    #[test]
    fn nonunicode_scope_does_not_alias_replacement_character(){
        use std::os::unix::ffi::OsStringExt;
        let a=PathBuf::from(std::ffi::OsString::from_vec(vec![b'x',0xff]));
        let b=PathBuf::from("x\u{fffd}");
        assert_eq!(a.to_string_lossy(),b.to_string_lossy());
        assert_ne!(Memory::key("q",&a),Memory::key("q",&b));
    }
    #[cfg(target_os="linux")]
    #[test]
    fn writable_shared_cache_root_is_refused(){
        use std::os::unix::fs::PermissionsExt;
        let d=tempfile::tempdir().unwrap();
        fs::set_permissions(d.path(),fs::Permissions::from_mode(0o777)).unwrap();
        assert!(Memory::open(d.path(),BUDGET).is_err());
        fs::set_permissions(d.path(),fs::Permissions::from_mode(0o700)).unwrap();
        assert!(Memory::open(d.path(),BUDGET).is_ok());
    }
    #[test]
    fn damaged_or_unsafe_plan_is_a_miss_and_can_be_relearned(){
        let d=tempfile::tempdir().unwrap();
        let m=Memory::open(d.path(),BUDGET).unwrap();
        let p=d.path().join(Memory::key("q",d.path()));
        for bad in ["", "{", r#"{"version":1,"steps":[{"type":"create","path":"x","text":"no"}]}"#]{
            fs::write(&p,bad).unwrap();
            assert!(m.recall("q",d.path()).unwrap().is_none());
            assert!(!p.exists());
            assert!(m.remember_verified("q",d.path(),&sample()).unwrap());
            assert_eq!(m.recall("q",d.path()).unwrap(),Some(sample()));
        }
    }
    #[test]
    fn recall_refreshes_eviction_order(){
        let d=tempfile::tempdir().unwrap();
        let m=Memory::open(d.path(),1024).unwrap();
        let p=sample();
        assert!(m.remember_verified("a",d.path(),&p).unwrap());
        assert!(m.remember_verified("b",d.path(),&p).unwrap());
        let a=d.path().join(Memory::key("a",d.path()));
        let b=d.path().join(Memory::key("b",d.path()));
        let old=SystemTime::UNIX_EPOCH+std::time::Duration::from_secs(1_000_000_000);
        open_entry(&a).unwrap().set_modified(old).unwrap();
        open_entry(&b).unwrap().set_modified(old+std::time::Duration::from_secs(10)).unwrap();
        assert_eq!(m.recall("a",d.path()).unwrap(),Some(p));
        assert!(fs::metadata(&a).unwrap().modified().unwrap()>fs::metadata(&b).unwrap().modified().unwrap());
        m.trim(1024-fs::metadata(&a).unwrap().len(),1).unwrap();
        assert!(a.exists());assert!(!b.exists());
    }
    #[test]
    fn interrupted_publication_is_cleaned_without_touching_other_files(){
        let d=tempfile::tempdir().unwrap();
        fs::write(d.path().join(".opendive-cache-dead.tmp"),"partial").unwrap();
        fs::write(d.path().join("unrelated.txt"),"keep").unwrap();
        let m=Memory::open(d.path(),BUDGET).unwrap();
        assert!(!d.path().join(".opendive-cache-dead.tmp").exists());
        assert_eq!(fs::read_to_string(d.path().join("unrelated.txt")).unwrap(),"keep");
        assert!(m.remember_verified("q",d.path(),&sample()).unwrap());
        assert!(!m.remember_verified("q",d.path(),&sample()).unwrap());
    }
    #[cfg(unix)]
    #[test]
    fn unsafe_cache_links_fail_closed(){
        let d=tempfile::tempdir().unwrap();let outside=tempfile::tempdir().unwrap();
        let m=Memory::open(d.path(),BUDGET).unwrap();
        let victim=outside.path().join("victim");
        fs::write(&victim,"untouched").unwrap();
        let p=d.path().join(Memory::key("q",d.path()));
        std::os::unix::fs::symlink(&victim,&p).unwrap();
        assert!(m.recall("q",d.path()).is_err());
        fs::remove_file(&p).unwrap();
        fs::hard_link(&victim,&p).unwrap();
        assert!(m.recall("q",d.path()).is_err());
        assert_eq!(fs::read_to_string(victim).unwrap(),"untouched");
    }
}
