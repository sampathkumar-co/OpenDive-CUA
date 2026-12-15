//! Hold Windows directory handles without write/delete sharing during operations.
//! This is a defensive path boundary, not AppContainer or a complete ACL sandbox.
#![cfg(windows)]
use anyhow::{ensure,Result};
use std::{ffi::c_void,fs::{File,OpenOptions},mem::MaybeUninit,os::windows::{fs::OpenOptionsExt,io::AsRawHandle},path::Path};
pub const OPEN_REPARSE:u32=0x00200000;
const BACKUP_SEMANTICS:u32=0x02000000;
const READ_SHARE:u32=1;
#[repr(C)]
struct FileTime{low:u32,high:u32}
#[repr(C)]
struct Info{attributes:u32,creation:FileTime,access:FileTime,write:FileTime,volume:u32,size_high:u32,size_low:u32,links:u32,index_high:u32,index_low:u32}
#[link(name="kernel32")]
extern "system"{fn GetFileInformationByHandle(h:*mut c_void,info:*mut Info)->i32;}
fn info(file:&File)->Result<Info>{
    let mut i=MaybeUninit::uninit();
    if unsafe{GetFileInformationByHandle(file.as_raw_handle(),i.as_mut_ptr())}==0{return Err(std::io::Error::last_os_error().into());}
    Ok(unsafe{i.assume_init()})
}
pub fn identity(file:&File)->Result<[u64;2]>{
    let i=info(file)?;
    Ok([i.volume as u64,((i.index_high as u64)<<32)|i.index_low as u64])
}
pub fn check(file:&File,directory:Option<bool>)->Result<()>{
    let i=info(file)?;
    ensure!(i.attributes & 0x400==0,"reparse points refused");
    let is_dir=i.attributes & 0x10!=0;
    if let Some(wanted)=directory{ensure!(wanted==is_dir,"unexpected object type");}
    ensure!(is_dir||i.links==1,"hard-linked file refused");
    ensure!(file.metadata()?.is_dir()||file.metadata()?.is_file(),"special object refused");
    Ok(())
}
pub fn pin(path:&Path,directory:Option<bool>)->Result<File>{
    let file=OpenOptions::new().access_mode(0x80).share_mode(READ_SHARE)
        .custom_flags(BACKUP_SEMANTICS|OPEN_REPARSE).open(path)?;
    check(&file,directory)?;Ok(file)
}
pub fn read(path:&Path)->Result<File>{
    let file=OpenOptions::new().read(true).share_mode(READ_SHARE).custom_flags(OPEN_REPARSE).open(path)?;
    check(&file,Some(false))?;Ok(file)
}
pub fn create(path:&Path)->Result<File>{
    let file=OpenOptions::new().read(true).write(true).create_new(true).share_mode(READ_SHARE)
        .custom_flags(OPEN_REPARSE).open(path)?;
    check(&file,Some(false))?;Ok(file)
}
