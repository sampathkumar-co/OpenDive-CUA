//! Reuse of a fully verified objective's plan, on any surface or mix of them.
//!
//! A recipe is the instruction's wording with its values removed, and the typed
//! proposals that wording led to. It holds no values, observed text, selectors
//! or permissions. A match only stands in for a planner reply: the proposal is
//! validated again, bound to freshly observed controls, reviewed and verified
//! exactly as a live reply would be.
use super::{hash,json,Value};
use anyhow::{ensure,Context,Result};
use serde::{de::DeserializeOwned,Deserialize,Serialize};
use std::{cell::RefCell,io::Read,path::{Path,PathBuf}};

const MAX_RECIPE:u64=32768;
const MAX_RECIPES:usize=64;
const MAX_VALUES:usize=8;
const EXTENSION:&str="objective";
/// Raised whenever verification becomes stricter. A plan learned under weaker
/// checks may have been wrong, so it is removed instead of replayed.
const VERSION:u8=2;
/// Private-use characters mark removed values, so ordinary text cannot collide.
const FIRST_SLOT:u32=0xE000;
/// Proposal fields that carry a user's value instead of naming a control.
const VALUE_KEYS:[&str;5]=["value","text","path","output","destination"];

#[derive(Clone,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
struct Step{phase:String,shape:String,proposal:Value}

#[derive(Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
struct Recipe{version:u8,scope:String,template:String,steps:Vec<Step>}

struct Replay{steps:std::vec::IntoIter<Step>,values:Vec<String>}

pub(super) struct PlanMemory{
    directory:PathBuf,
    scope:String,
    intent:String,
    replay:RefCell<Option<Replay>>,
    // None once a step was used that cannot be stored.
    recorded:RefCell<Option<Vec<Step>>>,
}

fn slot(index:usize)->char{char::from_u32(FIRST_SLOT+index as u32).expect("bounded private-use character")}
fn slot_index(c:char)->Option<usize>{
    (c as u32).checked_sub(FIRST_SLOT).map(|index|index as usize).filter(|index|*index<MAX_VALUES)
}
fn quote_pair(before:Option<char>,after:Option<char>)->bool{
    matches!((before,after),(Some('"'),Some('"'))|(Some('\''),Some('\''))|(Some('“'),Some('”'))|(Some('‘'),Some('’')))
}

/// A bare value must read as one value. Connecting words mean the instruction
/// may be asking for something else, which needs a planner and not a template.
fn plain_value(text:&str)->bool{
    const CONNECTORS:[&str;40]=["a","all","also","an","and","any","as","at","before","after","but","by","each","else","every","except",
        "for","from","if","in","into","is","it","its","not","of","on","or","otherwise","plus","same","that","the","then","this","to",
        "unless","when","with","without"];
    text.trim()==text&&!text.is_empty()&&text.split_whitespace().count()<=6
        &&!text.contains(['"','“','”',',',';','\n'])&&text.split_whitespace().all(|word|
            !CONNECTORS.contains(&word.to_lowercase().as_str()))
}
fn value_allowed(text:&str,before:Option<char>,after:Option<char>)->bool{
    text.len()<=1024&&!text.chars().any(|c|c.is_control()||slot_index(c).is_some())
        &&if quote_pair(before,after){!text.contains(['"','“','”'])}else{plain_value(text)}
}

/// Find the only way an instruction fits a template, or none.
fn align(template:&str,intent:&str)->Option<Vec<String>>{
    fn solve(template:&str,intent:&str,before:Option<char>,values:&mut Vec<String>,found:&mut Vec<Vec<String>>){
        if found.len()>1{return;}
        let Some(position)=template.find(|c|slot_index(c).is_some()) else{
            if template==intent{found.push(values.clone());}
            return;
        };
        let Some(rest)=intent.strip_prefix(&template[..position]) else{return;};
        let before=template[..position].chars().next_back().or(before);
        let tail=&template[position+slot(0).len_utf8()..];
        let end=tail.find(|c|slot_index(c).is_some()).unwrap_or(tail.len());
        let literal=&tail[..end];
        // Adjacent values cannot be separated.
        if literal.is_empty()&&!tail.is_empty(){return;}
        let candidates:Vec<usize>=if literal.is_empty(){vec![rest.len()]}
            else{rest.match_indices(literal).map(|(index,_)|index).collect()};
        for candidate in candidates{
            let value=&rest[..candidate];
            if value.is_empty()||!value_allowed(value,before,literal.chars().next()){continue;}
            values.push(value.to_owned());
            solve(tail,&rest[candidate..],None,values,found);
            values.pop();
        }
    }
    let mut found=Vec::new();
    solve(template,intent,None,&mut Vec::new(),&mut found);
    let [only]=found.as_slice() else{return None;};
    Some(only.clone())
}

