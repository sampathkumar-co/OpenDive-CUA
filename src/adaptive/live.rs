//! Live mode: look, choose one to three actions, do them, look again.
//!
//! Careful mode plans a whole request before it changes anything. Live mode is
//! for a person who is watching and can interrupt. Both use the same brokers,
//! target checks, cancellation, budgets and word accounting. What differs is
//! when the next step is chosen and what is asked: ordinary edits are covered by
//! one review of the session, and a press that may have consequences never is.
use super::*;
use super::wording::{self,Act,Kind,Reading};
use super::planning::{recovery_delay,wait_for_planning_retry};
use crate::approval::inbox;
use crate::browser::Action as BrowserAction;
use std::time::Duration;

const MAX_ACTS:usize=3;
/// A form is filled faster when every step only types into a field the user named.
const MAX_FIELDS:usize=6;
/// More than this is not a next step but a runaway reply.
const MOST_PROPOSED:usize=16;
/// Longest text of one control shown to the planner.
const SHOWN:usize=1500;

#[derive(Clone,Copy,Debug,PartialEq,Eq,Serialize,Deserialize)]
#[serde(rename_all="snake_case")]
pub(crate) enum Sort{Text,Field,Choice,Switch,Button}

/// One thing on screen. `key` identifies the control between observations and
/// `at` is its place in the surface's latest observation. Neither is sent.
#[derive(Clone,Debug)]
pub(super) struct Element{
    pub(super) key:String,pub(super) at:usize,pub(super) sort:Sort,pub(super) name:String,pub(super) group:String,
    pub(super) value:Option<String>,pub(super) on:Option<bool>,pub(super) options:Vec<String>,
}

#[derive(Clone,Debug,PartialEq,Eq)]
pub(super) enum Do{Set(String),Append(String),Turn(bool),Choose(String),Press}

/// Somewhere Live can look and act: a page, or the windows of one application.
pub(super) trait Surface{
    fn place(&self)->String;
    /// A public site, where typing and pressing reach somebody else.
    fn public(&self)->bool{false}
    /// What the user is talking about, in case not everything fits.
    fn focus(&mut self,_said:&str){}
    fn observe(&mut self)->Result<Vec<Element>>;
    /// Do one thing to an element of the latest observation. An error means the
    /// outcome is unknown, never that nothing happened.
    fn act(&mut self,element:&Element,what:&Do)->Result<()>;
    /// Open an installed application by its exact name and continue there.
    fn open(&mut self,_name:&str,_ask:&dyn Fn(&str)->Result<()>)->Result<()>{anyhow::bail!("opening applications is unavailable here")}
    fn can_open(&self)->bool{false}
}

#[derive(Clone,Debug,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
struct Shown{
    n:usize,sort:Sort,name:String,
    #[serde(default,skip_serializing_if="String::is_empty")] section:String,
    #[serde(default,skip_serializing_if="Option::is_none")] value:Option<String>,
    #[serde(default,skip_serializing_if="Option::is_none")] on:Option<bool>,
    #[serde(default,skip_serializing_if="Vec::is_empty")] options:Vec<String>,
}
#[derive(Clone,Debug,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct LiveQuery{
    /// What the user said, oldest first. Later words correct earlier ones.
    said:Vec<String>,
    place:String,
    screen:Vec<Shown>,
    /// Not called `done`: that is the yes or no the planner answers with.
    #[serde(default,skip_serializing_if="Vec::is_empty")] finished_steps:Vec<String>,
    #[serde(default,skip_serializing_if="Option::is_none")] note:Option<String>,
    #[serde(default,skip_serializing_if="std::ops::Not::not")] can_open_apps:bool,
}
impl LiveQuery{
    pub(crate) fn validate(&self)->Result<()>{
        ensure!((1..=16).contains(&self.said.len())&&self.said.iter().all(|text|!text.trim().is_empty()&&text.len()<=4096)
            &&self.screen.len()<=64&&serde_json::to_vec(self)?.len()<=49152,"live request exceeds its budget");
        Ok(())
    }
}
#[derive(Clone,Copy,Debug,PartialEq,Eq,Serialize,Deserialize)]
#[serde(rename_all="snake_case")]
enum Verb{Set,Append,On,Off,Choose,Press}
#[derive(Clone,Debug,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
struct Step{
    n:usize,#[serde(rename="do")] verb:Verb,
    #[serde(default)] text:Option<String>,
}
#[derive(Clone,Debug,Default,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct LiveReply{
    #[serde(default)] acts:Vec<Step>,
    /// Exact name of an installed application to open first.
    #[serde(default)] open:Option<String>,
    #[serde(default)] done:bool,
    /// One short sentence for the user. Never evidence.
    #[serde(default)] say:Option<String>,
    /// Numbers of the elements that answer a question.
    #[serde(default)] from:Vec<usize>,
}
impl LiveReply{
    pub(crate) fn validate(&self)->Result<()>{
        ensure!(self.acts.len()<=MOST_PROPOSED&&self.from.len()<=8,"a live reply holds too many actions");
        ensure!(self.say.as_ref().is_none_or(|text|text.len()<=600)&&self.open.as_ref().is_none_or(|name|(1..=160).contains(&name.len())),"live reply text exceeds its budget");
        ensure!(self.acts.iter().all(|step|step.text.as_ref().is_none_or(|text|text.len()<=8192&&!text.chars().any(|c|c.is_control()&&!matches!(c,'\n'|'\r'|'\t')))),"invalid live text");
        ensure!(!self.acts.is_empty()||self.done||self.open.is_some(),"the reply neither acts nor finishes");
        Ok(())
    }
    /// Keep only the first actions. The rest wait for a new look, so the reply
    /// cannot also be the last one.
    fn next_steps(mut self,named_field:impl Fn(usize)->bool)->Self{
        let typing=self.acts.iter().take(MAX_FIELDS).all(|step|matches!(step.verb,Verb::Set|Verb::Append)&&named_field(step.n));
        let most=if typing{MAX_FIELDS}else{MAX_ACTS};
        if self.acts.len()>most{self.acts.truncate(most);self.done=false;}
        self
    }
}

/// The same control in two looks. A position alone may now hold something else.
fn same(left:&Element,right:&Element)->bool{left.key==right.key&&left.sort==right.sort&&left.name==right.name}

/// Whether one step may run now.
#[derive(Debug,PartialEq,Eq)]
enum Permit{Go,Ask(String),No(String)}

/// Buttons whose press leaves the screen, spends, removes or commits something.
const WEIGHTY:&[&str]=&["don","send","delete","remove","erase","discard","pay","payment","buy","purchase","order","checkout","publish","post","submit","confirm",
    "transfer","uninstall","install","reset","sign","login","logout","log","unsubscribe","subscribe","accept","agree","approve","share","upload","book","reserve",
    "register","apply","donate","withdraw","cancel","terminate","shut","shutdown","restart","format","clear","empty","trash","archive","reply","forward","invite",
    "overwrite","replace","exit","quit","run","execute","call","merge","deploy"];
