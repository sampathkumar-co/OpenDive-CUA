use anyhow::{ensure, Result, Context};
use std::{fs::{self, OpenOptions}, io::{Read,Write}, path::{Path,PathBuf}};
pub const MAX_FILE_BYTES: usize=65536;
const MAX_READ: u64=MAX_FILE_BYTES as u64;
pub fn validate_path(s:&str)->Result<()> {
    ensure!(!s.is_empty() && s.len()<=512 && !s.contains(['\\',':']) && !s.chars().any(char::is_control), "invalid relative path");
    // Keep script joiners and variation selectors, which are escaped in reviews.
    // Reject other invisible formatting in actionable names without normalizing identities.
    ensure!(!s.chars().any(|c| crate::approval::review_escape(c)&&
        !matches!(c,'\u{200C}'|'\u{200D}'|'\u{180B}'..='\u{180D}'|'\u{180F}'|
            '\u{FE00}'..='\u{FE0F}'|'\u{E0100}'..='\u{E01EF}')),
        "invisible or directional formatting in path");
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
/// Names that round-trip through the portable action path grammar.
/// This does not assert file type, permissions or future existence.
#[derive(Debug,Default,PartialEq,Eq)]
pub struct DirectoryListing {
    pub entries:Vec<String>,
    pub unsupported:usize,
}
impl DirectoryListing {
    pub(crate) fn push(&mut self,parent:&str,name:Option<String>)->Result<()>{
        ensure!(self.entries.len()+self.unsupported<1024,"directory exceeds entry limit");
        if let Some(name)=name{
            let path=if parent=="."{name.clone()}else{format!("{parent}/{name}")};
            if name!="."&&name!=".."&&!name.contains('/')&&validate_path(&path).is_ok(){
                self.entries.push(name);return Ok(());
            }
        }
        self.unsupported+=1;Ok(())
    }
}
pub struct Workspace {
    root: PathBuf,
    #[cfg(target_os = "linux")]
    directory: std::os::fd::OwnedFd,
    #[cfg(windows)]
    windows_root: fs::File,
}
#[cfg(target_os = "linux")]
fn checked_linux_metadata(fd: &std::os::fd::OwnedFd) -> Result<rustix::fs::FileType> {
    use rustix::fs::{fstat, FileType};
    let stat = fstat(fd)?;
    let kind = FileType::from_raw_mode(stat.st_mode);
    ensure!(matches!(kind, FileType::RegularFile | FileType::Directory), "not an ordinary file or directory");
    // An internal path to an external inode is not a workspace-local file.
    ensure!(kind != FileType::RegularFile || stat.st_nlink == 1, "hard-linked files are not allowed");
    Ok(kind)
}
impl Workspace {
    pub fn open(root:&Path)->Result<Self>{
        let m=fs::symlink_metadata(root).context("inspect workspace root metadata")?;
        ensure!(ordinary(&m)&&m.is_dir(),"workspace must be a real directory");
        #[cfg(windows)]
        let windows_root=crate::windows_fs::pin(root,Some(true)).context("pin workspace root")?;
        let root = fs::canonicalize(root).context("canonicalize workspace root")?;
        #[cfg(windows)]
        ensure!(crate::windows_fs::identity(&windows_root)?==crate::windows_fs::identity(&crate::windows_fs::pin(&root,Some(true)).context("pin canonical workspace root")?)?,"root changed while opening");
        #[cfg(target_os = "linux")]
        let directory = {
            use rustix::fs::{fstat, open, Mode, OFlags};
            use std::os::unix::fs::MetadataExt;
            let directory = open(&root, OFlags::PATH | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC, Mode::empty())?;
            let stat = fstat(&directory)?;
            ensure!((m.dev(), m.ino()) == (stat.st_dev, stat.st_ino), "workspace changed while opening");
            directory
        };
        Ok(Self{
            root,
            #[cfg(target_os = "linux")]
            directory,
            #[cfg(windows)]
            windows_root,
        })
    }
    // A sandboxed child receives the already selected absolute root and its
    // object identity from the trusted launcher. Canonicalizing the name may
    // require inspecting ancestors outside the child's ACL. Do not widen ACLs
    // for that purpose. The root itself is opened no-follow and every later
    // operation is relative to this pinned handle.
    #[cfg(windows)]
    pub(crate) fn open_container_root(root:&Path,identity:[u64;2])->Result<Self>{
        use anyhow::Context;
        ensure!(root.is_absolute(),"container root must be absolute");
        let windows_root=crate::windows_fs::pin(root,Some(true)).context("open authorized container root handle")?;
        ensure!(crate::windows_fs::identity(&windows_root)?==identity,"container root object changed");
        Ok(Self{root:root.to_owned(),windows_root})
    }
    pub fn root(&self)->&Path{&self.root}
    #[cfg(target_os="linux")]
    pub fn identity(&self)->Result<[u64;2]>{
        let s=rustix::fs::fstat(&self.directory)?;
        Ok([s.st_dev as u64,s.st_ino as u64])
    }
    #[cfg(windows)]
    pub fn identity(&self)->Result<[u64;2]>{crate::windows_fs::identity(&self.windows_root)}
    #[cfg(not(any(target_os="linux",windows)))]
    pub fn identity(&self)->Result<[u64;2]>{anyhow::bail!("workspace identity unavailable")}
    #[cfg(windows)]
    fn windows_parents(&self,s:&str)->Result<Vec<fs::File>>{
        validate_path(s)?;
        // Retain each ancestor handle until the operation and verification
        // finish. A renamed absolute-path ancestor cannot redirect traversal.
        let mut pins=vec![self.windows_root.try_clone().context("duplicate pinned workspace root")?];
        if let Some((parent,_))=s.rsplit_once('/'){
            for p in parent.split('/'){
                let next=crate::windows_fs::relative_pin(pins.last().unwrap(),p,Some(true)).context("pin relative parent")?;
                pins.push(next);
            }
        }
        Ok(pins)
    }
    #[cfg(windows)]
    fn windows_target(&self,s:&str,directory:Option<bool>)->Result<(Vec<fs::File>,fs::File)>{
        let pins=self.windows_parents(s)?;
        let target=if s=="."{
            let f=self.windows_root.try_clone()?;
            crate::windows_fs::check(&f,directory)?;f
        }else{
            crate::windows_fs::relative_pin(pins.last().unwrap(),s.rsplit('/').next().unwrap(),directory).context("pin relative target")?
        };
        Ok((pins,target))
    }
    #[cfg(not(any(target_os = "linux",windows)))]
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
    #[cfg(target_os = "linux")]
    fn linux_open(&self, s: &str, flags: rustix::fs::OFlags) -> Result<std::os::fd::OwnedFd> {
        use rustix::fs::{openat2, Mode, OFlags, ResolveFlags};
        validate_path(s)?;
        // Resolve from the pinned workspace root in one kernel operation.
        // If the kernel cannot enforce these flags, return its error; never fall back.
        Ok(openat2(&self.directory, s, flags | OFlags::CLOEXEC, Mode::empty(),
            ResolveFlags::BENEATH | ResolveFlags::NO_SYMLINKS | ResolveFlags::NO_XDEV)?)
    }
    pub fn exists(&self, s: &str) -> Result<()> {
        #[cfg(target_os = "linux")]
        checked_linux_metadata(&self.linux_open(s, rustix::fs::OFlags::PATH)?)?;
        #[cfg(not(any(target_os = "linux",windows)))]
        self.resolve(s, false)?;
        #[cfg(windows)]
        {let (_pins,_target)=self.windows_target(s,None)?;}
        Ok(())
    }
    /// Missing targets are a normal observation. Permission, link, and path
    /// violations remain errors; do not retry with weaker path resolution.
    pub fn probe(&self,s:&str)->Result<bool>{
        match self.exists(s){
            Ok(())=>Ok(true),
            Err(e)=>{
                #[cfg(target_os="linux")]
                if e.downcast_ref::<rustix::io::Errno>()==Some(&rustix::io::Errno::NOENT){return Ok(false);}
                #[cfg(windows)]
                if e.downcast_ref::<std::io::Error>().is_some_and(|x|matches!(x.raw_os_error(),Some(2|3))){return Ok(false);}
                #[cfg(not(any(target_os="linux",windows)))]
                if e.downcast_ref::<std::io::Error>().is_some_and(|x|x.kind()==std::io::ErrorKind::NotFound){return Ok(false);}
                Err(e)
            }
        }
    }
    /// Compatibility API: do not silently omit unrepresentable entries.
    pub fn list(&self,s:&str)->Result<Vec<String>>{
        let report=self.list_report(s)?;
        ensure!(report.unsupported==0,"directory contains unsupported names; use list_report");
        Ok(report.entries)
    }
    #[cfg(target_os = "linux")]
    pub fn list_report(&self, s: &str) -> Result<DirectoryListing> {
        use rustix::fs::{Dir, OFlags};
        let fd = self.linux_open(s, OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NONBLOCK)?;
        let mut out = DirectoryListing::default();
        for entry in Dir::read_from(fd)? {
            let entry = entry?;
            let name = entry.file_name();
            if matches!(name.to_bytes(), b"." | b"..") { continue; }
            out.push(s,name.to_str().ok().map(str::to_owned))?;
        }
        out.entries.sort();
        Ok(out)
    }
    #[cfg(windows)]
    pub fn list_report(&self,s:&str)->Result<DirectoryListing>{
        let (_pins,dir)=self.windows_target(s,Some(true))?;
        crate::windows_fs::list_report_handle(&dir,s)
    }
    #[cfg(not(any(target_os = "linux",windows)))]
    pub fn list_report(&self,s:&str)->Result<DirectoryListing>{
        let p=self.resolve(s,false)?;
        let mut out=DirectoryListing::default();
        for e in fs::read_dir(p)? {
            out.push(s,e?.file_name().into_string().ok())?;
        }
        out.entries.sort();Ok(out)
    }
    #[cfg(target_os="linux")]
    fn verify_linux_read(&self,s:&str,file:&fs::File,before:&fs::Metadata)->Result<()>{
        use std::os::unix::fs::MetadataExt;
        let after=file.metadata()?;
        // Refuse observed modifications, link-count changes or replacement
        // before releasing bytes. This is not an atomic snapshot against an
        // adversarial same-user writer; the pinned root remains authoritative.
        ensure!(ordinary(&after)&&after.is_file()
            && (before.dev(),before.ino(),before.len(),before.mode(),before.nlink())
                ==(after.dev(),after.ino(),after.len(),after.mode(),after.nlink())
            && (before.mtime(),before.mtime_nsec(),before.ctime(),before.ctime_nsec())
                ==(after.mtime(),after.mtime_nsec(),after.ctime(),after.ctime_nsec()),
            "file changed during read");
        let target=self.linux_open(s,rustix::fs::OFlags::PATH)?;
        ensure!(checked_linux_metadata(&target)?==rustix::fs::FileType::RegularFile,"read target changed");
        let named=rustix::fs::fstat(&target)?;
        ensure!((named.st_dev,named.st_ino)==(after.dev(),after.ino()),"read path changed before verification");
        Ok(())
    }
    #[cfg(target_os = "linux")]
    pub fn read(&self, s: &str) -> Result<String> {
        use rustix::fs::{fstat, open, FileType, Mode, OFlags};
        use std::os::fd::AsRawFd;
        // Metadata-only first: do not open a FIFO or device as a data stream.
        let fd = self.linux_open(s, OFlags::PATH)?;
        ensure!(checked_linux_metadata(&fd)? == FileType::RegularFile, "not a file");
        let before = fstat(&fd)?;
        // Re-open the pinned inode, not the workspace path; unavailable procfs fails closed.
        let data = open(format!("/proc/self/fd/{}", fd.as_raw_fd()),
            OFlags::RDONLY | OFlags::NONBLOCK | OFlags::CLOEXEC, Mode::empty())?;
        let after = fstat(&data)?;
        ensure!((before.st_dev, before.st_ino) == (after.st_dev, after.st_ino)
            && checked_linux_metadata(&data)? == FileType::RegularFile, "file changed while opening");
        let mut file=fs::File::from(data);
        let snapshot=file.metadata()?;
        ensure!(ordinary(&snapshot)&&snapshot.is_file(),"unsafe read snapshot");
        let mut b = Vec::new();
        (&mut file).take(MAX_READ+1).read_to_end(&mut b)?;
        ensure!(b.len() as u64<=MAX_READ,"file exceeds read limit");
        self.verify_linux_read(s,&file,&snapshot)?;
        Ok(String::from_utf8(b)?)
    }
    #[cfg(windows)]
    pub fn read(&self,s:&str)->Result<String>{
        let (_pins,mut file)=self.windows_target(s,Some(false))?;
        let mut b=Vec::new();(&mut file).take(MAX_READ+1).read_to_end(&mut b).context("read pinned file")?;
        ensure!(b.len() as u64<=MAX_READ,"file exceeds read limit");
        // The no-write/no-delete share reservation remains held. Recheck
        // file type, reparse state and hardlink count before releasing bytes.
        crate::windows_fs::check(&file,Some(false))?;
        Ok(String::from_utf8(b)?)
    }
    #[cfg(not(any(target_os = "linux",windows)))]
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
    #[cfg(target_os = "linux")]
    pub fn restrict(&self)->Result<()>{
        crate::isolation::restrict_fd(&self.directory)
    }
    // Isolated mutation requires a workspace whose directory entries are
    // not writable by other unprivileged identities. Check the pinned object,
    // never chmod/chown a caller's workspace or trust a substituted path.
    // Same-UID processes and privileged actors remain outside this guard.
    #[cfg(target_os="linux")]
    pub(crate) fn validate_isolated_write_root(&self)->Result<()>{
        let s=rustix::fs::fstat(&self.directory)?;
        ensure!(s.st_uid==unsafe{libc::geteuid()} && s.st_mode & 0o022==0,
            "isolated mutation requires a user-owned workspace root not writable by group or others");
        Ok(())
    }
    #[cfg(target_os="linux")]
    pub fn restrict_for_action(&self,write:bool)->Result<()>{crate::isolation::restrict_fd_access(&self.directory,write)}
    #[cfg(not(target_os = "linux"))]
    pub fn restrict(&self)->Result<()>{
        crate::isolation::restrict_workspace(&self.root)
    }
    #[cfg(target_os = "linux")]
    fn linux_parent(&self,s:&str)->Result<(std::os::fd::OwnedFd,String)>{
        validate_path(s)?;
        ensure!(s!=".","cannot create root");
        let (parent,name)=s.rsplit_once('/').unwrap_or((".",s));
        Ok((self.linux_open(parent,rustix::fs::OFlags::PATH|rustix::fs::OFlags::DIRECTORY)?,name.to_owned()))
    }
    #[cfg(target_os="linux")]
    fn verify_linux_directory(&self,s:&str,parent:&std::os::fd::OwnedFd,created:&std::os::fd::OwnedFd)->Result<()>{
        use rustix::fs::{fstat,OFlags,FileType};
        let (parent_path,_)=s.rsplit_once('/').unwrap_or((".",s));
        let named_parent=self.linux_open(parent_path,OFlags::PATH|OFlags::DIRECTORY)?;
        let p=fstat(parent)?;let q=fstat(&named_parent)?;
        ensure!((p.st_dev,p.st_ino)==(q.st_dev,q.st_ino),"directory parent changed before verification");
        let named=self.linux_open(s,OFlags::PATH|OFlags::DIRECTORY)?;
        let a=fstat(created)?;let b=fstat(&named)?;
        ensure!(checked_linux_metadata(created)?==FileType::Directory
            && checked_linux_metadata(&named)?==FileType::Directory
            && (a.st_dev,a.st_ino)==(b.st_dev,b.st_ino),"directory identity changed before verification");
        Ok(())
    }
    #[cfg(target_os = "linux")]
    pub fn mkdir(&self,s:&str)->Result<()>{
        use rustix::fs::{mkdirat,openat2,Mode,OFlags,ResolveFlags};
        let (parent,name)=self.linux_parent(s)?;
        mkdirat(&parent,name.as_str(),Mode::RUSR|Mode::WUSR|Mode::XUSR)?;
        // mkdirat does not return a handle; this is the first post-create
        // observation, not an atomic identity proof against hostile rename.
        let created=openat2(&parent,name.as_str(),OFlags::PATH|OFlags::DIRECTORY|OFlags::CLOEXEC,
            Mode::empty(),ResolveFlags::BENEATH|ResolveFlags::NO_SYMLINKS|ResolveFlags::NO_XDEV)?;
        self.verify_linux_directory(s,&parent,&created)
    }
    #[cfg(target_os = "linux")]
    pub fn create(&self,s:&str,text:&str)->Result<()>{
        use rustix::fs::{openat2,Mode,OFlags,ResolveFlags,FileType,fstat};
        use std::io::{Seek,SeekFrom};
        ensure!(text.len()<=MAX_FILE_BYTES,"payload exceeds limit");
        validate_path(s)?;ensure!(s!=".","cannot create root");
        let fd=openat2(&self.directory,s,OFlags::RDWR|OFlags::CREATE|OFlags::EXCL|OFlags::CLOEXEC|OFlags::NONBLOCK,
            Mode::RUSR|Mode::WUSR,ResolveFlags::BENEATH|ResolveFlags::NO_SYMLINKS|ResolveFlags::NO_XDEV)?;
        ensure!(checked_linux_metadata(&fd)?==FileType::RegularFile,"unsafe created file");
        let before=fstat(&fd)?;
        let mut file=fs::File::from(fd);
        file.write_all(text.as_bytes())?;file.sync_all()?;file.seek(SeekFrom::Start(0))?;
        let mut b=Vec::new();(&mut file).take(MAX_READ+1).read_to_end(&mut b)?;
        ensure!(b==text.as_bytes(),"content verification failed");
        let target=self.linux_open(s,OFlags::PATH)?;
        let after=fstat(&target)?;
        ensure!(checked_linux_metadata(&target)?==FileType::RegularFile&&(before.st_dev,before.st_ino)==(after.st_dev,after.st_ino),"created path changed before verification");
        Ok(())
    }
    #[cfg(windows)]
    pub fn mkdir(&self,s:&str)->Result<()>{
        let _pins=self.windows_parents(s)?;ensure!(s!=".","cannot create root");
        let _created=crate::windows_fs::relative_create(_pins.last().unwrap(),s.rsplit('/').next().unwrap(),true)?;Ok(())
    }
    #[cfg(windows)]
    pub fn create(&self,s:&str,text:&str)->Result<()>{
        use std::io::{Seek,SeekFrom};
        ensure!(text.len()<=MAX_FILE_BYTES,"payload exceeds limit");
        let _pins=self.windows_parents(s)?;ensure!(s!=".","cannot create root");
        let mut f=crate::windows_fs::relative_create(_pins.last().unwrap(),s.rsplit('/').next().unwrap(),false)?;
        f.write_all(text.as_bytes())?;f.sync_all()?;f.seek(SeekFrom::Start(0))?;
        let mut b=Vec::new();(&mut f).take(MAX_READ+1).read_to_end(&mut b)?;
        ensure!(b==text.as_bytes(),"content verification failed");
        crate::windows_fs::check(&f,Some(false))?;
        Ok(())
    }
    #[cfg(not(any(target_os = "linux",windows)))]
    pub fn mkdir(&self,s:&str)->Result<()>{
        let p=self.resolve(s,true)?;fs::create_dir(&p)?;
        ensure!(self.resolve(s,false)?.is_dir(),"directory verification failed");Ok(())
    }
    #[cfg(not(any(target_os = "linux",windows)))]
    pub fn create(&self,s:&str,text:&str)->Result<()>{
        ensure!(text.len()<=MAX_FILE_BYTES,"payload exceeds limit");
        let p=self.resolve(s,true)?;
        let mut f=OpenOptions::new().write(true).create_new(true).open(&p)?;
        f.write_all(text.as_bytes())?;f.sync_all()?;drop(f);
        let mut b=Vec::new();
        fs::File::open(self.resolve(s,false)?)?.take(MAX_READ+1).read_to_end(&mut b)?;
        ensure!(b==text.as_bytes(),"content verification failed");
        Ok(())
    }
}


#[cfg(test)]
mod recovery_path_tests {
    use super::validate_path;
    #[test]
    fn rejects_directional_controls_in_every_path_component(){
        for c in ['\u{061C}','\u{200E}','\u{200F}','\u{202A}','\u{202B}','\u{202C}','\u{202D}','\u{202E}','\u{2066}','\u{2067}','\u{2068}','\u{2069}'] {
            assert!(validate_path(&format!("a{c}/file.txt")).is_err());
            assert!(validate_path(&format!("dir/a{c}txt.exe")).is_err());
        }
    }
    #[test]
    fn preserves_unicode_names_and_script_joiners(){
        for p in ["తెలుగు.txt","مرحبا.txt","dir/日本語.txt","క\u{0C4D}\u{200C}.txt","క\u{0C4D}\u{200D}.txt"] {
            assert!(validate_path(p).is_ok(),"{p}");
        }
    }
}


#[cfg(test)]
mod listing_tests{
    use super::*;
    #[test]
    fn full_relative_path_budget_and_all_entries_count(){
        let mut r=DirectoryListing::default();
        let parent=format!("{}/{}", "a".repeat(250),"b".repeat(250));
        r.push(&parent,Some("short".into())).unwrap();
        r.push(&parent,Some("x".repeat(20))).unwrap();
        r.push(&parent,None).unwrap();
        assert_eq!(r.entries,vec!["short"]);
        assert_eq!(r.unsupported,2);
        for _ in 3..1024{r.push(".",None).unwrap();}
        assert!(r.push(".",Some("safe".into())).is_err());
    }
}


#[cfg(all(test,target_os="linux"))]
mod read_boundary_tests{
    use super::*;
    #[test]
    fn read_postcondition_rejects_changed_content_and_link_count(){
        let d=tempfile::tempdir().unwrap();
        let path=d.path().join("note");
        fs::write(&path,"original").unwrap();
        let w=Workspace::open(d.path()).unwrap();
        let file=fs::File::open(&path).unwrap();
        let before=file.metadata().unwrap();
        assert!(w.verify_linux_read("note",&file,&before).is_ok());
        fs::write(&path,"different length").unwrap();
        assert!(w.verify_linux_read("note",&file,&before).is_err());
        let before=file.metadata().unwrap();
        fs::hard_link(&path,d.path().join("alias")).unwrap();
        assert!(w.verify_linux_read("note",&file,&before).is_err());
    }
    #[test]
    fn read_postcondition_rejects_replaced_name(){
        let d=tempfile::tempdir().unwrap();
        let path=d.path().join("note");
        fs::write(&path,"original").unwrap();
        let w=Workspace::open(d.path()).unwrap();
        let file=fs::File::open(&path).unwrap();
        fs::rename(&path,d.path().join("old")).unwrap();
        fs::write(&path,"replacement").unwrap();
        // Take the snapshot after rename to isolate the name identity check.
        let before=file.metadata().unwrap();
        assert!(w.verify_linux_read("note",&file,&before).is_err());
        assert_eq!(w.read("note").unwrap(),"replacement");
    }
}


#[cfg(all(test,target_os="linux"))]
mod directory_boundary_tests{
    use super::*;
    use rustix::fs::OFlags;
    #[test]
    fn directory_verifier_rejects_replaced_child(){
        let d=tempfile::tempdir().unwrap();
        let w=Workspace::open(d.path()).unwrap();
        w.mkdir("child").unwrap();
        let (parent,_)=w.linux_parent("child").unwrap();
        let original=w.linux_open("child",OFlags::PATH|OFlags::DIRECTORY).unwrap();
        assert!(w.verify_linux_directory("child",&parent,&original).is_ok());
        fs::rename(d.path().join("child"),d.path().join("old")).unwrap();
        fs::create_dir(d.path().join("child")).unwrap();
        assert!(w.verify_linux_directory("child",&parent,&original).is_err());
    }
    #[test]
    fn directory_verifier_rejects_replaced_parent(){
        let d=tempfile::tempdir().unwrap();
        let w=Workspace::open(d.path()).unwrap();
        w.mkdir("parent").unwrap();w.mkdir("parent/child").unwrap();
        let (parent,_)=w.linux_parent("parent/child").unwrap();
        let original=w.linux_open("parent/child",OFlags::PATH|OFlags::DIRECTORY).unwrap();
        fs::rename(d.path().join("parent"),d.path().join("old")).unwrap();
        fs::create_dir_all(d.path().join("parent/child")).unwrap();
        assert!(w.verify_linux_directory("parent/child",&parent,&original).is_err());
    }
}


#[cfg(test)]
#[test]
fn filename_formatting_keeps_script_joiners_without_hidden_separator_aliases(){
    for hidden in ['\u{00ad}','\u{200b}','\u{2060}','\u{feff}']{
        assert!(validate_path(&format!("doc{hidden}.txt")).is_err());
    }
    for path in ["తెలుగు.txt","తెలుగు\u{200d}పేరు.txt","نام\u{200c}نامه.txt","東京.txt"]{
        assert!(validate_path(path).is_ok(),"{path}");
    }
    let path="తెలుగు\u{200d}పేరు.txt";
    let rendered=crate::approval::display_json(path).unwrap();
    assert!(rendered.contains(r"\u200d"));
    assert_eq!(serde_json::from_str::<String>(&rendered).unwrap(),path);
}