fn strings(value:&Value,key:Option<&str>,visit:&mut dyn FnMut(Option<&str>,&str)){
    match value{
        Value::String(text)=>visit(key,text),
        Value::Array(items)=>items.iter().for_each(|item|strings(item,key,visit)),
        Value::Object(map)=>map.iter().for_each(|(key,item)|strings(item,Some(key),visit)),
        _=>{}
    }
}
fn rewrite(value:&mut Value,change:&dyn Fn(&str)->String){
    match value{
        Value::String(text)=>*text=change(text),
        Value::Array(items)=>items.iter_mut().for_each(|item|rewrite(item,change)),
        Value::Object(map)=>map.values_mut().for_each(|item|rewrite(item,change)),
        _=>{}
    }
}

fn mentions(text:&str,value:&str)->Vec<usize>{
    text.match_indices(value).filter(|(start,_)|{
        let outside=|c:Option<char>|c.is_none_or(|c|!c.is_alphanumeric()&&c!='_'&&c!='-');
        let after=&text[start+value.len()..];
        // "log.txt" inside "log.txt.bak" is another name, but a full stop is not.
        let extends=after.strip_prefix('.').is_some_and(|tail|tail.chars().next().is_some_and(char::is_alphanumeric));
        outside(text[..*start].chars().next_back())&&outside(after.chars().next())&&!extends
    }).map(|(start,_)|start).collect()
}

/// Replace each value that occurs exactly once in the instruction.
fn generalize(intent:&str,steps:&[Step])->Option<(String,Vec<Step>)>{
    if intent.chars().any(|c|slot_index(c).is_some()){return None;}
    let mut spans:Vec<(usize,String)>=Vec::new();
    for step in steps{
        strings(&step.proposal,None,&mut |key,text|{
            if !key.is_some_and(|key|VALUE_KEYS.contains(&key))||text.is_empty(){return;}
            let [start]=mentions(intent,text)[..] else{return;};
            let end=start+text.len();
            if spans.iter().any(|(at,known)|start<at+known.len()&&*at<end)||spans.len()==MAX_VALUES{return;}
            if value_allowed(text,intent[..start].chars().next_back(),intent[end..].chars().next()){spans.push((start,text.to_owned()));}
        });
    }
    spans.sort();
    let mut template=String::new();
    let mut at=0;
    for (index,(start,value)) in spans.iter().enumerate(){
        template.push_str(&intent[at..*start]);
        template.push(slot(index));
        at=start+value.len();
    }
    template.push_str(&intent[at..]);
    let values:Vec<_>=spans.into_iter().map(|(_,value)|value).collect();
    // Storing is safe only if this wording recovers these exact values.
    if align(&template,intent)?!=values{return None;}
    let mut steps=steps.to_vec();
    for step in &mut steps{
        rewrite(&mut step.proposal,&|text|{
            let mut text=text.to_owned();
            for (index,value) in values.iter().enumerate(){
                for start in mentions(&text,value).into_iter().rev(){
                    text.replace_range(start..start+value.len(),&slot(index).to_string());
                }
            }
            text
        });
    }
    Some((template,steps))
}

fn load(path:&Path)->Result<Recipe>{
    let file=crate::memory::open_entry(path)?;
    let mut raw=Vec::new();
    file.take(MAX_RECIPE+1).read_to_end(&mut raw)?;
    ensure!(raw.len() as u64<=MAX_RECIPE,"objective recipe exceeds its size limit");
    let recipe:Recipe=serde_json::from_slice(&raw)?;
    ensure!(recipe.version==VERSION&&(1..=16).contains(&recipe.steps.len())&&recipe.template.len()<=4096,"invalid objective recipe");
    Ok(recipe)
}

fn recipes(directory:&Path)->Vec<PathBuf>{
    let Ok(entries)=std::fs::read_dir(directory) else{return vec![];};
    let mut paths:Vec<_>=entries.flatten().map(|entry|entry.path())
        .filter(|path|path.extension().is_some_and(|extension|extension==EXTENSION)).collect();
    paths.sort();
    paths
}

