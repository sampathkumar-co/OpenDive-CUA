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
    #[test]fn activation_needs_explicit_reuse_ack_and_desktop_permission(){
        use crate::{engine::{Action,Plan},policy::{Mode,Policy}};
        let app=AppIdentity{name:"Test".into(),app_id:"Publisher.App_123456789abcd!App".into()};
        let make=|allow_existing|Plan{version:1,steps:vec![Action::DesktopAppActivate{app:app.clone(),allow_existing}]};
        assert!(make(false).validate().is_err());assert!(make(true).validate().is_ok());
        assert!(make(true).steps[0].writes());assert!(make(true).steps[0].desktop());
        assert!(Policy{mode:Mode::Isolated,desktop:false,cloud:false,cache:false}.preflight(&make(true)).is_err());
    }
}
