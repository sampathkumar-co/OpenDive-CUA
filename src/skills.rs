//! G6 phase 1: explicitly parameterized, verified read-only skills.
//! A skill is a proposal, not a capability or authorization. Trusted local
//! dedicated cache only. No raw observations, concrete training paths, or prompts.
use crate::{approval::consent,desktop::NativeDesktop,engine::{Action,Cancel,Engine,Plan,MAX_STEPS},
    policy::{Mode,Policy},workspace::{validate_path,Workspace}};
use anyhow::{ensure,Context,Result};
use serde::{Deserialize,Serialize};
use sha2::{Digest,Sha256};
use std::{collections::{BTreeMap,BTreeSet},fs::{self,File,OpenOptions},
    io::{Read,Write},path::{Path,PathBuf},time::SystemTime};

pub const MAX_ENTRIES:usize=512;
pub const MAX_RECORD:usize=8192;
// Conservative accounting reservation, not a filesystem allocation measurement.
// Real allocated size and metadata overhead must be measured separately.
pub const CHARGE_PER_ENTRY:u64=128*1024;
pub const MAX_CHARGED_BYTES:u64=MAX_ENTRIES as u64*CHARGE_PER_ENTRY;
type Bindings=BTreeMap<String,String>;
fn digest(bytes:&[u8])->String{format!("{:x}",Sha256::digest(bytes))}
fn label(s:&str)->bool{!s.is_empty()&&s.len()<=48&&s.bytes().all(|b|b.is_ascii_alphanumeric()||b==b'_'||b==b'-')}
fn hex(s:&str)->bool{s.len()==64&&s.bytes().all(|b|b.is_ascii_digit()||matches!(b,b'a'..=b'f'))}
fn scope(w:&Workspace)->Result<String>{
    let identity=w.identity()?;
    let bytes=serde_json::to_vec(&(w.root(),identity))?;
    Ok(digest(&bytes))
}
fn check_bindings(b:&Bindings)->Result<()>{
    ensure!(b.len()<=MAX_STEPS,"too many skill parameters");
    for (k,v) in b{ensure!(label(k),"invalid parameter label");validate_path(v)?;ensure!(v!=".","root is a separate literal");}
    Ok(())
}
#[derive(Clone,Debug,Serialize,Deserialize,PartialEq,Eq)]
#[serde(tag="kind",rename_all="snake_case",deny_unknown_fields)]
enum Target{Root,Parameter{name:String}}
#[derive(Clone,Copy,Debug,Serialize,Deserialize,PartialEq,Eq)]
#[serde(rename_all="snake_case")]
enum Kind{List,Exists}
#[derive(Clone,Debug,Serialize,Deserialize,PartialEq,Eq)]
#[serde(deny_unknown_fields)]
struct Step{kind:Kind,target:Target}
#[derive(Clone,Debug,Serialize,Deserialize,PartialEq,Eq)]
#[serde(deny_unknown_fields)]
pub struct Skill{version:u8,scope:String,steps:Vec<Step>}
impl Skill{
    // Only exact whole-field binding. No text substitution and no inferred
    // aliases. Ambiguous training examples must be redesigned, not guessed.
    fn compile(plan:&Plan,b:&Bindings,scope:String)->Result<Self>{
        plan.validate()?;check_bindings(b)?;
        ensure!(hex(&scope),"invalid scope");
        let mut reverse=BTreeMap::new();
        for(k,v)in b{ensure!(reverse.insert(v.as_str(),k.as_str()).is_none(),"ambiguous training values");}
        let mut steps=Vec::new();
        for a in &plan.steps{
            let (kind,path)=match a{Action::List{path}=>(Kind::List,path),Action::Exists{path}=>(Kind::Exists,path),
                _=>anyhow::bail!("G6 phase 1 accepts list and exists only")};
            let target=if path=="."{Target::Root}else{
                Target::Parameter{name:reverse.get(path.as_str()).context("every non-root path must have a declared parameter")?.to_string()}
            };
            steps.push(Step{kind,target});
        }
        let s=Self{version:1,scope,steps};
        ensure!(s.instantiate(b)?==*plan,"training plan round-trip mismatch");
        Ok(s)
    }
    fn validate(&self)->Result<BTreeSet<&str>>{
        ensure!(self.version==1&&hex(&self.scope),"invalid skill schema/scope");
        ensure!((1..=MAX_STEPS).contains(&self.steps.len()),"invalid skill step count");
        let mut names=BTreeSet::new();
        for s in &self.steps{if let Target::Parameter{name}=&s.target{ensure!(label(name),"invalid stored parameter");names.insert(name.as_str());}}
        Ok(names)
    }
    pub fn instantiate(&self,b:&Bindings)->Result<Plan>{
        check_bindings(b)?;
        let names=self.validate()?;
        ensure!(names==b.keys().map(String::as_str).collect(),"missing or extra parameters");
        let mut steps=Vec::new();
        for s in &self.steps{
            let path=match &s.target{Target::Root=>".".to_owned(),Target::Parameter{name}=>b.get(name).context("missing binding")?.clone()};
            steps.push(match s.kind{Kind::List=>Action::List{path},Kind::Exists=>Action::Exists{path}});
        }
        let plan=Plan{version:1,steps};plan.validate()?;Ok(plan)
    }
}
#[derive(Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
struct Record{key:String,skill:Skill,checksum:String}
impl Record{
    fn new(key:String,skill:Skill)->Result<Self>{
        let checksum=digest(&serde_json::to_vec(&(&key,&skill))?);
        Ok(Self{key,skill,checksum})
    }
    fn validate(&self,key:&str)->Result<()>{
        self.skill.validate()?;
        ensure!(self.key==key&&self.checksum==digest(&serde_json::to_vec(&(&self.key,&self.skill))?),"invalid skill record");
        Ok(())
    }
}
fn key(id:&str,scope:&str)->Result<String>{
    ensure!(label(id)&&hex(scope),"invalid skill identifier");
    Ok(digest(&serde_json::to_vec(&(id,scope))?))
}
fn regular(m:&fs::Metadata)->bool{
    if !m.is_file()||m.file_type().is_symlink(){return false;}
    #[cfg(unix)]{use std::os::unix::fs::MetadataExt;if m.nlink()!=1{return false;}}
    #[cfg(windows)]{use std::os::windows::fs::MetadataExt;if m.file_attributes()&0x400!=0{return false;}}
    true
}
struct Lock{path:PathBuf,_file:Option<File>}
impl Drop for Lock{fn drop(&mut self){drop(self._file.take());let _=fs::remove_file(&self.path);}}
struct Store{root:Workspace,_lock:Lock,entries:BTreeMap<String,(SystemTime,u64)>}
impl Store{
    fn open(path:&Path,workspace:&Workspace)->Result<Self>{
        // Must already exist and be dedicated; never create directories or
        // delete unknown files. No hostile or concurrently writable cache claim.
        let root=Workspace::open(path)?;
        ensure!(root.identity()?!=workspace.identity()?&&!root.root().starts_with(workspace.root())
            &&!workspace.root().starts_with(root.root()),"cache must be separate from workspace");
        let lockpath=root.root().join("writer.lock");
        let file=OpenOptions::new().write(true).create_new(true).open(&lockpath)
            .context("cache busy or stale lock; inspect manually, never auto-unlock")?;
        let lock=Lock{path:lockpath,_file:Some(file)};
        let mut entries=BTreeMap::new();
        for e in fs::read_dir(root.root())?{
            let e=e?;let name=e.file_name().into_string().map_err(|_|anyhow::anyhow!("unexpected cache filename"))?;
            if name=="writer.lock"{continue;}
            let id=name.strip_suffix(".skill").filter(|s|hex(s)).context("cache is not dedicated")?;
            let m=fs::symlink_metadata(e.path())?;
            ensure!(regular(&m)&&m.len()<=MAX_RECORD as u64,"unsafe cache record");
            let text=root.read(&name)?;
            let rec:Record=serde_json::from_str(&text)?;rec.validate(id)?;
            entries.insert(id.to_owned(),(m.modified().unwrap_or(SystemTime::UNIX_EPOCH),m.len()));
            ensure!(entries.len()<=MAX_ENTRIES,"cache count limit exceeded");
        }
        Ok(Self{root,_lock:lock,entries})
    }
    fn load(&self,id:&str,scope:&str)->Result<Option<Skill>>{
        let k=key(id,scope)?;
        if !self.entries.contains_key(&k){return Ok(None);}
        let name=format!("{k}.skill");
        let rec:Record=serde_json::from_str(&self.root.read(&name)?)?;
        rec.validate(&k)?;ensure!(rec.skill.scope==scope,"skill scope mismatch");
        Ok(Some(rec.skill))
    }
    fn insert_verified(&mut self,id:&str,s:Skill)->Result<bool>{
        let k=key(id,&s.scope)?;
        if let Some(old)=self.load(id,&s.scope)?{
            ensure!(old==s,"skill id already bound to a different structure");
            return Ok(false);
        }
        let bytes=serde_json::to_vec(&Record::new(k.clone(),s)?)?;
        ensure!(bytes.len()<=MAX_RECORD,"skill exceeds record limit");
        // FIFO by creation timestamp; deterministic hash tie-break. Evict
        // before writing. A partial write/crash is rejected on next open.
        if self.entries.len()>=MAX_ENTRIES{
            let oldest=self.entries.iter().min_by(|a,b|a.1.0.cmp(&b.1.0).then(a.0.cmp(b.0))).unwrap().0.clone();
            fs::remove_file(self.root.root().join(format!("{oldest}.skill")))?;
            self.entries.remove(&oldest);
        }
        let p=self.root.root().join(format!("{k}.skill"));
        let mut f=OpenOptions::new().write(true).create_new(true).open(&p)?;
        if let Err(e)=f.write_all(&bytes).and_then(|_|f.sync_all()){
            drop(f);let _=fs::remove_file(&p);return Err(e.into());
        }
        self.entries.insert(k,(f.metadata()?.modified().unwrap_or(SystemTime::UNIX_EPOCH),bytes.len() as u64));
        Ok(true)
    }
    fn stats(&self)->serde_json::Value{
        serde_json::json!({"entries":self.entries.len(),"payload_bytes":self.entries.values().map(|x|x.1).sum::<u64>(),
            "reserved_bytes":self.entries.len() as u64*CHARGE_PER_ENTRY,"max_entries":MAX_ENTRIES})
    }
}
fn read_json<T:serde::de::DeserializeOwned>(p:&Path)->Result<T>{
    let mut b=Vec::new();File::open(p)?.take(262145).read_to_end(&mut b)?;
    ensure!(b.len()<=262144,"input too large");Ok(serde_json::from_slice(&b)?)
}
// CLI intentionally requires explicit training plan, names, fresh bindings and
// a trusted local workspace. G7 can later supply model-proposed candidates.
pub fn cli()->Result<()>{
    let a:Vec<_>=std::env::args_os().skip(2).collect();
    ensure!((a.len()==6||a.len()==7)&&a[0]=="--trusted-workspace","usage: opendive skill --trusted-workspace train WORKSPACE CACHE ID BINDINGS PLAN | ... replay WORKSPACE CACHE ID BINDINGS");
    let train=a[1]=="train";ensure!((train&&a.len()==7)||(a[1]=="replay"&&a.len()==6),"invalid skill operation");
    let workspace=Workspace::open(Path::new(&a[2]))?;
    let scope=scope(&workspace)?;
    let id=a[4].to_str().context("invalid skill id")?;ensure!(label(id),"invalid skill id");
    let bindings:Bindings=read_json(Path::new(&a[5]))?;
    check_bindings(&bindings)?;
    let cancel=Cancel::default();crate::engine::install_cli_signal_handler(&cancel)?;
    ensure!(consent("Open dedicated trusted local skill cache?",&cancel)?,"cache access denied");
    cancel.check()?;
    let mut store=Store::open(Path::new(&a[3]),&workspace)?;
    let (plan,skill)=if train{
        let p:Plan=read_json(Path::new(&a[6]))?;
        let s=Skill::compile(&p,&bindings,scope.clone())?;
        if let Some(old)=store.load(id,&scope)?{ensure!(old==s,"skill id already bound to a different structure");}
        ensure!(consent("Store parameterized skill only after all actions verify?",&cancel)?,"learning denied");
        (p,s)
    }else{
        let s=store.load(id,&scope)?.context("skill not found in current workspace scope")?;
        (s.instantiate(&bindings)?,s)
    };
    let policy=Policy{mode:Mode::TrustedWorkspace,desktop:false,cloud:false,cache:true};
    policy.preflight(&plan)?;
    cancel.check()?;
    println!("{}",serde_json::json!({"source":if train{"skill_training"}else{"skill_replay"},"plan":plan}));
    let mut engine=Engine{workspace,desktop:NativeDesktop,allow_desktop:false,cancel:cancel.clone()};
    engine.run_using(&plan,|a|consent(&format!("Approve exact action? {}",serde_json::to_string(a)?),&cancel),
        |e|println!("{}",serde_json::json!({"step":e.step,"ok":e.ok,"micros":e.micros,
            "observation_sha256":digest(&serde_json::to_vec(&e.observation).expect("serializable observation"))})),
        |e,a|{
            let v=crate::worker::action(&e.workspace,policy,a,&e.cancel)?;
            match a{
                Action::List{..}=>{ensure!(v.get("entries").and_then(|x|x.as_array()).is_some_and(|x|x.iter().all(|v|v.is_string())),"invalid list outcome");}
                Action::Exists{..}=>{ensure!(v.get("exists").and_then(|x|x.as_bool())==Some(true),"existence not verified");}
                _=>anyhow::bail!("unsupported skill action")
            }
            Ok(v)
        })?;
    cancel.check()?;
    let learned=if train{store.insert_verified(id,skill)?}else{false};
    println!("{}",serde_json::json!({"learned":learned,"stats":store.stats(),"model_calls":0}));
    Ok(())
}

