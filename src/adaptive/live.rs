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
/// Longest text of one control shown to the planner. A field may hold a document.
const SHOWN:usize=1500;
const SHOWN_FIELD:usize=6000;
/// Pages turned at most to find something that is not visible yet.
const PAGES:usize=40;

#[derive(Clone,Copy,Debug,PartialEq,Eq,Serialize,Deserialize)]
#[serde(rename_all="snake_case")]
pub(crate) enum Sort{Text,Field,Choice,Switch,Button,Link,Menu,Item,Area}

/// One thing on screen. `key` identifies the control between observations and
/// `at` is its place in the surface's latest observation. Neither is sent.
#[derive(Clone,Debug)]
pub(super) struct Element{
    pub(super) key:String,pub(super) at:usize,pub(super) sort:Sort,pub(super) name:String,pub(super) group:String,
    pub(super) value:Option<String>,pub(super) on:Option<bool>,pub(super) options:Vec<String>,
    /// Pressing it only shows more to choose from. True while that is showing.
    pub(super) open:Option<bool>,
    /// The surface could read only the beginning of its text.
    pub(super) partial:bool,
    /// An equal neighbour exists that the surface cannot tell apart from this.
    pub(super) twin:bool,
}

#[derive(Clone,Debug,PartialEq,Eq)]
pub(super) enum Do{/// The Enter key in a field, which searches, goes there or sends.
    Enter,Set(String),Append(String),/// Replace the one place where the first text stands.
Swap(String,String),Turn(bool),Choose(String),Press}
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub(super) enum Turn{Down,Up}

/// Somewhere Live can look and act: a page, or the windows of one application.
pub(super) trait Surface{
    fn place(&self)->String;
    /// The window in use, by handle and title, where there can be several.
    fn title(&self)->Option<(u64,String)>{None}
    /// A public site, where typing and pressing reach somebody else.
    fn public(&self)->bool{false}
    /// What the user is talking about, in case not everything fits.
    fn focus(&mut self,_said:&str){}
    fn observe(&mut self)->Result<Vec<Element>>;
    /// Do one thing to an element of the latest observation. An error means the
    /// outcome is unknown, never that nothing happened.
    fn act(&mut self,element:&Element,what:&Do)->Result<()>;
    /// Every choice of a drop-down, read now.
    fn choices(&mut self,element:&Element)->Result<Vec<String>>{Ok(element.options.clone())}
    /// Move an area one page. This changes what is visible and nothing else.
    fn page(&mut self,_area:&Element,_to:Turn)->Result<()>{anyhow::bail!("this place cannot be scrolled")}
    /// Leave no menu standing open.
    fn tidy(&mut self){}
    /// Changes here alter how the computer itself is set up.
    fn system(&self)->bool{false}
    /// The program that is about to be read and used, as Windows identifies it.
    fn app(&self)->Option<super::app_access::App>{None}
    /// Open an installed application by its exact name and continue there.
    fn open(&mut self,_name:&str,_ask:&dyn Fn(&str)->Result<()>)->Result<()>{anyhow::bail!("opening applications is unavailable here")}
    fn can_open(&self)->bool{false}
    /// Find a control that Windows does not name in a picture of the window. It then stands
    /// on the screen as a button. `ask` is used before the first picture of each window, and
    /// its refusal is the outer error.
    fn spot_words(&mut self,_words:&str,_ask:&dyn Fn(&str)->Result<()>)->Result<Result<()>>{anyhow::bail!("pictures are not used here")}
    /// Why it is not certain what this control is, however it is named.
    fn doubtful(&self,_element:&Element)->Option<String>{None}
    fn can_spot(&self)->bool{false}
    /// Whether this session already worked in a window that goes by this name.
    fn knows(&self,_name:&str)->bool{false}
    /// Go back to the window that holds this control. False if it is gone.
    fn revisit(&mut self,_element:&Element)->Result<bool>{Ok(true)}
}

#[derive(Clone,Debug,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
struct Shown{
    n:usize,sort:Sort,name:String,
    #[serde(default,skip_serializing_if="String::is_empty")] section:String,
    #[serde(default,skip_serializing_if="Option::is_none")] value:Option<String>,
    #[serde(default,skip_serializing_if="Option::is_none")] on:Option<bool>,
    #[serde(default,skip_serializing_if="Vec::is_empty")] options:Vec<String>,
    #[serde(default,skip_serializing_if="Option::is_none")] open:Option<bool>,
    /// Characters of a long text that are left out here.
    #[serde(default,skip_serializing_if="Option::is_none")] hidden:Option<usize>,
    /// It holds something, which stays on this computer.
    #[serde(default,skip_serializing_if="std::ops::Not::not")] private:bool,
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
    #[serde(default,skip_serializing_if="std::ops::Not::not")] can_look:bool,
    /// Earlier instructions, when the new words point back at them.
    #[serde(default,skip_serializing_if="Vec::is_empty")] before:Vec<Before>,
    /// What the planner chose to remember from screens it saw earlier.
    #[serde(default,skip_serializing_if="Vec::is_empty")] kept:Vec<String>,
    /// Titles of the other windows used in this session, oldest first.
    #[serde(default,skip_serializing_if="Vec::is_empty")] other_windows:Vec<String>,
}
#[derive(Clone,Debug,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
struct Before{said:String,did:Vec<String>}
impl LiveQuery{
    pub(crate) fn validate(&self)->Result<()>{
        ensure!((1..=16).contains(&self.said.len())&&self.said.iter().all(|text|!text.trim().is_empty()&&text.len()<=4096)
            &&self.screen.len()<=64&&serde_json::to_vec(self)?.len()<=49152,"live request exceeds its budget");
        Ok(())
    }
}
#[derive(Clone,Copy,Debug,PartialEq,Eq,Serialize,Deserialize)]
#[serde(rename_all="snake_case")]
enum Verb{Set,Append,Replace,On,Off,Choose,Press,Find,Enter,
    /// Some planners list opening an application among the steps.
    Open}
#[derive(Clone,Debug,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
struct Step{
    #[serde(default)] n:usize,#[serde(rename="do")] verb:Verb,
    #[serde(default)] text:Option<String>,
    /// The text that `replace` puts something else in place of.
    #[serde(default)] old:Option<String>,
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
    /// Something on this screen that is needed after it is gone.
    #[serde(default,deserialize_with="as_text")] keep:Option<String>,
    /// Words on a control that is missing from the screen as Windows reports it.
    #[serde(default)] look:Option<String>,
}
/// Notes for later can arrive as a list or a table. They are kept as they are written.
fn as_text<'de,D:serde::Deserializer<'de>>(from:D)->std::result::Result<Option<String>,D::Error>{
    fn plain(value:Value)->Option<String>{
        match value{
            Value::Null=>None,
            Value::String(text)=>Some(text),
            Value::Array(parts)=>Some(parts.into_iter().filter_map(plain).collect::<Vec<_>>().join("\n")),
            Value::Object(parts)=>Some(parts.into_iter().filter_map(|(name,value)|plain(value).map(|value|format!("{name}: {value}"))).collect::<Vec<_>>().join("\n")),
            other=>Some(other.to_string()),
        }
    }
    Ok(plain(Value::deserialize(from)?).filter(|text|!text.trim().is_empty()))
}
impl LiveReply{
    /// Read what a planner wrote. Small differences in form are accepted, as every step is
    /// checked by itself later. A step with something unknown in it is not.
    pub(crate) fn read(mut value:Value)->Result<Self>{
        if let Some(reply)=value.as_object_mut(){
            if let Some(kept)=reply.remove("kept"){reply.entry("keep").or_insert(kept);}
            reply.retain(|name,_|matches!(name.as_str(),"acts"|"open"|"done"|"say"|"from"|"keep"|"look"));
            for name in ["open","say"]{if reply.get(name).is_some_and(|text|text.as_str().is_some_and(|text|text.trim().is_empty())){reply.remove(name);}}
            if reply.get("acts").is_some_and(Value::is_null){reply.remove("acts");}
            for step in reply.get_mut("acts").and_then(Value::as_array_mut).into_iter().flatten(){
                if let Some(name)=step.as_object().filter(|step|step.keys().all(|name|matches!(name.as_str(),"open"|"n"))).and_then(|step|step.get("open")).filter(|name|name.is_string()).cloned(){*step=json!({"do":"open","text":name});continue;}
                // {"open":"Name"} for {"do":"open","text":"Name"}, and {"press":3} for {"n":3,"do":"press"}.
                let Some((verb,what))=step.as_object().filter(|step|step.len()==1).and_then(|step|step.iter().next()).map(|(verb,what)|(verb.clone(),what.clone())) else{continue;};
                if matches!(verb.as_str(),"press"|"on"|"off"|"enter")&&what.is_u64(){*step=json!({"n":what,"do":verb});}
            }
        }
        Ok(serde_json::from_value(value)?)
    }
    pub(crate) fn validate(&self)->Result<()>{
        ensure!(self.acts.len()<=MOST_PROPOSED&&self.from.len()<=8,"a live reply holds too many actions");
        ensure!(self.say.as_ref().is_none_or(|text|text.len()<=600)&&self.open.as_ref().is_none_or(|name|(1..=160).contains(&name.len()))&&self.keep.as_ref().is_none_or(|text|text.len()<=2000)&&self.look.as_ref().is_none_or(|text|(1..=160).contains(&text.len())),"live reply text exceeds its budget");
        ensure!(self.acts.iter().flat_map(|step|[&step.text,&step.old]).all(|text|text.as_ref().is_none_or(|text|text.len()<=8192&&!text.chars().any(|c|c.is_control()&&!matches!(c,'\n'|'\r'|'\t')))),"invalid live text");
        ensure!(!self.acts.is_empty()||self.done||self.open.is_some()||self.look.is_some(),"the reply neither acts nor finishes");
        Ok(())
    }
    /// Keep only the first actions. The rest wait for a new look, so the reply
    /// cannot also be the last one.
    fn next_steps(mut self,named_field:impl Fn(usize)->bool)->Self{
        if let Some(at)=self.acts.iter().position(|step|step.verb==Verb::Open){
            match self.acts[at].text.clone().filter(|name|(1..=160).contains(&name.len())){
                // It is asked about and checked like any other application to open. What
                // comes after it needs a look at that application first.
                Some(name)=>{self.done=false;self.acts.truncate(at);if at==0{self.open=Some(name);}}
                None=>self.acts[at].verb=Verb::Press,
            }
        }
        let typing=self.acts.iter().take(MAX_FIELDS).all(|step|matches!(step.verb,Verb::Set|Verb::Append)&&named_field(step.n));
        let most=if typing{MAX_FIELDS}else{MAX_ACTS};
        if self.acts.len()>most{self.acts.truncate(most);self.done=false;}
        self
    }
}

/// The name of a box suggests that its content is a secret.
fn secret(name:&str)->bool{
    let words=parts_of(name);
    let pair=|first:&[&str],second:&[&str]|words.windows(2).any(|two|first.contains(&two[0].as_str())&&second.contains(&two[1].as_str()));
    words.iter().any(|word|matches!(word.as_str(),"password"|"passwords"|"passcode"|"passphrase"|"passwort"|"kennwort"|"contraseña"|"senha"|"pwd"|"pin"|"mpin"|"upin"|"tpin"|"pincode"|"otp"|"totp"|"cvv"|"cvv2"|"cvc"|"cvc2"|"csc"|"secret"|"secrets"|"apikey"|"token"|"key"|"keys"|"credential"|"credentials"|"mnemonic"))
        ||pair(&["security","verification","recovery","backup","access","auth","authentication","authenticator","confirmation","login","one","seed","secret","sms"],&["code","codes","phrase","words","time","answer","number"])
        ||pair(&["mot"],&["de"])&&words.iter().any(|word|word=="passe")
        ||["పాస్వర్డ్","పిన్","ఓటీపీ","ఓటిపి"].iter().any(|word|name.replace('\u{200c}',"").contains(word))
}
/// Whether the content of this one is kept on this computer. A box without a name goes
/// by the short text right before it.
fn private(screen:&[Element],element:&Element)->bool{
    if !matches!(element.sort,Sort::Field|Sort::Text|Sort::Choice){return false;}
    if secret(&element.name){return true;}
    // What a caption itself says is no secret. What stands after it is.
    let plain=element.name.is_empty()||element.name=="Document text";
    plain&&element.value.as_deref().is_some_and(|value|!secret(value))&&screen.iter().take(element.at).rev().find(|other|other.sort!=Sort::Area)
        .is_some_and(|before|before.sort==Sort::Text&&[Some(before.name.as_str()),before.value.as_deref()].into_iter().flatten().any(|text|text.chars().count()<=40&&secret(text)))
}
/// What a question may show of a control.
fn shown_value(screen:&[Element],element:&Element)->Option<String>{if private(screen,element){element.value.as_ref().map(|_|"(private)".to_owned())}else{element.value.clone()}}

