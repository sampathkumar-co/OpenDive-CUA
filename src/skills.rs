//! G6 phase 1: explicitly parameterized, verified read-only skills.
//! A skill is a proposal, not a capability or authorization. Trusted local
//! dedicated cache only. No raw observations, concrete training paths, or prompts.
use crate::{approval::consent,desktop::NativeDesktop,engine::{Action,Cancel,Engine,Plan,MAX_STEPS},
    policy::{Mode,Policy},workspace::{validate_path,Workspace}};
use anyhow::{ensure,Context,Result};
use serde::{Deserialize,Serialize};
use sha2::{Digest,Sha256};
use std::{collections::{BTreeMap,BTreeSet},fs::{self,File,OpenOptions},
    io::{Read,Write},path::Path,time::SystemTime};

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
pub struct Skill{
    version:u8,scope:String,steps:Vec<Step>,
    #[serde(default,skip_serializing_if="Option::is_none")]
    browser_steps:Option<Vec<BrowserStep>>,
    #[serde(default,skip_serializing_if="Option::is_none")]
    desktop_steps:Option<Vec<DesktopStep>>,
    #[serde(default,skip_serializing_if="Option::is_none")]
    visual_click:Option<VisualClickRecipe>,
    #[serde(default,skip_serializing_if="Option::is_none")]
    public_research:Option<Vec<(u8,String)>>,
}
#[derive(Clone,Debug,Serialize,Deserialize,PartialEq,Eq)]
#[serde(deny_unknown_fields)]
struct VisualClickRecipe{query:String,witness:String}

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
        let s=Self{version:1,scope,steps,browser_steps:None,desktop_steps:None,visual_click:None,public_research:None};
        ensure!(s.instantiate(b)?==*plan,"training plan round-trip mismatch");
        Ok(s)
    }
    fn validate(&self)->Result<BTreeSet<&str>>{
        ensure!(self.version==1&&hex(&self.scope),"invalid skill schema/scope");
        let mut names=BTreeSet::new();
        if let Some(excerpts)=&self.public_research{
            ensure!(self.steps.is_empty()&&self.desktop_steps.is_none()&&self.browser_steps.is_none()&&
                self.visual_click.is_none()&&(1..=9).contains(&excerpts.len())&&
                excerpts.iter().all(|(page,hash)|(1..=3).contains(page)&&hex(hash))&&
                excerpts.iter().collect::<BTreeSet<_>>().len()==excerpts.len(),"invalid public research recipe");
            return Ok(names);
        }
        if let Some(recipe)=&self.visual_click{
            ensure!(self.steps.is_empty()&&self.desktop_steps.is_none()&&self.browser_steps.is_none()&&
                recipe.query=="query"&&recipe.witness=="witness","invalid visual recipe");
            return Ok([recipe.query.as_str(),recipe.witness.as_str()].into_iter().collect());
        }
        if let Some(steps)=&self.desktop_steps{
            ensure!(self.steps.is_empty()&&self.browser_steps.is_none()&&(1..=15).contains(&steps.len()),"invalid desktop recipe structure");
            for s in steps{for name in [&s.selector,&s.expected,&s.value]{ensure!(label(name),"invalid desktop slot");names.insert(name.as_str());}}
            return Ok(names);
        }
        if let Some(steps)=&self.browser_steps{
            ensure!(self.steps.is_empty()&&(1..=MAX_STEPS).contains(&steps.len()),"invalid browser skill structure");
            for step in steps{
                for name in step.slots(){ensure!(label(name),"invalid browser slot");names.insert(name);}
            }
            return Ok(names);
        }
        ensure!((1..=MAX_STEPS).contains(&self.steps.len()),"invalid skill step count");
        for s in &self.steps{if let Target::Parameter{name}=&s.target{ensure!(label(name),"invalid stored parameter");names.insert(name.as_str());}}
        Ok(names)
    }
    pub fn instantiate(&self,b:&Bindings)->Result<Plan>{
        ensure!(self.browser_steps.is_none()&&self.desktop_steps.is_none()&&self.visual_click.is_none()&&self.public_research.is_none(),"not a filesystem skill");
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
/// Desktop recipes contain only operation and slot labels. Never persist
/// HWND, PID, process creation timestamp, runtime ID, labels or UI values.
#[derive(Clone,Copy,Debug,Serialize,Deserialize,PartialEq,Eq)]
#[serde(rename_all="snake_case")]
enum DesktopKind{SetValue,Toggle}
#[derive(Clone,Debug,Serialize,Deserialize,PartialEq,Eq)]
#[serde(deny_unknown_fields)]
struct DesktopStep{kind:DesktopKind,selector:String,expected:String,value:String}
#[derive(Clone,Debug,Serialize,Deserialize,PartialEq,Eq)]
#[serde(deny_unknown_fields)]
pub(crate) struct DesktopWindow{pub(crate) pid:u32,pub(crate) class:String,pub(crate) name:String}
impl DesktopWindow{
    pub(crate) fn validate(&self)->Result<()>{
        ensure!(self.pid>0&&!self.class.is_empty()&&!self.name.is_empty()&&
            [&self.class,&self.name].iter().all(|s|s.len()<=2048&&!s.chars().any(char::is_control)),"invalid explicit desktop window scope");
        Ok(())
    }
}
fn desktop_scope(w:&Workspace,window:&DesktopWindow)->Result<String>{
    window.validate()?;
    // A title/class is not authenticated executable identity. Explicit
    // fresh PID and exact control approval remain mandatory each session.
    Ok(digest(&serde_json::to_vec(&("desktop-uia-v1",scope(w)?,&window.class,&window.name))?))
}
#[derive(Clone,Debug,Serialize,Deserialize,PartialEq,Eq)]
#[serde(deny_unknown_fields)]
pub(crate) struct DesktopSelector{pub(crate) role:i32,pub(crate) automation_id:String,pub(crate) name:String}
impl DesktopSelector{
    fn validate(&self,kind:DesktopKind)->Result<()>{
        ensure!(self.role==match kind{DesktopKind::SetValue=>50004,DesktopKind::Toggle=>50002},"unsupported desktop control role");
        ensure!(!self.automation_id.is_empty()&&[&self.automation_id,&self.name].iter().all(|s|s.encode_utf16().count()<=256&&!s.chars().any(char::is_control)),"invalid exact desktop selector");
        Ok(())
    }
    #[cfg(windows)]
    fn matches(&self,t:&crate::semantic::UiaTarget)->bool{
        self.role==t.role&&self.automation_id==t.automation_id&&self.name==t.name
    }
}
#[derive(Clone,Debug,Serialize,Deserialize,PartialEq,Eq)]
#[serde(tag="type",rename_all="snake_case",deny_unknown_fields)]
pub(crate) enum DesktopRequest{
    SetValue{selector:DesktopSelector,expected:String,value:String},
    Toggle{selector:DesktopSelector,expected:bool,value:bool},
}
impl DesktopRequest{
    fn validate(&self)->Result<()>{
        match self{
            Self::SetValue{selector,expected,value}=>{
                selector.validate(DesktopKind::SetValue)?;
                crate::semantic::validate_uia_change(expected,value)?;
            }
            Self::Toggle{selector,expected,value}=>{
                selector.validate(DesktopKind::Toggle)?;
                ensure!(expected!=value,"unchanged toggle");
            }
        }
        Ok(())
    }
    fn kind(&self)->DesktopKind{
        match self{Self::SetValue{..}=>DesktopKind::SetValue,Self::Toggle{..}=>DesktopKind::Toggle}
    }
    fn replace_selector(&mut self,new:DesktopSelector){
        match self{Self::SetValue{selector,..}|Self::Toggle{selector,..}=>*selector=new}
    }
    fn selector(&self)->&DesktopSelector{
        match self{Self::SetValue{selector,..}|Self::Toggle{selector,..}=>selector}
    }
}
impl Skill{
    fn induce_desktop(requests:&[DesktopRequest],scope:String)->Result<(Self,Bindings)>{
        ensure!((1..=15).contains(&requests.len()),"desktop action budget");
        let mut b=Bindings::new();let mut steps=Vec::new();
        for(i,r)in requests.iter().enumerate(){
            r.validate()?;
            let (kind,selector,expected,value)=match r{
                DesktopRequest::SetValue{selector,expected,value}=>(DesktopKind::SetValue,selector,expected.clone(),value.clone()),
                DesktopRequest::Toggle{selector,expected,value}=>(DesktopKind::Toggle,selector,expected.to_string(),value.to_string()),
            };
            let mut slot=|field:&str,v:String|{let name=format!("s{}_{}",i+1,field);b.insert(name.clone(),v);name};
            steps.push(DesktopStep{kind,selector:slot("selector",serde_json::to_string(selector)?),
                expected:slot("expected",expected),value:slot("value",value)});
        }
        let s=Self{version:1,scope,steps:vec![],browser_steps:None,desktop_steps:Some(steps),visual_click:None,public_research:None};
        ensure!(s.instantiate_desktop(&b)?==requests,"desktop induction round-trip mismatch");
        Ok((s,b))
    }
    fn instantiate_desktop(&self,b:&Bindings)->Result<Vec<DesktopRequest>>{
        let names=self.validate()?;
        ensure!(names==b.keys().map(String::as_str).collect(),"missing or extra desktop bindings");
        ensure!(b.values().all(|v|v.len()<=8192&&!v.contains('\0')),"desktop binding budget");
        let mut requests=Vec::new();
        for s in self.desktop_steps.as_ref().context("not a desktop skill")?{
            let get=|name:&str|b.get(name).context("missing desktop binding");
            let selector=serde_json::from_str(get(&s.selector)?)?;
            let r=match s.kind{
                DesktopKind::SetValue=>DesktopRequest::SetValue{selector,expected:get(&s.expected)?.clone(),value:get(&s.value)?.clone()},
                DesktopKind::Toggle=>DesktopRequest::Toggle{selector,expected:get(&s.expected)?.parse()?,value:get(&s.value)?.parse()?},
            };
            r.validate()?;requests.push(r);
        }
        Ok(requests)
    }
}
#[cfg(windows)]
pub(crate) fn exact_window(snapshot:&crate::semantic::Snapshot,selected:&DesktopWindow)->Result<crate::semantic::Window>{
    snapshot.validate()?;selected.validate()?;
    ensure!(!snapshot.truncated,"incomplete window discovery");
    let mut matches=snapshot.windows.iter().filter(|w|w.pid==selected.pid&&w.class==selected.class&&w.name==selected.name);
    let found=matches.next().context("selected window absent")?;
    ensure!(matches.next().is_none(),"ambiguous selected window");
    Ok(found.clone())
}
pub(crate) fn validate_desktop_adaptive(requests:&[DesktopRequest],alternatives:&[Vec<DesktopSelector>])->Result<()>{
    ensure!((1..=15).contains(&requests.len())&&requests.len()==alternatives.len(),"desktop adaptive step budget");
    for(r,alt)in requests.iter().zip(alternatives){
        r.validate()?;
        ensure!(alt.len()<=2,"desktop alternative budget");
        for(i,sel)in alt.iter().enumerate(){
            sel.validate(r.kind())?;
            ensure!(sel!=r.selector()&&!alt[..i].contains(sel),"duplicate desktop selector");
        }
    }
    Ok(())
}
fn choose_desktop_selector(counts:&[usize])->Result<usize>{
    ensure!((1..=3).contains(&counts.len()),"selector count budget");
    for(i,n)in counts.iter().enumerate(){
        if *n==0{continue;}
        ensure!(*n==1,"ambiguous desktop selector; no fallback");
        return Ok(i)
    }
    anyhow::bail!("no permitted desktop selector found")
}
#[cfg(windows)]
fn execute_desktop(requests:&[DesktopRequest],selected:&DesktopWindow,cancel:&Cancel)->Result<()>{
    execute_desktop_inner(requests,selected,None,None,None,cancel).map(|_|())
}
#[cfg(windows)]
pub(crate) fn execute_desktop_adaptive(requests:&[DesktopRequest],selected:&DesktopWindow,alternatives:&[Vec<DesktopSelector>],cancel:&Cancel)->Result<Vec<DesktopRequest>>{
    validate_desktop_adaptive(requests,alternatives)?;
    execute_desktop_inner(requests,selected,Some(alternatives),None,None,cancel)
}
#[cfg(windows)]
pub(crate) fn execute_desktop_observed<F,G>(selected:&DesktopWindow,mut propose:F,mut effect:G,cancel:&Cancel)->Result<Vec<DesktopRequest>>
where F:FnMut(&serde_json::Value)->Result<Vec<DesktopRequest>>,G:FnMut(bool)->Result<()>{
    execute_desktop_inner(&[],selected,None,Some(&mut propose),Some(&mut effect),cancel)
}
#[cfg(windows)]
fn execute_desktop_inner(requests:&[DesktopRequest],selected:&DesktopWindow,alternatives:Option<&[Vec<DesktopSelector>]>,mut propose:Option<&mut dyn FnMut(&serde_json::Value)->Result<Vec<DesktopRequest>>>,mut effect:Option<&mut dyn FnMut(bool)->Result<()>>,cancel:&Cancel)->Result<Vec<DesktopRequest>>{
    use crate::semantic::{Snapshot,UiaTarget};
    use crate::worker::PersistentDesktop;
    let policy=Policy{mode:Mode::TrustedWorkspace,desktop:true,cloud:false,cache:true};
    ensure!(if propose.is_some(){requests.is_empty()&&alternatives.is_none()}else{(1..=15).contains(&requests.len())},"desktop action budget");
    for r in requests{r.validate()?;}
    // One inspect and two actions per step fit the persistent worker limit.
    ensure!(consent(&format!("Inspect current desktop for explicitly selected window? {}",crate::approval::display_json(selected)?),cancel)?,"desktop discovery denied");
    cancel.check()?;
    let mut worker=PersistentDesktop::start(policy,cancel)?;
    let initial=worker.action(&Action::DesktopInspect,policy,cancel)?;
    ensure!(initial["observation_complete"]==true,"incomplete window inventory");
    let snap:Snapshot=serde_json::from_value(serde_json::json!({"windows":initial["windows"],"truncated":initial["truncated"]}))?;
    let window=exact_window(&snap,selected)?;
    let mut process_created=None;
    let mut pending=requests.to_vec();
    if let Some(callback)=propose.take(){
        let observe=Action::DesktopUiaObserve{window:window.clone()};
        ensure!(consent(&format!("Inspect exact window controls for model planning? {}",crate::approval::display_json(&observe)?),cancel)?,"desktop observation denied");
        let observed=worker.action(&observe,policy,cancel)?;
        ensure!(observed["verified"]==true,"unverified desktop observation");
        let controls=observed["controls"].as_array().context("missing controls")?;
        for c in controls{
            let t:UiaTarget=serde_json::from_value(c["target"].clone())?;
            t.validate()?;ensure!(t.root==window,"foreign target");
            if let Some(created)=process_created{ensure!(created==t.process_created,"mixed process identities");}
            else{process_created=Some(t.process_created);}
        }
        pending=callback(&observed)?;
        cancel.check()?;
        ensure!((1..=8).contains(&pending.len()),"observed desktop action budget");
        for r in &pending{r.validate()?;}
    }
    let mut performed=Vec::new();
    for(i,r)in pending.iter().enumerate(){
        cancel.check()?;
        let observe=Action::DesktopUiaObserve{window:window.clone()};
        ensure!(consent(&format!("Inspect exact window controls? {}",crate::approval::display_json(&observe)?),cancel)?,"desktop observation denied");
        let observed=worker.action(&observe,policy,cancel)?;
        let controls=observed["controls"].as_array().context("missing fresh controls")?;
        let mut candidates=vec![r.selector().clone()];
        if let Some(alt)=alternatives{candidates.extend_from_slice(&alt[i]);}
        let mut observed_targets=Vec::new();
        for c in controls{
            let target:UiaTarget=serde_json::from_value(c["target"].clone())?;
            target.validate()?;
            ensure!(target.root==window,"foreign target in observation");
            if let Some(created)=process_created{ensure!(target.process_created==created,"desktop process replaced during workflow");}
            else{process_created=Some(target.process_created);}
            observed_targets.push((target,c));
        }
        let counts=candidates.iter().map(|sel|observed_targets.iter().filter(|(t,_)|sel.matches(t)).count()).collect::<Vec<_>>();
        let selected_index=choose_desktop_selector(&counts)?;
        let (target,control)=observed_targets.into_iter().find(|(t,_)|candidates[selected_index].matches(t)).context("selected target missing")?;
        let mut resolved=r.clone();
        resolved.replace_selector(candidates[selected_index].clone());
        if alternatives.is_some(){
            println!("{}",serde_json::json!({"event":"desktop_selector_resolution","step":i+1,
                "selected":candidates[selected_index],"fallback":selected_index>0,"counts":counts}));
        }
        if let Some(created)=process_created{ensure!(target.process_created==created,"desktop process replaced during workflow");}
        else{process_created=Some(target.process_created);}
        let action=match r{
            DesktopRequest::SetValue{expected,value,..}=>{
                ensure!(control["set_value"].as_bool()==Some(true)&&control["value"].as_str()==Some(expected.as_str()),"stale or unsupported value state");
                Action::DesktopUiaSetValue{target,expected:expected.clone(),value:value.clone(),expected_after:None}
            }
            DesktopRequest::Toggle{expected,value,..}=>{
                ensure!(control["toggle"].as_bool()==Some(true)&&control["value"].as_str()==Some(if *expected{"1"}else{"0"}),"stale or unsupported toggle state");
                Action::DesktopUiaToggle{target,expected:*expected,value:*value}
            }
        };
        policy.preflight(&Plan{version:1,steps:vec![action.clone()]})?;
        ensure!(consent(&format!("Approve exact desktop action? {}",crate::approval::display_json(&action)?),cancel)?,"desktop action declined");
        cancel.check()?;
        if let Some(effect)=&mut effect{effect(false)?;}
        let result=worker.action(&action,policy,cancel)?;
        let expected=match r{DesktopRequest::SetValue{value,..}=>value.as_str(),DesktopRequest::Toggle{value,..}=>if *value{"1"}else{"0"}};
        ensure!(result["verified"].as_bool()==Some(true)&&result["value"].as_str()==Some(expected),"desktop postcondition mismatch");
        if let Some(effect)=&mut effect{effect(true)?;}
        cancel.check()?;
        println!("{}",serde_json::json!({"step":i+1,"route":"desktop_skill","ok":true,"verified":true,"dispatch_us":result["dispatch_us"],"verify_us":result["verify_us"]}));
        performed.push(resolved);
    }
    Ok(performed)
}
#[cfg(windows)]
fn desktop_cli(a:&[std::ffi::OsString])->Result<()>{
    let train=a.get(1).is_some_and(|x|x=="train-auto");
    ensure!((train&&a.len()==6)||(a.get(1).is_some_and(|x|x=="replay-handle")&&a.len()==7),"invalid desktop skill arguments");
    let w=Workspace::open(Path::new(&a[2]))?;
    let selected:DesktopWindow=read_json(Path::new(&a[4]))?;
    let scope=desktop_scope(&w,&selected)?;
    let cancel=Cancel::default();crate::engine::install_cli_signal_handler(&cancel)?;
    ensure!(consent("Open dedicated trusted local skill cache?",&cancel)?,"cache access denied");
    let mut st=Store::open(Path::new(&a[3]),&w)?;
    let (requests,skill,id)=if train{
        let r:Vec<DesktopRequest>=read_json(Path::new(&a[5]))?;
        let (s,_)=Skill::induce_desktop(&r,scope.clone())?;
        let id=format!("auto-{}",&s.handle()?[..40]);
        if let Some(old)=st.load(&id,&scope)?{ensure!(old==s,"skill identifier collision");}
        ensure!(consent("Store desktop skill only after verified completion?",&cancel)?,"learning denied");
        (r,s,id)
    }else{
        let handle=a[5].to_str().context("invalid handle")?;
        let s=st.load_handle(handle,&scope)?.context("desktop skill not found in scope")?;
        let b:Bindings=read_json(Path::new(&a[6]))?;
        (s.instantiate_desktop(&b)?,s,String::new())
    };
    execute_desktop(&requests,&selected,&cancel)?;
    cancel.check()?;
    let handle=skill.handle()?;
    let learned=if train{st.insert_verified(&id,skill)?}else{false};
    println!("{}",serde_json::json!({"learned":learned,"handle":handle,"stats":st.stats(),"model_calls":0}));
    Ok(())
}

/// Field-specific browser slots. Every variable field is bound explicitly;
/// no stored URLs, selectors, expected page content, cookies or credentials.
#[derive(Clone,Debug,Serialize,Deserialize,PartialEq,Eq)]
#[serde(tag="kind",rename_all="snake_case",deny_unknown_fields)]
enum BrowserStep{
    Navigate{relative_url:String,title:String},
    Read{selector:String,expected:String},
    ApiGet{relative_url:String,expected_json:String},
    Fill{selector:String,value:String},
    Select{selector:String,value:String},
    Check{selector:String},Uncheck{selector:String},
    CheckKey{selector:String},UncheckKey{selector:String},
    Activate{selector:String,witness:String,expected:String},
    ClickTransition{selector:String,witness:String,before:String,expected:String},
    DragTransition{selector:String,destination:String,witness:String,before:String,expected:String},
}
impl BrowserStep{
    fn slots(&self)->Vec<&str>{
        match self{
            Self::Navigate{relative_url,title}=>vec![relative_url,title],
            Self::Read{selector,expected}=>vec![selector,expected],
            Self::ApiGet{relative_url,expected_json}=>vec![relative_url,expected_json],
            Self::Fill{selector,value}|Self::Select{selector,value}=>vec![selector,value],
            Self::Check{selector}|Self::Uncheck{selector}|Self::CheckKey{selector}|Self::UncheckKey{selector}=>vec![selector],
            Self::Activate{selector,witness,expected}=>vec![selector,witness,expected],
            Self::ClickTransition{selector,witness,before,expected}=>vec![selector,witness,before,expected],
            Self::DragTransition{selector,destination,witness,before,expected}=>vec![selector,destination,witness,before,expected],
        }
    }
}
fn check_browser_bindings(b:&Bindings)->Result<()>{
    ensure!(b.len()<=64,"too many browser bindings");
    for (k,v) in b{ensure!(label(k)&&v.len()<=4096&&!v.chars().any(char::is_control),"invalid browser binding");}
    Ok(())
}
fn browser_scope(w:&Workspace,origin:&str)->Result<String>{
    crate::browser::validate_origin(origin)?;
    Ok(digest(&serde_json::to_vec(&("browser-read-v1",scope(w)?,origin,"local_http"))?))
}
impl Skill{
    fn compile_browser(plan:&crate::browser::Plan,b:&Bindings,scope:String,origin:&str)->Result<Self>{
        use crate::browser::Action as A;
        plan.validate(origin)?;check_browser_bindings(b)?;
        let mut reverse=BTreeMap::new();
        for(k,v)in b{ensure!(reverse.insert(v.as_str(),k.as_str()).is_none(),"ambiguous browser training binding");}
        let find=|v:&str|->Result<String>{Ok(reverse.get(v).context("all browser fields must be explicitly bound")?.to_string())};
        let mut steps=Vec::new();
        for a in &plan.steps{
            steps.push(match a{
                A::Navigate{url,expected_title}=>BrowserStep::Navigate{relative_url:find(url.strip_prefix(origin).context("origin mismatch")?)?,title:find(expected_title)?},
                A::Read{id,expected}=>BrowserStep::Read{selector:find(id)?,expected:find(expected)?},
                A::ApiGet{url,expected}=>BrowserStep::ApiGet{relative_url:find(url.strip_prefix(origin).context("origin mismatch")?)?,expected_json:find(&serde_json::to_string(expected)?)?},
                A::Fill{id,value}=>BrowserStep::Fill{selector:find(id)?,value:find(value)?},
                A::Select{id,value}=>BrowserStep::Select{selector:find(id)?,value:find(value)?},
                A::Check{id}=>BrowserStep::Check{selector:find(id)?},
                A::Uncheck{id}=>BrowserStep::Uncheck{selector:find(id)?},
                A::CheckKey{id}=>BrowserStep::CheckKey{selector:find(id)?},
                A::UncheckKey{id}=>BrowserStep::UncheckKey{selector:find(id)?},
                A::Activate{id,verify_id,expected}=>BrowserStep::Activate{selector:find(id)?,witness:find(verify_id)?,expected:find(expected)?},
                A::ClickTransition{id,verify_id,before,expected}=>BrowserStep::ClickTransition{selector:find(id)?,witness:find(verify_id)?,before:find(before)?,expected:find(expected)?},
                A::DragTransition{id,destination,verify_id,before,expected}=>BrowserStep::DragTransition{selector:find(id)?,destination:find(destination)?,witness:find(verify_id)?,before:find(before)?,expected:find(expected)?},
                _=>anyhow::bail!("unsupported browser skill action"),
            });
        }
        let s=Self{version:1,scope,steps:vec![],browser_steps:Some(steps),desktop_steps:None,visual_click:None,public_research:None};
        ensure!(s.instantiate_browser(b,origin)?==*plan,"browser training round-trip mismatch");
        Ok(s)
    }
    fn instantiate_browser(&self,b:&Bindings,origin:&str)->Result<crate::browser::Plan>{
        use crate::browser::{Action as A,Plan as P};
        crate::browser::validate_origin(origin)?;
        check_browser_bindings(b)?;
        let names=self.validate()?;
        ensure!(names==b.keys().map(String::as_str).collect(),"missing or extra browser bindings");
        let get=|k:&str|->Result<String>{Ok(b.get(k).context("missing browser binding")?.clone())};
        let url=|k:&str|->Result<String>{
            let p=get(k)?;
            ensure!(p.starts_with('/')&&!p.starts_with("//"),"relative browser URL required");
            Ok(format!("{origin}{p}"))
        };
        let mut steps=Vec::new();
        for s in self.browser_steps.as_ref().context("not a browser skill")?{
            steps.push(match s{
                BrowserStep::Navigate{relative_url,title}=>A::Navigate{url:url(relative_url)?,expected_title:get(title)?},
                BrowserStep::Read{selector,expected}=>A::Read{id:get(selector)?,expected:get(expected)?},
                BrowserStep::ApiGet{relative_url,expected_json}=>A::ApiGet{url:url(relative_url)?,expected:serde_json::from_str(&get(expected_json)?)?},
                BrowserStep::Fill{selector,value}=>A::Fill{id:get(selector)?,value:get(value)?},
                BrowserStep::Select{selector,value}=>A::Select{id:get(selector)?,value:get(value)?},
                BrowserStep::Check{selector}=>A::Check{id:get(selector)?},
                BrowserStep::Uncheck{selector}=>A::Uncheck{id:get(selector)?},
                BrowserStep::CheckKey{selector}=>A::CheckKey{id:get(selector)?},
                BrowserStep::UncheckKey{selector}=>A::UncheckKey{id:get(selector)?},
                BrowserStep::Activate{selector,witness,expected}=>A::Activate{id:get(selector)?,verify_id:get(witness)?,expected:get(expected)?},
                BrowserStep::ClickTransition{selector,witness,before,expected}=>A::ClickTransition{id:get(selector)?,verify_id:get(witness)?,before:get(before)?,expected:get(expected)?},
                BrowserStep::DragTransition{selector,destination,witness,before,expected}=>A::DragTransition{id:get(selector)?,destination:get(destination)?,verify_id:get(witness)?,before:get(before)?,expected:get(expected)?},
            });
        }
        let p=P{version:1,steps};p.validate(origin)?;
        for a in &p.steps{if let A::Activate{id,verify_id,..}|A::ClickTransition{id,verify_id,..}=a{
            ensure!(id!=verify_id,"learned activation needs a separate witness");
        }}
        Ok(p)
    }
}
#[cfg(any(target_os="linux",windows))]
fn browser_cli(a:&[std::ffi::OsString])->Result<()>{
    // Explicit trusted loopback mode, workspace anchor, cache and interpreter.
    // Existing G3 worker performs every action and fresh approval itself.
    let auto=a.get(1).is_some_and(|x|x=="train-auto");
    let train=auto||a.get(1).is_some_and(|x|x=="train");
    let handle=a.get(1).is_some_and(|x|x=="replay-handle");
    ensure!((auto&&a.len()==7)||(!auto&&train&&a.len()==9)||((handle||a.get(1).is_some_and(|x|x=="replay"))&&a.len()==8),"invalid browser skill operation");
    let w=Workspace::open(Path::new(&a[2]))?;
    let mut id=if auto{String::new()}else{a[4].to_str().context("invalid skill identifier")?.to_owned()};
    if !auto{ensure!(if handle{hex(&id)}else{label(&id)},"invalid skill identifier");}
    let b:Bindings=if auto{Bindings::new()}else{read_json(Path::new(&a[5]))?};check_browser_bindings(&b)?;
    let offset=if auto{5}else if train{7}else{6};
    let origin=a[offset].to_str().context("invalid origin")?;
    let python=Path::new(&a[offset+1]);
    ensure!(python.is_absolute()&&python.is_file(),"trusted absolute interpreter required");
    let scope=browser_scope(&w,origin)?;
    let cancel=Cancel::default();crate::engine::install_cli_signal_handler(&cancel)?;
    ensure!(consent("Open dedicated trusted local skill cache?",&cancel)?,"cache access denied");
    cancel.check()?;
    let mut st=Store::open(Path::new(&a[3]),&w)?;
    let (plan,skill)=if train{
        let p:crate::browser::Plan=read_json(Path::new(&a[if auto{4}else{6}]))?;
        let s=if auto{Skill::induce_browser(&p,scope.clone(),origin)?.0}else{Skill::compile_browser(&p,&b,scope.clone(),origin)?};
        if auto{id=format!("auto-{}",&s.handle()?[..40]);}
        if let Some(old)=st.load(&id,&scope)?{ensure!(old==s,"skill identifier already bound");}
        ensure!(consent("Store browser skill only after all actions verify?",&cancel)?,"learning denied");
        (p,s)
    }else{
        let s=if handle{st.load_handle(&id,&scope)?}else{st.load(&id,&scope)?}.context("browser skill not found in current scope")?;
        (s.instantiate_browser(&b,origin)?,s)
    };
    plan.validate(origin)?;
    cancel.check()?;
    println!("{}",serde_json::json!({"source":if train{"browser_skill_training"}else{"browser_skill_replay"},"plan":plan}));
    crate::browser::run(python,origin,"local_http",&[plan],&cancel)?;
    cancel.check()?;
    let recipe_handle=skill.handle()?;
    let learned=if train{st.insert_verified(&id,skill)?}else{false};
    println!("{}",serde_json::json!({"learned":learned,"handle":recipe_handle,"stats":st.stats(),"model_calls":0}));
    Ok(())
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
/// Held only while the store is read or written, never across a review. The
/// operating system releases it when the process ends for any reason, so a
/// crash or an emergency stop cannot leave the store unusable. The file stays;
/// its content counts changes, so a task knows when another one wrote.
struct Lock(File);
impl Lock{
    const WAIT:std::time::Duration=std::time::Duration::from_secs(5);
    fn acquire(directory:&Path)->Result<Self>{
        let path=directory.join(".opendive-skills.lock");
        if let Ok(found)=fs::symlink_metadata(&path){ensure!(regular(&found),"unsafe skill lock file");}
        let file=OpenOptions::new().read(true).write(true).create(true).truncate(false).open(&path).context("skill store lock is unavailable")?;
        let started=std::time::Instant::now();
        loop{
            match file.try_lock(){
                Ok(())=>return Ok(Self(file)),
                Err(fs::TryLockError::WouldBlock)=>{
                    ensure!(started.elapsed()<Self::WAIT,"another OpenDive task is still using the skill store; nothing was changed, so try again shortly");
                    std::thread::sleep(std::time::Duration::from_millis(25));
                }
                Err(fs::TryLockError::Error(error))=>return Err(error).context("skill store could not be locked"),
            }
        }
    }
    fn changes(&mut self)->u64{
        use std::io::{Seek,SeekFrom};
        let mut text=String::new();
        let _=self.0.seek(SeekFrom::Start(0)).and_then(|_|(&self.0).take(32).read_to_string(&mut text));
        text.trim().parse().unwrap_or(0)
    }
    fn count_change(&mut self)->Result<u64>{
        use std::io::{Seek,SeekFrom};
        let next=self.changes()+1;
        self.0.set_len(0)?;
        self.0.seek(SeekFrom::Start(0))?;
        write!(self.0,"{next}")?;
        Ok(next)
    }
}
struct Store{root:Workspace,seen:u64,entries:BTreeMap<String,(SystemTime,u64)>,recipes:BTreeMap<String,Skill>,handles:BTreeMap<(String,String),BTreeSet<String>>}
impl Store{
    fn open(path:&Path,workspace:&Workspace)->Result<Self>{
        // Must already exist and be dedicated; never create directories or
        // delete unknown files. No hostile or concurrently writable cache claim.
        let root=Workspace::open(path)?;
        ensure!(root.identity()?!=workspace.identity()?&&!root.root().starts_with(workspace.root())
            &&!workspace.root().starts_with(root.root()),"cache must be separate from workspace");
        let mut lock=Lock::acquire(root.root())?;
        Self::snapshot(root,&mut lock)
    }
    fn snapshot(root:Workspace,lock:&mut Lock)->Result<Self>{
        let mut entries=BTreeMap::new();let mut recipes=BTreeMap::new();
        let mut handles:BTreeMap<(String,String),BTreeSet<String>>=BTreeMap::new();
        for e in fs::read_dir(root.root())?{
            let e=e?;let name=e.file_name().into_string().map_err(|_|anyhow::anyhow!("unexpected cache filename"))?;
            // Our own lock and unfinished writes, and the lock file older
            // versions could leave behind when they were killed.
            if name=="writer.lock"||name.starts_with(".opendive-"){continue;}
            // Verified objective plans share this directory, with their own reader.
            if name.strip_suffix(".objective").is_some_and(hex){continue;}
            let id=name.strip_suffix(".skill").filter(|s|hex(s)).context("cache is not dedicated")?;
            let m=fs::symlink_metadata(e.path())?;
            ensure!(regular(&m)&&m.len()<=MAX_RECORD as u64,"unsafe cache record");
            let text=root.read(&name)?;
            // Cut off by a crash while it was written, so it was never confirmed.
            let rec:Record=match serde_json::from_str(&text){
                Err(error) if error.is_eof()=>{fs::remove_file(e.path())?;continue;}
                other=>other?,
            };
            rec.validate(id)?;
            entries.insert(id.to_owned(),(m.modified().unwrap_or(SystemTime::UNIX_EPOCH),m.len()));
            handles.entry((rec.skill.scope.clone(),rec.skill.handle()?)).or_default().insert(id.to_owned());
            recipes.insert(id.to_owned(),rec.skill);
            ensure!(entries.len()<=MAX_ENTRIES,"cache count limit exceeded");
        }
        Ok(Self{root,seen:lock.changes(),entries,recipes,handles})
    }
    fn load(&self,id:&str,scope:&str)->Result<Option<Skill>>{
        let k=key(id,scope)?;
        if !self.entries.contains_key(&k){return Ok(None);}
        let name=format!("{k}.skill");
        let rec:Record=serde_json::from_str(&self.root.read(&name)?)?;
        rec.validate(&k)?;ensure!(rec.skill.scope==scope,"skill scope mismatch");
        ensure!(self.recipes.get(&k)==Some(&rec.skill),"skill changed after validated open");
        Ok(Some(rec.skill))
    }
    /// Take the lock and see what other tasks stored since this one looked.
    fn exclusive(&mut self)->Result<Lock>{
        let mut lock=Lock::acquire(self.root.root())?;
        if lock.changes()!=self.seen{*self=Self::snapshot(Workspace::open(self.root.root())?,&mut lock)?;}
        Ok(lock)
    }
    fn remove(&mut self,key:&str)->Result<()>{
        let mut lock=self.exclusive()?;
        self.remove_locked(key)?;
        self.seen=lock.count_change()?;
        Ok(())
    }
    fn remove_locked(&mut self,key:&str)->Result<()>{
        ensure!(hex(key)&&self.entries.contains_key(key),"unknown skill record");
        let stored=self.recipes.get(key).context("missing skill record")?;
        let rec:Record=serde_json::from_str(&self.root.read(&format!("{key}.skill"))?)?;
        rec.validate(key)?;
        ensure!(&rec.skill==stored,"skill record changed");
        let index=(stored.scope.clone(),stored.handle()?);
        let keys=self.handles.get_mut(&index).context("missing recipe index")?;
        ensure!(keys.contains(key),"missing indexed recipe key");
        fs::remove_file(self.root.root().join(format!("{key}.skill")))?;
        keys.remove(key);
        if keys.is_empty(){self.handles.remove(&index);}
        self.recipes.remove(key);
        self.entries.remove(key);
        Ok(())
    }
    fn insert_verified(&mut self,id:&str,s:Skill)->Result<bool>{
        let k=key(id,&s.scope)?;
        let mut lock=self.exclusive()?;
        if let Some(old)=self.load(id,&s.scope)?{
            ensure!(old==s,"skill id already bound to a different structure");
            return Ok(false);
        }
        let bytes=serde_json::to_vec(&Record::new(k.clone(),s.clone())?)?;
        ensure!(bytes.len()<=MAX_RECORD,"skill exceeds record limit");
        // FIFO by creation timestamp; deterministic hash tie-break. Evict
        // before writing.
        if self.entries.len()>=MAX_ENTRIES{
            let oldest=self.entries.iter().min_by(|a,b|a.1.0.cmp(&b.1.0).then(a.0.cmp(b.0))).unwrap().0.clone();
            self.remove_locked(&oldest)?;
        }
        let p=self.root.root().join(format!("{k}.skill"));
        // A crash here leaves a cut-off record, which the next open discards.
        let mut f=OpenOptions::new().write(true).create_new(true).open(&p).context("skill record could not be stored")?;
        f.write_all(&bytes)?;
        f.sync_all()?;
        self.entries.insert(k.clone(),(f.metadata()?.modified().unwrap_or(SystemTime::UNIX_EPOCH),bytes.len() as u64));
        self.handles.entry((s.scope.clone(),s.handle()?)).or_default().insert(k.clone());
        self.recipes.insert(k,s);
        self.seen=lock.count_change()?;
        Ok(true)
    }
    fn stats(&self)->serde_json::Value{
        serde_json::json!({"entries":self.entries.len(),"payload_bytes":self.entries.values().map(|x|x.1).sum::<u64>(),
            "reserved_bytes":self.entries.len() as u64*CHARGE_PER_ENTRY,"max_entries":MAX_ENTRIES})
    }
}
/// The model-facing interface exposes typed recipe structure, never training
/// values or observations. Handles are content addresses scoped to the
/// current workspace/origin, not authorization tokens.
#[derive(Clone,Copy,Debug,Serialize,Deserialize,PartialEq,Eq)]
#[serde(rename_all="snake_case")]
enum Operation{PublicResearch,VisualReviewClick,List,Exists,Navigate,Read,ApiGet,DesktopSetValue,DesktopToggle,BrowserFill,BrowserSelect,BrowserCheck,BrowserUncheck,BrowserCheckKey,BrowserUncheckKey,BrowserActivate,BrowserClickTransition,BrowserDragTransition}
#[derive(Clone,Debug,Serialize,PartialEq,Eq)]
struct Descriptor{
    handle:String,route:&'static str,operations:Vec<Operation>,slots:BTreeMap<String,BTreeSet<&'static str>>,
    recipe:serde_json::Value,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Goal{operations:Vec<Operation>,slots:BTreeSet<String>}
impl Goal{
    fn validate(&self)->Result<()>{
        ensure!((1..=MAX_STEPS).contains(&self.operations.len())&&self.slots.len()<=64
            &&self.slots.iter().all(|s|label(s)),"invalid typed skill query");
        Ok(())
    }
}
impl Skill{
    fn handle(&self)->Result<String>{Ok(digest(&serde_json::to_vec(self)?))}
    fn descriptor(&self)->Result<Descriptor>{
        self.validate()?;
        let mut slots:BTreeMap<String,BTreeSet<&'static str>>=BTreeMap::new();
        let mut operations=Vec::new();
        let mut add=|name:&str,kind:&'static str|{slots.entry(name.to_owned()).or_default().insert(kind);};
        let (route,recipe)=if let Some(excerpts)=&self.public_research{
            operations.push(Operation::PublicResearch);
            ("browser",serde_json::json!({"verified_excerpts":excerpts.len()}))
        }else if let Some(visual)=&self.visual_click{
            operations.push(Operation::VisualReviewClick);
            add(&visual.query,"visual_query");add(&visual.witness,"independent_visible_witness");
            ("visual",serde_json::to_value(visual)?)
        }else if let Some(steps)=&self.desktop_steps{
            for s in steps{
                operations.push(match s.kind{DesktopKind::SetValue=>Operation::DesktopSetValue,DesktopKind::Toggle=>Operation::DesktopToggle});
                add(&s.selector,"uia_selector_json");
                let ty=match s.kind{DesktopKind::SetValue=>"text",DesktopKind::Toggle=>"boolean"};
                add(&s.expected,ty);add(&s.value,ty);
            }
            ("desktop",serde_json::to_value(steps)?)
        }else if let Some(steps)=&self.browser_steps{
            for s in steps{match s{
                BrowserStep::Navigate{relative_url,title}=>{operations.push(Operation::Navigate);add(relative_url,"relative_url");add(title,"page_title");}
                BrowserStep::Read{selector,expected}=>{operations.push(Operation::Read);add(selector,"semantic_selector");add(expected,"expected_text");}
                BrowserStep::ApiGet{relative_url,expected_json}=>{operations.push(Operation::ApiGet);add(relative_url,"relative_url");add(expected_json,"expected_json");}
                BrowserStep::Fill{selector,value}=>{operations.push(Operation::BrowserFill);add(selector,"semantic_selector");add(value,"text");}
                BrowserStep::Select{selector,value}=>{operations.push(Operation::BrowserSelect);add(selector,"semantic_selector");add(value,"option_value");}
                BrowserStep::Check{selector}=>{operations.push(Operation::BrowserCheck);add(selector,"semantic_selector");}
                BrowserStep::Uncheck{selector}=>{operations.push(Operation::BrowserUncheck);add(selector,"semantic_selector");}
                BrowserStep::CheckKey{selector}=>{operations.push(Operation::BrowserCheckKey);add(selector,"semantic_selector");}
                BrowserStep::UncheckKey{selector}=>{operations.push(Operation::BrowserUncheckKey);add(selector,"semantic_selector");}
                BrowserStep::Activate{selector,witness,expected}=>{operations.push(Operation::BrowserActivate);add(selector,"semantic_selector");add(witness,"semantic_selector");add(expected,"expected_text");}
                BrowserStep::ClickTransition{selector,witness,before,expected}=>{operations.push(Operation::BrowserClickTransition);add(selector,"semantic_selector");add(witness,"semantic_selector");add(before,"expected_text");add(expected,"expected_text");}
                BrowserStep::DragTransition{selector,destination,witness,before,expected}=>{operations.push(Operation::BrowserDragTransition);add(selector,"semantic_selector");add(destination,"semantic_selector");add(witness,"semantic_selector");add(before,"expected_text");add(expected,"expected_text");}
            }}
            ("browser",serde_json::to_value(steps)?)
        }else{
            for s in &self.steps{
                operations.push(match s.kind{Kind::List=>Operation::List,Kind::Exists=>Operation::Exists});
                if let Target::Parameter{name}=&s.target{add(name,"relative_path");}
            }
            ("filesystem",serde_json::to_value(&self.steps)?)
        };
        Ok(Descriptor{handle:self.handle()?,route,operations,slots,recipe})
    }
    /// Induce conservative independent parameters directly from typed
    /// executed-plan candidates. Equal concrete values do not imply aliasing.
    fn induce_filesystem(p:&Plan,scope:String)->Result<(Self,Bindings)>{
        p.validate()?;
        let mut b=Bindings::new();let mut steps=Vec::new();
        for (i,a) in p.steps.iter().enumerate(){
            let (kind,path)=match a{Action::List{path}=>(Kind::List,path),Action::Exists{path}=>(Kind::Exists,path),_=>anyhow::bail!("unsupported induction action")};
            let target=if path=="."{Target::Root}else{
                let name=format!("s{}_path",i+1);b.insert(name.clone(),path.clone());Target::Parameter{name}
            };
            steps.push(Step{kind,target});
        }
        let s=Self{version:1,scope,steps,browser_steps:None,desktop_steps:None,visual_click:None,public_research:None};
        ensure!(s.instantiate(&b)?==*p,"induction round-trip mismatch");
        Ok((s,b))
    }
    fn induce_browser(p:&crate::browser::Plan,scope:String,origin:&str)->Result<(Self,Bindings)>{
        use crate::browser::Action as A;
        p.validate(origin)?;
        let mut b=Bindings::new();let mut steps=Vec::new();
        for (i,a) in p.steps.iter().enumerate(){
            let mut slot=|kind:&str,value:String|{let name=format!("s{}_{}",i+1,kind);b.insert(name.clone(),value);name};
            steps.push(match a{
                A::Navigate{url,expected_title}=>BrowserStep::Navigate{
                    relative_url:slot("url",url.strip_prefix(origin).context("origin mismatch")?.to_owned()),
                    title:slot("title",expected_title.clone())},
                A::Read{id,expected}=>BrowserStep::Read{selector:slot("selector",id.clone()),expected:slot("expected",expected.clone())},
                A::ApiGet{url,expected}=>BrowserStep::ApiGet{
                    relative_url:slot("url",url.strip_prefix(origin).context("origin mismatch")?.to_owned()),
                    expected_json:slot("json",serde_json::to_string(expected)?)},
                A::Fill{id,value}=>BrowserStep::Fill{selector:slot("selector",id.clone()),value:slot("value",value.clone())},
                A::Select{id,value}=>BrowserStep::Select{selector:slot("selector",id.clone()),value:slot("value",value.clone())},
                A::Check{id}=>BrowserStep::Check{selector:slot("selector",id.clone())},
                A::Uncheck{id}=>BrowserStep::Uncheck{selector:slot("selector",id.clone())},
                A::CheckKey{id}=>BrowserStep::CheckKey{selector:slot("selector",id.clone())},
                A::UncheckKey{id}=>BrowserStep::UncheckKey{selector:slot("selector",id.clone())},
                A::Activate{id,verify_id,expected}=>BrowserStep::Activate{selector:slot("selector",id.clone()),witness:slot("witness",verify_id.clone()),expected:slot("expected",expected.clone())},
                A::ClickTransition{id,verify_id,before,expected}=>BrowserStep::ClickTransition{selector:slot("selector",id.clone()),witness:slot("witness",verify_id.clone()),before:slot("before",before.clone()),expected:slot("expected",expected.clone())},
                A::DragTransition{id,destination,verify_id,before,expected}=>BrowserStep::DragTransition{selector:slot("selector",id.clone()),destination:slot("destination",destination.clone()),witness:slot("witness",verify_id.clone()),before:slot("before",before.clone()),expected:slot("expected",expected.clone())},
                _=>anyhow::bail!("unsupported browser induction action"),
            });
        }
        let s=Self{version:1,scope,steps:vec![],browser_steps:Some(steps),desktop_steps:None,visual_click:None,public_research:None};
        ensure!(s.instantiate_browser(&b,origin)?==*p,"browser induction round-trip mismatch");
        Ok((s,b))
    }
}
const CATALOG_PAGE:usize=32;
impl Store{
    fn scoped_recipes(&self,scope:&str)->Result<BTreeMap<String,Skill>>{
        ensure!(hex(scope),"invalid discovery scope");
        let mut unique=BTreeMap::new();
        // Scope-first range lookup: unrelated workspaces never need to be
        // traversed or hashed to enumerate this catalog.
        for ((indexed_scope,handle),keys) in self.handles.range((scope.to_owned(),String::new())..){
            if indexed_scope!=scope{break;}
            let mut entries=keys.iter();
            let key=entries.next().context("empty recipe index")?;
            let skill=self.recipes.get(key).context("indexed recipe missing")?;
            ensure!(skill.scope==scope&&skill.handle()?==*handle,"recipe index mismatch");
            for key in entries{
                ensure!(self.recipes.get(key)==Some(skill),"recipe hash collision or index mismatch");
            }
            unique.insert(handle.clone(),skill.clone());
        }
        Ok(unique)
    }
    fn catalog(&self,scope:&str,cursor:usize)->Result<serde_json::Value>{
        let recipes=self.scoped_recipes(scope)?;
        ensure!(cursor<=recipes.len(),"invalid catalog cursor");
        let total=recipes.len();
        let candidates:Vec<_>=recipes.values().skip(cursor).take(CATALOG_PAGE).map(Skill::descriptor).collect::<Result<_>>()?;
        let next=cursor+candidates.len();
        Ok(serde_json::json!({"status":"catalog","total":total,"cursor":cursor,"next_cursor":if next<total{Some(next)}else{None},"candidates":candidates}))
    }
    fn resolve(&self,scope:&str,goal:&Goal)->Result<serde_json::Value>{
        goal.validate()?;
        let mut matches=Vec::new();
        for s in self.scoped_recipes(scope)?.values(){
            let d=s.descriptor()?;
            if d.operations==goal.operations&&d.slots.keys().cloned().collect::<BTreeSet<_>>()==goal.slots{matches.push(d);}
        }
        let total=matches.len();
        let status=match total{0=>"miss",1=>"unique",_=>"ambiguous"};
        let handle=if total==1{Some(matches[0].handle.clone())}else{None};
        matches.truncate(CATALOG_PAGE);
        Ok(serde_json::json!({"status":status,"total":total,"handle":handle,"candidates":matches,"truncated":total>CATALOG_PAGE}))
    }
    fn load_handle(&self,handle:&str,scope:&str)->Result<Option<Skill>>{
        ensure!(hex(handle),"invalid recipe handle");
        // Selection never authorizes replay. Re-read the chosen disk record,
        // validate its checksum and compare with the snapshot.
        ensure!(hex(scope),"invalid recipe scope");
        let Some(keys)=self.handles.get(&(scope.to_owned(),handle.to_owned())) else{return Ok(None)};
        let key=keys.iter().next().context("empty recipe index")?;
        let skill=self.recipes.get(key).context("indexed recipe missing")?;
        ensure!(skill.scope==scope&&skill.handle()?==handle,"recipe index mismatch");
        let rec:Record=serde_json::from_str(&self.root.read(&format!("{key}.skill"))?)?;
        rec.validate(key)?;
        ensure!(&rec.skill==skill,"selected skill changed since discovery");
        Ok(Some(rec.skill))
    }
}
fn catalog_cli(a:&[std::ffi::OsString],browser:bool)->Result<()>{
    let desktop=a[0]=="--trusted-desktop";
    let scoped=browser||desktop;
    // Explicit local read consent. No action dispatch, no model call.
    let resolve=a[1]=="resolve";
    let expected=if scoped{if resolve{6}else{5}}else if resolve{5}else{4};
    ensure!(a.len()==expected||(!resolve&&a.len()==expected+1),"invalid catalog/resolve arguments");
    let w=Workspace::open(Path::new(&a[2]))?;
    let scope=if browser{browser_scope(&w,a[expected-1].to_str().context("invalid origin")?)?}
        else if desktop{desktop_scope(&w,&read_json(Path::new(&a[expected-1]))?)?}else{scope(&w)?};
    let cancel=Cancel::default();crate::engine::install_cli_signal_handler(&cancel)?;
    ensure!(consent("Open dedicated trusted local skill cache for discovery?",&cancel)?,"cache access denied");
    cancel.check()?;
    let st=Store::open(Path::new(&a[3]),&w)?;
    let start=std::time::Instant::now();
    let mut result=if resolve{
        let goal:Goal=read_json(Path::new(&a[4]))?;
        st.resolve(&scope,&goal)?
    }else{
        let cursor=if a.len()==expected+1{a[expected].to_str().context("invalid cursor")?.parse::<usize>()?}else{0};
        st.catalog(&scope,cursor)?
    };
    result["lookup_us"]=serde_json::json!(start.elapsed().as_micros());
    cancel.check()?;
    println!("{}",result);
    Ok(())
}
/// Provider payload for G6. Auto-generated structural metadata only.
#[derive(Clone,Debug,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct SkillCandidate{
    handle:String, operations:Vec<String>, slots:Vec<Option<String>>,
}
impl SkillCandidate{
    fn from_skill(s:&Skill)->Result<Option<Self>>{
        if s.desktop_steps.is_some()||s.browser_steps.is_some()||s.visual_click.is_some()||s.public_research.is_some(){return Ok(None);}
        let mut operations=Vec::new();let mut slots=Vec::new();
        for (i,step) in s.steps.iter().enumerate(){
            operations.push(match step.kind{Kind::List=>"list",Kind::Exists=>"exists"}.to_owned());
            match &step.target{
                Target::Root=>slots.push(None),
                Target::Parameter{name}=>{
                    // Do not send human-supplied slot labels to a model.
                    if *name!=format!("s{}_path",i+1){return Ok(None);}
                    slots.push(Some(name.clone()));
                }
            }
        }
        Ok(Some(Self{handle:s.handle()?,operations,slots}))
    }
    fn validate(&self)->Result<()>{
        ensure!(hex(&self.handle)&&(1..=MAX_STEPS).contains(&self.operations.len())&&self.operations.len()==self.slots.len(),"invalid skill candidate");
        for(i,(op,slot))in self.operations.iter().zip(&self.slots).enumerate(){
            ensure!(matches!(op.as_str(),"list"|"exists"),"unsupported candidate operation");
            if let Some(name)=slot{ensure!(*name==format!("s{}_path",i+1),"noncanonical candidate slot");}
        }
        Ok(())
    }
    fn instantiate(&self,b:&Bindings)->Result<Plan>{
        self.validate()?;check_bindings(b)?;
        let needed=self.slots.iter().flatten().cloned().collect::<BTreeSet<_>>();
        ensure!(needed==b.keys().cloned().collect(),"missing or extra candidate bindings");
        let mut steps=Vec::new();
        for(op,slot)in self.operations.iter().zip(&self.slots){
            let path=match slot{Some(name)=>b.get(name).context("missing binding")?.clone(),None=>".".to_owned()};
            steps.push(match op.as_str(){"list"=>Action::List{path},"exists"=>Action::Exists{path},_=>unreachable!()});
        }
        let p=Plan{version:1,steps};p.validate()?;Ok(p)
    }
}
#[derive(Clone,Debug,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct SkillQuery{
    pub(crate) intent:String,pub(crate) root_names:Vec<String>,pub(crate) candidates:Vec<SkillCandidate>,
    #[serde(default,skip_serializing_if="Vec::is_empty")]
    pub(crate) workspace_requirements:Vec<crate::adaptive::coordinator::AcceptanceRequirement>,
}
impl SkillQuery{
    pub(crate) fn validate(&self)->Result<()>{
        ensure!(!self.intent.trim().is_empty()&&self.intent.len()<=4096&&!self.intent.chars().any(char::is_control),"invalid model intent");
        ensure!(crate::planner::voice_inventory(self.root_names.clone())?==self.root_names,"invalid model inventory");
        ensure!(self.candidates.len()<=32&&self.workspace_requirements.len()<=6&&serde_json::to_vec(self)?.len()<=32768,"skill model payload budget");
        let mut handles=BTreeSet::new();
        for c in &self.candidates{c.validate()?;ensure!(handles.insert(&c.handle),"duplicate candidate handle");}
        Ok(())
    }
}
#[derive(Clone,Debug,Serialize,Deserialize)]
#[serde(tag="kind",rename_all="snake_case",deny_unknown_fields)]
pub(crate) enum SkillProposal{
    Plan{plan:Plan},
    Reuse{handle:String,bindings:Bindings},
    // Struct variant (not unit variant): serde's internally tagged unit
    // variants can silently discard unknown fields.
    Abstain{},
}
// An explicit sequence is accepted only when every clause is grounded
// independently and the complete structure has a learned recipe. Never split
// a filename containing the sequence delimiter or execute a partial sequence.
pub(crate) fn grounded_local_sequence(intent:&str,names:&[String])->Result<Option<Plan>>{
    if !intent.contains(';'){
        return Ok(crate::planner::grounded_voice_literal(intent,names)?
            .filter(|plan|validate_agent_plan(plan,names).is_ok()));
    }
    if intent.len()>480||!intent.is_ascii()||intent.chars().any(char::is_control)
        ||names.iter().any(|n|n.contains(';'))||intent.contains(['"','\'']){
        return Ok(None);
    }
    let clauses=intent.split(';').map(str::trim).collect::<Vec<_>>();
    if !(2..=4).contains(&clauses.len()){return Ok(None);}
    let mut steps=Vec::new();
    for clause in clauses{
        let Some(plan)=crate::planner::grounded_voice_literal(clause,names)? else{return Ok(None)};
        if plan.steps.len()!=1||validate_agent_plan(&plan,names).is_err(){return Ok(None);}
        steps.extend(plan.steps);
    }
    let plan=Plan{version:1,steps};
    validate_agent_plan(&plan,names)?;
    Ok(Some(plan))
}
#[test]
fn grounded_sequence_is_atomic(){
    let names=vec!["archives".to_owned(),"reports".to_owned()];
    let p=grounded_local_sequence("list archives; check if reports exists",&names).unwrap().unwrap();
    assert_eq!(p.steps,vec![Action::List{path:"archives".into()},Action::Exists{path:"reports".into()}]);
    for input in ["list archives; delete reports","list archives; read reports","list archives; list missing","list archives;","list archives; list archives; list archives; list archives; list archives"]{
        assert!(grounded_local_sequence(input,&names).unwrap().is_none(),"{input}");
    }
    let names=vec!["archives".to_owned(),"reports; list archives".to_owned()];
    assert!(grounded_local_sequence("list reports; list archives",&names).unwrap().is_none());
}
fn validate_agent_plan(plan:&Plan,names:&[String])->Result<()>{
    crate::planner::validate_voice_context_plan(plan,Some(names))?;
    ensure!(plan.steps.iter().all(|a|matches!(a,Action::List{..}|Action::Exists{..})),"G6 model path supports list and exists only");
    Ok(())
}
pub(crate) fn validate_skill_proposal(q:&SkillQuery,p:&SkillProposal)->Result<Option<Plan>>{
    q.validate()?;
    let plan=match p{
        SkillProposal::Abstain{}=>return Ok(None),
        SkillProposal::Plan{plan}=>plan.clone(),
        SkillProposal::Reuse{handle,bindings}=>{
            let c=q.candidates.iter().find(|c|c.handle==*handle).context("model selected an unoffered skill")?;
            c.instantiate(bindings)?
        }
    };
    if q.workspace_requirements.is_empty(){
        validate_agent_plan(&plan,&q.root_names)?;
    }else{
        crate::adaptive::validate_workspace_plan(q,&plan)?;
    }
    Ok(Some(plan))
}
impl Store{
    fn model_candidates(&self,scope:&str)->Result<Vec<SkillCandidate>>{
        let mut out=Vec::new();
        for s in self.scoped_recipes(scope)?.values(){
            if let Some(c)=SkillCandidate::from_skill(s)?{out.push(c);}
        }
        // Do not silently truncate an arbitrary catalog; if too large,
        // send no candidates and let the same model cold-plan instead.
        if out.len()>32||serde_json::to_vec(&out)?.len()>20000{return Ok(vec![]);}
        Ok(out)
    }
}
#[derive(Deserialize)]
#[serde(tag="kind",rename_all="snake_case",deny_unknown_fields)]
enum AgentRequest{
    Typed{goal:Goal,bindings:Bindings},
    Natural{intent:String,use_skills:bool,#[serde(default)] learn:bool,#[serde(default)] local_first:bool},
}
fn agent_cli(a:&[std::ffi::OsString])->Result<()>{
    ensure!(a.len()==5||a.len()==6&&a[5]=="--cloud","usage: opendive skill --trusted-workspace agent WORKSPACE CACHE REQUEST [--cloud]");
    let cloud=a.len()==6;
    let request:AgentRequest=read_json(Path::new(&a[4]))?;
    ensure!(cloud==matches!(&request,AgentRequest::Natural{..}),"natural requests require explicit --cloud; typed requests are offline");
    ensure!(!cloud||cfg!(feature="model"),"model feature not enabled");
    let workspace=Workspace::open(Path::new(&a[2]))?;
    let scope=scope(&workspace)?;
    let cancel=Cancel::default();crate::engine::install_cli_signal_handler(&cancel)?;
    let policy=Policy{mode:Mode::TrustedWorkspace,desktop:false,cloud,cache:true};
    let task_start=std::time::Instant::now();
    ensure!(consent("Open dedicated trusted local skill cache?",&cancel)?,"cache access denied");
    cancel.check()?;
    let mut st=Store::open(Path::new(&a[3]),&workspace)?;
    let planning=std::time::Instant::now();
    let (plan,source,calls,learn)=match request{
        AgentRequest::Typed{goal,bindings}=>{
            let result=st.resolve(&scope,&goal)?;
            ensure!(result["status"]=="unique","typed goal has no unique learned recipe");
            let handle=result["handle"].as_str().context("missing unique handle")?;
            let skill=st.load_handle(handle,&scope)?.context("selected skill disappeared")?;
            (skill.instantiate(&bindings)?,"typed_reuse",0,false)
        }
        AgentRequest::Natural{intent,use_skills,learn,local_first}=>{
            ensure!(!intent.trim().is_empty()&&intent.len()<=4096&&!intent.chars().any(char::is_control),"invalid model intent");
            ensure!(consent("Inspect workspace root names locally (no contents) for this model request?",&cancel)?,"inventory denied");
            cancel.check()?;
            let obs=crate::worker::action(&workspace,policy,&Action::List{path:".".into()},&cancel)?;
            let names:Vec<String>=serde_json::from_value(obs["entries"].clone())?;
            let names=crate::planner::voice_inventory(names)?;
            // Explicit opt-in to an exact grounded literal plan that matches
            // a learned recipe. No fuzzy matching or cached user text.
            let local=if local_first&&use_skills{
                if let Some(p)=grounded_local_sequence(&intent,&names)?{
                    if validate_agent_plan(&p,&names).is_ok(){
                        let (candidate,bindings)=Skill::induce_filesystem(&p,scope.clone())?;
                        if let Some(stored)=st.load_handle(&candidate.handle()?,&scope)?{
                            ensure!(stored.instantiate(&bindings)?==p,"stored recipe differs from grounded request");
                            Some(p)
                        }else{None}
                    }else{None}
                }else{None}
            }else{None};
            if let Some(p)=local{
                (p,"grounded_local_reuse",0,false)
            }else{
            let candidates=if use_skills{st.model_candidates(&scope)?}else{vec![]};
            let q=SkillQuery{intent,root_names:names,candidates,workspace_requirements:vec![]};q.validate()?;
            ensure!(consent(&format!("Send this instruction, exact root names and structural skill candidates to {}? {}",crate::planner::planning_destination()?,crate::approval::display_json(&q)?),&cancel)?,"model consent denied");
            cancel.check()?;
            println!("{}",serde_json::json!({"event":"model_call_attempt","candidate_count":q.candidates.len()}));
            let proposal=crate::worker::skill_cloud(&q,&cancel,false)?;
            cancel.check()?;
            let plan=validate_skill_proposal(&q,&proposal)?.context("model abstained; no action")?;
            let source=if let SkillProposal::Reuse{handle,bindings}=&proposal{
                let stored=st.load_handle(handle,&scope)?.context("selected skill no longer available")?;
                ensure!(stored.instantiate(bindings)?==plan,"stored recipe changed after model proposal");
                "model_reuse"
            }else{"model_plan"};
            (plan,source,1,learn)
            }
        }
    };
    policy.preflight(&plan)?;
    cancel.check()?;
    let planning_us=planning.elapsed().as_micros();
    println!("{}",serde_json::json!({"source":source,"plan":plan,"model_calls":calls,"planning_us":planning_us}));
    execute_agent_plan(&workspace,&plan,policy,&cancel)?;
    cancel.check()?;
    let mut learned=false;
    if learn{
        let (skill,_)=Skill::induce_filesystem(&plan,scope.clone())?;
        if consent("Store only the verified parameterized structure (no request or root names)?",&cancel)?{
            cancel.check()?;
            let id=format!("auto-{}",&skill.handle()?[..40]);
            learned=st.insert_verified(&id,skill)?;
        }
    }
    println!("{}",serde_json::json!({"verified":true,"learned":learned,"source":source,"model_calls":calls,
        "planning_us":planning_us,"task_us":task_start.elapsed().as_micros(),"stats":st.stats()}));
    Ok(())
}
fn execute_agent_plan(workspace:&Workspace,plan:&Plan,policy:Policy,cancel:&Cancel)->Result<()>{
    // Reopen the same root and compare identity, as for supervised actions.
    let w=Workspace::open(workspace.root())?;
    ensure!(w.identity()?==workspace.identity()?,"workspace identity changed");
    let mut e=Engine{workspace:w,desktop:NativeDesktop,allow_desktop:false,cancel:cancel.clone()};
    e.run_using(plan,|a|consent(&format!("Approve exact action? {}",crate::approval::display_json(a)?),cancel),
        |ev|println!("{}",serde_json::json!({"step":ev.step,"ok":ev.ok,"micros":ev.micros,
            "observation_sha256":digest(&serde_json::to_vec(&ev.observation).expect("serializable observation"))})),
        |e,a|{
            let v=crate::worker::action(&e.workspace,policy,a,&e.cancel)?;
            match a{
                Action::List{..}=>ensure!(v["entries"].as_array().is_some_and(|x|x.iter().all(|v|v.is_string())),"invalid list outcome"),
                Action::Exists{..}=>ensure!(v["exists"].as_bool()==Some(true),"existence not verified"),
                _=>anyhow::bail!("unsupported agent action")
            }
            Ok(v)
        })
}

/// Shared G6/G7 planner boundary. This session exposes proposals only.
/// Opening/learning requires caller-owned explicit consent; the caller must
/// independently verify actual execution before learning.
pub(crate) struct SkillSession{store:Store,scope:String}
impl SkillSession{
    pub(crate) fn open(path:&Path,w:&Workspace)->Result<Self>{
        Ok(Self{store:Store::open(path,w)?,scope:scope(w)?})
    }
    pub(crate) fn open_desktop(path:&Path,w:&Workspace,window:&DesktopWindow)->Result<Self>{
        Ok(Self{store:Store::open(path,w)?,scope:desktop_scope(w,window)?})
    }
    pub(crate) fn reuse_exact_desktop(&self,requests:&[DesktopRequest])->Result<Option<Vec<DesktopRequest>>>{
        let (candidate,bindings)=Skill::induce_desktop(requests,self.scope.clone())?;
        let Some(stored)=self.store.load_handle(&candidate.handle()?,&self.scope)? else{return Ok(None)};
        let result=stored.instantiate_desktop(&bindings)?;
        ensure!(result.as_slice()==requests,"learned desktop structure mismatch");
        Ok(Some(result))
    }
    pub(crate) fn learn_verified_desktop(&mut self,requests:&[DesktopRequest])->Result<bool>{
        let (s,_)=Skill::induce_desktop(requests,self.scope.clone())?;
        let id=format!("auto-{}",&s.handle()?[..40]);
        self.store.insert_verified(&id,s)
    }
    #[cfg(windows)]
    pub(crate) fn open_visual(path:&Path,w:&Workspace,window:&DesktopWindow)->Result<Self>{
        Ok(Self{store:Store::open(path,w)?,scope:digest(serde_json::to_vec(&("visual_review_click",desktop_scope(w,window)?))?.as_slice())})
    }
    #[cfg(windows)]
    fn visual_recipe(&self)->Skill{
        Skill{version:1,scope:self.scope.clone(),steps:vec![],browser_steps:None,desktop_steps:None,
            visual_click:Some(VisualClickRecipe{query:"query".into(),witness:"witness".into()}),public_research:None}
    }
    #[cfg(windows)]
    pub(crate) fn visual_handle(&self)->Result<Option<String>>{
        let candidate=self.visual_recipe();
        let handle=candidate.handle()?;
        let Some(stored)=self.store.load_handle(&handle,&self.scope)? else{return Ok(None)};
        ensure!(stored==candidate,"visual recipe differs from reviewed click structure");
        Ok(Some(handle))
    }
    #[cfg(windows)]
    pub(crate) fn learn_verified_visual(&mut self,_proof:crate::visual_model::VerifiedReviewClick)->Result<bool>{
        let recipe=self.visual_recipe();
        let id=format!("auto-{}",&recipe.handle()?[..40]);
        self.store.insert_verified(&id,recipe)
    }
    #[cfg(any(windows,target_os="linux"))]
    pub(crate) fn public_research_scope(w:&Workspace,template:&str)->Result<String>{
        ensure!(hex(template),"invalid public research template fingerprint");
        Ok(digest(&serde_json::to_vec(&("approved-public-research-v1",scope(w)?,template))?))
    }

    #[cfg(any(windows,target_os="linux"))]
    pub(crate) fn has_public_research(path:&Path,scope:&str)->Result<bool>{
        let id=key("public-research",scope)?;
        Ok(path.join(format!("{id}.skill")).is_file())
    }

    #[cfg(any(windows,target_os="linux"))]
    pub(crate) fn open_public_research(path:&Path,w:&Workspace,scope:String)->Result<Self>{
        ensure!(hex(&scope),"invalid public research scope");
        Ok(Self{store:Store::open(path,w)?,scope})
    }

    #[cfg(any(windows,target_os="linux"))]
    pub(crate) fn reuse_public_research(&self)->Result<Option<Vec<(u8,String)>>>{
        let Some(skill)=self.store.load("public-research",&self.scope)? else{return Ok(None)};
        Ok(Some(skill.public_research.context("stored recipe is not public research")?))
    }

    #[cfg(any(windows,target_os="linux"))]
    pub(crate) fn learn_verified_public_research(&mut self,excerpts:Vec<(u8,String)>)->Result<bool>{
        let recipe=Skill{version:1,scope:self.scope.clone(),steps:vec![],browser_steps:None,desktop_steps:None,
            visual_click:None,public_research:Some(excerpts)};
        recipe.validate()?;
        self.store.insert_verified("public-research",recipe)
    }

    pub(crate) fn open_browser(path:&Path,w:&Workspace,origin:&str)->Result<Self>{
        Ok(Self{store:Store::open(path,w)?,scope:browser_scope(w,origin)?})
    }
    pub(crate) fn reuse_exact_browser(&self,plan:&crate::browser::Plan,origin:&str)->Result<Option<crate::browser::Plan>>{
        let (candidate,bindings)=Skill::induce_browser(plan,self.scope.clone(),origin)?;
        let Some(stored)=self.store.load_handle(&candidate.handle()?,&self.scope)? else{return Ok(None)};
        let result=stored.instantiate_browser(&bindings,origin)?;
        ensure!(&result==plan,"learned browser plan differs from requested structure");
        Ok(Some(result))
    }
    pub(crate) fn learn_verified_browser(&mut self,plan:&crate::browser::Plan,origin:&str)->Result<bool>{
        let (s,_)=Skill::induce_browser(plan,self.scope.clone(),origin)?;
        let id=format!("auto-{}",&s.handle()?[..40]);
        self.store.insert_verified(&id,s)
    }
    pub(crate) fn query(&self,intent:String,root_names:Vec<String>,use_skills:bool)->Result<SkillQuery>{
        let q=SkillQuery{intent,root_names,candidates:if use_skills{self.store.model_candidates(&self.scope)?}else{vec![]},workspace_requirements:vec![]};
        q.validate()?;Ok(q)
    }
    pub(crate) fn materialize(&self,q:&SkillQuery,p:&SkillProposal)->Result<Option<Plan>>{
        let result=validate_skill_proposal(q,p)?;
        if let SkillProposal::Reuse{handle,bindings}=p{
            let stored=self.store.load_handle(handle,&self.scope)?.context("selected skill missing")?;
            ensure!(Some(stored.instantiate(bindings)?)==result,"stored skill differs from proposal");
        }
        Ok(result)
    }
    pub(crate) fn reuse_exact_structure(&self,plan:&Plan)->Result<Option<Plan>>{
        let (candidate,bindings)=Skill::induce_filesystem(plan,self.scope.clone())?;
        let Some(stored)=self.store.load_handle(&candidate.handle()?,&self.scope)? else{return Ok(None)};
        let result=stored.instantiate(&bindings)?;
        ensure!(&result==plan,"learned plan differs from requested typed structure");
        Ok(Some(result))
    }
    pub(crate) fn learn_verified(&mut self,plan:&Plan)->Result<bool>{
        let (s,_)=Skill::induce_filesystem(plan,self.scope.clone())?;
        let id=format!("auto-{}",&s.handle()?[..40]);
        self.store.insert_verified(&id,s)
    }
}

fn read_json<T:serde::de::DeserializeOwned>(p:&Path)->Result<T>{
    let mut b=Vec::new();File::open(p)?.take(262145).read_to_end(&mut b)?;
    ensure!(b.len()<=262144,"input too large");Ok(serde_json::from_slice(&b)?)
}
// CLI intentionally requires explicit training plan, names, fresh bindings and
// a trusted local workspace. G7 can later supply model-proposed candidates.
fn library_cli(a:&[std::ffi::OsString])->Result<()>{
    ensure!((a.len()==4&&a[1]=="list")||(a.len()==5&&a[1]=="delete"),
        "usage: opendive skill library list WORKSPACE CACHE or library delete WORKSPACE CACHE KEY");
    let cancel=Cancel::default();
    crate::engine::install_cli_signal_handler(&cancel)?;
    let workspace=Workspace::open(Path::new(&a[2]))?;
    let cache=Path::new(&a[3]);
    ensure!(consent(&format!("Open this exact trusted skill library? {}",crate::approval::display_json(cache)?),&cancel)?,"skill library declined");
    let mut store=Store::open(cache,&workspace)?;
    if a[1]=="delete"{
        let key=a[4].to_str().context("invalid skill key encoding")?;
        ensure!(hex(key),"invalid skill record key");
        let objective=crate::adaptive::stored_objective_plans(cache).into_iter().find(|(stored,_)|stored==key);
        let recipe=match &objective{
            Some((_,descriptor))=>descriptor.clone(),
            None=>serde_json::to_value(store.recipes.get(key).context("skill record missing")?.descriptor()?)?,
        };
        ensure!(consent(&format!("Delete this exact skill record? {}",crate::approval::display_json(&serde_json::json!({"key":key,"recipe":recipe}))?),&cancel)?,"skill deletion declined");
        cancel.check()?;
        if objective.is_some(){crate::adaptive::remove_objective_plan(cache,key)?;}else{store.remove(key)?;}
        println!("{}",serde_json::json!({"event":"skill_deleted","key":key}));
    }else{
        let mut recipes=store.recipes.iter().map(|(key,recipe)|Ok(serde_json::json!({"key":key,"descriptor":recipe.descriptor()?}))).collect::<Result<Vec<_>>>()?;
        recipes.extend(crate::adaptive::stored_objective_plans(cache).into_iter().map(|(key,descriptor)|serde_json::json!({"key":key,"descriptor":descriptor})));
        println!("{}",serde_json::json!({"event":"skill_library","recipes":recipes,"stats":store.stats()}));
    }
    Ok(())
}

pub fn cli()->Result<()>{
    let a:Vec<_>=std::env::args_os().skip(2).collect();
    if a.first().is_some_and(|arg|arg=="library"){return library_cli(&a);}
    if a.get(1).is_some_and(|x|x=="agent"){
        ensure!(a.first().is_some_and(|x|x=="--trusted-workspace"),"explicit trusted workspace required");
        return agent_cli(&a);
    }
    if a.get(1).is_some_and(|x|x=="catalog"||x=="resolve"){
        ensure!(a.first().is_some_and(|x|x=="--trusted-workspace"||x=="--trusted-local-browser"||x=="--trusted-desktop"),"explicit discovery scope required");
        return catalog_cli(&a,a[0]=="--trusted-local-browser");
    }
    if a.first().is_some_and(|x|x=="--trusted-desktop"){
        #[cfg(windows)]
        return desktop_cli(&a);
        #[cfg(not(windows))]
        anyhow::bail!("desktop skill mutation currently Windows-only");
    }
    if a.first().is_some_and(|x|x=="--trusted-local-browser"){
        #[cfg(any(target_os="linux",windows))]
        return browser_cli(&a);
        #[cfg(not(any(target_os="linux",windows)))]
        anyhow::bail!("browser skills unavailable on this platform");
    }
    ensure!(a.len()>=5&&a[0]=="--trusted-workspace","explicit trusted skill scope required");
    let auto=a[1]=="train-auto";let train=auto||a[1]=="train";let handle=a[1]=="replay-handle";
    ensure!((auto&&a.len()==5)||(!auto&&train&&a.len()==7)||((handle||a[1]=="replay")&&a.len()==6),"invalid skill operation");
    let workspace=Workspace::open(Path::new(&a[2]))?;
    let scope=scope(&workspace)?;
    let mut id=if auto{String::new()}else{a[4].to_str().context("invalid skill id")?.to_owned()};
    if !auto{ensure!(if handle{hex(&id)}else{label(&id)},"invalid skill id");}
    let bindings:Bindings=if auto{Bindings::new()}else{read_json(Path::new(&a[5]))?};
    check_bindings(&bindings)?;
    let cancel=Cancel::default();crate::engine::install_cli_signal_handler(&cancel)?;
    ensure!(consent("Open dedicated trusted local skill cache?",&cancel)?,"cache access denied");
    cancel.check()?;
    let mut store=Store::open(Path::new(&a[3]),&workspace)?;
    let (plan,skill)=if train{
        let p:Plan=read_json(Path::new(&a[if auto{4}else{6}]))?;
        let s=if auto{Skill::induce_filesystem(&p,scope.clone())?.0}else{Skill::compile(&p,&bindings,scope.clone())?};
        if auto{id=format!("auto-{}",&s.handle()?[..40]);}
        if let Some(old)=store.load(&id,&scope)?{ensure!(old==s,"skill id already bound to a different structure");}
        ensure!(consent("Store parameterized skill only after all actions verify?",&cancel)?,"learning denied");
        (p,s)
    }else{
        let s=if handle{store.load_handle(&id,&scope)?}else{store.load(&id,&scope)?}.context("skill not found in current workspace scope")?;
        (s.instantiate(&bindings)?,s)
    };
    let policy=Policy{mode:Mode::TrustedWorkspace,desktop:false,cloud:false,cache:true};
    policy.preflight(&plan)?;
    cancel.check()?;
    println!("{}",serde_json::json!({"source":if train{"skill_training"}else{"skill_replay"},"plan":plan}));
    let mut engine=Engine{workspace,desktop:NativeDesktop,allow_desktop:false,cancel:cancel.clone()};
    engine.run_using(&plan,|a|consent(&format!("Approve exact action? {}",crate::approval::display_json(a)?),&cancel),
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
    let recipe_handle=skill.handle()?;
    let learned=if train{store.insert_verified(&id,skill)?}else{false};
    println!("{}",serde_json::json!({"learned":learned,"handle":recipe_handle,"stats":store.stats(),"model_calls":0}));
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
    fn browser_skill_transfer_and_field_validation(){
        let origin="http://127.0.0.1:8080";
        let p:crate::browser::Plan=serde_json::from_value(serde_json::json!({"version":1,"steps":[
            {"type":"navigate","url":format!("{origin}/a"),"expected_title":"A title"},
            {"type":"read","id":"dom_id:summary","expected":"training content"},
            {"type":"api_get","url":format!("{origin}/api"),"expected":{"ok":true}}
        ]})).unwrap();
        let b:Bindings=serde_json::from_value(serde_json::json!({"url":"/a","title":"A title","id":"dom_id:summary",
            "content":"training content","api":"/api","expected_json":"{\"ok\":true}"})).unwrap();
        let s=Skill::compile_browser(&p,&b,"a".repeat(64),origin).unwrap();
        let serialized=serde_json::to_string(&s).unwrap();assert!(!serialized.contains("training content")&&!serialized.contains("127.0.0.1"));
        let mut new=b.clone();new.insert("url".into(),"/different".into());new.insert("id".into(),"name:other".into());
        assert!(s.instantiate_browser(&new,origin).is_ok());
        for invalid in ["//evil","http://127.0.0.1:8080/a","/bad#fragment","/bad\\path"]{
            new.insert("url".into(),invalid.into());assert!(s.instantiate_browser(&new,origin).is_err());
        }
        let mut bad=b.clone();bad.insert("id".into(),"css:input".into());assert!(s.instantiate_browser(&bad,origin).is_err());
        let mut bad=b.clone();bad.insert("expected_json".into(),"not json".into());assert!(s.instantiate_browser(&bad,origin).is_err());
        assert!(s.instantiate(&Bindings::new()).is_err());
        let mutation:crate::browser::Plan=serde_json::from_value(serde_json::json!({"version":1,"steps":[{"type":"click","id":"editor","verify_id":"status","expected":"test"}]})).unwrap();
        assert!(Skill::compile_browser(&mutation,&b,"a".repeat(64),origin).is_err());
    }
    #[test]
    fn browser_transition_skills_keep_preconditions_and_support_new_bindings(){
        let origin="http://127.0.0.1:8080";
        let plan:crate::browser::Plan=serde_json::from_value(serde_json::json!({"version":1,"steps":[
            {"type":"click_transition","id":"private-source","verify_id":"private-status","before":"private-before","expected":"private-after"},
            {"type":"drag_transition","id":"private-card","destination":"private-destination","verify_id":"private-status","before":"private-after","expected":"private-final"}
        ]})).unwrap();
        let (skill,bindings)=Skill::induce_browser(&plan,"a".repeat(64),origin).unwrap();
        assert_eq!(skill.instantiate_browser(&bindings,origin).unwrap(),plan);
        assert!(!serde_json::to_string(&skill).unwrap().contains("private-"));
        let mut next=bindings.clone();
        next.insert("s1_selector".into(),"new-source".into());
        next.insert("s2_destination".into(),"new-destination".into());
        assert_ne!(skill.instantiate_browser(&next,origin).unwrap(),plan);
        next.insert("s2_destination".into(),next["s2_selector"].clone());
        assert!(skill.instantiate_browser(&next,origin).is_err());
        let mut wrong=bindings.clone();wrong.insert("s1_expected".into(),wrong["s1_before"].clone());
        assert!(skill.instantiate_browser(&wrong,origin).is_err());
        let mut wrong=bindings.clone();wrong.insert("s1_witness".into(),wrong["s1_selector"].clone());
        assert!(skill.instantiate_browser(&wrong,origin).is_err());
    }
    #[test]
    fn desktop_adaptation_rejects_ambiguity_and_invalid_alternatives(){
        assert_eq!(choose_desktop_selector(&[0,1,1]).unwrap(),1);
        assert!(choose_desktop_selector(&[2,1]).is_err());
        assert!(choose_desktop_selector(&[0,0]).is_err());
        let selector=DesktopSelector{role:50004,automation_id:"old".into(),name:"field".into()};
        let alt=DesktopSelector{automation_id:"new".into(),..selector.clone()};
        let requests=vec![DesktopRequest::SetValue{selector:selector.clone(),expected:"old".into(),value:"new".into()}];
        assert!(validate_desktop_adaptive(&requests,&[vec![alt.clone()]]).is_ok());
        assert!(validate_desktop_adaptive(&requests,&[vec![selector]]).is_err());
        assert!(validate_desktop_adaptive(&requests,&[vec![DesktopSelector{role:50002,..alt}]]).is_err());
    }
    #[test]
    fn desktop_induction_keeps_no_target_or_state(){
        let selector=DesktopSelector{role:50004,automation_id:"private-id".into(),name:"private-control".into()};
        let r=vec![DesktopRequest::SetValue{selector,expected:"private-before".into(),value:"private-after".into()}];
        let (s,b)=Skill::induce_desktop(&r,"a".repeat(64)).unwrap();
        assert_eq!(s.instantiate_desktop(&b).unwrap(),r);
        assert!(!serde_json::to_string(&s).unwrap().contains("private-"));
        assert!(!serde_json::to_string(&s.descriptor().unwrap()).unwrap().contains("private-"));
        let mut wrong=b.clone();wrong.insert("s1_selector".into(),r#"{"role":50000,"automation_id":"x","name":"x"}"#.into());
        assert!(s.instantiate_desktop(&wrong).is_err());
        let mut wrong=b.clone();wrong.insert("s1_value".into(),"private-before".into());
        assert!(s.instantiate_desktop(&wrong).is_err());
        assert!(s.instantiate(&b).is_err());
    }
    #[test]
    fn automatic_induction_and_scoped_discovery(){
        let p=tempfile::tempdir().unwrap();let w=p.path().join("w");let c=p.path().join("c");
        fs::create_dir(&w).unwrap();fs::create_dir(&c).unwrap();
        let w=Workspace::open(&w).unwrap();let sc=scope(&w).unwrap();
        let (s,b)=Skill::induce_filesystem(&plan("private-training"),sc.clone()).unwrap();
        assert_eq!(b.len(),2);assert_eq!(s.instantiate(&b).unwrap(),plan("private-training"));
        let mut new=b.clone();new.insert("s1_path".into(),"other".into());
        let expected=Plan{version:1,steps:vec![Action::List{path:"other".into()},Action::Exists{path:"private-training".into()}]};
        assert_eq!(s.instantiate(&new).unwrap(),expected);
        let mut st=Store::open(&c,&w).unwrap();st.insert_verified("first",s.clone()).unwrap();st.insert_verified("duplicate",s.clone()).unwrap();
        let goal=Goal{operations:vec![Operation::List,Operation::Exists],slots:b.keys().cloned().collect()};
        let r=st.resolve(&sc,&goal).unwrap();assert_eq!(r["status"],"unique");assert_eq!(r["total"],1);
        let handle=r["handle"].as_str().unwrap();assert_eq!(st.load_handle(handle,&sc).unwrap(),Some(s.clone()));
        assert!(st.load_handle(handle,&"b".repeat(64)).unwrap().is_none());
        assert_eq!(st.handles.get(&(sc.clone(),handle.to_owned())).unwrap().len(),2);
        // The index is a proposal only: tampering with the selected record fails closed.
        let key=st.handles.get(&(sc.clone(),handle.to_owned())).unwrap().iter().next().unwrap().clone();
        let record=c.join(format!("{key}.skill"));
        let saved=fs::read(&record).unwrap();
        fs::write(&record,b"{}").unwrap();
        assert!(st.load_handle(handle,&sc).is_err());
        fs::write(&record,saved).unwrap();
        assert_eq!(st.load_handle(handle,&sc).unwrap(),Some(s.clone()));
        let serialized=st.catalog(&sc,0).unwrap().to_string();assert!(!serialized.contains("private-training"));
        let mut different=s.clone();different.steps.reverse();different.steps[0].kind=Kind::List;different.steps[1].kind=Kind::Exists;
        st.insert_verified("ambiguous",different).unwrap();
        let r=st.resolve(&sc,&goal).unwrap();assert_eq!(r["status"],"ambiguous");assert!(r["handle"].is_null());
        let miss=Goal{operations:vec![Operation::ApiGet],slots:b.keys().cloned().collect()};
        assert_eq!(st.resolve(&sc,&miss).unwrap()["status"],"miss");
    }
    #[test]
    fn scope_lock_checksum_and_unknown_file(){
        let parent=tempfile::tempdir().unwrap();
        let w=parent.path().join("workspace");let cache=parent.path().join("cache");let w2=parent.path().join("other");
        for p in [&w,&cache,&w2]{fs::create_dir(p).unwrap();}
        let w=Workspace::open(&w).unwrap();let w2=Workspace::open(&w2).unwrap();
        let sc=scope(&w).unwrap();
        let s=Skill::compile(&plan("training"),&bindings("training"),sc.clone()).unwrap();
        // A lock file left by a process that was killed, or by an older version.
        fs::write(cache.join("writer.lock"),"").unwrap();
        let mut st=Store::open(&cache,&w).unwrap();
        assert!(Store::open(w.root(),&w).is_err());
        // Tasks share the store. Each sees what the other stored before it writes.
        let mut other=Store::open(&cache,&w).unwrap();
        assert!(other.insert_verified("shared",s.clone()).unwrap()&&st.entries.is_empty());
        assert!(!st.insert_verified("shared",s.clone()).unwrap());
        // A holder delays the next writer, and never blocks it for good.
        let held=Lock::acquire(&cache).unwrap();
        let release=std::thread::spawn(move||{std::thread::sleep(std::time::Duration::from_millis(80));drop(held);});
        assert!(!st.insert_verified("shared",s.clone()).unwrap());
        release.join().unwrap();
        assert!(st.insert_verified("skill",s.clone()).unwrap());assert!(!st.insert_verified("skill",s.clone()).unwrap());
        assert_eq!(st.load("skill",&sc).unwrap(),Some(s));
        assert!(st.load("skill",&scope(&w2).unwrap()).unwrap().is_none());
        drop(st);
        fs::write(cache.join("unknown.txt"),"never delete").unwrap();assert!(Store::open(&cache,&w).is_err());
        assert!(cache.join("unknown.txt").exists());fs::remove_file(cache.join("unknown.txt")).unwrap();
        let st=Store::open(&cache,&w).unwrap();drop(st);
        let record=cache.join(format!("{}.skill",key("skill",&sc).unwrap()));
        let whole=fs::read(&record).unwrap();
        fs::write(&record,&whole[..whole.len()/2]).unwrap();
        assert!(Store::open(&cache,&w).unwrap().load("skill",&sc).unwrap().is_none()&&!record.exists());
        fs::write(&record,"{}").unwrap();
        assert!(Store::open(&cache,&w).is_err());
    }
    #[test]
    fn model_proposal_schema_and_grounding(){
        let p=Plan{version:1,steps:vec![Action::List{path:"reports".into()},Action::Exists{path:"index.txt".into()}]};
        let (s,_)=Skill::induce_filesystem(&p,"a".repeat(64)).unwrap();
        let candidate=SkillCandidate::from_skill(&s).unwrap().unwrap();
        let q=SkillQuery{intent:"Inspect reports and verify index".into(),root_names:vec!["index.txt".into(),"reports".into()],candidates:vec![candidate.clone()],workspace_requirements:vec![]};
        let b:Bindings=serde_json::from_value(serde_json::json!({"s1_path":"reports","s2_path":"index.txt"})).unwrap();
        let reuse=SkillProposal::Reuse{handle:candidate.handle.clone(),bindings:b.clone()};
        assert_eq!(validate_skill_proposal(&q,&reuse).unwrap(),Some(p.clone()));
        assert_eq!(validate_skill_proposal(&q,&SkillProposal::Plan{plan:p.clone()}).unwrap(),Some(p));
        assert!(validate_skill_proposal(&q,&SkillProposal::Abstain{}).unwrap().is_none());
        let mut wrong=b.clone();wrong.insert("s1_path".into(),"missing".into());
        assert!(validate_skill_proposal(&q,&SkillProposal::Reuse{handle:candidate.handle.clone(),bindings:wrong}).is_err());
        assert!(validate_skill_proposal(&q,&SkillProposal::Reuse{handle:"b".repeat(64),bindings:b.clone()}).is_err());
        assert!(validate_skill_proposal(&q,&SkillProposal::Plan{plan:Plan{version:1,steps:vec![Action::Mkdir{path:"reports".into()}]}}).is_err());
        assert!(validate_skill_proposal(&q,&SkillProposal::Plan{plan:Plan{version:1,steps:vec![Action::Read{path:"index.txt".into()}]}}).is_err());
        assert!(serde_json::from_str::<SkillProposal>(r#"{"kind":"abstain","approve":true}"#).is_err());
        assert!(matches!(serde_json::from_str::<SkillProposal>(r#"{"kind":"abstain"}"#).unwrap(),SkillProposal::Abstain{}));
        assert!(serde_json::from_str::<SkillProposal>(r#"{"kind":"abstain","kind":"plan"}"#).is_err());
        assert!(serde_json::from_str::<SkillProposal>(r#"{"kind":"reuse","handle":"x","bindings":{},"approve":true}"#).is_err());
        assert!(serde_json::from_str::<SkillProposal>(r#"{"kind":"plan","plan":{"version":1,"steps":[]},"approve":true}"#).is_err());
        let cold=SkillQuery{candidates:vec![],..q};
        assert!(validate_skill_proposal(&cold,&reuse).is_err());
    }
    #[test]
    fn discovery_lookup_benchmark(){
        if std::env::var("OPENDIVE_G6_STRESS").ok().as_deref()!=Some("1"){return;}
        let p=tempfile::tempdir().unwrap();let w=p.path().join("w");let c=p.path().join("c");
        fs::create_dir(&w).unwrap();fs::create_dir(&c).unwrap();
        let w=Workspace::open(&w).unwrap();let sc=scope(&w).unwrap();let mut st=Store::open(&c,&w).unwrap();
        for i in 0u32..512{
            let steps=(0..9).map(|bit|if i&(1<<bit)==0{Action::List{path:"target".into()}}else{Action::Exists{path:"target".into()}}).collect();
            let s=Skill::compile(&Plan{version:1,steps},&bindings("target"),sc.clone()).unwrap();
            st.insert_verified(&format!("bench-{i:03}"),s).unwrap();
        }
        drop(st);
        let start=std::time::Instant::now();let st=Store::open(&c,&w).unwrap();let open_us=start.elapsed().as_micros();
        let disk=||->Result<BTreeMap<String,Skill>>{
            let mut unique=BTreeMap::new();
            for k in st.entries.keys(){
                let rec:Record=serde_json::from_str(&st.root.read(&format!("{k}.skill"))?)?;
                rec.validate(k)?;if rec.skill.scope==sc{unique.insert(rec.skill.handle()?,rec.skill);}
            }
            Ok(unique)
        };
        let mut before=Vec::new();let mut after=Vec::new();let mut selected=Vec::new();
        for i in 0..30{
            let (old,new)=if i%2==0{
                let start=std::time::Instant::now();let old=disk().unwrap();before.push(start.elapsed().as_micros());
                let start=std::time::Instant::now();let new=st.scoped_recipes(&sc).unwrap();after.push(start.elapsed().as_micros());
                (old,new)
            }else{
                let start=std::time::Instant::now();let new=st.scoped_recipes(&sc).unwrap();after.push(start.elapsed().as_micros());
                let start=std::time::Instant::now();let old=disk().unwrap();before.push(start.elapsed().as_micros());
                (old,new)
            };
            assert_eq!(old,new);
            let (handle,skill)=new.iter().nth((i*17)%512).unwrap();
            let start=std::time::Instant::now();assert_eq!(st.load_handle(handle,&sc).unwrap().as_ref(),Some(skill));selected.push(start.elapsed().as_micros());
        }
        before.sort_unstable();after.sort_unstable();selected.sort_unstable();
        println!("G6_LOOKUP_BENCH {}",serde_json::json!({"records":512,"paired_trials":30,"open_us":open_us,
            "disk_scan_p50_us":before[15],"snapshot_scan_p50_us":after[15],"disk_scan_p95_us":before[28],
            "snapshot_scan_p95_us":after[28],"revalidate_selected_p95_us":selected[28],
            "scope":"local recipe discovery only; no inference or complete-task speedup"}));
    }
    // Include every file (including lock and temporary files) in this dedicated
    // test directory. NTFS volume metadata is outside this measurement.
    #[cfg(windows)]
    fn windows_file_allocation(dir:&Path)->u64 {
        use std::{ffi::c_void,os::windows::io::AsRawHandle};
        #[repr(C)]
        #[derive(Default)]
        struct Standard { allocation:i64, eof:i64, links:u32, pending:u8, directory:u8 }
        #[link(name="kernel32")]
        extern "system" {
            fn GetFileInformationByHandleEx(h:*mut c_void,class:i32,info:*mut c_void,size:u32)->i32;
        }
        fs::read_dir(dir).unwrap().map(|entry| {
            let entry=entry.unwrap();
            assert!(entry.file_type().unwrap().is_file());
            let f=fs::File::open(entry.path()).unwrap();
            let mut info=Standard::default();
            let ok=unsafe{GetFileInformationByHandleEx(f.as_raw_handle(),1,
                (&mut info as *mut Standard).cast(),std::mem::size_of::<Standard>() as u32)};
            assert_ne!(ok,0,"{}",std::io::Error::last_os_error());
            assert_eq!(info.directory,0);
            assert_eq!(info.eof as u64,f.metadata().unwrap().len());
            u64::try_from(info.allocation).unwrap()
        }).sum()
    }
    #[test]
    fn distinct_structure_storage_stress(){
        if std::env::var("OPENDIVE_G6_STRESS").ok().as_deref()!=Some("1"){return;}
        let p=tempfile::tempdir().unwrap();let w=p.path().join("w");let c=p.path().join("c");
        fs::create_dir(&w).unwrap();fs::create_dir(&c).unwrap();
        let w=Workspace::open(&w).unwrap();let sc=scope(&w).unwrap();let mut st=Store::open(&c,&w).unwrap();
        let mut hashes=BTreeSet::new();
        for i in 0u32..10000{
            let steps=(0..14).map(|bit|if i&(1<<bit)==0{Action::List{path:"target".into()}}else{Action::Exists{path:"target".into()}}).collect();
            let s=Skill::compile(&Plan{version:1,steps},&bindings("target"),sc.clone()).unwrap();
            assert!(hashes.insert(digest(&serde_json::to_vec(&s).unwrap())));
            assert!(st.insert_verified(&format!("structure-{i:05}"),s).unwrap());
        }
        #[cfg(windows)]
        let windows_bytes=windows_file_allocation(&c);
        #[cfg(windows)]
        assert!(windows_bytes<=100*1024*1024);
        #[cfg(windows)]
        println!("G6_WINDOWS_ALLOCATION {}",serde_json::json!({"file_bytes":windows_bytes,"includes_volume_metadata":false}));
        #[cfg(not(unix))] let allocated=None::<u64>;
        #[cfg(unix)] let allocated:Option<u64>;
        #[cfg(unix)]{use std::os::unix::fs::MetadataExt;
            let mut sum=fs::metadata(&c).unwrap().blocks()*512;
            for e in fs::read_dir(&c).unwrap(){sum+=e.unwrap().metadata().unwrap().blocks()*512;}
            allocated=Some(sum);assert!(sum<=100*1024*1024);
        }
        println!("G6_DISTINCT_STORAGE {}",serde_json::json!({"distinct_structural_records":hashes.len(),"stats":st.stats(),"allocated_tree_bytes_unix":allocated,"scope":"generated action sequences; storage stress not autonomous learning"}));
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
        #[cfg(windows)]
        let windows_bytes=windows_file_allocation(&c);
        #[cfg(windows)]
        assert!(windows_bytes<=100*1024*1024);
        #[cfg(windows)]
        println!("G6_WINDOWS_ALLOCATION {}",serde_json::json!({"file_bytes":windows_bytes,"includes_volume_metadata":false}));
        #[cfg(not(unix))] let allocated=None::<u64>;
        #[cfg(unix)] let allocated:Option<u64>;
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
