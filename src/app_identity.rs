//! Platform-independent application identities. Discovery and activation are
//! distinct from execution permission or process ownership.
use anyhow::{ensure,Result};
use serde::{Serialize,Deserialize};
#[derive(Clone,Debug,PartialEq,Eq,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AppIdentity{pub name:String,pub app_id:String}
pub fn query_valid(q:&str)->Result<()>{
    ensure!(!q.trim().is_empty()&&q.encode_utf16().count()<=128&&!q.chars().any(char::is_control),"invalid app search query");Ok(())
}
impl AppIdentity{
    pub fn validate(&self)->Result<()>{
        ensure!([&self.name,&self.app_id].iter().all(|s|!s.trim().is_empty()&&s.encode_utf16().count()<=512&&!s.chars().any(char::is_control)),"invalid catalog identity");Ok(())
    }
    pub fn packaged_id(&self)->Result<()>{
        self.validate()?;
        let (family,application)=self.app_id.split_once('!').ok_or_else(||anyhow::anyhow!("only packaged activation supported"))?;
        ensure!(!family.is_empty()&&!application.is_empty()&&family.contains('_')&&family.bytes().chain(application.bytes()).all(|c|c.is_ascii_alphanumeric()||b"._-".contains(&c)),"invalid packaged application identity");Ok(())
    }
    /// Interpret only registered System-folder identities already supported by
    /// the supervised launcher. Shell paths and generic legacy delegation
    /// have no objective activation adapter.
    pub fn scoped_system_app(&self)->Option<crate::engine::ScopedApp>{
        self.validate().ok()?;
        let (folder,image)=self.app_id.split_once('\\')?;
        if !folder.eq_ignore_ascii_case("{1AC14E77-02E7-4E5D-B744-2EB1AE5198B7}"){
            return None;
        }
        match image.to_ascii_lowercase().as_str(){
            "charmap.exe"=>Some(crate::engine::ScopedApp::CharacterMap),
            "winver.exe"=>Some(crate::engine::ScopedApp::WindowsVersion),
            _=>None,
        }
    }
}
#[cfg(test)]
mod tests{
    use super::*;
    #[test]fn strict_app_identity(){
        assert!(AppIdentity{name:"Any installed app".into(),app_id:"Publisher.App_123456789abcd!App".into()}.packaged_id().is_ok());
        for bad in ["cmd.exe","shell:AppsFolder","foo!bar","a_b!x!y","a_b!x /arg","a_b!x\\path","a_b!","a_b!x\0"]{
            assert!(AppIdentity{name:"App".into(),app_id:bad.into()}.packaged_id().is_err());
        }
        assert!(query_valid("").is_err());assert!(query_valid("x\n").is_err());assert!(query_valid("Calculator").is_ok());
    }
    #[test]fn objective_classic_activation_only_reuses_supervised_system_apps(){
        let mut app=AppIdentity{name:"Character Map".into(),
            app_id:r"{1AC14E77-02E7-4E5D-B744-2EB1AE5198B7}\charmap.exe".into()};
        assert!(matches!(app.scoped_system_app(),Some(crate::engine::ScopedApp::CharacterMap)));
        for id in [r"C:\Windows\System32\charmap.exe",r"{wrong}\charmap.exe",
            r"{1AC14E77-02E7-4E5D-B744-2EB1AE5198B7}\calc.exe",
            r"{1AC14E77-02E7-4E5D-B744-2EB1AE5198B7}\charmap.exe /q"]{
            app.app_id=id.into();
            assert!(app.scoped_system_app().is_none());
        }
    }
    #[test]fn activation_needs_explicit_reuse_ack_and_desktop_permission(){
        use crate::{engine::{Action,Plan},policy::{Mode,Policy}};
        let app=AppIdentity{name:"Test".into(),app_id:"Publisher.App_123456789abcd!App".into()};
        let make=|allow_existing|Plan{version:1,steps:vec![Action::DesktopAppActivate{app:app.clone(),allow_existing}]};
        assert!(make(false).validate().is_err());assert!(make(true).validate().is_ok());
        assert!(make(true).steps[0].writes());assert!(make(true).steps[0].desktop());
        assert!(Policy{mode:Mode::Isolated,desktop:false,cloud:false,cache:false}.preflight(&make(true)).is_err());
    }
}

