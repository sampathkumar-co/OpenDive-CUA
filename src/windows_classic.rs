//! Read-only App Paths registry discovery. Does not expand environment
//! variables, invoke shell handlers, load DLLs, or execute registration data.
use anyhow::{ensure,Result};
use serde_json::{json,Value};
use crate::app_identity::{ClassicRegistration,RegistrationSource,query_valid,classic_name_valid,classic_path_valid};
use std::{ffi::c_void,time::Instant};
type H=*mut c_void;
#[link(name="advapi32")]extern "system"{
    fn RegOpenKeyExW(key:H,sub:*const u16,options:u32,access:u32,out:*mut H)->i32;
    fn RegEnumKeyExW(key:H,index:u32,name:*mut u16,len:*mut u32,reserved:*mut u32,class:*mut u16,class_len:*mut u32,write:*mut c_void)->i32;
    fn RegQueryValueExW(key:H,name:*const u16,reserved:*mut u32,kind:*mut u32,data:*mut u8,bytes:*mut u32)->i32;
    fn RegCloseKey(key:H)->i32;
}
#[link(name="kernel32")]extern "system"{fn GetDriveTypeW(root:*const u16)->u32;}
struct Key(H);
impl Drop for Key{fn drop(&mut self){unsafe{RegCloseKey(self.0);}}}
fn wide(s:&str)->Vec<u16>{s.encode_utf16().chain(std::iter::once(0)).collect()}
fn open(h:H,path:&str,access:u32)->Result<Option<Key>>{
 let mut out=std::ptr::null_mut();
 let status=unsafe{RegOpenKeyExW(h,wide(path).as_ptr(),0,access,&mut out)};
 if status==2||status==3{return Ok(None)}
 ensure!(status==0&&!out.is_null(),"App Paths registry open failed ({status})");
 Ok(Some(Key(out)))
}
fn read_path(parent:H,name:&str)->Result<Option<String>>{
 let Some(k)=open(parent,name,1)? else{return Ok(None)};
 let(mut kind,mut bytes)=(0,2050u32);let mut buf=[0u16;1025];
 let status=unsafe{RegQueryValueExW(k.0,std::ptr::null(),std::ptr::null_mut(),&mut kind,buf.as_mut_ptr().cast(),&mut bytes)};
 // Only literal REG_SZ. No expansion, command lines or unterminated data.
 if status!=0||kind!=1||bytes<2||bytes>2050||bytes%2!=0{return Ok(None)}
 let b=&buf[..bytes as usize/2];if b.last()!=Some(&0)||b[..b.len()-1].contains(&0){return Ok(None)}
 let Ok(path)=String::from_utf16(&b[..b.len()-1]) else{return Ok(None)};
 if classic_path_valid(&path).is_err(){return Ok(None)}
 // Fixed local drives only. No removable devices or network shares.
 if unsafe{GetDriveTypeW(wide(&path[..3]).as_ptr())}!=3{return Ok(None)}
 Ok(Some(path))
}
pub fn discover(query:&str)->Result<Value>{
 query_valid(query)?;let started=Instant::now();let q=query.to_lowercase();
 let path=r"SOFTWARE\Microsoft\Windows\CurrentVersion\App Paths";
 let mut apps=Vec::new();let mut truncated=false;let mut skipped=0u32;let mut unresolved_views=0u32;
 for (source,hive,view) in [
 (RegistrationSource::Machine64,0x80000002u32,0x100u32),(RegistrationSource::Machine32,0x80000002,0x200),
 (RegistrationSource::User64,0x80000001,0x100),(RegistrationSource::User32,0x80000001,0x200)]{
  let h=hive as i32 as isize as H;
  let key=match open(h,path,9|view){Ok(Some(k))=>k,Ok(None)=>continue,Err(_)=>{unresolved_views+=1;continue}};
  let mut complete=false;
  for i in 0..2048{
   let mut name=[0u16;257];let mut len=257u32;
   let status=unsafe{RegEnumKeyExW(key.0,i,name.as_mut_ptr(),&mut len,std::ptr::null_mut(),std::ptr::null_mut(),std::ptr::null_mut(),std::ptr::null_mut())};
   if status==259{complete=true;break}
   if status==234{skipped+=1;continue}
   ensure!(status==0&&len>0&&len<257,"App Paths enumeration failed ({status})");
   let Ok(name)=String::from_utf16(&name[..len as usize])else{skipped+=1;continue};
   if !name.to_lowercase().contains(&q){continue}
   if classic_name_valid(&name).is_err(){skipped+=1;continue}
   match read_path(key.0,&name){
    Ok(Some(registered_path))=>{
     if apps.len()>=64{truncated=true;break}
     let row=ClassicRegistration{source,executable_name:name,registered_path};row.validate()?;apps.push(row);
    },_=>skipped+=1
   }
  }
  truncated|=!complete;
  if apps.len()>=64{break}
 }
 Ok(json!({"verified":true,"adapter":"windows_registered_app_paths","registrations":apps,"truncated":truncated,"unresolved_views":unresolved_views,"skipped_matching_entries":skipped,"authorization":"observation_only","executable_existence_verified":false,"complete_installed_software_inventory":false,"observation_us":started.elapsed().as_micros()}))
}

pub fn revalidate(app:&ClassicRegistration)->Result<()> {
    let view=match app.source{
        RegistrationSource::Machine64=>0x100,
        RegistrationSource::Machine32=>0x200,
        _=>anyhow::bail!("machine registration required")
    };
    let key=open(0x80000002u32 as i32 as isize as H,
        r"SOFTWARE\Microsoft\Windows\CurrentVersion\App Paths",9|view)?
        .ok_or_else(||anyhow::anyhow!("registration view absent"))?;
    ensure!(read_path(key.0,&app.executable_name)?.as_ref()==Some(&app.registered_path),
        "registration absent or changed");
    Ok(())
}