#[cfg(test)]
mod tests{
    use super::*;
    fn plan(path:&str)->Plan{Plan{version:1,steps:vec![Action::List{path:path.into()},Action::Exists{path:path.into()}]}}
    fn bindings(path:&str)->Bindings{[("target".into(),path.into())].into_iter().collect()}
    #[test]
    fn parameter_transfer_round_trip_and_rejections(){
        let s=Skill::compile(&plan("training-only-name"),&bindings("training-only-name"),"a".repeat(64)).unwrap();
        assert_eq!(s.instantiate(&bindings("new/folder")).unwrap(),plan("new/folder"));
        assert!(!serde_json::to_string(&s).unwrap().contains("training-only-name"));
        for p in ["../outside","C:/secret","CON.txt","a//b","."]{assert!(s.instantiate(&bindings(p)).is_err());}
        assert!(s.instantiate(&Bindings::new()).is_err());
        let mut extra=bindings("new");extra.insert("extra".into(),"unused".into());assert!(s.instantiate(&extra).is_err());
        assert!(Skill::compile(&plan("not-bound"),&bindings("other"),"a".repeat(64)).is_err());
        let write=Plan{version:1,steps:vec![Action::Mkdir{path:"target".into()}]};
        assert!(Skill::compile(&write,&bindings("target"),"a".repeat(64)).is_err());
    }
    #[test]
    fn scope_lock_checksum_and_unknown_file(){
        let parent=tempfile::tempdir().unwrap();
        let w=parent.path().join("workspace");let cache=parent.path().join("cache");let w2=parent.path().join("other");
        for p in [&w,&cache,&w2]{fs::create_dir(p).unwrap();}
        let w=Workspace::open(&w).unwrap();let w2=Workspace::open(&w2).unwrap();
        let sc=scope(&w).unwrap();
        let s=Skill::compile(&plan("training"),&bindings("training"),sc.clone()).unwrap();
        let mut st=Store::open(&cache,&w).unwrap();
        assert!(Store::open(&cache,&w).is_err());assert!(Store::open(w.root(),&w).is_err());
        assert!(st.insert_verified("skill",s.clone()).unwrap());assert!(!st.insert_verified("skill",s.clone()).unwrap());
        assert_eq!(st.load("skill",&sc).unwrap(),Some(s));
        assert!(st.load("skill",&scope(&w2).unwrap()).unwrap().is_none());
        drop(st);
        fs::write(cache.join("unknown.txt"),"never delete").unwrap();assert!(Store::open(&cache,&w).is_err());
        assert!(cache.join("unknown.txt").exists());fs::remove_file(cache.join("unknown.txt")).unwrap();
        let st=Store::open(&cache,&w).unwrap();drop(st);
        fs::write(cache.join(format!("{}.skill",key("skill",&sc).unwrap())),"{}").unwrap();
        assert!(Store::open(&cache,&w).is_err());
    }
    #[test]
    fn ten_thousand_storage_insertions(){
        let p=tempfile::tempdir().unwrap();let w=p.path().join("w");let c=p.path().join("c");
        fs::create_dir(&w).unwrap();fs::create_dir(&c).unwrap();
        let w=Workspace::open(&w).unwrap();let sc=scope(&w).unwrap();
        let s=Skill::compile(&plan("training"),&bindings("training"),sc.clone()).unwrap();
        let mut st=Store::open(&c,&w).unwrap();
        let start=std::time::Instant::now();
        // Unique ids, same structural template: storage stress, NOT ten
        // thousand independently learned or semantically unique workflows.
        let n=if std::env::var("OPENDIVE_G6_STRESS").ok().as_deref()==Some("1"){10000}else{MAX_ENTRIES+8};
        for i in 0..n{assert!(st.insert_verified(&format!("id-{i:05}"),s.clone()).unwrap());assert!(st.entries.len()<=MAX_ENTRIES);}
        assert_eq!(st.entries.len(),MAX_ENTRIES);
        let mut allocated=None::<u64>;
        #[cfg(unix)]{
            use std::os::unix::fs::MetadataExt;
            let mut sum=fs::metadata(&c).unwrap().blocks()*512;
            for e in fs::read_dir(&c).unwrap(){sum+=e.unwrap().metadata().unwrap().blocks()*512;}
            allocated=Some(sum);assert!(sum<=100*1024*1024);
        }
        println!("G6_STORE_STRESS {}",serde_json::json!({"unique_ids_inserted":n,"stats":st.stats(),"allocated_tree_bytes_unix":allocated,"elapsed_ms":start.elapsed().as_millis(),"scope":"same template storage stress only"}));
        drop(st);assert_eq!(Store::open(&c,&w).unwrap().entries.len(),MAX_ENTRIES);
    }
}