/// Presses that only move around or show more.
const MOVING:&[&str]=&["next","back","previous","open","view","show","more","less","menu","file","edit","search","find","home","tab","expand","collapse","details",
    "settings","options","help","format","insert","tools","window","zoom","up","down","first","last","page","refresh","new","close"];

fn words_of(name:&str)->Vec<String>{
    name.split(|c:char|!c.is_alphanumeric()).filter(|word|!word.is_empty()).map(str::to_lowercase).collect()
}

fn means_document(intent:&str)->bool{
    words_of(intent).iter().any(|word|matches!(word.as_str(),"document"|"text"|"note"|"file"|"letter"|"page"))
}

/// What a permission depends on besides the step itself.
struct Setting<'a>{
    said:&'a [String],public:bool,
    /// The control's text was shown to the planner only in part.
    truncated:bool,
    /// The only place on screen that takes text.
    only_field:bool,
    /// The control still holds what this session put there.
    own:bool,
    /// What this session was already allowed to use.
    earlier:&'a BTreeSet<String>,
    condition_met:bool,
}

fn permit(setting:&Setting<'_>,element:&Element,what:&Do)->Permit{
    let Setting{said,public,truncated,only_field,own,earlier,condition_met}=*setting;
    let intent=said.join(". ");
    let name=element.name.as_str();
    // "Write it in the document" means the one place that takes text.
    let general=only_field&&element.sort==Sort::Field&&means_document(&intent);
    let named=!name.is_empty()&&wording::names(&intent,name);
    let act=match what{
        Do::Set(text)|Do::Append(text)=>Act{kind:Kind::Put,label:name,value:Some(text)},
        Do::Choose(option)=>Act{kind:Kind::Put,label:name,value:Some(option)},
        Do::Turn(on)=>Act{kind:Kind::State(*on),label:name,value:None},
        Do::Press=>Act{kind:Kind::Press,label:name,value:None},
    };
    // Later words may correct earlier ones, so each is read by itself and the
    // latest one that names the control decides.
    if let Some((index,latest))=said.iter().enumerate().rev().find(|(_,text)|
        (named&&wording::names(text,name))||(general&&means_document(text))){
        if let Some(reason)=wording::forbids(latest,&act){return Permit::No(reason);}
        // After a correction names this field, its latest words supersede
        // earlier literal consent. A composed value can still be reviewed.
        if index>0{
            if let Do::Set(value)|Do::Append(value)|Do::Choose(value)=what{
                if !wording::states(latest,value){
                    let written=|text:&str|!text.trim().is_empty()&&said.iter().any(|words|words.contains(text.trim()));
                    // A value taken from the words that were corrected is out of date.
                    if said[..index].iter().any(|text|text.contains(value.trim()))&&!value.trim().is_empty(){
                        return Permit::No("the proposed value conflicts with your latest correction".into());
                    }
                    // "Make it friendlier" revises text that Live composed itself.
                    if own&&!written(element.value.as_deref().unwrap_or_default()){return Permit::Go;}
                    return Permit::Ask("your latest instruction did not state this value".into());
                }
            }
        }
    }
    if !condition_met&&wording::conditional(&intent){
        return Permit::Ask("your request depends on a condition, so please confirm that it is met".into());
    }
    let spoken=words_of(&intent);
    let narrowed=spoken.windows(2).any(|pair|matches!((pair[0].as_str(),pair[1].as_str()),("anything"|"nothing"|"any"|"no","else"|"other")))
        ||spoken.iter().any(|word|word=="only");
    let named=named||general;
    let known=named||earlier.contains(&element.key);
    if narrowed&&!known&&*what!=Do::Press{return Permit::Ask("you limited the task, and did not mention this control".into());}
    match what{
        Do::Press=>{
            let parts=words_of(name);
            if parts.is_empty(){return Permit::Ask("this button has no readable name".into());}
            if parts.iter().any(|word|WEIGHTY.contains(&word.as_str())){return Permit::Ask("this may send, spend, submit or remove something".into());}
            if known||!narrowed&&parts.iter().all(|word|MOVING.contains(&word.as_str())){Permit::Go}
            else{Permit::Ask("you did not mention this button".into())}
        }
        Do::Set(text)=>{
            let current=element.value.as_deref().unwrap_or_default().trim();
            if truncated{return Permit::Ask("this replaces a long text that was only partly read".into());}
            if !current.is_empty()&&!named&&!own&&!text.contains(current){return Permit::Ask("this replaces text you did not mention".into());}
            if named&&!own&&!current.is_empty()&&wording::adds(&intent,name)&&!text.contains(current){return Permit::Ask("you asked to add, and this replaces what is there".into());}
            if text.is_empty()&&!words_of(&intent).iter().any(|word|matches!(word.as_str(),"clear"|"empty"|"erase"|"blank"|"delete"|"remove")){return Permit::Ask("this empties the field".into());}
            // On a public site a field can be read by its owner as it is typed.
            if public&&!wording::states(&intent,text){return Permit::Ask("this text is not in your words, and the site can read it".into());}
            if !known&&!only_field&&!wording::states(&intent,text){return Permit::Ask("you mentioned neither this field nor this text".into());}
            Permit::Go
        }
        Do::Append(text)=>if public&&!wording::states(&intent,text){Permit::Ask("this text is not in your words, and the site can read it".into())}
            else if !known&&!only_field{Permit::Ask("you did not mention this field".into())}else{Permit::Go},
        // Many switches take effect at once.
        Do::Turn(_)=>if known{Permit::Go}else{Permit::Ask("you did not mention this switch".into())},
        Do::Choose(option)=>if known||wording::states(&intent,option){Permit::Go}else{Permit::Ask("you mentioned neither this list nor this choice".into())},
    }
}

fn describe(element:&Element,what:&Do)->String{
    let name=if element.name.is_empty(){"an unnamed control"}else{&element.name};
    match what{
        Do::Set(text)=>format!("put {text:?} in {name:?}"),
        Do::Append(text)=>format!("add {text:?} to {name:?}"),
        Do::Choose(text)=>format!("choose {text:?} in {name:?}"),
        Do::Turn(on)=>format!("turn {name:?} {}",if *on{"on"}else{"off"}),
        Do::Press=>format!("press {name:?}"),
    }
}

/// What the screen shows, to tell whether a press did anything.
fn picture(screen:&[Element])->Vec<(&str,&str,Option<&str>,Option<bool>)>{
    screen.iter().map(|element|(element.key.as_str(),element.name.as_str(),element.value.as_deref(),element.on)).collect()
}