/// The same control in two looks. A position alone may now hold something else.
fn same(left:&Element,right:&Element)->bool{left.key==right.key&&left.sort==right.sort&&left.name==right.name}

/// Whether one step may run now.
#[derive(Debug,PartialEq,Eq)]
enum Permit{Go,Ask(String),No(String)}

/// Buttons whose press leaves the screen, spends, removes or commits something.
const WEIGHTY:&[&str]=&["don","send","delete","remove","erase","discard","pay","payment","buy","purchase","order","checkout","publish","post","submit","confirm",
    "transfer","uninstall","install","reset","sign","signin","signout","signup","login","logout","logoff","log","unsubscribe","subscribe","accept","agree","approve","share","upload","book","reserve",
    "register","apply","donate","withdraw","cancel","terminate","shut","shutdown","restart","reboot","format","clear","empty","trash","archive","reply","forward","invite",
    "overwrite","replace","exit","quit","run","execute","call","merge","deploy","close","wipe",
    "sell","trade","bid","deposit","spend","tweet","comment","vote","join","leave","enroll","rsvp","print","download","restore","revert","revoke","grant","allow","authorize","authorise",
    "deactivate","disable","disconnect","unlink","block","destroy","purge","kill","without","unsaved","permanently","anyway","administrator","admin","password",
    // The same in the languages Windows programs are most often installed in.
    "enviar","eliminar","borrar","comprar","pagar","envoyer","supprimer","acheter","payer","senden","kaufen","bezahlen","entfernen","invia","elimina","acquista","paga","excluir","verwijderen","verzenden","kopen"];
/// These are asked about unless the user said so. If closing would lose work, the program
/// asks for itself, and the answer to that is always a question here.
const SAID:&[&str]=&["close","exit","quit","print","download"];
/// Answers to a question that a program asks. What it asks about decides.
const AGREEING:&[&str]=&["yes","ok","okay","continue","proceed","y"];
/// Presses that only move around or show more.
const MOVING:&[&str]=&["next","back","previous","open","view","show","more","less","menu","file","edit","search","find","home","tab","expand","collapse","details",
    "help","zoom","up","down","first","last","page","refresh"];

/// The words in the name of a control, also when it is written as one: "SendNow".
fn parts_of(name:&str)->Vec<String>{
    let mut spaced=String::with_capacity(name.len()+8);
    let mut before=' ';
    for c in name.chars(){
        if c.is_uppercase()&&before.is_lowercase(){spaced.push(' ');}
        spaced.push(c);
        before=c;
    }
    words_of(&spaced)
}
fn weighty(name:&str)->bool{parts_of(name).iter().any(|word|WEIGHTY.contains(&word.as_str()))}
/// An entry with this name or these details starts a program when it is opened.
fn starts_program(element:&Element)->bool{
    let ends=|text:&str|text.trim().rsplit_once('.').is_some_and(|(_,end)|["exe","msi","msix","appx","appinstaller","bat","cmd","com","scr","ps1","vbs","vbe","js","jse","wsf","hta","jar","reg","lnk","url","cpl","msc"].iter().any(|known|end.eq_ignore_ascii_case(known)));
    ends(&element.name)||element.value.as_deref().unwrap_or_default().split(',').any(|part|{
        let part=part.trim().to_lowercase();
        ends(&part)||matches!(part.as_str(),"application"|"shortcut"|"installer")||part.ends_with(" script")||part.ends_with(" script file")||part.ends_with(" batch file")||part.starts_with("windows installer")||part=="registration entries"
    })
}
/// The place asks something whose answer matters, or asks something that cannot be read.
fn grave_question(screen:&[Element],place:&str)->bool{
    let texts:Vec<&str>=screen.iter().filter(|element|element.sort==Sort::Text).flat_map(|element|[Some(element.name.as_str()),element.value.as_deref()]).flatten().filter(|text|!text.trim().is_empty()).collect();
    texts.is_empty()||texts.into_iter().chain([place]).any(|text|words_of(text).iter().any(|word|WEIGHTY.contains(&word.as_str())
        ||matches!(word.as_str(),"deleted"|"removed"|"sent"|"paid"|"lose"|"lost"|"changes"|"charged"|"cost"|"erased"|"replaced"|"overwritten"|"installed"|"published"|"submitted"|"undone"|"undo"|"device"|"license"|"terms"|"exists"|"sending"|"deleting"|"removing"|"installing"|"payments"|"orders")))
}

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
    /// A program is asking something that matters.
    grave:bool,
    /// There is an equals sign to press, so a lone cross multiplies here.
    sums:bool,
    /// Why more than one thing on screen could be meant.
    unsure:Option<String>,
    system:bool,
}

/// Why the user may have meant another of these. `names` are all things of the
/// same kind that could be chosen here, with the chosen one among them.
fn unsure(said:&[String],names:&[&str],chosen:&str,others:usize)->Option<String>{
    if others>0{return Some(format!("{} things here are called {chosen:?}",others+1));}
    let intent=said.join(". ");
    if wording::states(&intent,chosen)||wording::names(&intent,chosen){return None;}
    // "High" fits both "High, today" and "High, this week".
    let words:BTreeSet<String>=words_of(&intent).into_iter().filter(|word|word.len()>2).collect();
    let fit=|name:&str|words_of(name).iter().filter(|word|words.contains(*word)).count();
    let best=fit(chosen);
    let rivals:Vec<&str>=names.iter().copied().filter(|name|*name!=chosen&&best>0&&fit(name)>=best).take(3).collect();
    (!rivals.is_empty()).then(||format!("{} could be meant as well",rivals.iter().map(|name|format!("{name:?}")).collect::<Vec<_>>().join(", ")))
}

