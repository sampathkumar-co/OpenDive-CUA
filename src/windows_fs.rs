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
    // FILE_READ_ATTRIBUTES alone does not participate in normal share checks.
    // FILE_READ_DATA / FILE_LIST_DIRECTORY forces a real read share reservation.
    let file=OpenOptions::new().access_mode(0x81).share_mode(READ_SHARE)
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


// NT relative opens are anchored to a live, validated parent handle. Each
// name is a single validated component. Reparse points are opened, never
// followed, and rejected. No absolute path lookup after the root is pinned.
#[repr(C)]
struct UnicodeString{length:u16,maximum_length:u16,buffer:*mut u16}
#[repr(C)]
struct ObjectAttributes{length:u32,root:*mut c_void,name:*mut UnicodeString,attributes:u32,security:*mut c_void,qos:*mut c_void}
#[repr(C)]
struct IoStatus{status:usize,information:usize}
#[link(name="ntdll")]
extern "system"{
    fn NtCreateFile(out:*mut *mut c_void,access:u32,attr:*mut ObjectAttributes,ios:*mut IoStatus,
        allocation:*const i64,file_attrs:u32,share:u32,disposition:u32,options:u32,ea:*const c_void,ea_len:u32)->i32;
    fn RtlNtStatusToDosError(status:i32)->u32;
    fn NtQueryDirectoryFile(file:*mut c_void,event:*mut c_void,apc:*mut c_void,context:*mut c_void,
        ios:*mut IoStatus,buffer:*mut c_void,length:u32,info_class:u32,single:u8,pattern:*mut UnicodeString,restart:u8)->i32;
}
const SYNCHRONIZE:u32=0x00100000;
const READ_DATA:u32=0x0001;
const WRITE_DATA:u32=0x0002;
const READ_ATTRIBUTES:u32=0x0080;
const FILE_OPEN:u32=1;
const FILE_CREATE:u32=2;
const DIRECTORY_FILE:u32=1;
const NON_DIRECTORY_FILE:u32=0x40;
const SYNCHRONOUS_IO_NONALERT:u32=0x20;
const OPEN_REPARSE_POINT:u32=0x00200000;
fn nt_error(status:i32)->anyhow::Error{
    std::io::Error::from_raw_os_error(unsafe{RtlNtStatusToDosError(status)} as i32).into()
}
fn relative(parent:&File,name:&str,directory:Option<bool>,create:bool,write:bool)->Result<File>{
    use std::os::windows::io::FromRawHandle;
    crate::workspace::validate_path(name)?;
    ensure!(name!="."&&!name.contains('/'),"expected one relative component");
    let mut wide:Vec<u16>=name.encode_utf16().collect();
    let n=u16::try_from(wide.len()*2)?;
    let mut u=UnicodeString{length:n,maximum_length:n,buffer:wide.as_mut_ptr()};
    let mut attr=ObjectAttributes{length:std::mem::size_of::<ObjectAttributes>() as u32,root:parent.as_raw_handle(),
        name:&mut u,attributes:0x40,security:std::ptr::null_mut(),qos:std::ptr::null_mut()};
    let mut ios=IoStatus{status:0,information:0};
    let mut out=std::ptr::null_mut();
    let kind=match directory{Some(true)=>DIRECTORY_FILE,Some(false)=>NON_DIRECTORY_FILE,None=>0};
    let access=SYNCHRONIZE|READ_DATA|READ_ATTRIBUTES|if write{WRITE_DATA}else{0};
    let status=unsafe{NtCreateFile(&mut out,access,&mut attr,&mut ios,std::ptr::null(),
        0,READ_SHARE,if create{FILE_CREATE}else{FILE_OPEN},kind|SYNCHRONOUS_IO_NONALERT|OPEN_REPARSE_POINT,std::ptr::null(),0)};
    if status<0{return Err(nt_error(status));}
    ensure!(!out.is_null(),"native open returned no handle");
    let file=unsafe{File::from_raw_handle(out)};
    // FILE_CREATED is the native completion disposition of FILE_CREATE.
    // Do not treat a different completion disposition as successful creation.
    if create{ensure!(ios.information==2,"native create disposition mismatch");}
    check(&file,directory)?;
    Ok(file)
}
pub fn relative_pin(parent:&File,name:&str,directory:Option<bool>)->Result<File>{relative(parent,name,directory,false,false)}
pub fn relative_create(parent:&File,name:&str,directory:bool)->Result<File>{relative(parent,name,Some(directory),true,!directory)}
pub fn list_handle(dir:&File)->Result<Vec<String>>{
    let report=list_report_handle(dir,".")?;
    ensure!(report.unsupported==0,"directory contains unsupported names");
    Ok(report.entries)
}
pub(crate) fn list_report_handle(dir:&File,parent:&str)->Result<crate::workspace::DirectoryListing>{
    check(dir,Some(true))?;
    let mut result=crate::workspace::DirectoryListing::default();
    let mut buffer=[0u64;8192]; // aligned native output buffer
    let mut restart=1u8;
    loop{
        let mut ios=IoStatus{status:0,information:0};
        // FileNamesInformation: NextEntryOffset, FileIndex, FileNameLength,
        // followed by UTF-16 filename. Read from this specific directory object.
        let status=unsafe{NtQueryDirectoryFile(dir.as_raw_handle(),std::ptr::null_mut(),std::ptr::null_mut(),
            std::ptr::null_mut(),&mut ios,buffer.as_mut_ptr().cast(),std::mem::size_of_val(&buffer) as u32,12,0,std::ptr::null_mut(),restart)};
        restart=0;
        if status as u32==0x80000006{break;} // STATUS_NO_MORE_FILES
        if status<0{return Err(nt_error(status));}
        ensure!(ios.information>=12&&ios.information<=std::mem::size_of_val(&buffer),"invalid directory response");
        let data=unsafe{std::slice::from_raw_parts(buffer.as_ptr().cast::<u8>(),ios.information)};
        let mut offset=0usize;
        loop{
            ensure!(offset+12<=data.len(),"invalid directory record");
            let next=u32::from_ne_bytes(data[offset..offset+4].try_into()?) as usize;
            let len=u32::from_ne_bytes(data[offset+8..offset+12].try_into()?) as usize;
            ensure!(len%2==0&&len<=data.len()-offset-12,"invalid directory name");
            let name:Vec<u16>=data[offset+12..offset+12+len].chunks_exact(2).map(|x|u16::from_ne_bytes([x[0],x[1]])).collect();
            let name=String::from_utf16(&name).ok();
            if !matches!(name.as_deref(),Some("."|"..")){
                result.push(parent,name)?;
            }
            if next==0{break;}
            ensure!(next>=12+len&&next<=data.len()-offset,"invalid directory next offset");
            offset+=next;
        }
    }
    result.entries.sort();Ok(result)
}