/// The effect of a step, read from a later observation.
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
enum Effect{Seen,NotYet}
fn effect(before:&[Element],after:&[Element],element:&Element,what:&Do)->Effect{
    let now=after.iter().find(|other|same(other,element)).or_else(||{
        let mut same=after.iter().filter(|other|other.sort==element.sort&&other.name==element.name&&other.group==element.group);
        same.next().filter(|_|same.next().is_none())
    });
    let seen=match what{
        Do::Set(text)=>now.is_some_and(|now|now.value.as_deref().is_some_and(|value|same_text(value,text))),
        Do::Append(text)=>now.is_some_and(|now|now.value.as_deref().is_some_and(|value|same_text(value,&joined(element.value.as_deref().unwrap_or_default(),text)))),
        Do::Turn(on)=>now.is_some_and(|now|now.on==Some(*on)),
        Do::Choose(text)=>now.is_some_and(|now|now.value.as_deref().is_some_and(|value|value.eq_ignore_ascii_case(text))),
        Do::Press=>picture(before)!=picture(after),
    };
    if seen{Effect::Seen}else{Effect::NotYet}
}
fn same_text(left:&str,right:&str)->bool{left.replace("\r\n","\n").replace('\r',"\n").trim_end_matches('\n')==right.replace("\r\n","\n").replace('\r',"\n").trim_end_matches('\n')}
pub(super) fn joined(current:&str,more:&str)->String{
    [current,more].concat()
}

struct Clock{instruction:Instant,first_action:Option<u128>,to_action:Vec<u128>,model:Vec<u128>,observe:Vec<u128>,
    /// Requests sent, and time spent waiting before trying again.
    attempts:usize,waited:Duration,
    /// Input and output tokens, or none once a call did not report them.
    tokens:Option<(u64,u64)>}
/// Dollars per million input and output tokens, as the user entered them.
fn prices()->Option<(f64,f64)>{
    let raw=std::env::var("OPENDIVE_LIVE_PRICES").ok()?;
    let (input,output)=raw.split_once(',')?;
    let rate=|text:&str|text.trim().parse::<f64>().ok().filter(|rate|rate.is_finite()&&*rate>=0.0);
    rate(input).zip(rate(output))
}
fn median(values:&[u128])->Option<u128>{
    let mut sorted=values.to_vec();sorted.sort_unstable();
    sorted.get(sorted.len()/2).copied()
}

#[derive(Default)]
struct Session{allowed:BTreeSet<String>,
    /// What Live last put in each field.
    written:std::collections::BTreeMap<String,String>,planner:Option<worker::LivePlanner>}

/// The changes that should still stand: every press, and the last change of each control.
fn standing(performed:&[(Element,Do)])->Vec<(Element,Do)>{
    let mut standing:Vec<(Element,Do)>=vec![];
    for (element,what) in performed{
        if !matches!(what,Do::Press){standing.retain(|(other,done)|other.key!=element.key||matches!(done,Do::Press));}
        standing.push((element.clone(),what.clone()));
    }
    standing
}

/// How far the user's own words are accounted for by these changes and answers.
fn reading(words:&str,standing:&[(Element,Do)],answers:&[&Element],screen:&[Element],place:&str)->Option<Reading>{
    let live:Vec<&str>=screen.iter().filter(|element|element.sort!=Sort::Text).map(|element|element.name.as_str()).filter(|name|!name.is_empty()).collect();
    let fields=screen.iter().filter(|other|other.sort==Sort::Field).count();
    let mut acts:Vec<Act<'_>>=standing.iter().map(|(element,what)|{
        // The only text area is what "the document" means, whatever its own name.
        let alone=element.sort==Sort::Field&&!wording::names(words,&element.name)&&fields==1;
        let label=wording::document_word(words).filter(|_|alone).unwrap_or(&element.name);
        match what{
            Do::Set(text)|Do::Choose(text)=>Act{kind:Kind::Put,label,value:Some(text)},
            // The space or line break that joins an addition is not a stated word.
            Do::Append(text)=>Act{kind:Kind::Put,label,value:Some(text.trim())},
            Do::Turn(on)=>Act{kind:Kind::State(*on),label,value:None},
            Do::Press=>Act{kind:Kind::Press,label,value:None},
        }
    }).collect();
    acts.extend(answers.iter().map(|element|Act{kind:Kind::Read,label:&element.name,value:None}));
    if acts.is_empty(){return None;}
    let mut context=vec![place,"window","page","app","document"];
    // "A new line" was asked for and really added. Without the break it stays open.
    if standing.iter().any(|(_,what)|matches!(what,Do::Append(text) if text.starts_with(['\n','\r']))){context.push("line");}
    Some(wording::account(words,&acts,&live,&context))
}

/// Look repeatedly until a step's effect shows, then until the screen is quiet.
fn watch(surface:&mut dyn Surface,before:&[Element],element:&Element,what:&Do,cancel:&Cancel,clock:&mut Clock)->Result<(Vec<Element>,Effect)>{
    let started=Instant::now();
    let limit=Duration::from_millis(if matches!(what,Do::Press){1500}else{700});
    loop{
        cancel.check()?;
        let looked=Instant::now();
        let mut screen=surface.observe()?;
        clock.observe.push(looked.elapsed().as_micros());
        if effect(before,&screen,element,what)==Effect::Seen{
            // A press often changes the screen in more than one step.
            while matches!(what,Do::Press)&&started.elapsed()<limit{
                std::thread::sleep(Duration::from_millis(40));
                let next=surface.observe()?;
                let quiet=picture(&next)==picture(&screen);
                screen=next;
                if quiet{break;}
            }
            return Ok((screen,Effect::Seen));
        }
        if started.elapsed()>=limit||inbox::waiting(){return Ok((screen,Effect::NotYet));}
        std::thread::sleep(Duration::from_millis(25));
    }
}