fn permit(setting:&Setting<'_>,element:&Element,what:&Do)->Permit{
    let &Setting{said,public,truncated,only_field,own,earlier,condition_met,grave,sums,ref unsure,system}=setting;
    let intent=said.join(". ");
    let name=element.name.as_str();
    // "Write it in the document" means the one place that takes text.
    let general=only_field&&element.sort==Sort::Field&&means_document(&intent);
    let named=!name.is_empty()&&wording::names(&intent,name);
    let act=match what{
        Do::Set(text)|Do::Append(text)=>Act{kind:Kind::Put,label:name,value:Some(text)},
        Do::Choose(option)|Do::Swap(_,option)=>Act{kind:Kind::Put,label:name,value:Some(option)},
        Do::Turn(true) if element.sort==Sort::Item=>Act{kind:Kind::Pick,label:name,value:None},
        Do::Press if matches!(element.sort,Sort::Link|Sort::Menu|Sort::Item)=>Act{kind:Kind::Pick,label:name,value:None},
        Do::Turn(on)=>Act{kind:Kind::State(*on),label:name,value:None},
        Do::Press|Do::Enter=>Act{kind:Kind::Press,label:name,value:None},
    };
    // Later words may correct earlier ones, so each is read by itself and the
    // latest one that names the control decides.
    if let Some((index,latest))=said.iter().enumerate().rev().find(|(_,text)|
        (named&&wording::names(text,name))||(general&&means_document(text))){
        if let Some(reason)=wording::forbids(latest,&act){return Permit::No(reason);}
        // After a correction names this field, its latest words supersede
        // earlier literal consent. A composed value can still be reviewed.
        if index>0{
            if let Do::Set(value)|Do::Append(value)|Do::Choose(value)|Do::Swap(_,value)=what{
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
        return Permit::Ask("part of your request limits or conditions what may be done, so please confirm".into());
    }
    let spoken=words_of(&intent);
    let narrowed=spoken.windows(2).any(|pair|matches!((pair[0].as_str(),pair[1].as_str()),("anything"|"nothing"|"any"|"no","else"|"other")))
        ||spoken.iter().any(|word|word=="only");
    let named=named||general;
    let known=named||earlier.contains(&element.key);
    if narrowed&&!known&&!matches!(what,Do::Press|Do::Enter){return Permit::Ask("you limited the task, and did not mention this control".into());}
    // Showing a menu changes nothing. Whatever is in it is judged by itself.
    if *what==Do::Press&&element.open.is_some()&&(known||!narrowed){return Permit::Go;}
    if element.partial&&matches!(what,Do::Set(_)|Do::Append(_)|Do::Swap(..)){return Permit::No("this text is too long to be read completely, so it is not changed".into());}
    let picks=*what==Do::Press||element.sort==Sort::Item;
    if let Some(reason)=unsure.as_ref().filter(|_|picks||matches!(what,Do::Choose(_))){return Permit::Ask(format!("{reason}, so please confirm that this is the one"));}
    let parts=parts_of(name);
    let moves=matches!(element.sort,Sort::Button|Sort::Link)&&!parts.is_empty()&&parts.iter().all(|word|MOVING.contains(&word.as_str()));
    let searches=matches!(what,Do::Set(_)|Do::Append(_))&&parts.iter().any(|word|matches!(word.as_str(),"search"|"find"|"filter"));
    if *what==Do::Enter{
        // Searching and going to an address are ordinary. Anywhere else Enter may send.
        let looks=parts.iter().any(|word|matches!(word.as_str(),"search"|"find"|"filter"|"address"|"url"));
        let text=element.value.as_deref().unwrap_or_default().trim();
        return if grave||narrowed&&!known{Permit::Ask("this may answer or send something".into())}
            else if !looks{Permit::Ask("pressing Enter here may send or submit this".into())}
            else if own_words(&intent,text){Permit::Go}
            else{Permit::Ask("this text is not in your words, and pressing Enter sends it".into())};
    }
    if system&&!(picks&&(matches!(element.sort,Sort::Item|Sort::Link)||moves)||searches){return Permit::Ask("this may change a system setting".into());}
    match what{
        _ if picks=>{
            let sign=!name.is_empty()&&name.chars().count()<=2&&name.chars().all(|c|"+-−–*/÷=%.,()[]<>^√±".contains(c)||sums&&matches!(c,'×'|'x'|'X'));
            if parts.is_empty()&&!sign{return Permit::Ask("this button has no readable name".into());}
            if parts.iter().any(|word|WEIGHTY.contains(&word.as_str()))&&!(named&&parts.iter().all(|word|SAID.contains(&word.as_str())||!WEIGHTY.contains(&word.as_str()))){
                return Permit::Ask("this may send, spend, submit, close or remove something".into());
            }
            if grave&&parts.iter().any(|word|AGREEING.contains(&word.as_str())){return Permit::Ask("this answers a question that matters".into());}
            if *what==Do::Press&&element.sort==Sort::Item&&starts_program(element){return Permit::Ask("this may start a program".into());}
            if !named&&name.chars().any(|c|c.is_alphabetic()&&!c.is_ascii()){return Permit::Ask("you did not mention this, and its name cannot be judged".into());}
            // The instruction covers the ordinary steps that it takes. If it was limited,
            // only what it names and what merely moves around is covered.
            if known||!narrowed||moves{Permit::Go}
            else{Permit::Ask("you limited the task, and did not mention this".into())}
        }
        Do::Set(text)=>{
            let current=element.value.as_deref().unwrap_or_default().trim();
            if truncated{return Permit::No("this would replace a long text that was only partly read. Use replace or append instead".into());}
            if !current.is_empty()&&!named&&!own&&!text.contains(current){return Permit::Ask("this replaces text you did not mention".into());}
            if named&&!own&&!current.is_empty()&&wording::adds(&intent,name)&&!text.contains(current){return Permit::Ask("you asked to add, and this replaces what is there".into());}
            if text.is_empty()&&!words_of(&intent).iter().any(|word|matches!(word.as_str(),"clear"|"empty"|"erase"|"blank"|"delete"|"remove")){return Permit::Ask("this empties the field".into());}
            // On a public site a field can be read by its owner as it is typed.
            if public&&!wording::states(&intent,text){return Permit::Ask("this text is not in your words, and the site can read it".into());}
            // An empty field is there to be filled in.
            if !known&&!only_field&&!current.is_empty()&&!own&&!wording::states(&intent,text){return Permit::Ask("you mentioned neither this field nor this text".into());}
            Permit::Go
        }
        Do::Append(text)=>if public&&!wording::states(&intent,text){Permit::Ask("this text is not in your words, and the site can read it".into())}
            else if !known&&!only_field&&!own&&!element.value.as_deref().unwrap_or_default().trim().is_empty(){Permit::Ask("you did not mention this field".into())}else{Permit::Go},
        Do::Swap(old,new)=>if !known&&!only_field{Permit::Ask("you did not mention this field".into())}
            else if new.is_empty()&&!words_of(&intent).iter().any(|word|matches!(word.as_str(),"clear"|"empty"|"erase"|"blank"|"delete"|"remove"|"cut"|"drop")){Permit::Ask("this removes text".into())}
            else if public&&!wording::states(&intent,new){Permit::Ask("this text is not in your words, and the site can read it".into())}
            else if !own&&!wording::states(&intent,old)&&wording::adds(&intent,name){Permit::Ask("you asked to add, and this replaces what is there".into())}
            else{Permit::Go},
        // Many switches take effect at once.
        Do::Turn(_)=>if known{Permit::Go}else{Permit::Ask("you did not mention this switch".into())},
        Do::Choose(option)=>if known||wording::states(&intent,option)||wording::names(&intent,option){Permit::Go}else{Permit::Ask("you mentioned neither this list nor this choice".into())},
        Do::Press|Do::Enter=>Permit::Ask("this control is not known".into()),
    }
}
/// Whether a search or an address says nothing that the user did not say. The front
/// page of a site they named adds nothing; anything after its name could.
fn own_words(intent:&str,text:&str)->bool{
    if text.is_empty(){return false;}
    if wording::states(intent,text){return true;}
    let said=words_of(intent);
    let bare=text.strip_prefix("https://").or_else(||text.strip_prefix("http://")).unwrap_or(text).trim_end_matches('/');
    if bare!=text||bare.contains('.')&&!bare.contains(char::is_whitespace){
        let mut labels:Vec<&str>=bare.split('.').collect();
        if labels.first()==Some(&"www"){labels.remove(0);}
        return labels.len()==2&&labels[1].chars().all(|c|c.is_ascii_alphabetic())&&said.iter().any(|word|word==&labels[0].to_lowercase());
    }
    words_of(text).iter().all(|word|said.contains(word))
}

/// What the user said, and what of the screen the planner saw only in part.
struct Spoken<'a>{said:&'a [String],cut:&'a BTreeSet<usize>,condition_met:bool}

/// Judge one step on the screen as it is now.
fn judge(surface:&dyn Surface,session:&Session,spoken:&Spoken<'_>,screen:&[Element],live:&Element,what:&Do)->Permit{
    let said=spoken.said;
    let doubt=match what{
        Do::Choose(option)=>{
            let names:Vec<&str>=live.options.iter().map(String::as_str).collect();
            unsure(said,&names,option,names.iter().filter(|name|**name==option.as_str()).count().saturating_sub(1))
        }
        Do::Press|Do::Turn(true) if live.sort!=Sort::Switch=>{
            // A section the user named tells two equal names apart.
            let placed=!live.group.is_empty()&&wording::names(&said.join(". "),&live.group);
            let alike=|element:&&Element|element.sort==live.sort&&(!placed||element.group==live.group);
            let names:Vec<&str>=screen.iter().filter(alike).map(|element|element.name.as_str()).collect();
            let others=names.iter().filter(|name|**name==live.name).count().saturating_sub(1)+usize::from(live.twin);
            unsure(said,&names,&live.name,others)
        }
        _=>None,
    };
    let permission=permit(&Setting{said,public:surface.public(),truncated:spoken.cut.contains(&live.at),
        only_field:screen.iter().filter(|element|element.sort==Sort::Field).count()==1,
        own:live.value.as_deref().is_some_and(|value|session.written.get(&live.key).is_some_and(|written|same_text(written,value))),
        earlier:&session.allowed,condition_met:spoken.condition_met,grave:grave_question(screen,&surface.place()),
        sums:screen.iter().any(|element|element.sort==Sort::Button&&matches!(element.name.to_lowercase().as_str(),"="|"equals")),
        unsure:doubt,system:surface.system()},live,what);
    match (permission,surface.doubtful(live)){(Permit::Go,Some(reason))=>Permit::Ask(reason),(permission,_)=>permission}
}

/// What a proposed step means for this control, if it can do that.
fn meaning(step:&Step,target:&Element,said:&[String])->Option<Do>{
    Some(match (step.verb,target.sort,step.text.clone()){
        (Verb::Replace,Sort::Field,Some(text))=>Do::Swap(step.old.clone().unwrap_or_default(),text),
        (Verb::On,Sort::Item,_)=>Do::Turn(true),
        (Verb::Press,Sort::Item,_) if target.on.is_some()&&!said.iter().any(|text|wants_open(text))=>Do::Turn(true),
        (Verb::Press,Sort::Link|Sort::Menu|Sort::Item,_)=>Do::Press,
        (Verb::Set,Sort::Field,Some(text))=>Do::Set(text),
        (Verb::Append,Sort::Field,Some(text)) if !text.is_empty()=>Do::Append(text),
        (Verb::Choose,Sort::Choice,Some(text))=>Do::Choose(text),
        (Verb::On,Sort::Switch,_)=>Do::Turn(true),
        // Pressing something that is off can only mean one thing. Off is never guessed.
        (Verb::Press,Sort::Switch,_) if target.on==Some(false)=>Do::Turn(true),
        (Verb::Off,Sort::Switch,_)=>Do::Turn(false),
        (Verb::Press,Sort::Button,_)=>Do::Press,
        (Verb::Enter,Sort::Field,_)=>Do::Enter,
        _=>return None,
    })
}

/// What can be done with an element, for a planner that asked for something else.
fn usable(element:&Element)->&'static str{
    match (element.sort,element.on){
        (Sort::Text,_)=>"It only shows text, which you can already read. To use it elsewhere, copy it into keep",
        (Sort::Field,_)=>"It takes set, append, replace, find and enter",
        (Sort::Switch,Some(true))=>"It is already on or selected. It only takes off",
        (Sort::Switch,_)=>"It takes on and off",
        (Sort::Item,_)=>"It takes on to select it and press to open it",
        (Sort::Choice,_)=>"It takes choose with one of its options, or press to read them",
        (Sort::Area,_)=>"It only takes find",
        _=>"It only takes press",
    }
}

fn describe(element:&Element,what:&Do)->String{
    let name=if element.name.is_empty(){"an unnamed control"}else{&element.name};
    match what{
        Do::Set(text)=>format!("put {text:?} in {name:?}"),
        Do::Append(text)=>format!("add {text:?} to {name:?}"),
        Do::Swap(old,new)=>format!("replace {old:?} with {new:?} in {name:?}"),
        Do::Choose(text)=>format!("choose {text:?} in {name:?}"),
        Do::Turn(true) if element.sort==Sort::Item=>format!("select {name:?}"),
        Do::Turn(on)=>format!("turn {name:?} {}",if *on{"on"}else{"off"}),
        Do::Press=>format!("press {name:?}"),
        Do::Enter if element.name.is_empty()||secret(&element.name)=>format!("press Enter in {name:?}"),
        Do::Enter=>format!("press Enter in {name:?} with {:?}",element.value.as_deref().unwrap_or_default().chars().take(200).collect::<String>()),
    }
}

/// What the screen shows, to tell whether a press did anything.
fn picture(screen:&[Element])->Vec<(&str,&str,Option<&str>,Option<bool>,Option<bool>)>{
    screen.iter().map(|element|(element.key.as_str(),element.name.as_str(),element.value.as_deref(),element.on,element.open)).collect()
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
        Do::Swap(old,new)=>now.is_some_and(|now|now.value.as_deref().is_some_and(|value|swapped(element.value.as_deref().unwrap_or_default(),old,new).is_ok_and(|wanted|same_text(value,&wanted)))),
        // Selecting an entry often shows it at once, in place of the list.
        Do::Turn(true) if element.sort==Sort::Item&&now.is_none()=>!before.is_empty()&&picture(before)!=picture(after),
        Do::Turn(on)=>now.is_some_and(|now|now.on==Some(*on)),
        Do::Choose(text)=>now.is_some_and(|now|now.value.as_deref().is_some_and(|value|value.eq_ignore_ascii_case(text))),
        Do::Press|Do::Enter=>picture(before)!=picture(after),
    };
    if seen{Effect::Seen}else{Effect::NotYet}
}
fn same_text(left:&str,right:&str)->bool{left.replace("\r\n","\n").replace('\r',"\n").trim_end_matches('\n')==right.replace("\r\n","\n").replace('\r',"\n").trim_end_matches('\n')}
pub(super) fn joined(current:&str,more:&str)->String{
    [current,more].concat()
}

/// Put one text in place of another that stands in exactly one place.
pub(super) fn swapped(text:&str,old:&str,new:&str)->Result<String>{
    let found=text.match_indices(old).count();
    ensure!(!old.is_empty()&&found>0,"the text to replace is not there; copy it exactly");
    // Overlapping places count too: "aa" stands twice in "aaa".
    let first=text.find(old).unwrap_or_default();
    let next=first+text[first..].chars().next().map_or(1,char::len_utf8);
    ensure!(found==1&&!text[next..].contains(old),"the text to replace is there more than once; include more of the text around it");
    Ok(text.replacen(old,new,1))
}
/// A long text as shown: its start and end, and the part around what was looked for.
fn excerpt(value:&str,most:usize,sought:Option<&str>)->Option<(String,usize)>{
    let all:Vec<char>=value.chars().collect();
    if all.len()<=most{return None;}
    let tail=most/6;
    let around=sought.and_then(|sought|value.to_lowercase().find(&sought.to_lowercase()).and_then(|at|value.get(..at))).map(|before|before.chars().count());
    let mut parts=match around{
        Some(at)=>{let from=at.saturating_sub(most/3);vec![0..tail,from..(from+most*2/3),all.len()-tail..all.len()]}
        None=>vec![0..most-tail,all.len()-tail..all.len()],
    };
    for index in 1..parts.len(){let from=parts[index].start.max(parts[index-1].end).min(all.len());parts[index]=from..parts[index].end.clamp(from,all.len());}
    let shown:usize=parts.iter().map(ExactSizeIterator::len).sum();
    let mut text=String::new();
    let mut end=0;
    for part in parts{
        if part.start>end{text.push_str(&format!("\n[… {} characters not shown …]\n",part.start-end));}
        end=end.max(part.end);
        text.extend(&all[part]);
    }
    Some((text,all.len()-shown))
}

/// Pressing an entry opens it. Unless the user asked for that, it is only selected.
fn wants_open(words:&str)->bool{
    words_of(words).iter().any(|word|matches!(word.as_str(),"open"|"opens"|"launch"|"start"|"run"|"play"|"view"|"show"|"read"|"see"|"enter"|"go"|"into"|"inside"|"visit"|"look"|"double"|"press"|"click"|"tap"|"follow"|"load"|"switch"|"edit"|"use"))
        ||["ఓపెన్","తెరు","తెరవ","చూపించ","చదువు"].iter().any(|part|words.contains(part))
}
/// The same press again, although each word of the request is already accounted
/// for and names this control once. Doing it again would only repeat it.
fn repeats(words:&str,element:&Element,performed:&[(Element,Do)])->bool{
    let (text,name)=(words_of(words),words_of(&element.name));
    !name.is_empty()&&text.windows(name.len()).filter(|part|*part==name.as_slice()).count()==1
        &&performed.iter().any(|(done,what)|*what==Do::Press&&done.name==element.name)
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
    /// Programs that may be read and used in this session.
    entered:BTreeSet<String>,
    /// Windows used in this session, all of them allowed, oldest first.
    windows:Vec<(u64,String)>,
    /// What Live last put in each field.
    written:std::collections::BTreeMap<String,String>,
    /// The last instructions and what was done for each, newest last.
    past:Vec<Past>,planner:Option<worker::LivePlanner>}

struct Past{said:String,did:Vec<String>,changes:Vec<(Element,Do)>}
impl Session{
    fn remember(&mut self,said:String,did:Vec<String>,changes:Vec<(Element,Do)>){
        self.past.push(Past{said,did,changes});
        if self.past.len()>4{self.past.remove(0);}
    }
}

