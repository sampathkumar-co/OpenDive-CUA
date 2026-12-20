use super::*;
#[derive(Default,Serialize)]
pub(super) struct Grant {
    pub enabled: bool,
    pub urls: Vec<String>,
    pub scripts: Vec<String>,
    pub posts: Vec<String>,
    pub redirects: Vec<[String;2]>,
}
fn origin_of(url:&str)->Result<&str>{
    let (host,_)=url.strip_prefix("https://").context("public HTTPS required")?.split_once('/').context("absolute path required")?;
    ensure!(host.len()<=253 && host.contains('.') && host.split('.').all(|s|!s.is_empty() && s.len()<=63 && !s.starts_with('-') && !s.ends_with('-') && s.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b==b'-')) && host.rsplit('.').next().unwrap().bytes().all(|b|b.is_ascii_lowercase()),"noncanonical host");
    let origin=&url[..8+host.len()];
    validate_url(url,origin)?;
    Ok(origin)
}
impl Grant {
    pub fn validate(&self,primary:&str,batch:bool)->Result<()>{
        ensure!(!self.urls.is_empty() && self.urls.len()+self.scripts.len()+self.posts.len()<=32 && serde_json::to_vec(self)?.len()<16384,"invalid public HTTPS grant budget");
        let mut found=false;
        for url in self.urls.iter().chain(&self.scripts).chain(&self.posts){
            let o=origin_of(url)?;
            ensure!(!batch || o==primary,"batch restricted to primary HTTPS origin");
            found|=o==primary && self.urls.contains(url);
        }
        let mut sources=std::collections::HashSet::new();
        for [from,to] in &self.redirects{
            ensure!(self.urls.contains(from)&&self.urls.contains(to)&&origin_of(from)?==origin_of(to)?,
                "redirect endpoints require same-origin exact GET grants");
            ensure!(sources.insert(from)&&!self.redirects.iter().any(|p|p[0]==*to),
                "ambiguous or chained redirect");
        }
        ensure!(found,"missing primary origin grant");
        Ok(())
    }
    pub fn action<'a>(&self,a:&'a Action,primary:&'a str)->Result<&'a str>{
        match a {
            Action::Open{url}|Action::Navigate{url,..}|Action::ApiGet{url,..}|Action::SpaTransition{url,..}=>{
                ensure!(self.urls.contains(url),"GET outside session grant");
                origin_of(url)
            }
            Action::PublicPopup{url,..}=>{
                ensure!(self.urls.contains(url)&&!self.redirects.iter().any(|p|p[0]==*url),"popup requires direct GET grant");
                origin_of(url)
            }
            Action::ProbeValue{..}=>anyhow::bail!("value probe unavailable on public HTTPS sessions"),
            Action::PublicPost{url,verify_url,..}=>{
                ensure!(self.posts.contains(url)&&self.urls.contains(verify_url)&&origin_of(url)?==origin_of(verify_url)?,"mutation outside session grant");
                origin_of(url)
            }
            _=>Ok(primary)
        }
    }
    #[cfg(any(windows,target_os="linux"))]
    pub fn approve(&self,cancel:&Cancel)->Result<()>{
        use std::io::Write;
        println!("{}",serde_json::json!({"approval_required":true,"public_session":self,"requests":64,"notice":"Anonymous HTTPS. Exact GET URLs and scripts may run automatically. Declared redirects require exactly one matching HTTPS hop. POST requires separate approval. No browser profile import."}));
        std::io::stdout().flush()?;
        ensure!(std::str::from_utf8(&read_session_frame(128,cancel)?)?.trim()=="y","HTTPS session denied");
        Ok(())
    }
}
pub(super) fn source()->Result<String>{
    let mut code=String::from("import types,sys\n");
    for (name,source) in [
        ("g3_browser",include_str!("../../tools/g3_browser.py")),
        ("g3_https_origin",include_str!("../../tools/g3_https_origin.py")),
        ("g3_public_session",include_str!("../../tools/g3_public_session.py")),
    ] {
        code.push_str(&format!("m=sys.modules['{name}']=types.ModuleType('{name}')\nexec({},vars(m))\n",serde_json::to_string(source)?));
    }
    code.push_str(include_str!("../../tools/g3_public_worker.py"));
    Ok(code)
}
#[test]
fn public_grants(){
    assert!(source().unwrap().len()<131072);
    let primary="https://example.org";
    let g=Grant{enabled:true,urls:vec![format!("{primary}/"),"https://example.com/a".into()],..Default::default()};
    assert!(g.validate(primary,false).is_ok());
    assert!(g.validate(primary,true).is_err());
    let mut g=g;
    g.urls.push(format!("{primary}/end"));
    for (from,to,ok) in [(0,1,false),(0,0,false),(0,2,true),(0,2,false),(2,0,false)]{
        g.redirects.push([g.urls[from].clone(),g.urls[to].clone()]);
        assert_eq!(g.validate(primary,false).is_ok(),ok);
        if !ok{g.redirects.pop();}
    }
    for s in ["https://example.org/a","https://example.org.evil.com/","https://127.0.0.1/"]{
        assert!(g.action(&Action::Open{url:s.into()},primary).is_err());
    }
    for s in ["https://example.org@x.com/","https://example.org:444/","https://127.0.0.1/","http://example.org/"]{assert!(origin_of(s).is_err());}
}