/// Carry out one spoken or typed instruction, and any corrections made on the way.
fn pursue(surface:&mut dyn Surface,session:&mut Session,first:String,heard:Instant,strict:bool,cancel:&Cancel,objective:&Coordinator<'_>)->Result<()>{
    let task=objective.session();
    let mut said=vec![first];
    let mut clock=Clock{instruction:heard,first_action:None,to_action:vec![],model:vec![],observe:vec![],attempts:0,waited:Duration::ZERO,tokens:Some((0,0))};
    let (mut history,mut note):(Vec<String>,Option<String>)=(vec![],None);
    let mut performed:Vec<(Element,Do)>=vec![];
    let mut unclear:Vec<String>=vec![];
    let (mut condition_met,mut repairs,mut asked)=(false,0u8,0usize);
    let mut refused=BTreeSet::new();
    surface.focus(&said.join(". "));
    let mut screen=surface.observe()?;
    objective.observe();
    let (model_note,answers)=loop{
        cancel.check()?;
        if let Some((text,at))=inbox::take(){
            println!("{}",json!({"event":"live_corrected","after_ms":at.elapsed().as_millis()}));
            said.push(text);
            ensure!(said.len()<=16,"too many corrections to one instruction; start a new one");
            (note,repairs,condition_met)=(None,0,false);
            refused.clear();
            surface.focus(&said.join(". "));
            screen=surface.observe()?;
        }
        let observed=Instant::now();
        let intent=said.join(". ");
        let picked=pick(&screen,&intent);
        let mut cut=BTreeSet::new();
        let query=LiveQuery{said:said.clone(),place:surface.place(),can_open_apps:surface.can_open(),finished_steps:history.iter().rev().take(10).rev().cloned().collect(),note:note.take(),
            screen:picked.iter().enumerate().map(|(index,&at)|{
                let element=&screen[at];
                let value=element.value.clone().map(|mut value|{
                    if value.chars().count()>SHOWN{value=value.chars().take(SHOWN).collect::<String>()+"…";cut.insert(at);}
                    value
                });
                Shown{n:index+1,sort:element.sort,name:element.name.clone(),section:element.group.clone(),value,on:element.on,options:element.options.iter().take(24).cloned().collect()}
            }).collect()};
        query.validate()?;
        let mut faults=0;
        let reply=loop{
            if session.planner.is_none(){session.planner=Some(worker::LivePlanner::start(cancel)?);}
            let asked_model=Instant::now();
            let outcome=session.planner.as_mut().context("live planner missing")?.next(&query,cancel,&||inbox::waiting());
            clock.attempts+=1;
            let status=outcome.as_ref().err().and_then(|error|error.downcast_ref::<crate::planner::PlanningHttp>());
            println!("{}",json!({"event":"live_model_call","ms":asked_model.elapsed().as_millis(),
                "outcome":match &outcome{Ok(Some(_))=>"reply",Ok(None)=>"interrupted",Err(_) if status.is_some()=>"http_error",Err(_)=>"error"},
                "http_status":status.map(|status|status.code),"retry_after_secs":status.and_then(|status|status.retry_after_secs).filter(|secs|*secs!=u64::MAX)}));
            match outcome{
                Ok(Some((reply,usage)))=>{
                    clock.model.push(asked_model.elapsed().as_micros());
                    clock.tokens=clock.tokens.zip(usage["input_tokens"].as_u64().zip(usage["output_tokens"].as_u64())).map(|((a,b),(c,d))|(a+c,b+d));
                    break Some(reply);
                }
                // The user spoke. What the planner would have said no longer matters.
                Ok(None)=>{session.planner=None;break None;}
                Err(error)=>{
                    session.planner=None;
                    if let Some(delay)=recovery_delay(&error).filter(|_|faults<2){faults+=1;let paused=Instant::now();wait_for_planning_retry(cancel,delay)?;clock.waited+=paused.elapsed();continue;}
                    let invalid=error.is::<crate::planner::InvalidPlanningReply>()||error.is::<worker::LiveReplyRejected>();
                    repairs+=1;
                    if !invalid||repairs>2{return Err(error);}
                    break Some(LiveReply{say:None,..Default::default()});
                }
            }
        };
        let Some(reply)=reply else{continue;};
        let reply=reply.next_steps(|n|n.checked_sub(1).and_then(|index|picked.get(index)).is_some_and(|&at|screen[at].sort==Sort::Field&&wording::names(&intent,&screen[at].name)));
        if reply.acts.is_empty()&&reply.open.is_none()&&!reply.done{
            note=Some("Your last reply was not usable. Return exactly one JSON object: acts is a list of at most three actions, and done is true or false.".into());
            continue;
        }
        if let Some(name)=&reply.open{
            ensure!(surface.can_open(),"opening applications is unavailable here");
            let opening=Act{kind:Kind::Press,label:name,value:None};
            if let Some(reason)=said.iter().rev().find(|text|wording::names(text,name)).and_then(|text|wording::forbids(text,&opening)){
                repairs+=1;ensure!(repairs<=3,"{name} may not be opened: {reason}");
                note=Some(format!("Refused to open {name}: {reason}."));continue;
            }
            let covered=wording::names(&intent,name)&&(condition_met||!wording::conditional(&intent));
            let ask=|prompt:&str|if covered&&!strict{Ok(())}else{task.approve(prompt)};
            match surface.open(name,&ask){
                Ok(())=>{println!("{}",json!({"event":"live_opened","name":name}));history.push(format!("opened {name}"));}
                Err(error)=>{cancel.check()?;repairs+=1;ensure!(repairs<=3,"{name} could not be opened: {error}");note=Some(format!("Could not open {name}: {error}"));}
            }
            clock.first_action.get_or_insert_with(||clock.instruction.elapsed().as_micros());
            screen=surface.observe()?;
            continue;
        }
        if reply.done&&reply.acts.is_empty(){
            let picked:Vec<Element>=reply.from.iter().filter_map(|n|n.checked_sub(1).and_then(|index|picked.get(index))).map(|&at|screen[at].clone()).collect();
            break (reply.say.clone(),picked);
        }
        let mut first_in_reply=true;
        let targets:Vec<Option<Element>>=reply.acts.iter().map(|step|step.n.checked_sub(1).and_then(|index|picked.get(index)).map(|&at|screen[at].clone())).collect();
        for (step,target) in reply.acts.iter().zip(targets){
            if inbox::waiting(){break;}
            let Some(target)=target else{note=Some(format!("There is no element {}.",step.n));repairs+=1;break;};
            let what=match (step.verb,target.sort,step.text.clone()){
                (Verb::Set,Sort::Field,Some(text))=>Do::Set(text),
                (Verb::Append,Sort::Field,Some(text)) if !text.is_empty()=>Do::Append(text),
                (Verb::Choose,Sort::Choice,Some(text))=>Do::Choose(text),
                (Verb::On,Sort::Switch,_)=>Do::Turn(true),(Verb::Off,Sort::Switch,_)=>Do::Turn(false),
                (Verb::Press,Sort::Button,_)=>Do::Press,
                _=>{note=Some(format!("Element {} cannot do that.",step.n));repairs+=1;break;}
            };
            let shown=describe(&target,&what);
            // Find the same control in the latest look. Never act on a leftover.
            let Some(live)=screen.iter().find(|element|same(element,&target)).cloned() else{
                note=Some(format!("The control for \"{shown}\" is no longer there."));break;
            };
            if effect(&[],&screen,&live,&what)==Effect::Seen&&!matches!(what,Do::Press|Do::Append(_)){history.push(format!("{shown}: already so"));performed.push((live,what));continue;}
            if refused.contains(&shown){note=Some(format!("The user declined to {shown}. Do not propose it again."));repairs+=1;break;}
            let again=matches!(what,Do::Press)&&unclear.contains(&shown);
            let permission=if again{Permit::Ask("this was already pressed once with no visible result".into())}
                else{permit(&Setting{said:&said,public:surface.public(),truncated:cut.contains(&live.at),
                    only_field:screen.iter().filter(|element|element.sort==Sort::Field).count()==1,own:live.value.as_deref().is_some_and(|value|session.written.get(&live.key).is_some_and(|written|same_text(written,value))),earlier:&session.allowed,condition_met},&live,&what)};
            let permission=match permission{
                Permit::Go if strict=>Permit::Ask("strict confirmation is active".into()),
                other=>other,
            };
            match permission{
                Permit::Go=>{}
                Permit::No(reason)=>{
                    println!("{}",json!({"event":"live_step_refused","step":shown,"reason":reason}));
                    note=Some(format!("Refused to {shown}: {reason}."));repairs+=1;
                    break;
                }
                Permit::Ask(reason)=>{
                    asked+=1;
                    let prompt=format!("Live wants to {shown}. Allow it? Reason for asking: {reason}. {}",crate::approval::display_json(&json!({"where":surface.place(),"section":live.group,"now":live.value}))?);
                    match task.approve(&prompt){
                        Ok(())=>{condition_met=true;if !words_of(&live.name).iter().any(|word|WEIGHTY.contains(&word.as_str())){session.allowed.insert(live.key.clone());}}
                        Err(_) if cancel.check().is_ok()=>{
                            if inbox::waiting(){break;}
                            refused.insert(shown.clone());
                            note=Some(format!("The user declined to {shown}. Do not propose it again."));
                            break;
                        }
                        Err(error)=>return Err(error),
                    }
                    // Time passed. Make sure the same control is still there, unchanged.
                    screen=surface.observe()?;
                }
            }
            if inbox::waiting(){break;}
            cancel.check()?;
            let Some(live)=screen.iter().find(|element|same(element,&live)&&element.value==live.value&&element.on==live.on).cloned() else{
                note=Some(format!("The control for \"{shown}\" changed before it was used."));break;
            };
            let slot=objective.require(Criterion::ObservedOutcome);
            objective.dispatch_mutation()?;
            if first_in_reply{clock.to_action.push(observed.elapsed().as_micros());first_in_reply=false;}
            clock.first_action.get_or_insert_with(||clock.instruction.elapsed().as_micros());
            let acting=Instant::now();
            let result=surface.act(&live,&what);
            cancel.check()?;
            let (after,seen)=watch(surface,&screen,&live,&what,cancel,&mut clock)?;
            println!("{}",json!({"event":"live_step","step":shown,"seen":seen==Effect::Seen,"act_ms":acting.elapsed().as_millis(),
                "problem":result.as_ref().err().map(|error|error.to_string())}));
            let moved=after.len()!=screen.len()||after.iter().zip(&screen).any(|(new,old)|new.key!=old.key);
            screen=after;
            objective.observe();
            if seen==Effect::Seen{
                objective.verify_mutation();
                objective.verify(slot);
                if let (Do::Set(_)|Do::Append(_),Some(value))=(&what,screen.iter().find(|element|same(element,&live)).and_then(|element|element.value.clone())){session.written.insert(live.key.clone(),value);}
                history.push(shown);
                performed.push((live,what));
            }else{
                // Never assumed done or undone. The next look decides.
                objective.accept_unclear();
                ensure!(unclear.iter().filter(|known|**known==shown).count()<2,"{shown} keeps having no visible result");
                note=Some(format!("After trying to {shown}, nothing visible changed. Look before deciding what to do."));
                history.push(format!("{shown}: no visible result"));
                unclear.push(shown);
                break;
            }
            // Later steps of this reply were chosen for the earlier screen.
            if moved{break;}
        }
        if reply.done&&note.is_none()&&!inbox::waiting(){break (reply.say.clone(),vec![]);}
        // Every word is accounted for by changes already seen, so asking the
        // planner whether anything is left would only cost time. A press may
        // have opened something, so it always gets another look.
        if said.len()==1&&note.is_none()&&unclear.is_empty()&&!inbox::waiting()&&!performed.iter().any(|(_,what)|*what==Do::Press)
            &&reading(&said[0],&standing(&performed),&[],&screen,&surface.place())==Some(Reading::Full){break (None,vec![]);}
        ensure!(repairs<=6,"the planner kept proposing steps that cannot be done here");
    };
    // Every change that should still stand is read once more.
    let last=surface.observe()?;
    let standing=standing(&performed);
    let pressed=performed.iter().any(|(_,what)|*what==Do::Press);
    let lost:Vec<String>=standing.iter().filter(|(element,what)|!matches!(what,Do::Press|Do::Append(_))
        &&(!pressed||last.iter().any(|other|same(other,element)))&&effect(&[],&last,element,what)==Effect::NotYet)
        .map(|(element,what)|describe(element,what)).collect();
    // Pointing at a control that was just changed shows the change. It is not an
    // answer to something the user asked.
    let answered:Vec<&Element>=answers.iter().filter(|element|!standing.iter().any(|(changed,_)|changed.key==element.key)).collect();
    for element in &answers{objective.read(json!({"label":element.name,"text":element.value}));}
    // Only a plain request without corrections can be matched word for word.
    let reading=if said.len()==1{reading(&said[0],&standing,&answered,&last,&surface.place())}else{None};
    let matched=lost.is_empty()&&unclear.is_empty()&&reading==Some(Reading::Full);
    if matched{objective.accept_original();}
    let unexplained=match reading{Some(Reading::Open(parts))=>parts,Some(Reading::Missing(name))=>vec![name],_=>vec![]};
    // What the screen showed is stated as fact. The model's own words can claim
    // things that never happened, so they travel separately and marked as such.
    let seen=answers.iter().map(|element|{
        let value=element.value.clone().unwrap_or_else(||match element.on{Some(true)=>"on".into(),Some(false)=>"off".into(),None=>String::new()});
        if element.name.is_empty(){value}else{format!("{}: {value}",element.name)}
    }).collect::<Vec<_>>().join("\n");
    let summary=if !answered.is_empty()||!matched&&!seen.is_empty(){seen}
        else if matched{"The requested outcome was verified.".to_owned()}
        else if !performed.is_empty(){format!("Steps seen on screen: {}. The full request was not verified.",performed.iter().map(|(element,what)|describe(element,what)).collect::<Vec<_>>().join("; "))}
        else{"Nothing was changed.".to_owned()};
    let model_note=model_note.filter(|note|!matched&&!note.trim().is_empty());
    println!("{}",json!({"event":"live_finished","say":summary,"model_note":model_note,"matched_request":matched,"changes_checked":lost.is_empty()&&unclear.is_empty(),
        "steps":performed.len(),"not_kept":lost,"unclear":unclear,"unexplained":unexplained,"questions_asked":asked,
        "first_action_ms":clock.first_action.map(|us|us/1000),"look_to_action_ms":median(&clock.to_action).map(|us|us/1000),
        "model_ms":median(&clock.model).map(|us|us/1000),"look_ms":median(&clock.observe).map(|us|us/1000),"model_calls":clock.model.len(),"model_attempts":clock.attempts,"retry_wait_ms":clock.waited.as_millis(),
        "input_tokens":clock.tokens.map(|(input,_)|input),"output_tokens":clock.tokens.map(|(_,output)|output),
        "estimated_cost_usd":clock.tokens.zip(prices()).map(|((input,output),(a,b))|(input as f64*a+output as f64*b)/1e6),
        "review_ms":task.approval_us()/1000,"elapsed_ms":clock.instruction.elapsed().as_millis()}));
    Ok(())
}