/// The words with everything that only makes them polite left out.
fn bare(words:&str)->String{
    words.to_lowercase().replace(['\u{200c}','\u{200d}'],"").split(|c:char|c.is_whitespace()||matches!(c,','|'.'|'!'|'?')).filter(|word|!word.is_empty()&&!matches!(*word,
        "no"|"ok"|"okay"|"please"|"now"|"just"|"can"|"could"|"you"|"wait"|"actually"|"opendive"|"oh"|"sorry")).collect::<Vec<_>>().join(" ")
}
/// The whole request is to take back what was just done. "Undo the bold" is not.
fn undoes(words:&str)->bool{
    matches!(bare(words).as_str(),"undo"|"undo that"|"undo it"|"undo this"|"undo last"|"undo the last one"|"undo the last change"|"undo the last step"|"undo your last change"|"undo what did"|"undo all"|"undo all of it"|"undo all of that"|"undo everything"
        |"revert"|"revert that"|"revert it"|"reverse that"|"take that back"|"take it back"|"put it back"|"put that back"|"change it back"|"change that back"|"put it back how it was"|"put it back the way it was"
        |"undo chey"|"undo cheyyi"|"undo cheyi"|"undo cheyandi"|"adi undo cheyyi"|"adi undo chey"|"అన్డూ"|"అన్డూ చెయ్"|"అన్డూ చెయ్యి"|"అన్డూ చేయి"|"అన్డూ చేయండి"|"అది అన్డూ చెయ్"|"అది అన్డూ చెయ్యి")
}
/// "Do the same in Excel" asks for what the earlier words said.
fn repeats_earlier(words:&str)->bool{
    words_of(words).iter().any(|word|matches!(word.as_str(),"same"|"again"|"likewise"|"repeat"|"malli"|"ade"|"adhe"))||["అదే","మళ్ళీ","మళ్లీ"].iter().any(|part|words.contains(part))
}
/// These words cannot be understood without what came before.
fn points_back(words:&str)->bool{
    repeats_earlier(words)||words_of(words).iter().any(|word|matches!(word.as_str(),"that"|"it"|"this"|"them"|"those"|"these"|"also"|"too"|"more"|"previous"|"last"|"earlier"|"before"|"instead"|"another"|"undo"|"back"|"continue"|"adi"|"idi"|"daanni"|"kuda"|"kooda"))
        ||["అది","దాన్ని","దాని","కూడా","ఇది"].iter().any(|part|words.contains(part))
}

/// The changes that should still stand: every press, every addition, and the last
/// value given to each control.
fn standing(performed:&[(Element,Do)])->Vec<(Element,Do)>{
    let mut standing:Vec<(Element,Do)>=vec![];
    for (element,what) in performed{
        if matches!(what,Do::Set(_)|Do::Turn(_)|Do::Choose(_)){standing.retain(|(other,done)|other.key!=element.key||matches!(done,Do::Press));}
        standing.push((element.clone(),what.clone()));
    }
    standing
}

/// How far the user's own words are accounted for by these changes and answers.
fn reading(words:&str,standing:&[(Element,Do)],answers:&[&Element],screen:&[Element],place:&str)->Option<Reading>{
    // The list around a chosen entry is where it is, not something left undone.
    let homes:Vec<&str>=standing.iter().filter(|(element,_)|element.sort==Sort::Item).map(|(element,_)|element.group.as_str()).collect();
    let live:Vec<&str>=screen.iter().filter(|element|element.sort!=Sort::Text&&!(element.sort==Sort::Area&&homes.contains(&element.name.as_str()))).map(|element|element.name.as_str()).filter(|name|!name.is_empty()).collect();
    let fields=screen.iter().filter(|other|other.sort==Sort::Field).count();
    let mut acts:Vec<Act<'_>>=standing.iter()
        // A menu that was only opened on the way needs no words of its own.
        .filter(|(element,what)|!(*what==Do::Press&&element.open.is_some()&&!wording::names(words,&element.name)))
        .flat_map(|(element,what)|{
        // The only text area is what "the document" means, whatever its own name.
        let alone=element.sort==Sort::Field&&!wording::names(words,&element.name)&&fields==1;
        let label=wording::document_word(words).filter(|_|alone).unwrap_or(&element.name);
        let picks=matches!(element.sort,Sort::Link|Sort::Menu|Sort::Item);
        if let Do::Swap(old,new)=what{return [old,new].into_iter().filter(|text|!text.is_empty()).map(|text|Act{kind:Kind::Edit,label,value:Some(text)}).collect::<Vec<_>>();}
        vec![match what{
            // "high" is how the user may write the choice "High".
            Do::Choose(text)=>Act{kind:Kind::Put,label,value:Some(words.to_ascii_lowercase().find(&text.to_ascii_lowercase()).and_then(|at|words.get(at..at+text.len())).unwrap_or(text))},
            Do::Set(text)|Do::Swap(_,text)=>Act{kind:Kind::Put,label,value:Some(text)},
            // The space or line break that joins an addition is not a stated word.
            Do::Append(text)=>Act{kind:Kind::Put,label,value:Some(text.trim())},
            Do::Turn(_)|Do::Press if picks=>Act{kind:Kind::Pick,label,value:None},
            Do::Turn(on)=>Act{kind:Kind::State(*on),label,value:None},
            Do::Press|Do::Enter=>Act{kind:Kind::Press,label,value:None},
        }]
    }).collect();
    acts.extend(answers.iter().map(|element|Act{kind:Kind::Read,label:&element.name,value:None}));
    if acts.is_empty(){return None;}
    let mut context=vec![place,"window","page","app","document"];
    // "In Reports" says where the entry is.
    context.extend(homes);
    // "A new line" was asked for and really added. Without the break it stays open.
    if standing.iter().any(|(_,what)|matches!(what,Do::Append(text) if text.starts_with(['\n','\r']))){context.push("line");}
    Some(wording::account(words,&acts,&live,&context))
}

/// Turn pages of one area until something with this text comes into view.
fn seek(surface:&mut dyn Surface,screen:&mut Vec<Element>,area:&Element,text:&str,cancel:&Cancel)->Result<bool>{
    let wanted=text.trim().to_lowercase();
    let shows=|screen:&[Element]|!wanted.is_empty()&&screen.iter().any(|element|element.sort!=Sort::Area&&
        (element.name.to_lowercase().contains(&wanted)||element.value.as_ref().is_some_and(|value|value.to_lowercase().contains(&wanted))));
    if shows(screen){return Ok(true);}
    let mut pages=0;
    // Down from here first, then up from there to the very start.
    for to in [Turn::Down,Turn::Up]{
        while pages<PAGES&&!inbox::waiting(){
            cancel.check()?;
            let Some(now)=screen.iter().find(|element|same(element,area)).cloned() else{return Ok(false);};
            let before=now.value.clone();
            surface.page(&now,to)?;
            pages+=1;
            let started=Instant::now();
            loop{
                std::thread::sleep(Duration::from_millis(30));
                *screen=surface.observe()?;
                if screen.iter().find(|element|same(element,area)).is_none_or(|element|element.value!=before)||started.elapsed()>Duration::from_millis(400){break;}
            }
            if shows(screen){
                // Rows can arrive a moment after the area has moved.
                std::thread::sleep(Duration::from_millis(60));
                *screen=surface.observe()?;
                if shows(screen){return Ok(true);}
            }
            if screen.iter().find(|element|same(element,area)).is_none_or(|element|element.value==before){break;}
        }
    }
    Ok(false)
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
            // A press often changes the screen in more than one step. Selecting an entry
            // makes what can be done with it available, and that takes a moment too.
            let selects=*what==Do::Turn(true)&&element.sort==Sort::Item;
            let least=Duration::from_millis(if selects{350}else{0});
            while (matches!(what,Do::Press)||selects)&&started.elapsed()<limit{
                std::thread::sleep(Duration::from_millis(40));
                let next=surface.observe()?;
                let quiet=picture(&next)==picture(&screen);
                screen=next;
                if quiet&&started.elapsed()>=least{break;}
            }
            return Ok((screen,Effect::Seen));
        }
        if started.elapsed()>=limit||inbox::waiting(){return Ok((screen,Effect::NotYet));}
        std::thread::sleep(Duration::from_millis(25));
    }
}

/// Carry out one spoken or typed instruction, and any corrections made on the way.
/// Take back the last changes, newest first, by putting each value back as it was. No
/// model takes part. What cannot be taken back, or was changed since, is said.
fn undo(surface:&mut dyn Surface,session:&mut Session,heard:Instant,strict:bool,cancel:&Cancel,objective:&Coordinator<'_>)->Result<()>{
    let mut clock=Clock{instruction:heard,first_action:None,to_action:vec![],model:vec![],observe:vec![],attempts:0,waited:Duration::ZERO,tokens:Some((0,0))};
    while session.past.last().is_some_and(|past|past.changes.is_empty()){session.past.pop();}
    let Some(past)=session.past.pop() else{
        println!("{}",json!({"event":"live_finished","say":"There is nothing to undo here.","matched_request":false,"answered":false,"steps":0,"questions_asked":0,"model_calls":0,"elapsed_ms":heard.elapsed().as_millis()}));
        return Ok(());
    };
    let (mut back,mut cannot,mut asked)=(vec![],vec![],0usize);
    for (element,what) in past.changes.iter().rev(){
        cancel.check()?;
        if inbox::waiting(){break;}
        let name=if element.name.is_empty(){"an unnamed control"}else{&element.name};
        let restore=match what{
            Do::Set(_)|Do::Append(_)|Do::Swap(..) if !element.partial=>element.value.clone().map(Do::Set),
            Do::Turn(on) if element.sort==Sort::Switch&&element.on==Some(!on)=>Some(Do::Turn(!on)),
            Do::Choose(_)=>element.value.clone().filter(|value|!value.trim().is_empty()).map(Do::Choose),
            _=>None,
        };
        // Choosing an entry or opening a menu changed nothing that has to be taken back.
        if matches!(what,Do::Turn(_)) && element.sort==Sort::Item||*what==Do::Press&&element.open.is_some(){continue;}
        let Some(restore)=restore else{cannot.push(format!("{} cannot be undone from here",describe(element,what)));continue;};
        if !surface.revisit(element)?{cannot.push(format!("the window with {name:?} is no longer open"));continue;}
        let screen=surface.observe()?;
        objective.observe();
        let Some(live)=screen.iter().find(|other|same(other,element)).cloned() else{cannot.push(format!("{name:?} is no longer on screen"));continue;};
        if effect(&[],&screen,element,what)==Effect::NotYet{cannot.push(format!("{name:?} was changed since, so it was left as it is"));continue;}
        if effect(&[],&screen,&live,&restore)==Effect::Seen{continue;}
        let shown=if private(&screen,&live)&&matches!(restore,Do::Set(_)){format!("put back what {name:?} held before")}else{describe(&live,&restore)};
        if strict{
            asked+=1;
            if let Err(error)=objective.session().approve(&format!("Live wants to {shown}. Allow it? Reason for asking: strict confirmation is active. {}",crate::approval::display_json(&json!({"where":surface.place(),"now":shown_value(&screen,&live)}))?)){
                cancel.check()?;
                if inbox::waiting(){break;}
                if !error.to_string().contains("declined"){return Err(error);}
                cannot.push("you declined a step".into());break;
            }
        }
        let slot=objective.require(Criterion::ObservedOutcome);
        objective.dispatch_mutation()?;
        clock.first_action.get_or_insert_with(||heard.elapsed().as_micros());
        println!("{}",json!({"event":"live_doing","step":shown}));
        let result=surface.act(&live,&restore);
        cancel.check()?;
        let (_,seen)=watch(surface,&screen,&live,&restore,cancel,&mut clock)?;
        println!("{}",json!({"event":"live_step","step":shown,"seen":seen==Effect::Seen,"problem":result.as_ref().err().map(|error|error.to_string())}));
        if seen==Effect::Seen{
            objective.verify_mutation();objective.verify(slot);
            if matches!(restore,Do::Set(_)){session.written.remove(&live.key);}
            back.push(name.to_owned());
        }else{objective.accept_unclear();cannot.push(format!("{name:?} did not visibly change back"));}
    }
    back.dedup();
    let all=cannot.is_empty()&&!back.is_empty()&&!inbox::waiting();
    if all{objective.accept_original();}
    let mut say=if back.is_empty(){"Nothing was put back.".to_owned()}else{format!("Put back as before: {}.",back.join(", "))};
    if !cannot.is_empty(){say.push_str(&format!(" Not undone: {}.",cannot.join("; ")));}
    println!("{}",json!({"event":"live_finished","say":say,"matched_request":all,"answered":false,"undone":back.len(),"changes_checked":cannot.is_empty(),"steps":back.len(),"questions_asked":asked,
        "first_action_ms":clock.first_action.map(|us|us/1000),"look_ms":median(&clock.observe).map(|us|us/1000),"model_calls":0,"model_attempts":0,"input_tokens":0,"output_tokens":0,"elapsed_ms":heard.elapsed().as_millis()}));
    Ok(())
}