#[derive(Clone,Copy,Debug,PartialEq,Eq,Serialize,Deserialize)]
#[serde(rename_all="snake_case")]
pub enum RegistrationSource{Machine64,Machine32,User64,User32}
/// Exact registered executable. Discovery is not permission to execute.
#[derive(Clone,Debug,PartialEq,Eq,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ClassicRegistration{pub source:RegistrationSource,pub executable_name:String,pub registered_path:String}
pub fn classic_name_valid(s:&str)->Result<()>{
    ensure!(s.len()>=5&&s.len()<=128&&s.to_ascii_lowercase().ends_with(".exe")&&s.bytes().all(|c|c.is_ascii_alphanumeric()||b"._- ".contains(&c))&&!s.starts_with(' ')&&!s.contains(".."),"invalid classic registration name");Ok(())
}
pub fn classic_path_valid(s:&str)->Result<()>{
    let b=s.as_bytes();
    ensure!(s.encode_utf16().count()<=1024&&b.len()>=8&&b[0].is_ascii_alphabetic()&&b[1]==b':'&&b[2]==b'\\'&&s.to_ascii_lowercase().ends_with(".exe"),"not an absolute local executable path");
    ensure!(!s.chars().any(|c|c.is_control()||matches!(c,'"'|'%'|'<'|'>'|'|'|'?'|'*'|'/' ))&&!s[2..].contains(':'),"ambiguous executable path");
    ensure!(s[3..].split('\\').all(|c|!c.is_empty()&&c!="."&&c!=".."&&!c.ends_with(['.',' '])),"noncanonical executable path");
    Ok(())
}
impl ClassicRegistration{pub fn validate(&self)->Result<()>{classic_name_valid(&self.executable_name)?;classic_path_valid(&self.registered_path)}}
#[cfg(test)]
#[test]fn classic_path_rejects_ambiguous_forms(){
    assert!(classic_path_valid(r"C:\Program Files\Example\App.exe").is_ok());
    for path in [r"\\server\share\App.exe",r"C:\Windows\App.exe /q",r"C:\Windows\..\App.exe",r"C:\Temp\App.exe:other.exe",r"C:\%PATH%\App.exe",r"C:App.exe",r"C:\Temp\App .\App.exe",r"C:\Temp\App.exe\",r"C:\Temp\App.cmd"]{assert!(classic_path_valid(path).is_err(),"{path}");}
    assert!(classic_name_valid("app.exe").is_ok());assert!(classic_name_valid(r"other\app.exe").is_err());
}

impl ClassicRegistration {
    pub fn validate_launch(&self,digest:&str)->Result<()> {
        self.validate()?;
        ensure!(matches!(self.source,RegistrationSource::Machine32|RegistrationSource::Machine64),
                "only machine registrations may be launched");
        ensure!(self.registered_path.rsplit('\\').next()==Some(self.executable_name.as_str()),
                "registration alias or mismatched image");
        ensure!(digest.len()==64 && digest.bytes().all(|b|b.is_ascii_hexdigit()),
                "explicit executable SHA-256 required");
        Ok(())
    }
}

#[cfg(test)]
#[test]
fn registered_launch_is_exact_and_write_scoped(){
    use crate::engine::Action;
    let mut app=ClassicRegistration{source:RegistrationSource::Machine64,
        executable_name:"Example.exe".into(),registered_path:r"C:\Program Files\Example.exe".into()};
    let hash="a".repeat(64);
    assert!(app.validate_launch(&hash).is_ok());
    assert!(app.validate_launch("not a hash").is_err());
    let a=Action::DesktopLaunchRegistered{app:app.clone(),sha256:hash.clone()};
    assert!(a.desktop() && a.writes() && !a.reusable());
    app.source=RegistrationSource::User64;
    assert!(app.validate_launch(&hash).is_err());
    app.source=RegistrationSource::Machine32;
    app.executable_name="Other.exe".into();
    assert!(app.validate_launch(&hash).is_err());
}