/// At most 64 elements: what the words mention first, then what can be used.
fn pick(screen:&[Element],intent:&str)->Vec<usize>{
    let words:BTreeSet<String>=words_of(intent).into_iter().filter(|word|word.len()>2).collect();
    let mut order:Vec<usize>=(0..screen.len()).filter(|&at|screen[at].sort!=Sort::Text||screen[at].value.as_ref().is_some_and(|value|!value.trim().is_empty())).collect();
    if order.len()>64{
        order.sort_by_key(|&at|{
            let element=&screen[at];
            (!words_of(&element.name).iter().any(|word|words.contains(word)),element.sort==Sort::Text)
        });
        order.truncate(64);
        order.sort_unstable();
    }
    // Long pages of text must not push the request past its budget.
    let mut room=24_000usize;
    order.retain(|&at|{
        let element=&screen[at];
        let size=element.name.len()+element.value.as_ref().map_or(0,|value|value.len().min(SHOWN*4))+element.options.iter().map(String::len).sum::<usize>()+48;
        let fits=size<=room;
        if fits{room-=size;}
        fits
    });
    order
}

pub(super) struct PageSurface<'p,'d>{label:String,public:bool,terms:Vec<String>,page:&'p mut Page<'d>,controls:Vec<BrowserControl>}
impl Surface for PageSurface<'_,'_>{
    fn place(&self)->String{self.label.clone()}
    fn public(&self)->bool{self.public}
    fn focus(&mut self,said:&str){self.terms=goal_agent::inventory_terms(said);self.terms.truncate(64);}
    fn observe(&mut self)->Result<Vec<Element>>{
        let value=(self.page.dispatch)(&BrowserAction::InspectControls{terms:self.terms.clone(),values:true})?;
        self.controls=serde_json::from_value(value["controls"].clone())?;
        Ok(self.controls.iter().enumerate().map(|(at,control)|{
            let sort=match control.kind{ControlKind::Edit=>Sort::Field,ControlKind::Select=>Sort::Choice,ControlKind::Checkbox=>Sort::Switch,ControlKind::Button=>Sort::Button,ControlKind::Text=>Sort::Text};
            let shown=|option:&str|control.option_text(option).unwrap_or(option).to_owned();
            Element{key:control.selector.clone(),at,sort,name:control.label.clone(),group:control.group.clone(),
                value:match sort{Sort::Text=>Some(control.text.clone()),Sort::Field=>control.value.clone(),Sort::Choice=>control.value.as_deref().map(shown),_=>None},
                on:control.checked,options:control.options.iter().map(|option|shown(option)).collect()}
        }).collect())
    }
    fn act(&mut self,element:&Element,what:&Do)->Result<()>{
        let control=self.controls.get(element.at).filter(|control|control.selector==element.key).context("stale page control")?;
        let id=control.selector.clone();
        let action=match what{
            Do::Set(text)=>BrowserAction::Fill{id,value:super::typed_value(&control.format,text)?},
            Do::Append(text)=>BrowserAction::Fill{id,value:joined(element.value.as_deref().unwrap_or_default(),text)},
            Do::Choose(text)=>BrowserAction::Select{id,value:control.option_value(text).context("that option is not offered")?.to_owned()},
            Do::Turn(true)=>BrowserAction::Check{id},Do::Turn(false)=>BrowserAction::Uncheck{id},
            Do::Press=>BrowserAction::Press{id},
        };
        let reply=(self.page.dispatch)(&action)?;
        if let (Do::Press,Some(url),Some(title))=(what,reply["url"].as_str(),reply["title"].as_str()){self.page.location=Some((url.to_owned(),title.to_owned()));}
        Ok(())
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct LiveRequest{
    #[serde(default)] intent:Option<String>,
    #[serde(default)] browser:Option<BrowserOffer>,
    #[serde(default)] desktop:Option<DesktopOffer>,
    /// Keep listening for further instructions after each one.
    #[serde(default)] stay:bool,
    /// Show the page in a window the person can watch.
    #[serde(default)] visible:bool,
    #[serde(default)] strict:bool,
}

/// One review opens the session. It names the place, what may happen without
/// asking and where the screen text goes.
fn authorize(task:&goal_agent::ObjectiveSession<'_>,scope:&Value,public:bool,strict:bool)->Result<()>{
    let changes=if public{"type words you said, choose options and use ordinary buttons on this site"}else{"type, choose options and use ordinary buttons there"};
    let review=if strict{"Each change or application launch requires your exact approval."}
        else{"It asks before any button that looks like it sends, spends, submits, removes or signs in, and before buttons and switches you did not mention."};
    let text=format!("Start Live here? While it is on, OpenDive looks at the visible controls and text of this place, sends them with your words to the listed destination, and may {changes}. \
{review} Password fields are never read. Say or press stop at any time. {}",
        crate::approval::display_json(&json!({"scope":scope,"planning_destination":crate::planner::live_destination()?}))?);
    inbox::starting(true);
    let answer=task.approve(&text);
    inbox::starting(false);
    answer
}

fn serve(surface:&mut dyn Surface,scope:&Value,request:&LiveRequest,cancel:&Cancel)->Result<()>{
    let mut session=Session::default();
    let mut next=request.intent.clone().map(|intent|(intent,Instant::now()));
    let mut opened=false;
    if next.is_none(){
        // Review, open the place and connect now, so that the first words run at once.
        let objective=Coordinator::new("start a Live session".into(),vec!["live"],cancel)?;
        authorize(objective.session(),scope,surface.public(),request.strict)?;
        opened=true;
        surface.observe()?;
        session.planner=Some(worker::LivePlanner::start(cancel)?);
        println!("{}",json!({"event":"live_ready"}));
    }
    loop{
        let (intent,heard)=match next.take(){Some(found)=>found,None=>match inbox::wait(cancel,Duration::from_secs(1800))?{Some(found)=>found,None=>return Ok(())}};
        let budget=cancel.clone().with_planning_limit(super::planning::live_limit()?)?;
        let objective=Coordinator::new(intent.clone(),vec!["live"],&budget)?;
        let result=(||{
            if !opened{authorize(objective.session(),scope,surface.public(),request.strict)?;opened=true;}
            // Opening time is the reader's, not the agent's.
            let heard=if objective.session().approval_us()>0{Instant::now()}else{heard};
            pursue(surface,&mut session,intent,heard,request.strict,&budget,&objective)
        })();
        let result=objective.finish(result);
        cancel.check()?;
        if !request.stay{return result;}
        if let Err(error)=result{println!("{}",json!({"event":"live_stopped","reason":error.root_cause().to_string()}));ensure!(opened,"Live was not started");}
        println!("{}",json!({"event":"live_ready"}));
    }
}

pub(super) fn cli(raw:&[u8],cancel:&Cancel)->Result<()>{
    let request:LiveRequest=serde_json::from_slice(raw)?;
    ensure!(cfg!(feature="model"),"model feature not enabled");
    ensure!(request.browser.is_none()||request.desktop.is_none(),"Live works in one place at a time");
    ensure!(request.intent.is_some()||request.stay,"Live needs an instruction or an open session");
    inbox::open(cancel)?;
    if let Some(browser)=request.browser.clone(){
        crate::browser::validate_objective_origin(&browser.origin)?;
        let public=crate::browser::public_site(&browser.origin);
        return crate::browser::live_session(&browser.python,&browser.origin,request.visible,cancel,&mut |dispatch|{
            let page=&mut Page{dispatch,opened:false,location:None};
            // The session review covers opening this exact page.
            let navigate=BrowserAction::Navigate{url:browser.url.clone(),expected_title:browser.expected_title.clone()};
            let mut surface=LazyPage{open:Some(navigate),inner:PageSurface{label:browser.label.clone(),public,terms:vec![],page,controls:vec![]}};
            serve(&mut surface,&json!({"page":browser.url,"public_site":public}),&request,cancel)
        });
    }
    #[cfg(windows)]
    {
        let mut surface=super::native_objective::WindowSurface::new(request.desktop.as_ref().map(|offer|offer.window.clone()),cancel)?;
        let scope=match &request.desktop{Some(offer)=>json!({"window":offer.window}),None=>json!({"applications":"those you name; others are asked for"})};
        serve(&mut surface,&scope,&request,cancel)
    }
    #[cfg(not(windows))]
    anyhow::bail!("Live for applications requires Windows; select a page")
}

/// A page is loaded only after the session was approved.
struct LazyPage<'p,'d>{open:Option<BrowserAction>,inner:PageSurface<'p,'d>}
impl Surface for LazyPage<'_,'_>{
    fn place(&self)->String{self.inner.place()}
    fn public(&self)->bool{self.inner.public()}
    fn focus(&mut self,said:&str){self.inner.focus(said);}
    fn observe(&mut self)->Result<Vec<Element>>{
        if let Some(open)=self.open.take(){(self.inner.page.dispatch)(&open)?;}
        self.inner.observe()
    }
    fn act(&mut self,element:&Element,what:&Do)->Result<()>{self.inner.act(element,what)}
}

#[cfg(test)]
mod tests{
    use super::*;
    fn element(sort:Sort,name:&str,value:&str)->Element{
        Element{key:name.to_owned(),at:0,sort,name:name.to_owned(),group:String::new(),value:Some(value.to_owned()),on:None,options:vec![]}
    }
    fn ask(said:&str,element:&Element,what:Do,public:bool)->Permit{judge(&[said.to_owned()],element,&what,public,false)}
    fn judge(said:&[String],element:&Element,what:&Do,public:bool,truncated:bool)->Permit{
        permit(&Setting{said,public,truncated,only_field:true,own:false,earlier:&BTreeSet::new(),condition_met:false},element,what)
    }

    #[test]
    fn ordinary_steps_go_and_weighty_ones_ask(){
        let note=element(Sort::Field,"Note","");
        assert_eq!(ask("put milk in Note",&note,Do::Set("milk".into()),false),Permit::Go);
        assert_eq!(ask("write a thank you message",&note,Do::Set("Thank you!".into()),false),Permit::Go);
        assert!(matches!(ask("write a thank you message",&note,Do::Set("Thank you!".into()),true),Permit::Ask(_)));
        for name in ["Send","Place order","Delete all","Submit form","","Sign in"]{
            assert!(matches!(ask(&format!("press {name}"),&element(Sort::Button,name,""),Do::Press,false),Permit::Ask(_)),"{name}");
        }
        assert_eq!(ask("press Calculate",&element(Sort::Button,"Calculate",""),Do::Press,false),Permit::Go);
        assert_eq!(ask("find the total",&element(Sort::Button,"Next page",""),Do::Press,false),Permit::Go);
        assert!(matches!(ask("find the total",&element(Sort::Button,"Calculate",""),Do::Press,false),Permit::Ask(_)));
    }

    #[test]
    fn corrected_field_cannot_reuse_the_old_literal_grant(){
        let field=element(Sort::Field,"Note","amber 41");
        let said=["Put amber 41 in Note".to_owned(),"No, put blue 9 in Note".to_owned()];
        assert!(matches!(judge(&said,&field,&Do::Set("amber 41".into()),false,false),Permit::No(_)));
        assert!(matches!(judge(&said,&field,&Do::Set("green 7".into()),false,false),Permit::Ask(_)));
        assert!(matches!(judge(&said,&field,&Do::Set("blue 9".into()),false,false),Permit::Go));
        let composed=element(Sort::Field,"Note","Thank you.");
        let said=["Write a thank you in Note".to_owned(),"No, make the Note friendlier".to_owned()];
        let revise=|own|permit(&Setting{said:&said,public:false,truncated:false,only_field:true,own,earlier:&BTreeSet::new(),condition_met:false},&composed,&Do::Set("Thank you so much!".into()));
        assert_eq!(revise(true),Permit::Go);
        assert!(matches!(revise(false),Permit::Ask(_)));
    }

    #[test]
    fn the_latest_words_protect_and_redirect(){
        let hold=element(Sort::Switch,"Hold","");
        assert!(matches!(ask("do not touch Hold",&hold,Do::Turn(true),false),Permit::No(_)));
        assert!(matches!(ask("turn Hold off",&hold,Do::Turn(true),false),Permit::No(_)));
        let said=["turn Hold off".to_owned(),"no, turn Hold on".to_owned()];
        assert_eq!(judge(&said,&hold,&Do::Turn(true),false,false),Permit::Go);
        assert!(matches!(ask("if Status is Ready, turn Hold on",&hold,Do::Turn(true),false),Permit::Ask(_)));
    }

    #[test]
    fn existing_text_is_not_replaced_silently(){
        let note=element(Sort::Field,"Remarks","keep this");
        assert_eq!(ask("change the document to hello",&note,Do::Set("hello".into()),false),Permit::Go);
        assert!(matches!(ask("write hello",&note,Do::Set("hello".into()),false),Permit::Ask(_)));
        assert_eq!(ask("write hello",&note,Do::Set("keep this\nhello".into()),false),Permit::Go);
        assert!(matches!(ask("add hello to Remarks",&note,Do::Set("hello".into()),false),Permit::Ask(_)));
        assert_eq!(ask("change Remarks to hello",&note,Do::Set("hello".into()),false),Permit::Go);
        assert!(matches!(judge(&["change Remarks to hello".into()],&note,&Do::Set("hello".into()),false,true),Permit::Ask(_)));
    }

    #[test]
    fn controls_nobody_mentioned_are_not_used_freely(){
        assert!(matches!(ask("put milk in Note",&element(Sort::Switch,"Share location",""),Do::Turn(true),false),Permit::Ask(_)));
        assert!(matches!(ask("put milk in Note",&element(Sort::Choice,"Audience",""),Do::Choose("Everyone".into()),false),Permit::Ask(_)));
        assert_eq!(ask("set the priority to High",&element(Sort::Choice,"Level",""),Do::Choose("High".into()),false),Permit::Go);
        assert!(matches!(ask("put milk in Note and touch nothing else",&element(Sort::Field,"Name",""),Do::Set("milk".into()),false),Permit::Ask(_)));
        let several=Setting{said:&["what is the total?".to_owned()],public:false,truncated:false,only_field:false,own:false,earlier:&BTreeSet::new(),condition_met:false};
        assert!(matches!(permit(&several,&element(Sort::Field,"Name",""),&Do::Set("x".into())),Permit::Ask(_)));
    }

    #[test]
    fn the_only_text_area_answers_to_document(){
        let said="Write amber 41 in the document";
        let word=wording::document_word(said).unwrap();
        let act=Act{kind:Kind::Put,label:word,value:Some("amber 41")};
        assert_eq!(wording::account(said,&[act],&["Text Editor"],&["window","document"]),Reading::Full);
    }

    #[test]
    fn the_request_and_the_reply_share_no_field_name(){
        // One name with two meanings made a model answer with the wrong one.
        let query=LiveQuery{said:vec!["put milk in Note".into()],place:"Form".into(),screen:vec![],finished_steps:vec!["put \"Ravi\" in \"Name\"".into()],note:Some("x".into()),can_open_apps:true};
        let sent=serde_json::to_value(&query).unwrap();
        let answered=serde_json::to_value(LiveReply::default()).unwrap();
        assert!(answered.as_object().unwrap().keys().all(|name|sent.get(name).is_none()));
    }

    #[test]
    fn a_long_reply_is_done_three_actions_at_a_time(){
        let reply=|count:usize|serde_json::from_value::<LiveReply>(json!({"acts":(1..=count).map(|n|json!({"n":n,"do":"set","text":"x"})).collect::<Vec<_>>(),"done":true})).unwrap();
        let six=reply(6);
        assert!(six.validate().is_ok());
        let six=six.next_steps(|_|false);
        assert_eq!(six.acts.iter().map(|step|step.n).collect::<Vec<_>>(),[1,2,3]);
        assert!(!six.done,"work that was put off is not finished");
        assert!(reply(3).next_steps(|_|false).done);
        // Six are allowed only when every one of them types into a named field.
        assert!(reply(6).next_steps(|_|true).done);
        assert_eq!(reply(7).next_steps(|_|true).acts.len(),6);
        assert_eq!(reply(6).next_steps(|n|n!=5).acts.len(),3);
        let mut pressing=reply(6);
        pressing.acts[5].verb=Verb::Press;
        assert_eq!(pressing.next_steps(|_|true).acts.len(),3);
        assert!(reply(MOST_PROPOSED+1).validate().is_err());
    }

    #[test]
    fn a_request_is_finished_only_when_every_word_is_accounted_for(){
        let (name,note)=(element(Sort::Field,"Name","Ravi"),element(Sort::Field,"Note","milk"));
        let screen=[name.clone(),note.clone()];
        let first=vec![(name.clone(),Do::Set("Ravi".into()))];
        let both=vec![first[0].clone(),(note.clone(),Do::Set("milk".into()))];
        let read=|words:&str,done:&[(Element,Do)]|reading(words,&standing(done),&[],&screen,"Form");
        assert_eq!(read("put Ravi in Name and put milk in Note",&both),Some(Reading::Full));
        assert_ne!(read("put Ravi in Name and put milk in Note",&first),Some(Reading::Full));
        assert_ne!(read("put Ravi in Name and put milk in Note, then email it to Asha",&both),Some(Reading::Full));
        assert_ne!(read("if Note is empty put Ravi in Name",&first),Some(Reading::Full));
        assert_eq!(read("put Ravi in Name",&[]),None);
        // A line break that joins added text is not a word the user must say.
        let document=element(Sort::Field,"Text Editor","bread");
        let added=[(document.clone(),Do::Append("\nmilk".into()))];
        assert_eq!(reading("add milk to the document",&added,&[],&[document.clone()],"Notepad"),Some(Reading::Full));
        let line="add a new line that says milk to the document";
        assert_eq!(reading(line,&added,&[],&[document.clone()],"Notepad"),Some(Reading::Full));
        let same_line=[(document.clone(),Do::Append(" milk".into()))];
        assert_ne!(reading(line,&same_line,&[],&[document],"Notepad"),Some(Reading::Full));
    }

    #[test]
    fn effects_are_read_from_the_screen(){
        let before=[element(Sort::Field,"Note","a"),element(Sort::Text,"State","Idle")];
        let after=[element(Sort::Field,"Note","a\r\nb"),element(Sort::Text,"State","Idle")];
        assert_eq!(effect(&before,&after,&before[0],&Do::Append("\nb".into())),Effect::Seen);
        assert_eq!(effect(&before,&after,&before[0],&Do::Set("b".into())),Effect::NotYet);
        assert_eq!(effect(&before,&before,&before[1],&Do::Press),Effect::NotYet);
        assert_eq!(effect(&before,&after,&before[1],&Do::Press),Effect::Seen);
    }
}