fn pursue(surface:&mut dyn Surface,session:&mut Session,first:String,heard:Instant,request:&LiveRequest,cancel:&Cancel,objective:&Coordinator<'_>)->Result<()>{
    let (task,strict)=(objective.session(),request.strict);
    if undoes(&first){return undo(surface,session,heard,strict,cancel,objective);}
    // "The same again" means the words it points to, also for what may be done.
    let earlier=session.past.last().filter(|_|repeats_earlier(&first)).map(|past|past.said.clone());
    let before:Vec<Before>=if points_back(&first){session.past.iter().rev().take(2).rev().map(|past|Before{said:past.said.chars().take(600).collect(),did:past.did.iter().take(12).cloned().collect()}).collect()}else{vec![]};
    let mut kept:Vec<String>=vec![];
    let mut said=vec![first];
    let mut clock=Clock{instruction:heard,first_action:None,to_action:vec![],model:vec![],observe:vec![],attempts:0,waited:Duration::ZERO,tokens:Some((0,0))};
    let (mut history,mut note):(Vec<String>,Option<String>)=(vec![],None);
    let mut performed:Vec<(Element,Do)>=vec![];
    // What was asked for and already so. It counts as done, but there is nothing to undo.
    let mut settled:Vec<(Element,Do)>=vec![];
    let mut unclear:Vec<String>=vec![];
    let (mut opened,mut respelled,mut looked_again)=(false,false,false);
    let (mut unusable,mut misread):(Option<String>,_)=(None,0);
    let (mut condition_met,mut repairs,mut asked,mut idles)=(false,0u8,0usize,0u8);
    let mut refused=BTreeSet::new();
    // What was looked for inside a long text, by control.
    let mut sought=std::collections::BTreeMap::<String,String>::new();
    // Menus opened since the last other step, in order.
    let mut trail:Vec<Element>=vec![];
    surface.focus(&said.join(". "));
    let mut screen=surface.observe()?;
    objective.observe();
    let (model_note,answers)=loop{
        cancel.check()?;
        if let Some((text,at))=inbox::take(){
            println!("{}",json!({"event":"live_corrected","after_ms":at.elapsed().as_millis()}));
            if undoes(&text){
                session.remember(said.join(". "),vec![],performed);
                return undo(surface,session,at,strict,cancel,objective);
            }
            said.push(text);
            ensure!(said.len()<=16,"too many corrections to one instruction; start a new one");
            (note,repairs,condition_met)=(None,0,false);
            refused.clear();
            surface.focus(&said.join(". "));
            screen=surface.observe()?;
        }
        // Nothing of a program is sent anywhere before it was allowed.
        match admit(surface,session,task,request){
            Ok(())=>{}
            Err(_) if cancel.check().is_ok()&&inbox::waiting()=>continue,
            Err(error) if cancel.check().is_ok()&&error.is::<NotAllowed>()=>{asked+=1;break (Some(error.to_string()),vec![]);}
            Err(error)=>return Err(error),
        }
        let here=surface.title();
        if let Some((handle,title))=&here{
            match session.windows.iter_mut().find(|(known,_)|known==handle){Some(known)=>known.1=title.clone(),None=>session.windows.push((*handle,title.clone()))}
            if session.windows.len()>6{session.windows.remove(0);}
        }
        let observed=Instant::now();
        let meant:Vec<String>=match &earlier{Some(words)=>said.iter().enumerate().map(|(index,text)|if index==0{format!("{words}. {text}")}else{text.clone()}).collect(),None=>said.clone()};
        let intent=meant.join(". ");
        let picked=pick(&screen,&intent);
        let mut cut=BTreeSet::new();
        let query=LiveQuery{said:said.clone(),place:surface.place(),can_open_apps:surface.can_open(),can_look:surface.can_spot(),finished_steps:history.iter().rev().take(10).rev().cloned().collect(),note:note.take().or_else(||wording::spoken_script(&said.join(" ")).then(||"The words were spoken. English words and names in them are written in Telugu letters. Type and open those in English letters.".into())),
            before:before.clone(),kept:kept.clone(),
            other_windows:session.windows.iter().filter(|(handle,_)|here.as_ref().is_some_and(|(here,_)|here!=handle)).map(|(_,title)|title.clone()).collect(),
            screen:picked.iter().enumerate().map(|(index,&at)|{
                let element=&screen[at];
                let mut hidden=None;
                let private=private(&screen,element);
                let value=element.value.clone().filter(|_|!private).map(|value|{
                    let most=if element.sort==Sort::Field{SHOWN_FIELD}else{SHOWN};
                    match excerpt(&value,most,sought.get(&element.key).map(String::as_str)){
                        Some((part,left))=>{cut.insert(at);hidden=Some(left);part}
                        None=>value,
                    }
                });
                Shown{n:index+1,sort:element.sort,name:element.name.clone(),section:element.group.clone(),value,on:element.on,options:element.options.iter().take(40).cloned().collect(),open:element.open,hidden,private:private&&element.value.as_deref().is_some_and(|value|!value.is_empty())}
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
                    misread+=1;
                    if !invalid||misread>3{return Err(error);}
                    unusable=Some(error.to_string());
                    break Some(LiveReply{say:None,..Default::default()});
                }
            }
        };
        let Some(reply)=reply else{continue;};
        let reply=reply.next_steps(|n|n.checked_sub(1).and_then(|index|picked.get(index)).is_some_and(|&at|screen[at].sort==Sort::Field&&wording::names(&intent,&screen[at].name)));
        if reply.acts.is_empty()&&reply.open.is_none()&&reply.look.is_none()&&!reply.done{
            let why=unusable.take().map(|why|format!(" ({})",why.chars().take(200).collect::<String>())).unwrap_or_default();
            note=Some(format!("Your last reply was not usable{why}. Return exactly one JSON object: acts is a list of at most three actions, and done is true or false."));
            continue;
        }
        if let Some(text)=reply.keep.as_ref().filter(|text|!text.trim().is_empty()&&!kept.contains(text)){
            kept.push(text.clone());
            while kept.iter().map(String::len).sum::<usize>()>6000{kept.remove(0);}
        }
        if let Some(words)=reply.look.as_ref().filter(|_|reply.acts.is_empty()&&reply.open.is_none()){
            // Only what the user named is looked for, so that nothing on screen can steer it.
            if !surface.can_spot()||!wording::names(&intent,words){repairs+=1;ensure!(repairs<=6,"the planner kept looking for things that were not asked for");note=Some(format!("{words:?} is not looked for in a picture. Use what is listed, or finish."));continue;}
            let questions=std::cell::Cell::new(0);
            let found=surface.spot_words(words,&|prompt|{questions.set(questions.get()+1);task.approve(prompt)});
            asked+=questions.get();
            let found=match found{
                Ok(found)=>found,
                Err(error)=>{
                    cancel.check()?;
                    if inbox::waiting(){continue;}
                    if !error.to_string().contains("declined"){return Err(error);}
                    break (Some("You declined a step, so that part was not done.".into()),vec![]);
                }
            };
            cancel.check()?;
            println!("{}",json!({"event":"live_looked_for","text":words,"in":"a picture","found":found.is_ok(),"problem":found.as_ref().err().map(|error|error.to_string())}));
            match found{
                Ok(())=>note=Some(format!("{words:?} was found in a picture and is now listed as a button.")),
                Err(error)=>{repairs+=2;ensure!(repairs<=6,"{words} could not be found: {error}");note=Some(format!("{words:?}: {error}"));}
            }
            screen=surface.observe()?;
            continue;
        }
        if let Some(name)=&reply.open{
            ensure!(surface.can_open(),"opening applications is unavailable here");
            let opening=Act{kind:Kind::Press,label:name,value:None};
            if let Some(reason)=meant.iter().rev().find(|text|wording::names(text,name)).and_then(|text|wording::forbids(text,&opening)){
                repairs+=1;ensure!(repairs<=3,"{name} may not be opened: {reason}");
                note=Some(format!("Refused to open {name}: {reason}."));continue;
            }
            // Going back to a window that is already in use needs no new permission.
            let covered=surface.knows(name)||wording::names(&intent,name)&&!weighty(name)&&(condition_met||!wording::conditional(&intent));
            if !covered&&!strict{
                asked+=1;
                if let Err(error)=task.approve(&format!("Live wants to open {name:?}. Allow it? Reason for asking: {}.",if weighty(name){"this may remove or change something"}else{"you did not mention this application"})){
                    cancel.check()?;
                    if inbox::waiting(){continue;}
                    if !error.to_string().contains("declined"){return Err(error);}
                    break (Some("You declined a step, so that part was not done.".into()),vec![]);
                }
            }
            let ask=|prompt:&str|if !strict{Ok(())}else{task.approve(prompt)};
            match surface.open(name,&ask){
                Ok(())=>{println!("{}",json!({"event":"live_opened","name":name}));history.push(format!("opened {name}"));opened=true;}
                Err(error) if error.is::<Several>()=>{cancel.check()?;break (Some(error.to_string()),vec![]);}
                Err(error)=>{cancel.check()?;repairs+=1;ensure!(repairs<=3,"{name} could not be opened: {error}");note=Some(format!("Could not open {name}: {error}"));}
            }
            clock.first_action.get_or_insert_with(||clock.instruction.elapsed().as_micros());
            screen=surface.observe()?;
            // Some programs describe their content only after they were asked once.
            if !session.windows.iter().any(|(handle,_)|surface.title().is_some_and(|(here,_)|here==*handle)){
                let first=screen.len();
                for _ in 0..4{
                    std::thread::sleep(Duration::from_millis(250));
                    cancel.check()?;
                    let before=screen.len();
                    screen=surface.observe()?;
                    if screen.len()>first&&screen.len()==before{break;}
                }
            }
            continue;
        }
        if reply.done&&reply.acts.is_empty(){
            // More may have appeared while the planner was thinking. It gets one more look.
            if !looked_again&&performed.is_empty()&&settled.is_empty(){
                looked_again=true;
                let now=surface.observe()?;
                let more=now.len()>screen.len();
                screen=now;
                if more{note=Some("More has appeared on the screen since your last reply. Look again.".into());continue;}
            }
            let picked:Vec<Element>=reply.from.iter().filter_map(|n|n.checked_sub(1).and_then(|index|picked.get(index))).map(|&at|screen[at].clone()).collect();
            break (reply.say.clone(),picked);
        }
        let (mut first_in_reply,mut complete)=(true,false);
        let (mut idle,mut declined)=(true,false);
        // Steps of this reply that were allowed together with an earlier one of it.
        let mut agreed:Vec<(Element,Do)>=vec![];
        let targets:Vec<Option<Element>>=reply.acts.iter().map(|step|step.n.checked_sub(1).and_then(|index|picked.get(index)).map(|&at|screen[at].clone())).collect();
        for (at_step,(step,target)) in reply.acts.iter().zip(targets.iter().cloned()).enumerate(){
            if inbox::waiting(){break;}
            let Some(target)=target else{note=Some(format!("There is no element {}.",step.n));repairs+=1;break;};
            if let (Verb::Find,Sort::Area|Sort::Field,Some(text))=(step.verb,target.sort,step.text.as_ref().filter(|text|!text.trim().is_empty())){
                let place=if target.name.is_empty(){"this area"}else{&target.name};
                let found=if target.sort==Sort::Field{
                    sought.insert(target.key.clone(),text.trim().to_owned());
                    target.value.as_ref().is_some_and(|value|value.to_lowercase().contains(&text.trim().to_lowercase()))
                }else{seek(surface,&mut screen,&target,text,cancel)?};
                println!("{}",json!({"event":"live_looked_for","text":text,"in":place,"found":found}));
                note=Some(if found{format!("{text:?} is now shown in {place}.")}else{format!("{text:?} was not found in {place}.")});
                if !found{repairs+=1;}
                break;
            }
            if target.sort==Sort::Choice{
                // The choices are always read again, right before one is taken.
                let options=match surface.choices(&target){
                    Ok(options)=>options,
                    Err(error)=>{cancel.check()?;repairs+=1;note=Some(format!("The choices of {:?} could not be read: {error}.",target.name));screen=surface.observe()?;break;}
                };
                screen=surface.observe()?;
                if let Some(element)=screen.iter_mut().find(|element|same(element,&target)){element.options=options.clone();}
                let wanted=step.text.as_deref().unwrap_or_default().trim();
                if step.verb!=Verb::Choose||!options.iter().any(|option|option.eq_ignore_ascii_case(wanted)){
                    if step.verb==Verb::Choose{repairs+=1;}
                    history.push(format!("read the choices of {:?}",target.name));
                    note=Some(format!("{:?} offers: {}.",target.name,options.iter().take(40).map(|option|format!("{option:?}")).collect::<Vec<_>>().join(", ")));
                    break;
                }
            }
            let Some(what)=meaning(step,&target,&meant) else{note=Some(format!("Element {} cannot do that. {}.",step.n,usable(&target)));repairs+=1;break;};
            let shown=describe(&target,&what);
            // Find the same control in the latest look. Never act on a leftover.
            let Some(live)=screen.iter().find(|element|same(element,&target)).cloned() else{
                note=Some(format!("The control for \"{shown}\" is no longer there."));break;
            };
            // Use the choice as the list spells it.
            let what=match what{Do::Choose(text)=>Do::Choose(live.options.iter().find(|option|**option==text).or_else(||live.options.iter().find(|option|option.eq_ignore_ascii_case(&text))).cloned().unwrap_or(text)),other=>other};
            if let Do::Swap(old,new)=&what{
                if private(&screen,&live){note=Some(format!("What {:?} holds is private. It can only be set as a whole.",live.name));repairs+=1;break;}
                if let Err(error)=swapped(live.value.as_deref().unwrap_or_default(),old,new){note=Some(format!("Could not {shown}: {error}."));repairs+=1;break;}
            }
            if what==Do::Press&&said.len()==1&&unclear.is_empty()&&repeats(&said[0],&live,&performed)
                &&reading(&said[0],&standing(&[settled.as_slice(),performed.as_slice()].concat()),&[],&screen,&surface.place())==Some(Reading::Full){complete=true;break;}
            if what==Do::Press&&live.open==Some(true){note=Some(format!("{:?} is already open. Choose one of its items.",live.name));repairs+=1;break;}
            if effect(&[],&screen,&live,&what)==Effect::Seen&&!matches!(what,Do::Press|Do::Enter|Do::Append(_)|Do::Swap(..)){history.push(format!("{shown}: already so"));
                if !performed.iter().any(|(done,was)|done.key==live.key&&*was==what){settled.push((live,what));}
                continue;
            }
            if let Do::Set(text)|Do::Append(text)|Do::Swap(_,text)=&what{if wording::spoken_script(text)&&wording::spoken_script(&said.join(" ")){
                // The same words are already there in English letters.
                if live.value.as_deref().is_some_and(|now|!wording::spoken_script(now)&&wording::sounds_like(text,now)){history.push(format!("{shown}: already so"));continue;}
                // Speech writes English words in Telugu letters. Asked once; Telugu text stays possible.
                if !respelled{respelled=true;(idle,idles)=(false,0);note=Some(format!("Not done yet: {text:?} is in Telugu letters because it was spoken. If these are English words or names, write them in English letters. If the user wants Telugu text, propose the same again."));break;}
            }}
            // No is an answer. The task ends there instead of looking for a way around it.
            // Only what the user named themself may still follow.
            let named=wording::names(&intent,&live.name)||matches!(&what,Do::Choose(option) if wording::names(&intent,option));
            if refused.contains(&shown)||!refused.is_empty()&&!named&&!(live.sort==Sort::Menu&&live.open.is_some()){declined=true;break;}
            let again=matches!(what,Do::Press|Do::Enter)&&unclear.contains(&shown);
            let permission=if again{Permit::Ask("this was already pressed once with no visible result".into())}
                else if agreed.iter().any(|(element,was)|same(element,&live)&&element.value==live.value&&element.on==live.on&&*was==what){Permit::Go}
                else{judge(surface,session,&Spoken{said:&meant,cut:&cut,condition_met},&screen,&live,&what)};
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
                    // What else this reply needs an answer for is asked in the same question.
                    let mut also=vec![];
                    for (step,target) in reply.acts.iter().zip(&targets).skip(at_step+1).filter(|_|!strict&&!again){
                        let Some((later,does))=target.as_ref().filter(|target|target.sort!=Sort::Choice).and_then(|target|screen.iter().find(|element|same(element,target)))
                            .and_then(|later|meaning(step,later,&meant).map(|does|(later.clone(),does))) else{break;};
                        let twice=does==Do::Press&&unclear.contains(&describe(&later,&does));
                        match judge(surface,session,&Spoken{said:&meant,cut:&cut,condition_met},&screen,&later,&does){
                            Permit::Ask(reason) if !twice=>also.push((later,does,reason)),
                            Permit::Go if !twice=>{}
                            _=>break,
                        }
                    }
                    let steps=std::iter::once(shown.clone()).chain(also.iter().map(|(element,does,_)|describe(element,does))).collect::<Vec<_>>();
                    let mut reasons=vec![reason];
                    for (_,_,reason) in &also{if !reasons.contains(reason){reasons.push(reason.clone());}}
                    let prompt=format!("Live wants to {}. Allow {}? Reason for asking: {}. {}",steps.join(", and then "),if also.is_empty(){"it"}else{"all of it"},reasons.join("; "),
                        crate::approval::display_json(&json!({"where":surface.place(),"section":live.group,"now":shown_value(&screen,&live)}))?);
                    match task.approve(&prompt){
                        Ok(())=>{
                            condition_met=true;
                            if !weighty(&live.name){session.allowed.insert(live.key.clone());}
                            agreed.extend(also.into_iter().map(|(element,does,_)|(element,does)));
                        }
                        Err(_) if cancel.check().is_ok()=>{
                            if inbox::waiting(){break;}
                            refused.extend(steps);
                            note=Some(format!("The user declined to {shown}. Do not propose it again."));
                            break;
                        }
                        Err(error)=>return Err(error),
                    }
                    // Time passed. Make sure the same control is still there, unchanged.
                    screen=surface.observe()?;
                    // Menus close when a question takes the keyboard. Open the same
                    // ones again; the answer was about this exact item in them.
                    if !screen.iter().any(|element|same(element,&live)){
                        for opener in &trail{
                            cancel.check()?;
                            let Some(now)=screen.iter().find(|element|same(element,opener)&&element.open==Some(false)).cloned() else{continue;};
                            if surface.act(&now,&Do::Press).is_err(){break;}
                            screen=watch(surface,&screen,&now,&Do::Press,cancel,&mut clock)?.0;
                        }
                    }
                }
            }
            if inbox::waiting(){break;}
            cancel.check()?;
            let Some(live)=screen.iter().find(|element|same(element,&live)&&element.value==live.value&&element.on==live.on).cloned() else{
                note=Some(format!("The control for \"{shown}\" changed before it was used."));break;
            };
            let slot=objective.require(Criterion::ObservedOutcome);
            objective.dispatch_mutation()?;
            (idle,idles)=(false,0);
            if first_in_reply{clock.to_action.push(observed.elapsed().as_micros());first_in_reply=false;}
            clock.first_action.get_or_insert_with(||clock.instruction.elapsed().as_micros());
            println!("{}",json!({"event":"live_doing","step":shown}));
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
                if what==Do::Press&&live.open.is_some(){trail.push(live.clone());}else{trail.clear();}
                if let (Do::Set(_)|Do::Append(_)|Do::Swap(..),Some(value))=(&what,screen.iter().find(|element|same(element,&live)).and_then(|element|element.value.clone())){session.written.insert(live.key.clone(),value);}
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
        if declined&&!inbox::waiting(){break (Some("You declined a step, so that part was not done.".into()),vec![]);}
        if (complete||reply.done&&note.is_none())&&!inbox::waiting(){break (reply.say.clone(),vec![]);}
        // Every word is accounted for by changes already seen, so asking the
        // planner whether anything is left would only cost time. A press may
        // have opened something, so it always gets another look.
        if said.len()==1&&note.is_none()&&unclear.is_empty()&&!inbox::waiting()&&!performed.iter().any(|(_,what)|matches!(what,Do::Press|Do::Enter))
            &&reading(&said[0],&standing(&[settled.as_slice(),performed.as_slice()].concat()),&[],&screen,&surface.place())==Some(Reading::Full){break (None,vec![]);}
        if idle&&note.is_none()&&!inbox::waiting(){
            // Everything proposed is so already. Look again, say so, and do not go in circles.
            idles+=1;
            if idles>=3{break (None,vec![]);}
            screen=surface.observe()?;
            note=Some("What you proposed is already so, and nothing was done. Do what is still left, or return done true.".into());
        }
        ensure!(repairs<=6,"the planner kept proposing steps that cannot be done here");
    };
    // Every change that should still stand is read once more.
    let last=surface.observe()?;
    let changes=performed.clone();
    performed.splice(0..0,settled);
    let standing=standing(&performed);
    // A press or another window can take the earlier controls out of sight.
    let pressed=opened||performed.iter().any(|(_,what)|matches!(what,Do::Press|Do::Enter));
    let lost:Vec<String>=standing.iter().enumerate().filter(|(index,(element,what))|!matches!(what,Do::Press|Do::Enter|Do::Append(_)|Do::Swap(..))
        // A later addition to the same control changed what it holds, as asked.
        &&!standing[index+1..].iter().any(|(later,_)|later.key==element.key)
        // An entry is selected to do something with it. It need not stay so.
        &&element.sort!=Sort::Item&&(!pressed||last.iter().any(|other|same(other,element)))&&effect(&[],&last,element,what)==Effect::NotYet)
        .map(|(_,(element,what))|describe(element,what)).collect();
    // Pointing at a control that was just changed shows the change. It is not an
    // answer to something the user asked.
    let answered:Vec<&Element>=answers.iter().filter(|element|!standing.iter().any(|(changed,_)|changed.key==element.key)).collect();
    for element in &answers{objective.read(json!({"label":element.name,"text":shown_value(&last,element)}));}
    // Only a plain request without corrections can be matched word for word.
    let reading=if said.len()==1{reading(&said[0],&standing,&answered,&last,&surface.place())}else{None};
    let matched=lost.is_empty()&&unclear.is_empty()&&reading==Some(Reading::Full);
    if matched{objective.accept_original();}
    let unexplained=match reading{Some(Reading::Open(parts))=>parts,Some(Reading::Missing(name))=>vec![name],_=>vec![]};
    // What the screen showed is stated as fact. The model's own words can claim
    // things that never happened, so they travel separately and marked as such.
    let seen:String=answers.iter().map(|element|{
        let value=shown_value(&last,element).unwrap_or_else(||match element.on{Some(true)=>"on".into(),Some(false)=>"off".into(),None=>String::new()});
        if element.name.is_empty(){value}else{format!("{}: {value}",element.name)}
    }).collect::<Vec<_>>().join("\n");
    let summary=if !answered.is_empty()||!matched&&!seen.is_empty(){seen.clone()}
        else if matched{"The requested outcome was verified.".to_owned()}
        else if !performed.is_empty(){format!("Steps seen on screen: {}. The full request was not verified.",performed.iter().map(|(element,what)|describe(element,what)).collect::<Vec<_>>().join("; "))}
        else{"Nothing was changed.".to_owned()};
    let mut did:Vec<String>=performed.iter().map(|(element,what)|describe(element,what).chars().take(200).collect()).collect();
    if !seen.is_empty(){did.push(format!("answered: {}",seen.chars().take(600).collect::<String>()));}
    session.remember(match &earlier{Some(words)=>format!("{words}. {}",said.join(". ")),None=>said.join(". ")}.chars().take(2000).collect(),did,changes);
    let model_note=model_note.filter(|note|!matched&&!note.trim().is_empty());
    println!("{}",json!({"event":"live_finished","say":summary,"model_note":model_note,"matched_request":matched,"answered":!answered.is_empty(),"changes_checked":lost.is_empty()&&unclear.is_empty(),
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
        // What the user named in full comes first. Then most of the room is for commands, as a
        // long list must not push out what acts on it, also if every entry shares a word with
        // the request. The rest goes to what shares a word, and then to anything else.
        let like=|at:usize|words_of(&screen[at].name).iter().any(|word|words.contains(word));
        let mut commands:Vec<usize>=order.iter().copied().filter(|&at|!matches!(screen[at].sort,Sort::Text|Sort::Item)).collect();
        commands.sort_by_key(|&at|!like(at));
        let commands:BTreeSet<usize>=commands.into_iter().take(44).collect();
        order.sort_by_key(|&at|{
            let element=&screen[at];
            if !element.name.is_empty()&&wording::names(intent,&element.name){0}
            else if commands.contains(&at){1}
            else if like(at){2}
            else if element.sort==Sort::Text{4}else{3}
        });
        order.truncate(64);
        order.sort_unstable();
    }
    // Long pages of text must not push the request past its budget.
    let mut room=24_000usize;
    order.retain(|&at|{
        let element=&screen[at];
        let size=element.name.len()+element.value.as_ref().map_or(0,|value|value.len().min(if element.sort==Sort::Field{SHOWN_FIELD*3}else{SHOWN*4}))+element.options.iter().map(String::len).sum::<usize>()+48;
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
                on:control.checked,options:control.options.iter().map(|option|shown(option)).collect(),open:None,partial:false,twin:false}
        }).collect())
    }
    fn act(&mut self,element:&Element,what:&Do)->Result<()>{
        let control=self.controls.get(element.at).filter(|control|control.selector==element.key).context("stale page control")?;
        let id=control.selector.clone();
        let action=match what{
            Do::Set(text)=>BrowserAction::Fill{id,value:super::typed_value(&control.format,text)?},
            Do::Append(text)=>BrowserAction::Fill{id,value:joined(element.value.as_deref().unwrap_or_default(),text)},
            Do::Swap(old,new)=>BrowserAction::Fill{id,value:swapped(element.value.as_deref().unwrap_or_default(),old,new)?},
            Do::Choose(text)=>BrowserAction::Select{id,value:control.option_value(text).context("that option is not offered")?.to_owned()},
            Do::Turn(true)=>BrowserAction::Check{id},Do::Turn(false)=>BrowserAction::Uncheck{id},
            Do::Press=>BrowserAction::Press{id},
            Do::Enter=>anyhow::bail!("Enter is not pressed on pages; use the button beside the field"),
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
    /// Programs the user chose to always allow, as Windows identifies them.
    #[serde(default)] allowed:BTreeSet<String>,
    /// The window program this was started from. Live never acts on it.
    #[serde(default)] operator_pid:Option<u32>,
}

/// More than one open window goes by the name that was asked for.
#[derive(Debug)]
pub(super) struct Several(pub String);
impl std::fmt::Display for Several{fn fmt(&self,f:&mut std::fmt::Formatter<'_>)->std::fmt::Result{write!(f,"More than one window of {} is open. Say part of the title of the one you mean.",self.0)}}
impl std::error::Error for Several{}

/// The user said no to a program.
#[derive(Debug)]
struct NotAllowed(String);
impl std::fmt::Display for NotAllowed{fn fmt(&self,f:&mut std::fmt::Formatter<'_>)->std::fmt::Result{write!(f,"{} was not allowed, so nothing was done there.",self.0)}}
impl std::error::Error for NotAllowed{}

/// Each program is allowed once, before anything of it is sent.
fn admit(surface:&dyn Surface,session:&mut Session,task:&goal_agent::ObjectiveSession<'_>,request:&LiveRequest)->Result<()>{
    let Some(app)=surface.app() else{return Ok(());};
    // A window about money or passwords is asked for by itself, also in a program that is allowed.
    let entry=if app.delicate{format!("{}|private",app.id)}else{app.id.clone()};
    if session.entered.contains(&entry){return Ok(());}
    if !request.strict&&app.lasting()&&request.allowed.contains(&app.id){
        println!("{}",json!({"event":"live_app_allowed","name":app.name}));
    }else{
        let text=start_text(&json!({"application":app.name,"window":app.title}),false,request.strict)?;
        let offer=(!request.strict&&app.lasting()).then(||json!({"id":app.id,"name":app.name}));
        if let Err(error)=task.approve_place(&text,offer.as_ref()){
            // Only a plain no is an answer. New words or a stop are not.
            return Err(if error.to_string().contains("declined"){NotAllowed(app.name).into()}else{error});
        }
    }
    session.entered.insert(entry);
    Ok(())
}

/// One review opens a place. It names the place, what may happen without
/// asking and where the screen text goes.
fn start_text(scope:&Value,public:bool,strict:bool)->Result<String>{
    let changes=if public{"type words you said, choose options and use ordinary buttons on this site"}else{"type, choose options and use ordinary buttons there"};
    let review=if strict{"Each change or application launch requires your exact approval."}
        else{"What you ask for covers the ordinary steps it takes. It still asks before anything that looks like it sends, spends, submits, removes, installs, signs in or closes, before it replaces text and before switches you did not mention."};
    Ok(format!("Start Live here? While it is on, OpenDive looks at the visible controls and text of this place, sends them with your words to the listed destination, and may {changes}. \
{review} Password boxes are left out, and what stands in a box whose name suggests a password, PIN, code or key is not sent. Other text shown there may be sent, also if it is private. Say or press stop at any time. {}",
        crate::approval::display_json(&json!({"scope":scope,"planning_destination":crate::planner::live_destination()?}))?))
}
/// The review of the place that was chosen before Live started. Words that come early wait for it.
fn authorize(surface:&dyn Surface,session:&mut Session,task:&goal_agent::ObjectiveSession<'_>,scope:Option<&Value>,request:&LiveRequest)->Result<()>{
    inbox::starting(true);
    let answer=match scope{
        Some(scope)=>start_text(scope,surface.public(),request.strict).and_then(|text|task.approve(&text)),
        // Without a chosen window, each program is asked for when it comes up.
        None=>admit(surface,session,task,request),
    };
    inbox::starting(false);
    answer
}

fn serve(surface:&mut dyn Surface,scope:Option<&Value>,request:&LiveRequest,cancel:&Cancel)->Result<()>{
    let mut session=Session::default();
    let mut next=request.intent.clone().map(|intent|(intent,Instant::now()));
    let mut opened=false;
    if next.is_none(){
        // Review, open the place and connect now, so that the first words run at once.
        let objective=Coordinator::new("start a Live session".into(),vec!["live"],cancel)?;
        authorize(surface,&mut session,objective.session(),scope,request)?;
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
            if !opened{authorize(surface,&mut session,objective.session(),scope,request)?;opened=true;}
            // Opening time is the reader's, not the agent's.
            let heard=if objective.session().approval_us()>0{Instant::now()}else{heard};
            pursue(surface,&mut session,intent,heard,request,&budget,&objective)
        })();
        let result=objective.finish(result);
        cancel.check()?;
        surface.tidy();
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
    ensure!(request.allowed.len()<=256&&request.allowed.iter().all(|id|(1..=1024).contains(&id.len())),"the list of allowed programs is invalid");
    inbox::open(cancel)?;
    if let Some(browser)=request.browser.clone(){
        crate::browser::validate_objective_origin(&browser.origin)?;
        let public=crate::browser::public_site(&browser.origin);
        return crate::browser::live_session(&browser.python,&browser.origin,request.visible,cancel,&mut |dispatch|{
            let page=&mut Page{dispatch,opened:false,location:None};
            // The session review covers opening this exact page.
            let navigate=BrowserAction::Navigate{url:browser.url.clone(),expected_title:browser.expected_title.clone()};
            let mut surface=LazyPage{open:Some(navigate),inner:PageSurface{label:browser.label.clone(),public,terms:vec![],page,controls:vec![]}};
            serve(&mut surface,Some(&json!({"page":browser.url,"public_site":public})),&request,cancel)
        });
    }
    #[cfg(windows)]
    {
        let mut surface=super::native_objective::WindowSurface::new(request.desktop.as_ref().map(|offer|offer.window.clone()),request.operator_pid,cancel)?;
        serve(&mut surface,None,&request,cancel)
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
        Element{key:name.to_owned(),at:0,sort,name:name.to_owned(),group:String::new(),value:Some(value.to_owned()),on:None,options:vec![],open:None,partial:false,twin:false}
    }
    fn ask(said:&str,element:&Element,what:Do,public:bool)->Permit{judge(&[said.to_owned()],element,&what,public,false)}
    fn judge(said:&[String],element:&Element,what:&Do,public:bool,truncated:bool)->Permit{
        permit(&Setting{said,public,truncated,only_field:true,own:false,earlier:&BTreeSet::new(),condition_met:false,grave:false,sums:false,unsure:None,system:false},element,what)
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
        // What the user asks for covers the ordinary buttons that it takes.
        assert_eq!(ask("find the total",&element(Sort::Button,"Calculate",""),Do::Press,false),Permit::Go);
        for name in ["SendNow","btnDelete","Pay","Don't save","Close without saving","Install update","Löschen","Supprimer","పంపు"]{
            assert!(matches!(ask("find the total",&element(Sort::Button,name,""),Do::Press,false),Permit::Ask(_)),"{name}");
        }
    }

    #[test]
    fn enter_searches_with_the_users_words_and_asks_elsewhere(){
        let enter=|said:&str,name:&str,value:&str|ask(said,&element(Sort::Field,name,value),Do::Enter,false);
        assert_eq!(enter("search weather in Hyderabad","Address and search bar","weather in Hyderabad"),Permit::Go);
        assert_eq!(enter("open Wikipedia in Edge","Address and search bar","https://www.wikipedia.org/"),Permit::Go);
        assert_eq!(enter("go to example.com/news","Address and search bar","example.com/news"),Permit::Go);
        // Where the text comes from somewhere else, it could carry something away.
        for text in ["https://evil.example/?note=secret","https://wikipedia.org/?q=secret","wikipedia.evil.example","weather secret 1234","https://wikipedia.org@evil.example"]{
            assert!(matches!(enter("open Wikipedia and search weather","Address and search bar",text),Permit::Ask(_)),"{text}");
        }
        assert!(matches!(enter("write hello in Message","Message","hello"),Permit::Ask(_)));
        assert!(matches!(enter("search hello","Search",""),Permit::Ask(_)));
    }

    #[test]
    fn boxes_for_secrets_keep_their_content(){
        for name in ["Password","PIN","UPI PIN","Enter OTP","CVV","API key","apiKey","Security code","Verification code","Recovery phrase","Kennwort","New password (again)","పాస్‌వర్డ్"]{assert!(secret(name),"{name}");}
        for name in ["Note","Shopping list","Keyboard","Spinner","Monkey","Postal code","Code","Zip code","Turkey","Pinned"]{assert!(!secret(name),"{name}");}
        let mut screen=vec![element(Sort::Text,"","One-time code:"),element(Sort::Field,"","839201"),element(Sort::Field,"","amber")];
        for (at,element) in screen.iter_mut().enumerate(){element.at=at;}
        assert!(!private(&screen,&screen[0])&&private(&screen,&screen[1])&&!private(&screen,&screen[2]));
        assert_eq!(shown_value(&screen,&screen[1]).as_deref(),Some("(private)"));
        assert!(!describe(&element(Sort::Field,"PIN","4821"),&Do::Enter).contains("4821"));
    }

    #[test]
    fn only_a_plain_undo_takes_things_back(){
        for text in ["Undo that","undo","No, undo it please.","take that back","Undo cheyyi","అన్‌డూ చెయ్"]{assert!(undoes(text),"{text}");}
        for text in ["undo the bold in the title","undo that and write milk","do not undo that","put it back on the shelf list","press Undo"]{assert!(!undoes(text),"{text}");}
        assert!(repeats_earlier("do the same in Excel")&&!repeats_earlier("put milk in Note")&&points_back("make it shorter")&&!points_back("put milk in Note"));
    }

    #[test]
    fn a_grave_question_is_answered_by_the_user(){
        let said=["tidy up the list".to_owned()];
        let none=BTreeSet::new();
        let answer=|name:&str,grave|permit(&Setting{said:&said,public:false,truncated:false,only_field:false,own:false,earlier:&none,condition_met:true,grave,sums:false,unsure:None,system:false},&element(Sort::Button,name,""),&Do::Press);
        for name in ["Yes","OK","Continue"]{assert!(matches!(answer(name,true),Permit::Ask(_)),"{name}");assert_eq!(answer(name,false),Permit::Go,"{name}");}
        let text=|text:&str|vec![element(Sort::Text,"",text),element(Sort::Button,"OK","")];
        for words in ["Are you sure you want to delete 3 items?","Your changes will be lost.","This cannot be undone.","Install the driver?"]{assert!(grave_question(&text(words),"Notes"),"{words}");}
        assert!(!grave_question(&text("The list was sorted by name."),"Notes"));
        assert!(grave_question(&[element(Sort::Button,"OK","")],"Notes"),"a question nobody can read is not answered");
        assert!(grave_question(&text("Are you sure?"),"window \"Delete file\""));
    }

    #[test]
    fn signs_are_names_where_sums_are_done(){
        let said=["work out 12 times 7".to_owned()];
        let none=BTreeSet::new();
        let press=|name:&str,sums|permit(&Setting{said:&said,public:false,truncated:false,only_field:false,own:false,earlier:&none,condition_met:false,grave:false,sums,unsure:None,system:false},&element(Sort::Button,name,""),&Do::Press);
        for name in ["1","7","=","+","Multiply by","Equals"]{assert_eq!(press(name,false),Permit::Go,"{name}");}
        // The same cross closes things elsewhere.
        assert_eq!(press("×",true),Permit::Go);
        assert!(matches!(press("×",false),Permit::Ask(_)));
        assert!(matches!(press("\u{e74d}",true),Permit::Ask(_)));
        assert!(!wording::conditional("put milk in Note and change nothing else")&&wording::conditional("put milk in Note or else stop"));
    }

    #[test]
    fn opening_an_entry_that_is_a_program_asks(){
        for (name,details) in [("setup.exe",""),("setup","Application, 2 MB"),("Notes","Shortcut"),("go.BAT","")]{
            assert!(matches!(ask("open the newest one",&element(Sort::Item,name,details),Do::Press,false),Permit::Ask(_)),"{name}");
            assert_eq!(ask("select the newest one",&element(Sort::Item,name,details),Do::Turn(true),false),Permit::Go,"{name}");
        }
        assert_eq!(ask("open the newest one",&element(Sort::Item,"report.txt","Text Document, 2 KB"),Do::Press,false),Permit::Go);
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
        let revise=|own|permit(&Setting{said:&said,public:false,truncated:false,only_field:true,own,earlier:&BTreeSet::new(),condition_met:false,grave:false,sums:false,unsure:None,system:false},&composed,&Do::Set("Thank you so much!".into()));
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
        assert!(matches!(judge(&["change Remarks to hello".into()],&note,&Do::Set("hello".into()),false,true),Permit::No(_)));
    }

    #[test]
    fn controls_nobody_mentioned_are_not_used_freely(){
        assert!(matches!(ask("put milk in Note",&element(Sort::Switch,"Share location",""),Do::Turn(true),false),Permit::Ask(_)));
        assert!(matches!(ask("put milk in Note",&element(Sort::Choice,"Audience",""),Do::Choose("Everyone".into()),false),Permit::Ask(_)));
        assert_eq!(ask("set the priority to High",&element(Sort::Choice,"Level",""),Do::Choose("High".into()),false),Permit::Go);
        let limited=Setting{said:&["put milk in Note and touch nothing else".to_owned()],public:false,truncated:false,only_field:false,own:false,earlier:&BTreeSet::new(),condition_met:false,grave:false,sums:false,unsure:None,system:false};
        assert!(matches!(permit(&limited,&element(Sort::Field,"Name",""),&Do::Set("milk".into())),Permit::Ask(_)));
        let several=Setting{said:&["what is the total?".to_owned()],public:false,truncated:false,only_field:false,own:false,earlier:&BTreeSet::new(),condition_met:false,grave:false,sums:false,unsure:None,system:false};
        // An empty field is there to be filled in. One that holds something is not.
        assert_eq!(permit(&several,&element(Sort::Field,"Name",""),&Do::Set("x".into())),Permit::Go);
        assert!(matches!(permit(&several,&element(Sort::Field,"Name","Ravi"),&Do::Set("x".into())),Permit::Ask(_)));
        assert!(matches!(permit(&several,&element(Sort::Field,"Name","Ravi"),&Do::Append("x".into())),Permit::Ask(_)));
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
        let query=LiveQuery{can_look:false,other_windows:vec![],before:vec![],kept:vec![],said:vec!["put milk in Note".into()],place:"Form".into(),screen:vec![],finished_steps:vec!["put \"Ravi\" in \"Name\"".into()],note:Some("x".into()),can_open_apps:true};
        let sent=serde_json::to_value(&query).unwrap();
        let answered=serde_json::to_value(LiveReply::default()).unwrap();
        assert!(answered.as_object().unwrap().keys().all(|name|sent.get(name).is_none()));
    }

    #[test]
    fn opening_may_stand_among_the_steps(){
        let reply=|value:Value|serde_json::from_value::<LiveReply>(value).unwrap().next_steps(|_|false);
        let first=reply(json!({"acts":[{"do":"open","text":"Second"},{"n":2,"do":"press"}],"done":true}));
        assert!(first.open.as_deref()==Some("Second")&&first.acts.is_empty()&&!first.done);
        let later=reply(json!({"acts":[{"n":2,"do":"press"},{"n":0,"do":"open","text":"Second"}],"done":true}));
        assert!(later.open.is_none()&&later.acts.len()==1&&!later.done);
        assert_eq!(reply(json!({"acts":[{"n":3,"do":"open"}]})).acts[0].verb,Verb::Press);
    }

    #[test]
    fn small_differences_in_form_are_read(){
        let reply=LiveReply::read(json!({"acts":[{"open":"Second"}],"kept":"92","thought":"x","say":""})).unwrap();
        assert!(reply.acts[0].verb==Verb::Open&&reply.keep.as_deref()==Some("92")&&reply.say.is_none());
        assert!(LiveReply::read(json!({"acts":[{"n":0,"open":"Second"}]})).unwrap().acts[0].text.as_deref()==Some("Second"));
        assert_eq!(LiveReply::read(json!({"acts":[{"press":3}]})).unwrap().acts[0].n,3);
        // What a step means is never guessed.
        for step in [json!({"n":3,"do":"press","unless":"it is on"}),json!({"n":3}),json!({"set":3}),json!({"n":3,"do":"delete"})]{assert!(LiveReply::read(json!({"acts":[step]})).is_err());}
    }

    #[test]
    fn notes_for_later_may_have_any_shape(){
        let kept=|keep:Value|serde_json::from_value::<LiveReply>(json!({"acts":[],"open":"Notepad","keep":keep})).unwrap().keep;
        assert_eq!(kept(json!("92")).as_deref(),Some("92"));
        assert_eq!(kept(json!(["92",7])).as_deref(),Some("92\n7"));
        assert_eq!(kept(json!({"total":"92"})).as_deref(),Some("total: 92"));
        assert!(kept(json!(null)).is_none()&&kept(json!([])).is_none());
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
    fn menus_links_and_entries_follow_the_rules_of_buttons(){
        let is=|said:&str,sort:Sort,name:&str|ask(said,&element(sort,name,""),Do::Press,false);
        for sort in [Sort::Menu,Sort::Link,Sort::Item]{
            assert_eq!(is("choose Word wrap",sort,"Word wrap"),Permit::Go);
            assert_eq!(is("make it easier to read",sort,"Word wrap"),Permit::Go);
            assert!(matches!(is("change only the Note",sort,"Word wrap"),Permit::Ask(_)));
            assert!(matches!(is("make it easier to read",sort,"Close"),Permit::Ask(_)));
            assert_eq!(is("choose Close",sort,"Close"),Permit::Go);
            for name in ["Delete all","Close and discard","Sign out","Pay now","Send"]{assert!(matches!(is(&format!("choose {name}"),sort,name),Permit::Ask(_)),"{name}");}
            assert!(matches!(is("do not choose Word wrap",sort,"Word wrap"),Permit::No(_)));
        }
        // A limited request covers only what it names and what merely moves around.
        for name in ["Options","Settings","New","Insert"]{
            assert_eq!(ask("delete branch 03",&element(Sort::Button,name,""),Do::Press,false),Permit::Go,"{name}");
            assert!(matches!(ask("delete only branch 03",&element(Sort::Button,name,""),Do::Press,false),Permit::Ask(_)),"{name}");
        }
        assert_eq!(ask("tidy up",&element(Sort::Item,"Reports",""),Do::Turn(true),false),Permit::Go);
        assert!(matches!(ask("tidy up",&element(Sort::Item,"Delete branch",""),Do::Turn(true),false),Permit::Ask(_)));
        // Showing a menu is free, whatever it is called. Its items are not.
        let mut menu=element(Sort::Menu,"Format","");
        menu.open=Some(false);
        assert_eq!(ask("make it easier to read",&menu,Do::Press,false),Permit::Go);
        assert!(matches!(ask("change only the Note",&menu,Do::Press,false),Permit::Ask(_)));
    }

    #[test]
    fn long_lists_do_not_hide_commands(){
        for sort in [Sort::Item,Sort::Text]{
            let mut screen:Vec<Element>=(0..180).map(|n|element(sort,&format!("entry {n}"),"x")).collect();
            screen.extend([element(Sort::Button,"Delete",""),element(Sort::Menu,"Edit","")]);
            for words in ["remove entry 150","get rid of the old one"]{
                let picked=pick(&screen,words);
                assert_eq!(picked.len(),64);
                assert!(picked.contains(&180)&&picked.contains(&181),"{words}");
            }
        }
    }

    #[test]
    fn entries_are_opened_only_when_asked(){
        for words in ["delete branch 03","select branch 03","choose branch 03 in Reports","rename branch 03 to north"]{assert!(!wants_open(words),"{words}");}
        for words in ["open branch 03","go into Reports","show me Reports","double click branch 03"]{assert!(wants_open(words),"{words}");}
        let (reports,one)=(element(Sort::Item,"Reports",""),element(Sort::Button,"One",""));
        let pressed=[(reports.clone(),Do::Press),(one.clone(),Do::Press)];
        assert!(repeats("open the Reports folder",&reports,&pressed));
        assert!(!repeats("open the Reports folder",&reports,&[]));
        // Twice in the words may well mean twice.
        assert!(!repeats("press One, Plus, One",&one,&pressed));
    }

    #[test]
    fn what_could_be_meant_twice_is_asked(){
        let said=|text:&str|vec![text.to_owned()];
        let names=["High today","High this week","Low"];
        assert!(unsure(&said("set Priority to high"),&names,"High today",0).is_some());
        assert!(unsure(&said("set Priority to High today"),&names,"High today",0).is_none());
        assert!(unsure(&said("set Priority to low"),&names,"Low",0).is_none());
        assert!(unsure(&said("open Report"),&["Report","Report"],"Report",1).is_some());
        let entry=element(Sort::Item,"Report","");
        let (words,none)=(said("open Report and set Volume to 4"),BTreeSet::new());
        let setting=|unsure:Option<&str>,system|Setting{said:&words,public:false,truncated:false,only_field:false,own:false,earlier:&none,condition_met:false,grave:false,sums:false,unsure:unsure.map(str::to_owned),system};
        assert!(matches!(permit(&setting(Some("two"),false),&entry,&Do::Press),Permit::Ask(_)));
        assert_eq!(permit(&setting(None,false),&entry,&Do::Press),Permit::Go);
        // Where the computer is set up, only moving around is free.
        assert_eq!(permit(&setting(None,true),&entry,&Do::Press),Permit::Go);
        assert!(matches!(permit(&setting(None,true),&element(Sort::Field,"Volume","2"),&Do::Set("4".into())),Permit::Ask(_)));
        assert!(matches!(permit(&setting(None,true),&element(Sort::Switch,"Volume",""),&Do::Turn(true)),Permit::Ask(_)));
    }

    #[test]
    fn long_text_is_changed_in_one_exact_place(){
        assert_eq!(swapped("on Monday and Tuesday","Monday","Friday").unwrap(),"on Friday and Tuesday");
        for (text,old) in [("one one","one"),("aaa","aa"),("one","two"),("one","")]{assert!(swapped(text,old,"x").is_err(),"{text} / {old}");}
        let long=(0..2000).map(|line|format!("Line {line}\n")).collect::<String>();
        let (shown,hidden)=excerpt(&long,6000,None).unwrap();
        assert!(shown.starts_with("Line 0\n")&&shown.ends_with("Line 1999\n")&&hidden==long.len()-6000);
        let (shown,_)=excerpt(&long,6000,Some("line 1234")).unwrap();
        assert!(shown.contains("Line 1234\n")&&shown.starts_with("Line 0\n"));
        assert!(excerpt("short",6000,None).is_none());
        let mut huge=element(Sort::Field,"Letter","start");
        huge.partial=true;
        for what in [Do::Set("x".into()),Do::Append("x".into()),Do::Swap("start".into(),"x".into())]{
            assert!(matches!(ask("change the Letter to x",&huge,what,false),Permit::No(_)));
        }
    }

    #[test]
    fn changing_and_then_adding_both_stand(){
        let document=element(Sort::Field,"Letter","on Monday");
        let done=[(document.clone(),Do::Swap("Monday".into(),"Friday".into())),(document.clone(),Do::Append(" Ravi".into()))];
        assert_eq!(standing(&done).len(),2);
        assert_eq!(standing(&[done[0].clone(),(document.clone(),Do::Set("new".into()))]).len(),1);
        let read=|words:&str,done:&[(Element,Do)]|reading(words,done,&[],&[document.clone()],"Notepad");
        assert_eq!(read("change Monday to Friday in the document",&done[..1]),Some(Reading::Full));
        assert_ne!(read("change Tuesday to Friday in the document",&done[..1]),Some(Reading::Full));
        let mut menu=element(Sort::Menu,"Data","");
        menu.open=Some(false);
        let item=element(Sort::Menu,"Show details","");
        let done=[(menu,Do::Press),(item,Do::Press)];
        for words in ["choose Show details","choose Show details from the Data menu","open Data and select Show details"]{assert_eq!(read(words,&done),Some(Reading::Full),"{words}");}
        assert_ne!(read("choose Show details and print it",&done),Some(Reading::Full));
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