/// Delete our own plans from before the current checks. Nothing else is touched.
fn discard_outdated(directory:&Path){
    #[derive(Deserialize)]
    struct Header{version:u8,#[serde(rename="scope")] _scope:String,#[serde(rename="template")] _template:String,#[serde(rename="steps")] _steps:Vec<Value>}
    let outdated=recipes(directory).into_iter().filter(|path|{
        let mut raw=Vec::new();
        crate::memory::open_entry(path).is_ok_and(|file|file.take(MAX_RECIPE).read_to_end(&mut raw).is_ok())
            &&serde_json::from_slice::<Header>(&raw).is_ok_and(|header|header.version<VERSION)
    }).filter(|path|std::fs::remove_file(path).is_ok()).count();
    if outdated>0{println!("{}",json!({"event":"objective_plans_invalidated","count":outdated,"reason":"learned before the current verification"}));}
}

fn wording(template:&str)->String{
    template.chars().map(|c|if slot_index(c).is_some(){"[value]".to_owned()}else{c.to_string()}).collect()
}

/// Stored plans for the skill library, as record keys and readable summaries.
pub(crate) fn stored(directory:&Path)->Vec<(String,Value)>{
    recipes(directory).into_iter().filter_map(|path|{
        let key=path.file_stem()?.to_str()?.to_owned();
        let recipe=load(&path).ok()?;
        let phases=recipe.steps.iter().map(|step|step.phase.clone()).collect::<Vec<_>>();
        Some((key,json!({"route":"objective","operations":phases,"slots":[wording(&recipe.template)]})))
    }).chain(ways(directory).into_iter().filter_map(|(path,way)|Some((path.file_stem()?.to_str()?.to_owned(),json!({"route":"objective","operations":["way"],"slots":[format!("{}: {}",way.app,way.names.join(" > "))]}))))).collect()
}

pub(crate) fn remove(directory:&Path,key:&str)->Result<()>{
    ensure!(key.len()==64&&key.bytes().all(|byte|byte.is_ascii_hexdigit()),"invalid objective plan key");
    let mut path=directory.join(key).with_extension(EXTENSION);
    if !path.exists(){path.set_extension(WAYS);}
    crate::memory::open_entry(&path)?;
    Ok(std::fs::remove_file(path)?)
}

impl PlanMemory{
    /// `approve` is asked before any stored recipe is read, and only if one exists.
    pub(super) fn open(directory:&Path,scope:&Value,intent:&str,reuse:bool,approve:impl Fn(&str)->Result<()>)->Result<Self>{
        let memory=Self{directory:directory.to_owned(),scope:hash(scope)?,intent:intent.to_owned(),
            replay:RefCell::new(None),recorded:RefCell::new(Some(Vec::new()))};
        discard_outdated(directory);
        let stored=if reuse{recipes(directory)}else{vec![]};
        if stored.is_empty(){return Ok(memory);}
        approve("Look for a previously verified plan in the trusted objective cache?")?;
        // A damaged or foreign file is only a miss.
        let mut matches:Vec<_>=stored.iter().filter_map(|path|load(path).ok()).filter(|recipe|recipe.scope==memory.scope)
            .filter_map(|recipe|align(&recipe.template,intent).map(|values|(recipe,values))).collect();
        // The most specific wording leaves the least text to interpretation.
        matches.sort_by_key(|(_,values)|values.iter().map(String::len).sum::<usize>());
        if let Some((recipe,values))=(!matches.is_empty()).then(||matches.swap_remove(0)){
            println!("{}",json!({"event":"objective_plan_matched","steps":recipe.steps.len(),"values":values.len(),"authorization":"proposal_only"}));
            *memory.replay.borrow_mut()=Some(Replay{steps:recipe.steps.into_iter(),values});
        }
        Ok(memory)
    }

    pub(super) fn recall<P:DeserializeOwned>(&self,phase:&str,shape:&Value,valid:impl Fn(&P)->Result<()>)->Result<Option<P>>{
        let mut replay=self.replay.borrow_mut();
        let Some(active)=replay.as_mut() else{return Ok(None);};
        let proposal=active.steps.next().filter(|step|step.phase==phase&&hash(shape).is_ok_and(|digest|digest==step.shape))
            .and_then(|mut step|{
                rewrite(&mut step.proposal,&|text|text.chars().map(|c|slot_index(c)
                    .map_or_else(||c.to_string(),|index|active.values.get(index).cloned().unwrap_or_default())).collect());
                serde_json::from_value::<P>(step.proposal).ok()
            }).filter(|proposal|valid(proposal).is_ok());
        if proposal.is_none(){
            // The application or wording differs. Plan the rest normally.
            *replay=None;
        }
        println!("{}",json!({"event":if proposal.is_some(){"objective_plan_reused"}else{"objective_plan_not_applicable"},
            "phase":phase,"model_calls":0}));
        // A partly replayed objective is not stored again as a new recipe.
        self.forget();
        Ok(proposal)
    }

    pub(super) fn record(&self,phase:&str,shape:&Value,proposal:&impl Serialize)->Result<()>{
        if let Some(steps)=self.recorded.borrow_mut().as_mut(){
            steps.push(Step{phase:phase.to_owned(),shape:hash(shape)?,proposal:serde_json::to_value(proposal)?});
        }
        Ok(())
    }
    pub(super) fn forget(&self){*self.recorded.borrow_mut()=None;}

    /// Call only for a fully verified objective.
    pub(super) fn store(&self,approve:impl Fn(&str)->Result<bool>)->Result<bool>{
        let recorded=self.recorded.borrow();
        let Some(steps)=recorded.as_ref().filter(|steps|(1..=16).contains(&steps.len())) else{return Ok(false);};
        let Some((template,steps))=generalize(&self.intent,steps) else{return Ok(false);};
        let recipe=Recipe{version:VERSION,scope:self.scope.clone(),template,steps};
        let raw=serde_json::to_vec(&recipe)?;
        if raw.len() as u64>MAX_RECIPE{return Ok(false);}
        if !approve(&format!("Store this verified plan for reuse without another model call? It keeps this wording and the control labels, not your values or anything read. {}",
            crate::approval::display_json(&wording(&recipe.template))?))?{return Ok(false);}
        let mut existing=recipes(&self.directory);
        existing.sort_by_key(|path|std::fs::metadata(path).and_then(|meta|meta.modified()).ok());
        let name=hash(&json!([recipe.scope,recipe.template]))?;
        let path=self.directory.join(name).with_extension(EXTENSION);
        crate::memory::write_entry(&path,&raw).context("objective recipe could not be stored")?;
        // Only after the new one is safe. What cannot be removed now goes next time.
        existing.retain(|old|*old!=path);
        for old in existing.iter().take((existing.len()+1).saturating_sub(MAX_RECIPES)){
            if crate::memory::open_entry(old).is_ok(){let _=std::fs::remove_file(old);}
        }
        println!("{}",json!({"event":"objective_plan_learned","steps":recipe.steps.len()}));
        Ok(true)
    }
}

/// A way through a program that Live used with success: the program and the names of the
/// controls, in order. Nothing the user said, wrote or saw is in it.
#[derive(Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
struct Way{version:u8,app:String,names:Vec<String>}
const WAYS:&str="route";
const MAX_WAYS:usize=128;
fn ways(directory:&Path)->Vec<(PathBuf,Way)>{
    let Ok(entries)=std::fs::read_dir(directory) else{return vec![];};
    let mut found:Vec<_>=entries.flatten().map(|entry|entry.path()).filter(|path|path.extension().is_some_and(|extension|extension==WAYS)).filter_map(|path|{
        let mut raw=Vec::new();
        crate::memory::open_entry(&path).ok()?.take(8193).read_to_end(&mut raw).ok()?;
        let way:Way=serde_json::from_slice(&raw).ok()?;
        (way.version==1&&(2..=16).contains(&way.names.len())&&way.names.iter().all(|name|plain_name(name))).then_some((path,way))
    }).collect();
    found.sort_by(|left,right|left.0.cmp(&right.0));
    found
}
/// A name that a program gives its own controls. Names of files, people, places and numbers
/// look different, or are kept out by the kind of control they stand on.
pub(super) fn plain_name(name:&str)->bool{
    let name=name.trim();
    super::risk::common_name(name)&&!name.is_empty()&&name.chars().count()<=60&&name.split_whitespace().count()<=8&&!name.chars().any(|c|c.is_ascii_digit()||c.is_control()||matches!(c,'\\'|'/'|'@'|':'|'"'|'“'|'”'|'_'))
        &&!name.rsplit_once('.').is_some_and(|(_,end)|!end.is_empty()&&end.len()<=5&&end.chars().all(char::is_alphanumeric))
}
pub(super) fn remember_route(directory:&Path,app:&str,names:&[String])->Result<()>{
    ensure!((2..=16).contains(&names.len())&&names.iter().all(|name|plain_name(name)),"this way is not kept");
    std::fs::create_dir_all(directory)?;
    let known=ways(directory);
    let path=directory.join(hash(&json!([app,names]))?).with_extension(WAYS);
    if known.iter().any(|(there,_)|*there==path){return Ok(());}
    crate::memory::write_entry(&path,&serde_json::to_vec(&Way{version:1,app:app.to_owned(),names:names.to_vec()})?)?;
    // Only after the new one is safe. What cannot be removed now goes next time.
    for (old,_) in known.iter().take((known.len()+1).saturating_sub(MAX_WAYS)){let _=std::fs::remove_file(old);}
    Ok(())
}
/// At most two ways of this program that end at something the words speak of. Only a hint:
/// every step of it is judged like any other.
pub(super) fn routes(directory:&Path,app:&str,said:&[String])->Vec<String>{
    let mut found:Vec<(usize,String)>=ways(directory).into_iter().filter(|(_,way)|way.app==app).filter_map(|(_,way)|{
        let fit=way.names.iter().rev().take(2).map(|name|super::risk::shared(said,name)).max().unwrap_or(0);
        (fit>0).then(||(fit,way.names.join(" > ")))
    }).collect();
    found.sort_by(|left,right|right.0.cmp(&left.0).then_with(||left.1.cmp(&right.1)));
    found.into_iter().take(2).map(|(_,way)|way).collect()
}

#[cfg(test)]
mod tests{
    #[test]
    fn a_way_keeps_names_of_controls_and_nothing_else(){
        let directory=tempfile::tempdir().unwrap();
        let names=|list:&[&str]|list.iter().map(|name|(*name).to_owned()).collect::<Vec<_>>();
        remember_route(directory.path(),"Painter",&names(&["Tools","Preferences","Show rulers"])).unwrap();
        for bad in [&["Open","C:\\Users\\Ravi"][..],&["Open","report.docx"],&["Open","Order 4821"],&["Mail","ravi@example.com"],&["Priya Reddy, papers","Show clock"],&["View","Salary letter for HR"],&["Tools"]]{assert!(remember_route(directory.path(),"Painter",&names(bad)).is_err(),"{bad:?}");}
        let ask=|app:&str,said:&str|routes(directory.path(),app,&[said.to_owned()]);
        assert_eq!(ask("Painter","please turn the rulers on"),["Tools > Preferences > Show rulers"]);
        assert!(ask("Writer","please turn the rulers on").is_empty()&&ask("Painter","draw a circle").is_empty());
        std::fs::write(directory.path().join("x.route"),b"{\"version\":1,\"app\":\"Painter\",\"names\":[\"Send now\",\"C:/rulers\"]}").unwrap();
        assert_eq!(ask("Painter","rulers").len(),1);
        // The oldest go when it is full, and only once the new one is there.
        for at in 0..MAX_WAYS+3{remember_route(directory.path(),&format!("Writer {at}"),&names(&["Tools","Show rulers"])).unwrap();}
        assert_eq!(ways(directory.path()).len(),MAX_WAYS);
        assert_eq!(ask(&format!("Writer {}",MAX_WAYS+2),"show the rulers").len(),1);
    }
    use super::*;

    fn step(proposal:Value)->Step{Step{phase:"p".into(),shape:"s".into(),proposal}}
    const INTENT:&str="Put amber 9 in the Parcel note field, then create log.txt with the text sent";
    fn steps()->Vec<Step>{vec![
        step(json!({"requirements":[{"kind":"other","excerpt":"Put amber 9 in the Parcel note field,"}]})),
        step(json!({"kind":"form","goals":[{"kind":"fill","label":"Parcel note","value":"amber 9"}]})),
        step(json!({"kind":"plan","steps":[{"type":"create","path":"log.txt","text":"sent"}]})),
    ]}

    #[test]
    fn values_are_removed_and_new_values_recovered(){
        let (template,stored)=generalize(INTENT,&steps()).unwrap();
        let raw=serde_json::to_string(&(&template,stored.iter().map(|step|&step.proposal).collect::<Vec<_>>())).unwrap();
        assert!(["amber","log.txt","sent"].iter().all(|value|!raw.contains(value)),"{raw}");
        assert!(raw.contains("Parcel note"));
        assert_eq!(align(&template,"Put cobalt 22 in the Parcel note field, then create out.txt with the text packed").unwrap(),
            ["cobalt 22","out.txt","packed"]);
    }

    #[test]
    fn a_template_never_absorbs_another_request(){
        let (template,_)=generalize(INTENT,&steps()).unwrap();
        for other in [
            "Put nothing in the Hold box and cobalt 5 in the Parcel note field, then create out.txt with the text packed",
            "Put cobalt 5 in the Parcel note field, then create out.txt with the text packed and tick Hold",
            "Put cobalt 5 in the Customs field, then create out.txt with the text packed",
            "Put cobalt 5 in the Parcel note field",
            "Put the date in the Parcel note field, then create out.txt with the text packed",
        ]{assert!(align(&template,other).is_none(),"{other}");}
    }

    #[test]
    fn quoted_values_may_hold_any_words_but_not_a_quote(){
        let steps=[step(json!({"value":"hold and wait"}))];
        let (template,_)=generalize("Set Note to \"hold and wait\" now",&steps).unwrap();
        assert_eq!(align(&template,"Set Note to \"if in doubt, ask\" now").unwrap(),["if in doubt, ask"]);
        assert!(align(&template,"Set Note to \"a\" or \"b\" now").is_none());
        assert!(generalize("Set Note to hold and wait now",&steps).is_none_or(|(template,_)|!template.contains(slot(0))));
    }

    #[test]
    fn a_repeated_word_stays_part_of_the_wording(){
        let (template,_)=generalize("Set Mode to Mode",&[step(json!({"value":"Mode"}))]).unwrap();
        assert_eq!(template,"Set Mode to Mode");
        assert!(align(&template,"Set Mode to Other").is_none());
    }

    #[test]
    fn stored_recipes_replay_in_order_and_stop_on_a_changed_surface(){
        let directory=tempfile::tempdir().unwrap();
        let scope=json!(["browser"]);
        let open=|intent:&str|PlanMemory::open(directory.path(),&scope,intent,true,|_|Ok(())).unwrap();
        let first=open(INTENT);
        for step in steps(){first.record("p",&json!("screen"),&step.proposal).unwrap();}
        assert!(!first.store(|_|Ok(false)).unwrap()&&recipes(directory.path()).is_empty());
        assert!(first.store(|prompt|{assert!(prompt.contains("[value]")&&!prompt.contains("amber"));Ok(true)}).unwrap());
        let next="Put cobalt 22 in the Parcel note field, then create out.txt with the text packed";
        let replay=open(next);
        let contract=replay.recall::<Value>("p",&json!("screen"),|_|Ok(())).unwrap().unwrap();
        assert_eq!(contract["requirements"][0]["excerpt"],"Put cobalt 22 in the Parcel note field,");
        assert!(replay.recall::<Value>("p",&json!("another screen"),|_|Ok(())).unwrap().is_none());
        assert!(replay.recall::<Value>("p",&json!("screen"),|_|Ok(())).unwrap().is_none());
        assert!(!replay.store(|_|Ok(true)).unwrap());
        let [(key,descriptor)]=stored(directory.path()).try_into().unwrap();
        assert!(descriptor.to_string().contains("Parcel note")&&!descriptor.to_string().contains("amber"));
        assert!(remove(directory.path(),"../escape").is_err());
        let foreign=PlanMemory::open(directory.path(),&json!(["desktop"]),next,true,|_|Ok(())).unwrap();
        assert!(foreign.recall::<Value>("p",&json!("screen"),|_|Ok(())).unwrap().is_none());
        assert!(PlanMemory::open(directory.path(),&scope,next,true,|_|anyhow::bail!("declined")).is_err());
        let path=directory.path().join(&key).with_extension(EXTENSION);
        let mut old:Value=serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        old["version"]=json!(1);
        std::fs::write(directory.path().join("0".repeat(64)).with_extension(EXTENSION),old.to_string()).unwrap();
        open(next);
        assert_eq!(recipes(directory.path()),[path]);
        remove(directory.path(),&key).unwrap();
        assert!(recipes(directory.path()).is_empty());
    }
}
