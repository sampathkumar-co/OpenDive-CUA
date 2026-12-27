//! Live mode: look, choose the next few actions, do them, look again.
//!
//! Careful mode plans a whole request before it changes anything. Live mode is
//! for a person who is watching and can interrupt. Both use the same brokers,
//! target checks, cancellation, budgets and word accounting. What differs is
//! when the next step is chosen and what is asked: ordinary edits are covered by
//! one review of the session, and a press that may have consequences never is.
use super::*;
use super::wording::{self,Act,Aim,Kind,Reading,Said as Way};
use super::damage;
use super::risk::{self,Around};
use super::planning::{recovery_delay,wait_for_planning_retry};
use crate::approval::inbox;
use crate::browser::Action as BrowserAction;
use std::time::Duration;

const MAX_ACTS:usize=3;
/// A form is filled faster when every step only types into a field the user named, and a
/// keypad when every step only presses a button that is there.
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
    /// The name is only what programmers call it, so a caption may say more.
    pub(super) technical:bool,
    /// Its content is kept on this computer. Decided once, for every use of it.
    pub(super) private:bool,
    /// It belongs to a page of a site, whose buttons reach somebody else.
    pub(super) web:bool,
    /// A tab: choosing it shows another page of the same window.
    pub(super) tab:bool,
    /// The place where it was used.
    pub(super) home:String,
    /// Which element it was and what stood around it, where a name and a place can pass to another one.
    pub(super) mark:String,
}
impl Element{
    /// Still what was looked at: the same surroundings, and the same element or an unchanged page.
    fn stands(&self,before:&Element)->bool{
        let parts=|mark:&str|mark.split(' ').map(str::to_owned).collect::<Vec<_>>();
        let (now,was)=(parts(&self.mark),parts(&before.mark));
        now==was||now.len()==3&&was.len()==3&&now[1]==was[1]&&(now[0]==was[0]||now[2]==was[2])
    }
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
    /// How many controls here have no name.
    fn hidden(&self)->usize{0}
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
    /// What the last step led to was seen. What comes up later is somebody else's doing.
    fn settled(&mut self){}
    /// Find a control that Windows does not name in a picture of the window. It then stands
    /// on the screen as a button. `ask` is used before the first picture of each window, and
    /// its refusal is the outer error.
    fn spot_words(&mut self,_words:&str,_ask:&dyn Fn(&str)->Result<()>)->Result<Result<()>>{anyhow::bail!("pictures are not used here")}
    /// Why it is not certain what this control is, however it is named.
    fn doubtful(&self,_element:&Element)->Option<String>{None}
    fn can_spot(&self)->bool{false}
    /// The window that was just opened by name has that name only as a part of its title.
    fn loosely(&self)->Option<String>{None}
    /// Whether this session already worked in a window that goes by this name.
    fn knows(&mut self,_name:&str)->bool{false}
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
    /// It came up with the last step.
    #[serde(default,skip_serializing_if="std::ops::Not::not")] new:bool,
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
    /// Ways that led somewhere in this program before: names of controls, in order.
    #[serde(default,skip_serializing_if="Vec::is_empty")] known_ways:Vec<String>,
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
    /// What element `n` is called. Planners miscount, and then the two differ.
    #[serde(default)] name:Option<String>,
    #[serde(default)] text:Option<String>,
    /// The text that `replace` puts something else in place of.
    #[serde(default)] old:Option<String>,
    /// A few words that should be on the screen after this step.
    #[serde(default)] expect:Option<String>,
    /// The planner thinks that this cannot be taken back. It only ever leads to a question.
    #[serde(default)] risky:bool,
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
    /// The places on the way, for the user to follow. It permits nothing.
    #[serde(default)] route:Vec<String>,
    /// The program cannot do what was asked.
    #[serde(default)] impossible:bool,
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
            reply.retain(|name,_|matches!(name.as_str(),"acts"|"open"|"done"|"say"|"from"|"keep"|"look"|"route"|"impossible"));
            for name in ["route","impossible"]{if reply.get(name).is_some_and(Value::is_null){reply.remove(name);}}
            // A route may come as one line.
            if let Some(line)=reply.get("route").and_then(Value::as_str).map(str::to_owned){reply.insert("route".into(),json!(line.split(['>','›','→']).map(str::trim).filter(|part|!part.is_empty()).collect::<Vec<_>>()));}
            for name in ["open","say"]{if reply.get(name).is_some_and(|text|text.as_str().is_some_and(|text|text.trim().is_empty())){reply.remove(name);}}
            if reply.get("acts").is_some_and(Value::is_null){reply.remove("acts");}
            for step in reply.get_mut("acts").and_then(Value::as_array_mut).into_iter().flatten(){
                if let Some(name)=step.as_object().filter(|step|step.keys().all(|name|matches!(name.as_str(),"open"|"n"|"name"|"do"))&&step.get("do").is_none_or(|verb|verb=="open")).and_then(|step|step.get("open")).filter(|name|name.is_string()).cloned(){*step=json!({"do":"open","text":name});continue;}
                // {"open":"Name"} for {"do":"open","text":"Name"}, and {"press":3} for {"n":3,"do":"press"}.
                if let Some(step)=step.as_object_mut(){for name in ["expect","risky"]{if step.get(name).is_some_and(Value::is_null){step.remove(name);}}}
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
        ensure!(self.route.iter().all(|part|part.len()<=400&&!part.chars().any(char::is_control))&&self.acts.iter().all(|step|step.expect.as_ref().is_none_or(|text|text.len()<=400)),"a live route exceeds its budget");
        ensure!(!self.acts.is_empty()||self.done||self.impossible||self.open.is_some()||self.look.is_some()||self.keep.is_some(),"the reply neither acts nor finishes");
        Ok(())
    }
    /// The name decides when it does not belong to the number. If it stands nowhere, or more than
    /// once, that step and the ones after it are left out, and the reason is returned.
    fn recount(&mut self,screen:&[Shown])->Option<String>{
        let plain=|text:&str|wording::plain_label(text).trim().to_lowercase();
        for at in 0..self.acts.len(){
            let step=&self.acts[at];
            let Some(name)=step.name.as_ref().map(|name|plain(name)).filter(|name|!name.is_empty()) else{continue;};
            let meant=step.n.checked_sub(1).and_then(|index|screen.get(index));
            if meant.is_some_and(|shown|shown.name.trim().is_empty()||plain(&shown.name)==name){continue;}
            let same:Vec<usize>=screen.iter().filter(|shown|!matches!(shown.sort,Sort::Text)&&plain(&shown.name)==name).map(|shown|shown.n).collect();
            if let [only]=same.as_slice(){self.acts[at].n=*only;continue;}
            // Not its exact name, but plainly the same: "Search" for "Search the page".
            if same.is_empty()&&meant.is_some_and(|shown|wording::names(&shown.name,&name)||wording::names(&name,&shown.name)||shown.value.as_ref().is_some_and(|value|plain(value)==name)||plain(&shown.section)==name){continue;}
            let wrong=format!("Element {} is {:?}, not {:?}. Look at the numbers again.",step.n,meant.map_or("not there",|shown|shown.name.as_str()),step.name.as_deref().unwrap_or_default());
            self.acts.truncate(at);
            self.done=false;
            return Some(wrong);
        }
        None
    }
    /// Keep only the first actions. The rest wait for a new look, so the reply
    /// cannot also be the last one.
    fn next_steps(mut self,named_field:impl Fn(usize)->bool,button:impl Fn(usize)->bool)->Self{
        if let Some(at)=self.acts.iter().position(|step|step.verb==Verb::Open){
            match self.acts[at].text.clone().filter(|name|(1..=160).contains(&name.len())){
                // It is asked about and checked like any other application to open. What
                // comes after it needs a look at that application first.
                Some(name)=>{self.done=false;self.acts.truncate(at);if at==0{self.open=Some(name);}}
                None=>self.acts[at].verb=Verb::Press,
            }
        }
        let typing=self.acts.iter().take(MAX_FIELDS).all(|step|matches!(step.verb,Verb::Set|Verb::Append)&&named_field(step.n));
        let pressing=self.acts.iter().take(MAX_FIELDS).all(|step|step.verb==Verb::Press&&button(step.n));
        let most=if typing||pressing{MAX_FIELDS}else{MAX_ACTS};
        if self.acts.len()>most{self.acts.truncate(most);self.done=false;}
        self
    }
}

/// Look at the place as it is now. A window that was closed shows nothing more.
fn look(surface:&mut dyn Surface)->Result<Vec<Element>>{
    let mut screen=match surface.observe(){Err(error) if error.is::<Closed>()=>vec![],other=>other?};
    mark_private(&mut screen);
    Ok(screen)
}

/// "Order code", "error code" and the like are no secrets.
fn ordinary_code(kind:&str)->bool{matches!(kind,"order"|"error"|"source"|"item"|"zip"|"postal"|"country"|"area"|"dress"|"qr"|"bar"|"promo"|"coupon"|"product"|"status"|"exit"|"tracking"|"reference"|"voucher"|"morse"|"branch"|"ifsc"|"swift"|"subject"|"course"|"hsn"|"tax"|"discount"|"booking"|"employee"|"staff"|"customer"|"client"|"colour"|"color"|"student"|"flight"|"supplier"|"vendor"|"dealer"|"batch"|"part"|"style"|"project"|"department"|"unit"|"invoice"|"ticket"|"serial"|"machine"|"plant"|"stock")}
/// The name of a box suggests that its content is a secret.
fn secret(name:&str)->bool{
    // "P.I.N." is written in single letters.
    let mut split:Vec<String>=vec![];
    let mut single=false;
    for word in parts_of(name){let one=word.chars().count()==1&&word.chars().all(char::is_alphabetic);if one&&single{split.last_mut().unwrap().push_str(&word);}else{split.push(word);}single=one;}
    // "Order code", "error code" and "source code" are ordinary, and so is a word in "dress code".
    let mut at=0;
    while at+1<split.len(){if matches!(split[at+1].as_str(),"code"|"codes")&&ordinary_code(&split[at]){split.drain(at..at+2);}else{at+=1;}}
    let words:Vec<String>=split.into_iter().map(|word|if word.chars().any(char::is_alphabetic){word.trim_matches(|c:char|c.is_ascii_digit()).to_owned()}else{word}).collect();
    let pair=|first:&[&str],second:&[&str]|words.windows(2).any(|two|first.contains(&two[0].as_str())&&second.contains(&two[1].as_str()));
    let has=|wanted:&[&str]|words.iter().any(|word|wanted.contains(&word.as_str()));
    has(&["pwd","pin","mpin","upin","tpin","otp","totp","cvv","cvc","csc","secret","secrets","apikey","credential","credentials","mnemonic","contraseña","contrasena","senha","clave","hasło","wachtwoord","heslo","parola","пароль","密码","密碼","パスワード","pswd","psw","passwrd","sifre","şifre","lösenord","losenord","aadhaar","aadhar","ssn","cardnumber","otpcode","codeotp","2fa","mfa"])
        ||words.iter().any(|word|["passw","passc","passk","passphr","kennw","authtoken","accesstoken","secretkey","privatekey","accesskey"].iter().any(|stem|word.starts_with(stem)))
        ||words.len()==1&&matches!(words[0].as_str(),"pass"|"pw"|"key"|"token"|"seed")
        ||pair(&["security","verification","recovery","backup","access","auth","authentication","authenticator","confirmation","login","otp","seed","secret","sms","private","api","license","licence","activation","wifi","fi","ssh","network","router","wep","wpa","wpa2","door","gate","alarm","unlock","locker","safe","factor","fa","time","unique","reset","encryption","signing","master","bearer","session","refresh","personal"],
            &["code","codes","phrase","words","key","keys","token","tokens","answer","question","combination"])
        ||pair(&["product"],&["key","keys"])||pair(&["pass"],&["word","words","phrase","code"])||pair(&["card"],&["number","no"])||pair(&["credit","debit"],&["card"])||pair(&["social"],&["security"])
        ||has(&["code","digits","number"])&&has(&["sent","texted","emailed","mailed","messaged"])||words.len()<=3&&pair(&["your","enter","the"],&["code"])
        ||pair(&["memorable"],&["word","answer","information"])||pair(&["digit"],&["code"])||pair(&["one"],&["time"])&&has(&["code","codes","passcode"])||pair(&["mot"],&["de"])&&has(&["passe"])
        ||["పాస్వర్డ్","పాస్ వర్డ్","ధృవీకరణ కోడ్","ధ్రువీకరణ కోడ్","सत्यापन कोड","పిన్","ఓటీపీ","ఓటిపి","पासवर्ड","पिन कोड","ओटीपी","கடவுச்சொல்"].iter().any(|word|name.replace('\u{200c}',"").contains(word))
}
/// Where the secret itself begins in "Your new password is river7", in one sentence.
fn secret_from(text:&str)->Option<usize>{
    let next=|after:&str|after.trim_start_matches([' ','"','\'','“','‘',':','=']).split_whitespace().next().unwrap_or_default().trim_end_matches([',','.','!','?',';','"','\'','”','’']).to_owned();
    // "Your password is too short" says none.
    let telling=|word:&str|word.chars().any(char::is_alphanumeric)&&(word.chars().any(|c|c.is_ascii_digit())||!["a","an","the","too","not","no","required","needed","necessary","wrong","incorrect","invalid","weak","strong","empty","missing","expired","expiring","now","correct","hidden","shown","in","on","at","same","set","changed","saved","safe","case","sent","being","optional","used","stored","private","good","ok","okay","to","for","active","inactive","about","ready","your","my","try","and","or","never","always","only","done","available","valid","different","below","above","enter","please","like","what","open","unknown","forgotten","protected","must","should"].contains(&word.to_lowercase().as_str()));
    let marked=[(" is\n",4),(" is ",4),(" are ",5),(" lautet ",8),(" est ",5),(" es ",4),(":",1),("=",1)].iter().flat_map(|(mark,long)|text.match_indices(mark).map(move |(at,_)|(at,at+long)))
        .filter(|&(before,from)|secret(tail_of(&text[..before]))&&text.is_char_boundary(from)&&telling(&next(&text[from..])));
    // "I set the password to Tiger", and "username ravi, password Tiger" names both.
    let lower=text.to_lowercase();
    let given=lower.match_indices(" to ").filter(|&(at,_)|lower.len()==text.len()&&secret(tail_of(&text[..at]))&&["set","changed","change","reset","updated","update"].iter().any(|word|parts_of(tail_of(&text[..at])).iter().any(|part|part==word))&&telling(&next(&text[at+4..]))&&!next(&text[at+4..]).contains('@')).map(|(at,_)|at+4).min();
    let paired=["password ","passcode ","pwd ","pass "].iter().filter_map(|word|lower.rfind(word).map(|at|at+word.len())).filter(|&at|lower.len()==text.len()&&{
        let value=next(&text[at..]);
        let before=parts_of(&text[..at]);
        telling(&value)&&(before.iter().any(|word|matches!(word.as_str(),"username"|"user"|"userid"|"login"|"id"))&&text[..at].contains([',',';','/'])||value.chars().any(|c|"@#$!%^&*_+".contains(c))&&!value.contains(".com")&&!value.starts_with("&"))
    }).min();
    // "Verification code A7K9QP", "password river7", "recovery phrase apple river stone".
    let words:Vec<(usize,&str)>=text.split_whitespace().map(|word|(word.as_ptr() as usize-text.as_ptr() as usize,word)).collect();
    let noun=|word:&str|{let word=word.to_lowercase();["passw","passc","passphr","పాస్","కోడ్","ఓటీ"].iter().any(|stem|word.starts_with(stem))||matches!(word.trim_matches(|c:char|!c.is_alphanumeric()),"code"|"codes"|"pin"|"mpin"|"otp"|"cvv"|"cvc"|"key"|"phrase"|"token"|"secret"|"వర్డ్"|"2fa"|"पासवर्ड"|"कोड")};
    let coded=|word:&str,after:Option<&(usize,&str)>|{
        let word=word.trim_matches(|c:char|!c.is_alphanumeric());
        let count=word.chars().filter(|c|c.is_alphanumeric()).count();
        // "Password expires in 90 days", "PIN 4 photos".
        let unit=after.is_some_and(|(_,next)|next.chars().next().is_some_and(char::is_alphabetic))&&word.chars().all(|c|c.is_ascii_digit())&&count<4;
        count>=3&&!unit&&(word.chars().any(|c|c.is_ascii_digit())&&!word.contains('.')||count>=10&&word.contains('-'))
    };
    let entry=parts_of(text).windows(2).any(|two|matches!(two[0].as_str(),"sign"|"log")&&two[1]=="in"||two[0]=="to"&&two[1]=="verify");
    let direct=(1..words.len()).filter(|&at|{
        // "Password - river7".
        let before=if at>1&&matches!(words[at-1].1,"-"|"–"|"—"){at-2}else{at-1};
        let ends=words[before].0+words[before].1.len();
        noun(words[before].1)&&(secret(tail_of(&text[..ends]))||entry||words[before].1.eq_ignore_ascii_case("2fa"))&&!(lives(text)&&!tail_of(&text[..ends]).to_lowercase().contains("your")&&words[at].1.trim_matches(|c:char|!c.is_ascii_digit()).len()==6)
    }).filter(|&at|{
        let phrase=words[at-1].1.to_lowercase();
        coded(words[at].1,words.get(at+1))||(phrase.ends_with("phrase")||phrase=="words")&&words.len()-at>=3&&words[at..].iter().all(|(_,word)|word.chars().all(|c|c.is_lowercase()||c==','))
    }).map(|at|words[at].0);
    // "river7 is your password", "839201 - Authenticator".
    let turned=(0..words.len().saturating_sub(2)).filter(|&at|coded(words[at].1,None)&&matches!(words[at+1].1,"is"|"as"|"-"|"–")&&(secret(&text[words[at+2].0..])||text[words[at+2].0..].to_lowercase().starts_with("authenticator"))).map(|at|words[at].0);
    let shaped=words.iter().filter(|(_,word)|key_shaped(word)).map(|(at,_)|*at);
    marked.map(|(_,from)|from+(text[from..].len()-text[from..].trim_start().len())).chain(given).chain(paired).chain(direct).chain(turned).chain(shaped).chain(card_in(text)).min()
}
/// Where somebody lives: "12 MG Road, Hyderabad, PIN code 500081".
fn lives(text:&str)->bool{
    let words=parts_of(text);
    words.iter().any(|word|word.len()==6&&word.chars().all(|c|c.is_ascii_digit()))&&!words.iter().any(|word|matches!(word.as_str(),"upi"|"atm"|"card"|"secret"|"door"|"gate"|"lock"|"locker"|"alarm"|"wifi"|"phone"|"sim"|"login"|"safe"))
        &&(text.matches(',').count()>=2||words.iter().any(|word|matches!(word.as_str(),"address"|"road"|"street"|"nagar"|"colony"|"city"|"district"|"village"|"town"|"floor"|"flat"|"lane")))
}
/// The last clause of what stands before a mark.
fn tail_of(before:&str)->&str{
    let mut from=before.rfind([';','.','!','?',',','\n']).map_or(0,|at|at+1);
    while !before.is_char_boundary(from){from+=1;}
    // A sentence that has gone on for long is about something else by now.
    let words:Vec<&str>=before[from..].split_whitespace().collect();
    if words.len()>8{let word=words[words.len()-8];from=word.as_ptr() as usize-before.as_ptr() as usize;}
    &before[from..]
}
/// Keys of programs have a form of their own.
fn key_shaped(word:&str)->bool{
    let word=word.trim_matches(|c:char|!c.is_alphanumeric());
    word.len()>=12&&["sk-","sk_","pk_","ghp_","gho_","github_pat_","xox","AKIA","AIza","eyJ","glpat-","ya29."].iter().any(|start|word.starts_with(start))&&word.chars().any(|c|c.is_ascii_digit())
}
/// The number of a payment card, by its length, first digit and check digit.
fn card_in(text:&str)->Option<usize>{
    let bytes=text.as_bytes();
    // Parcels and devices have long numbers too.
    if parts_of(text).iter().any(|word|matches!(word.as_str(),"tracking"|"imei"|"awb"|"consignment"|"shipment"|"parcel")){return None;}
    (0..bytes.len()).filter(|&at|matches!(bytes[at],b'2'..=b'6')&&(at==0||!bytes[at-1].is_ascii_alphanumeric())).find(|&at|{
        let run:Vec<u32>=text[at..].chars().take_while(|c|c.is_ascii_digit()||matches!(c,' '|'-')).filter_map(|c|c.to_digit(10)).collect();
        [16usize,15].iter().any(|&long|run.len()>=long&&(run.len()==long||run.len()<=long+4)&&run[..long].iter().rev().enumerate().map(|(index,digit)|if index%2==1{let two=digit*2;if two>9{two-9}else{two}}else{*digit}).sum::<u32>()%10==0)
    })
}
/// Sentences and lines, each with what ends it. "Your password is:" goes on in the next line.
fn sentences(text:&str)->Vec<&str>{
    let mut parts=vec![];
    let mut from=0;
    for (at,c) in text.char_indices(){
        let end=at+c.len_utf8();
        // "OTP" may stand in a line of its own above the number.
        let alone=c=='\n'&&parts_of(&text[from..at]).len()<=4&&secret(&text[from..at])&&text[end..].split_whitespace().next().is_some_and(|word|word.chars().filter(char::is_ascii_digit).count()>=3);
        let ends=c=='\n'&&!alone&&!text[from..at].trim_end().ends_with([':','='])&&!text[from..at].trim_end().ends_with(" is")||matches!(c,'.'|'!'|'?')&&text[end..].starts_with(char::is_whitespace);
        if ends&&text[from..end].chars().any(char::is_alphanumeric){parts.push(&text[from..end]);from=end;}
    }
    if from<text.len(){parts.push(&text[from..]);}
    parts
}
/// The same text without the secrets it says. For titles, names and choices, which are sent as they are otherwise.
fn masked(text:&str)->String{
    sentences(text).into_iter().map(|part|{
        if !tells(part){return part.to_owned();}
        let end=if part.ends_with('\n'){"\n"}else{""};
        match secret_from(part){
            Some(at)=>{
                // "Code 839201 - Sign in" keeps the name of the program.
                let rest=part[at..].trim_end().split_once(" - ").filter(|(code,rest)|code.chars().any(|c|c.is_ascii_digit())&&!rest.chars().any(|c|c.is_ascii_digit())).map(|(_,rest)|format!(" - {rest}")).unwrap_or_default();
                format!("{}(private){rest}{end}",&part[..at])
            }
            None=>part.split(' ').map(|word|if word.chars().any(|c|c.is_ascii_digit()){"(private)"}else{word}).collect::<Vec<_>>().join(" "),
        }
    }).collect()
}
/// A text that says a secret itself: "Your new password is river7", "Use 839 201 to sign in".
fn tells_secret(text:&str)->bool{sentences(text).into_iter().any(tells)}
fn tells(text:&str)->bool{
    if secret_from(text).is_some(){return true;}
    let words=parts_of(text);
    if words.len()>40{return false;}
    let digits=text.split(|c:char|!c.is_ascii_digit()&&!matches!(c,' '|'-')).map(|part|part.chars().filter(char::is_ascii_digit).count()).max().unwrap_or(0);
    if lives(text)&&words.iter().any(|word|word=="pin"||word=="pincode"){return false;}
    let dated=words.iter().any(|word|["january","february","march","april","may","june","july","august","september","october","november","december","jan","feb","mar","apr","jun","jul","aug","sep","oct","nov","dec"].contains(&word.as_str()))||words.iter().filter(|word|word.len()==4&&(word.starts_with("20")||word.starts_with("19"))&&word.chars().all(|c|c.is_ascii_digit())).count()>0&&digits==4;
    // Next to a date only what is not the date itself counts: "use 482190 to log in on 26 Dec".
    let undated=words.iter().filter(|word|word.chars().all(|c|c.is_ascii_digit())&&word.len()>2&&!(word.len()==4&&(word.starts_with("20")||word.starts_with("19")))).map(String::len).sum::<usize>();
    let dated=dated&&undated<4;
    let named=words.iter().enumerate().any(|(at,word)|matches!(word.as_str(),"code"|"codes"|"otp"|"pin")&&(at==0||!ordinary_code(&words[at-1])))||["మీ కోడ్","आपका कोड","código"].iter().any(|part|text.contains(part));
    digits>=4&&!dated&&(secret(text)||named||words.windows(2).any(|two|matches!(two[0].as_str(),"sign"|"log")&&two[1]=="in"))
}
/// Decide whose content is kept on this computer. A box without a name of its own goes by
/// the caption before it, and so do the boxes that follow it: a code may be split over several.
fn mark_private(screen:&mut [Element]){
    // In an address, a PIN code is where somebody lives.
    let postal=screen.iter().any(|element|parts_of(&element.name).iter().any(|word|matches!(word.as_str(),"city"|"district"|"postal"|"street"|"village"|"town")));
    let hides=|text:&str|secret(text)&&!lives(text)&&!(postal&&matches!(parts_of(text).join(" ").as_str(),"pin code"|"pincode"|"area pin code"|"postal pin code"));
    // A code split over boxes of one sign each: "Digit 1", "Digit 2" and so on.
    let numbered=|element:&Element|->Option<String>{let words=parts_of(&element.name);(element.sort==Sort::Field&&words.last().is_some_and(|word|word.chars().all(|c|c.is_ascii_digit()))&&element.value.as_deref().unwrap_or_default().chars().count()<=1).then(||words[..words.len()-1].join(" ")).filter(|name|name.is_empty()||name.split(' ').any(|word|matches!(word,"digit"|"character"|"char"|"letter"|"symbol"|"code"|"pin"|"otp"|"box"|"number"|"input"|"field"|"cell"|"position"|"sign")))};
    let split:Vec<String>=screen.iter().filter_map(numbered).collect();
    let split:Vec<String>=split.iter().filter(|name|split.iter().filter(|other|other==name).count()>=4).cloned().collect();
    let mut caption=false;
    let mut shown=0usize;
    let mut asked=false;
    for element in screen.iter_mut().filter(|element|element.sort!=Sort::Area){
        // A row of a table may show the secret next to its name.
        let holds=matches!(element.sort,Sort::Field|Sort::Text|Sort::Choice)||element.sort==Sort::Item&&element.value.is_some();
        let plain=element.sort!=Sort::Item&&(element.name.is_empty()||element.name=="Document text"||element.technical);
        // What can be written in is never a caption, whatever it says.
        let says=(element.sort==Sort::Text).then(||[Some(element.name.as_str()),element.value.as_deref()].into_iter().flatten().any(|text|text.chars().count()<=160&&hides(text))).unwrap_or(false);
        // In a table called "Passwords" every row holds one.
        element.private=holds&&(numbered(element).is_some_and(|name|split.contains(&name)||caption)||matches!(element.sort,Sort::Field|Sort::Choice)&&element.value.as_deref().is_some_and(|value|value.len()<40&&(card_in(value).is_some()||key_shaped(value)))
            ||element.sort==Sort::Item&&(hides(&element.group)||parts_of(&element.group).iter().any(|word|matches!(word.as_str(),"logins"|"passwords")))||hides(&element.name)&&!(element.sort==Sort::Text&&element.value.as_deref().is_some_and(|value|value==element.name))
            ||plain&&caption&&!says);
        // "Confirm" and "Re-enter" below a password ask for it again.
        if element.sort==Sort::Field{
            let words=parts_of(&element.name);
            if asked&&!words.is_empty()&&words.iter().all(|word|matches!(word.as_str(),"re"|"enter"|"reenter"|"retype"|"repeat"|"confirm"|"verify"|"type"|"again"|"it"|"once"|"more")){element.private=true;}
            asked=element.private;
        }
        // Of a longer text only the sentence that says it is left out, where the text is sent.
        if element.sort==Sort::Text&&!postal&&element.value.as_deref().is_some_and(tells_secret){element.private=element.value.as_deref().is_some_and(|value|value.chars().count()<=240);caption=false;continue;}
        if says&&!element.private{
            // "Your code: 839201" says it all in one.
            if element.value.as_deref().unwrap_or_default().split(|c:char|!c.is_alphanumeric()&&c!='-').any(|word|word.chars().filter(char::is_ascii_digit).count()>=4){element.private=true;}
            (caption,shown)=(true,0);
            continue;
        }
        // Other text after the secret, or a box with a name, starts something new.
        if element.sort==Sort::Text{
            shown+=1;
            let spoken=element.value.as_deref().unwrap_or_default().split_whitespace().count()>2;
            if spoken&&shown>1||!plain{caption=false;}
            if spoken&&!element.private{caption=false;}
        // Two captions may stand before two boxes, and Windows then gives the first box the wrong one.
        }else if !plain&&holds{(caption,shown)=(element.private&&element.sort==Sort::Field,0);}
    }
}
/// What a question may show of a control.
fn shown_value(element:&Element)->Option<String>{if element.private{element.value.as_ref().map(|_|"(private)".to_owned())}else{element.value.clone()}}

/// The same control in two looks. A position alone may now hold something else.
fn same(left:&Element,right:&Element)->bool{left.key==right.key&&left.sort==right.sort&&left.name==right.name}

/// Pressing it does its work at once and shows no list or menu.
fn plain_button(element:&Element)->bool{element.sort==Sort::Button&&element.open.is_none()}
/// All but a few controls are the same ones as before: no new page, dialog or list.
fn settled_around(before:&[Element],now:&[Element])->bool{
    let few=(before.len().max(now.len())/12).max(1);
    before.iter().filter(|old|!now.iter().any(|new|same(old,new))).count()<=few&&now.iter().filter(|new|!before.iter().any(|old|same(old,new))).count()<=few
}

/// Whether one step may run now.
#[derive(Debug,PartialEq,Eq)]
pub(super) enum Permit{
    Go,
    /// It could do real damage. Nothing else is a question.
    Ask(String),
    /// Harmless, and perhaps not what was meant. The planner thinks once more, and then it is done.
    Think(String),
    /// Against what the user said. The planner has to find another way.
    Other(String),
    No(String),
}

/// Buttons whose press leaves the screen, spends, removes or commits something.
pub(super) const WEIGHTY:&[&str]=&["don","send","delete","remove","erase","discard","pay","payment","buy","purchase","order","checkout","publish","post","submit","confirm",
    "transfer","uninstall","install","reset","sign","signin","signout","signup","login","logout","logoff","log","unsubscribe","subscribe","accept","agree","approve","share","upload","book","reserve",
    "register","apply","donate","withdraw","cancel","terminate","shut","shutdown","restart","reboot","format","clear","empty","trash","archive","reply","forward","invite",
    "overwrite","replace","exit","quit","run","execute","call","merge","deploy","close","wipe",
    "sell","trade","bid","deposit","spend","tweet","comment","vote","join","leave","enroll","rsvp","print","download","restore","revert","revoke","grant","allow","authorize","authorise",
    "deactivate","disable","disconnect","unlink","block","destroy","purge","kill","without","unsaved","permanently","anyway","administrator","admin","password",
    // The same in the languages Windows programs are most often installed in.
    "enviar","eliminar","borrar","comprar","pagar","envoyer","supprimer","acheter","payer","senden","kaufen","bezahlen","entfernen","invia","elimina","acquista","paga","excluir","verwijderen","verzenden","kopen"];
/// A link that starts with one of these does something, and does not only lead somewhere.
pub(super) const DOING:&[&str]=&["unfriend","friend","unfollow","follow","unmatch","report","claim","redeem","opt","make","turn","switch","set","change","activate","enable","upgrade","downgrade","renew","like","dislike","retweet","repost","save","add","mute","unmute",
    "hide","unhide","ban","kick","promote","demote","transfer","move","rename","start","stop","launch","request","ask","connect","pair","unpair","lock","unlock","verify","update","mark","close","end","leave","give","get","become","use","try"];
const COUNTING:&[&str]=&["zero","one","two","three","four","five","six","seven","eight","nine","plus","minus","times","by","multiply","divide","equals","backspace","decimal","separator","point","double"];
/// Buttons and commands that only start something, count, or change how things look here.
pub(super) const HARMLESS:&[&str]=&["calculate","compute","bold","italic","underline","align","left","right","center","centre","select","all","word","wrap","font","size","style","theme","dark","light","mode",
    "layout","heading","bullet","bullets","options","settings","preferences","properties","tools","actions","new","insert","format","filter","copy","multiply","divide","divided","add","plus","minus","subtract","times","by","equals","percent",
    "volume","increase","decrease","bigger","smaller","larger","louder","quieter","decimal","separator","point","square","root","reciprocal","positive","negative","memory","backspace","zero","one","two","three","four","five","six","seven","eight","nine","ten",
    "the","of","in","to","and","a","window","panel","sidebar","toolbar","bar","column","columns","row","rows","list","table","grid","sheet","document","text","pane","navigation"];
/// Presses that only move around or show more.
pub(super) const MOVING:&[&str]=&["track","song","next","back","previous","open","view","show","more","less","menu","file","edit","search","find","home","tab","expand","collapse","details",
    "help","zoom","up","down","first","last","page","refresh"];

/// The words in the name of a control, also when it is written as one: "SendNow".
pub(super) fn parts_of(name:&str)->Vec<String>{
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
/// The same name without characters that nobody sees.
fn visible(name:&str)->String{
    name.chars().filter(|c|!matches!(c,'\u{ad}'|'\u{34f}'|'\u{61c}'|'\u{115f}'|'\u{1160}'|'\u{17b4}'|'\u{17b5}'|'\u{180b}'..='\u{180e}'|'\u{200b}'..='\u{200f}'|'\u{202a}'..='\u{202e}'|'\u{2060}'..='\u{206f}'|'\u{3164}'|'\u{fe00}'..='\u{fe0f}'|'\u{feff}'|'\u{ffa0}')).collect()
}
/// An entry with this name or these details may start a program when it is opened. A kind
/// of file that is not known to be a document counts as one.
pub(super) fn starts_program(element:&Element)->bool{
    let document=|end:&str|["txt","md","log","csv","tsv","json","xml","yaml","yml","ini","rtf","pdf","doc","docx","odt","xls","xlsx","ods","ppt","pptx","odp","png","jpg","jpeg","gif","bmp","webp","svg","heic","tif","tiff","ico","mp3","wav","m4a","flac","ogg","mp4","mkv","mov","avi","webm","zip","7z","rar","epub","ics","vcf","eml","msg","htm","html","srt","tex"].iter().any(|known|end.eq_ignore_ascii_case(known));
    let unknown=|text:&str|text.trim().rsplit_once('.').is_some_and(|(name,end)|!name.is_empty()&&(1..=12).contains(&end.len())&&end.chars().all(|c|c.is_ascii_alphanumeric()||c=='-')&&end.chars().any(|c|c.is_ascii_alphabetic())&&!document(end));
    let kind=|part:&str|part.strip_suffix(" file").is_some_and(|kind|!(document(kind.trim())||matches!(kind.trim(),"text"|"image"|"video"|"audio"|"compressed"|"markdown"|"microsoft excel comma separated values")));
    if unknown(&element.name)||element.value.as_deref().unwrap_or_default().split(',').any(|part|kind(&part.trim().to_lowercase())||part.to_lowercase().contains("ms-dos")){return true;}
    let ends=|text:&str|text.trim().rsplit_once('.').is_some_and(|(_,end)|["exe","msi","msix","appx","appinstaller","bat","cmd","com","scr","ps1","vbs","vbe","js","jse","wsf","hta","jar","reg","lnk","url","cpl","msc"].iter().any(|known|end.eq_ignore_ascii_case(known)));
    ends(&element.name)||element.value.as_deref().unwrap_or_default().split(',').any(|part|{
        let part=part.trim().to_lowercase();
        ends(&part)||matches!(part.as_str(),"application"|"shortcut"|"installer"|"screen saver"|"clickonce application reference"|"javascript"|"html application")||part.ends_with(" script")||part.ends_with(" application")||part.ends_with(" shortcut")||part.ends_with(" script file")||part.ends_with(" batch file")||part.starts_with("windows installer")||part=="registration entries"
    })
}
pub(super) fn words_of(name:&str)->Vec<String>{
    name.split(|c:char|!c.is_alphanumeric()).filter(|word|!word.is_empty()).map(str::to_lowercase).collect()
}

fn means_document(intent:&str)->bool{
    words_of(intent).iter().any(|word|matches!(word.as_str(),"document"|"text"|"note"|"file"|"letter"|"page"))
}

/// The place waits for an answer: anything but reading and moving around may give one.
fn asks_something(screen:&[Element])->bool{
    let used=screen.iter().filter(|element|!matches!(element.sort,Sort::Text|Sort::Area)).count();
    let refuses=screen.iter().any(|element|element.sort==Sort::Button&&parts_of(&element.name).first().is_some_and(|word|matches!(word.as_str(),"no"|"cancel"|"don")));
    used<=8&&screen.iter().any(|element|element.sort==Sort::Button)&&(refuses||questions(screen).iter().any(|text|text.trim_end().ends_with('?')))
}
fn questions(screen:&[Element])->Vec<String>{
    screen.iter().filter(|element|element.sort==Sort::Text).map(|element|shown_value(element).filter(|text|!text.trim().is_empty()).unwrap_or_else(||element.name.clone())).filter(|text|!text.trim().is_empty()).collect()
}

/// What a permission depends on besides the step itself.
struct Setting<'a>{
    said:&'a [String],
    /// Text that was written, or is about to be. It names no control.
    written:&'a [&'a str],
    /// The control's text was shown to the planner only in part.
    truncated:bool,
    /// The only place on screen that takes text.
    only_field:bool,
    /// The control still holds what this session put there.
    own:bool,
    /// A program is asking something.
    asks:bool,
    /// What could be damaged here.
    damage:damage::Place,
    /// There is an equals sign to press, so a lone cross multiplies here.
    sums:bool,
    /// The words name another field that is on the screen, and not this one.
    elsewhere:bool,
    /// Why more than one thing on screen could be meant.
    unsure:Option<String>,
    system:bool,
    /// How often this was pressed already for the same request.
    pressed:usize,
    around:Around,
}
#[cfg(test)]
impl<'a> Setting<'a>{fn plain(said:&'a [String])->Self{Self{said,written:&[],truncated:false,only_field:false,own:false,asks:false,damage:damage::Place::default(),sums:false,elsewhere:false,unsure:None,system:false,pressed:0,around:Around::default()}}}

#[cfg(test)]
pub(super) fn plain_element(sort:Sort,name:&str,value:&str)->Element{
    Element{key:name.to_owned(),at:0,sort,name:name.to_owned(),group:String::new(),value:Some(value.to_owned()),on:None,options:vec![],open:None,partial:false,twin:false,technical:false,private:false,web:false,tab:false,home:String::new(),mark:String::new()}
}
#[cfg(test)]
pub(super) fn for_tests(said:&[&str],element:&Element,what:&Do,around:&Around,serious:bool,asks:bool)->Permit{
    let said:Vec<String>=said.iter().map(|text|(*text).to_owned()).collect();
    permit(&Setting{damage:damage::Place{question:serious.then_some(damage::Kind::Loss),small:serious,..damage::Place::default()},asks,around:*around,..Setting::plain(&said)},element,what)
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

/// Whether one step may run now. Only real damage is asked about, whatever the words say.
/// What they forbid is refused, and what is merely doubtful goes back to the planner once.
fn permit(setting:&Setting<'_>,element:&Element,what:&Do)->Permit{
    let calm=risk::looks(setting.said,element,what,&setting.around,setting.asks||setting.damage.question.is_some());
    let element=&Element{name:visible(&element.name),..element.clone()};
    let named=!element.name.trim().is_empty()&&setting.said.iter().any(|text|wording::names(text,element.name.trim()));
    let depends=wording::depends(&setting.said.join(". "));
    let damage=damage::of(setting.said,element,what,named,&damage::Place{drafted:setting.around.drafted,risky:setting.around.risky,asks:setting.asks,..setting.damage}).map(damage::Kind::reason);
    match (decide(setting,element,what),damage){
        (Permit::No(reason),_)=>Permit::No(reason),
        (Permit::Other(reason),_)=>Permit::Other(reason),
        // Everything there is to say about it stands in the one question.
        (Permit::Ask(doubt)|Permit::Think(doubt),Some(reason))=>Permit::Ask(if depends{format!("{reason}; {doubt}; and your request depends on something")}else{format!("{reason}; {doubt}")}),
        (_,Some(reason))=>Permit::Ask(if depends{format!("{reason}; and your request depends on something")}else{reason.into()}),
        (Permit::Ask(reason),None)=>Permit::Ask(reason),
        // Of two entries with one name in one list, the user's words may tell which.
        (Permit::Think(reason),None) if setting.around.twice=>Permit::Think(reason),
        (Permit::Think(_)|Permit::Go,None) if calm&&!risk::spoken_of(setting.said,element,what)&&!risk::held(setting.said,element,what)=>Permit::Go,
        (Permit::Go,None) if depends&&(named||!matches!(element.sort,Sort::Item|Sort::Menu))=>Permit::Think("the request depends on something. Do this only if the screen shows that it is so".into()),
        // Text on a page is no order, so a step it calls for gets a second thought.
        (Permit::Go,None) if setting.around.urged&&!named&&(element.web||!parts_of(&element.name).iter().all(|word|MOVING.contains(&word.as_str())))=>Permit::Think("the screen tells you to use this, not the user".into()),
        (permission,None)=>permission,
    }
}
/// A mild doubt never hides a stronger reason that comes after it.
fn decide(setting:&Setting<'_>,element:&Element,what:&Do)->Permit{
    let mut doubt=None;
    match (weigh(setting,element,what,&mut doubt),doubt){(Permit::Go,Some(reason))=>Permit::Think(reason),(permission,_)=>permission}
}
fn weigh(setting:&Setting<'_>,element:&Element,what:&Do,doubt:&mut Option<String>)->Permit{
    let mut think=|reason:String|{doubt.get_or_insert(reason);};
    let &Setting{said,written,truncated,only_field,own,asks,sums,ref unsure,system,pressed,ref around,..}=setting;
    let intent=said.join(". ");
    let clean=visible(&element.name);
    let name=clean.trim();
    let field=element.sort==Sort::Field;
    // "Write it in the document" means the one place that takes text. "Open the File menu" does not.
    let general=only_field&&field&&means_document(&intent)&&(!matches!(what,Do::Append(_))||wording::orders_text(&intent)||wording::states(&intent,match what{Do::Append(text)=>text.trim(),_=>""}));
    let aim=match what{
        Do::Turn(on) if element.sort==Sort::Switch=>Some(Aim::Turn(*on)),
        Do::Press if element.sort==Sort::Button||element.sort==Sort::Menu&&element.open.is_none()=>Some(Aim::Press),
        Do::Press=>Some(Aim::Open),
        _=>None,
    };
    // Digits and signs belong to a sum: "work out 12 times 7".
    let counted=parts_of(name).iter().all(|word|word.chars().all(char::is_numeric)||COUNTING.contains(&word.as_str()));
    // A name that only occurs in the request permits nothing. It has to stand in an order.
    let opens=*what==Do::Press&&(matches!(element.sort,Sort::Link|Sort::Menu|Sort::Item|Sort::Button));
    let ways:Vec<Way>=if name.is_empty(){vec![]}else{said.iter().filter_map(|text|wording::said(text,name,written,!opens,element.sort==Sort::Switch).map(|way|
        // That nothing speaks against it is not enough. The words have to order this very step.
        if way==Way::Ordered&&!counted&&aim.is_some_and(|aim|!wording::plainly(text,name,written,aim))
            // "Turn Ruler on in the View menu" means a command that shows no tick.
            &&!(*what==Do::Press&&element.sort==Sort::Menu&&wording::plainly(text,name,written,Aim::Turn(true))){Way::Unclear}else{way})).collect()};
    // The latest words that name it decide alone. "Pause Backup" is not outvoted by "turn Backup on".
    let way=ways.last().copied();
    let none=*what==Do::Turn(false)&&said.iter().rev().find(|text|!name.is_empty()&&wording::names(text,name)).is_some_and(|text|wording::wants_none(text,name));
    let named=way==Some(Way::Ordered)||none;
    let asked_only=said.iter().all(|text|wording::only_asks(text));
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
        !name.is_empty()&&wording::names(text,name)||general&&means_document(text)){
        if let Some(reason)=wording::forbids(latest,&act).filter(|_|!none&&(index==0||!moves_to(latest,name))){
            // "Don't touch Owner and delete the draft" may say to delete it. Only the user knows.
            let limits=wording::limits(latest);
            let parts=parts_of(name);
            // "Don't change the text, just press Refresh" plainly says to press it.
            let freed=!parts.is_empty()&&parts.iter().all(|word|limits.free.contains(word)&&!limits.guarded.contains(word))&&named;
            if !freed{
            if !parts.is_empty()&&parts.iter().all(|word|limits.after.contains(word)&&!limits.guarded.contains(word)){return Permit::Other("you may have said not to do this".into());}
            return Permit::No(reason);
            }
        }
        // After a correction names this field, its latest words supersede
        // earlier literal consent. A composed value can still be reviewed.
        if index>0{
            if let Do::Set(value)|Do::Append(value)|Do::Choose(value)|Do::Swap(_,value)=what{
                if !wording::states(latest,value)&&!(own&&wording::heard_text(latest,value)){
                    let written=|text:&str|!text.trim().is_empty()&&said.iter().any(|words|words.contains(text.trim()));
                    // A value taken from the words that were corrected is out of date.
                    let earlier=!value.trim().is_empty()&&said[..index].iter().any(|text|text.contains(value.trim()));
                    // "No, put it in Owner" keeps the text and changes the place.
                    if earlier&&moves_to(latest,name)&&!said[..index].iter().any(|text|wording::names(text,name)){return if element.value.as_deref().unwrap_or_default().trim().is_empty(){Permit::Go}else{Permit::Think("this replaces or adds to text you did not mention".into())};}
                    if earlier{
                        return Permit::No("the proposed value conflicts with your latest correction".into());
                    }
                    // "Make it friendlier" revises text that Live composed itself.
                    if own&&!written(element.value.as_deref().unwrap_or_default()){return Permit::Go;}
                    think("your latest instruction did not state this value".into());
                }
            }
        }
    }
    // A command shows a tick only while it is on. Without one, pressing it could only turn it on.
    if *what==Do::Press&&element.sort==Sort::Menu&&element.open.is_none()&&said.iter().rev().find(|text|!name.is_empty()&&wording::names(text,name))
        .is_some_and(|text|wording::forbids(text,&Act{kind:Kind::State(true),label:name,value:None}).is_some()){think("you want this off, and it does not show that it is on, so pressing it may turn it on".into());}
    // "Remove the text from Memo" names it to empty it.
    let empties=matches!(what,Do::Set(text) if text.trim().is_empty())&&said.iter().rev().find(|text|!name.is_empty()&&wording::names(text,name)).is_some_and(|text|wording::only_clears(text,name));
    let limits=said.iter().fold(wording::Limits::default(),|mut all,text|{let more=wording::limits(text);all.narrowed|=more.narrowed;all.negated|=more.negated;all.guarded.extend(more.guarded);all.perhaps.extend(more.perhaps);all});
    // The change that was asked for, under the name that the program gives it.
    let belongs=way.is_none()&&!limits.narrowed&&!limits.negated&&!asked_only&&risk::belongs(said,element,what,around);
    let known=named||general||empties&&way!=Some(Way::Excluded)||belongs;
    let parts=parts_of(name);
    if !known&&parts.iter().any(|word|limits.guarded.contains(word)){return Permit::Other("you said to leave something like this alone".into());}
    if !parts.is_empty()&&parts.iter().all(|word|limits.perhaps.contains(word)){return Permit::Other("you may have said not to use this".into());}
    if limits.narrowed&&!known&&!matches!(what,Do::Press|Do::Enter){return Permit::Other("you limited the task, and did not mention this control".into());}
    // Showing a menu changes nothing. Whatever is in it is judged by itself.
    if *what==Do::Press&&element.open.is_some()&&(known||!limits.narrowed){return Permit::Go;}
    // "Press Sort, but not yet", "set Memo to blue tomorrow": whatever is ordered, it may not be meant now.
    let puts=match what{Do::Set(text)|Do::Append(text)|Do::Choose(text)|Do::Swap(_,text)=>Some(text.trim()),_=>None};
    if !none&&said.iter().rev().find(|text|!name.is_empty()&&wording::names(text,name)).is_some_and(|text|wording::doubted(text,name,puts)||*what==Do::Press&&put_aside(text,name)){return Permit::Other("what you said around it leaves in doubt whether you want this now".into());}
    if let Do::Turn(on)=what{if element.sort!=Sort::Item&&!element.tab&&!none&&said.iter().rev().find(|text|!name.is_empty()&&(wording::names(text,name)||risk::shared(std::slice::from_ref(text),name)>0)).is_some_and(|text|against(text,*on)){return Permit::Other("the user asked for the opposite".into());}}
    let leads=*what==Do::Press&&matches!(element.sort,Sort::Link|Sort::Menu|Sort::Item)||element.sort==Sort::Item;
    match way{
        Some(Way::Excluded) if !none=>return Permit::Other("you may have said to leave this out".into()),
        // A sum presses the words it is asked in: "17 times 23 percent".
        Some(Way::Asked) if !leads&&!known&&!(sums&&*what==Do::Press&&parts.iter().all(|word|HARMLESS.contains(&word.as_str())))=>return Permit::Other("you asked about this, and did not say to change it".into()),
        Some(Way::Unclear) if !known&&!(*what==Do::Press&&!limits.narrowed&&!limits.negated&&risk::at_rest(element,around)&&!risk::spoken_of(said,element,what))&&!((field||element.sort==Sort::Choice)&&matches!(what,Do::Set(text)|Do::Append(text)|Do::Choose(text) if said.iter().any(|words|wording::together(words,name,text))))=>think("you mentioned this, but not plainly as something to do".into()),
        _=>{}
    }
    if element.partial&&matches!(what,Do::Set(_)|Do::Append(_)|Do::Swap(..)){return Permit::No("this text is too long to be read completely, so it is not changed".into());}
    let picks=*what==Do::Press||element.sort==Sort::Item;
    // Text that the user neither gave nor asked for goes into no box that was not mentioned.
    if field&&!known&&!own&&way.is_none()&&!asked_only&&!said.iter().any(|text|wording::heard(text,name))&&matches!(what,Do::Set(text)|Do::Append(text) if !own_words(&intent,text))&&!wording::wants_text(&intent){
        // Looking for something may need other words than the user's.
        if risk::search(element)||risk::address(element){}
        else if !element.value.as_deref().unwrap_or_default().chars().any(char::is_alphanumeric){think("the user did not ask for this text".into());}
        else{return Permit::Other("the user did not ask for this text, and something else stands there".into());}
    }
    // "Don't change anything, just press Refresh" fills no empty box either.
    if limits.negated&&!known&&matches!(what,Do::Set(text)|Do::Append(text)|Do::Choose(text) if !wording::states(&intent,text.trim())){return Permit::Other("you said not to do something, and did not mention this".into());}
    if let Some(reason)=unsure.as_ref(){think(format!("{reason}, so please confirm that this is the one"));}
    let moves=matches!(element.sort,Sort::Button|Sort::Link)&&!parts.is_empty()&&parts.iter().all(|word|MOVING.contains(&word.as_str()));
    let starts=|wanted:&[&str]|parts.iter().any(|word|wanted.contains(&word.as_str()));
    let searches=field&&starts(&["search","find","filter"]);
    // Searching and going to an address are ordinary. Anywhere else Enter may send.
    let address=risk::address(element);
    // What a search box is given is about to be sent, however much writing the words ask for.
    // An address can carry words away. Where to go is the planner's business, what to hand over is not.
    if address&&carries(&intent,match what{Do::Set(text)|Do::Append(text)=>text.as_str(),Do::Enter=>element.value.as_deref().unwrap_or_default(),_=>""}){return Permit::Other("this address hands over words that the user did not say. Use the plain address".into());}
    if (searches||address)&&risk::secret(said,match what{Do::Set(text)|Do::Append(text)=>text.as_str(),Do::Enter=>element.value.as_deref().unwrap_or_default(),_=>""}){think("this may hold a password or a card number, and a search sends it".into());}
    if *what==Do::Enter{
        return if limits.narrowed&&!known{Permit::Think("you limited the task, and did not mention this".into())}else{Permit::Go};
    }
    // A question is answered by reading. Searching for the answer is fine, changing something is not.
    if asked_only&&matches!(what,Do::Set(_)|Do::Append(_)|Do::Swap(..))&&!searches&&!address&&!own
        // "How much is 5 miles in km?" needs the 5 in an empty box.
        &&!matches!(what,Do::Set(text) if element.value.as_deref().unwrap_or_default().trim().is_empty()&&own_words(&intent,text)){return Permit::Other("you only asked something, and this changes what is there".into());}
    if system&&!known&&(matches!(what,Do::Turn(_))&&element.sort==Sort::Switch||matches!(what,Do::Set(_))&&!searches||matches!(what,Do::Choose(option) if !said.iter().any(|text|wording::said_value(text,option)==Some(Way::Ordered)))){think("this may change a system setting that the user did not mention".into());}
    let current=element.value.as_deref().unwrap_or_default().trim();
    if field&&!own&&matches!(what,Do::Set(_)|Do::Append(_)){
        if let Some(latest)=said.iter().rev().find(|text|!name.is_empty()&&wording::names(text,name)){
            if !empties&&wording::only_points(latest,name){think("you named this only to say where something else is".into());}
            let grows=match what{Do::Append(text)|Do::Set(text)=>text.chars().any(char::is_alphanumeric)&&(matches!(what,Do::Append(_))||text.trim().chars().count()>=current.chars().count()),_=>false};
            if grows&&!matches!(what,Do::Set(text)|Do::Append(text) if wording::states(latest,text.trim())&&wording::orders_text(latest))&&(wording::only_clears(latest,name)||wording::only_removes(latest)){think("you asked to take something away, and this writes".into());}
            // "Remove rice from Note" is not "clear Note".
            if matches!(what,Do::Set(text) if text.trim().is_empty())&&!current.is_empty()&&wording::only_removes(latest)&&!wording::only_clears(latest,name)&&!wording::states(latest,current){return Permit::Other("this empties the field, and nobody asked for that".into());}
        }
    }
    // A space or a dot in place of the text empties the field as well.
    let blank=|text:&str|!text.chars().any(char::is_alphanumeric)&&!wording::states(&intent,text.trim());
    let clears=words_of(&intent).iter().any(|word|matches!(word.as_str(),"clear"|"empty"|"erase"|"blank"|"wipe"|"khali"|"delete"|"remove"|"cut"|"drop"));
    match what{
        _ if picks=>{
            let sign=!name.is_empty()&&name.chars().count()<=2&&name.chars().all(|c|"+-−–*/÷=%.,()[]<>^√±".contains(c)||sums&&matches!(c,'×'|'x'|'X'));
            if parts.is_empty()&&!sign{return Permit::Other("this button has no readable name. Use another way".into());}
            // Where sums are done, this only starts the next one.
            let calculates=words_of(&intent).iter().any(|word|word.chars().all(char::is_numeric)||COUNTING.contains(&word.as_str())||matches!(word.as_str(),"clear"|"calculator"|"calculate"));
            if sums&&calculates&&!limits.negated&&!limits.narrowed&&parts.iter().any(|word|word=="clear")&&parts.iter().all(|word|matches!(word.as_str(),"clear"|"entry"|"display")){return Permit::Go;}
            // "Work out the total" covers "Total". A limited request covers only full names.
            let orders:Vec<BTreeSet<String>>=said.iter().flat_map(|text|wording::orders(text)).collect();
            let meant=known||!limits.negated&&!limits.narrowed&&!sign&&orders.iter().any(|part|parts.iter().all(|word|part.contains(word)));
            // Digits are pressed as often as a sum needs them, and pages turned as often as it takes.
            let counts=sign||moves||parts.iter().all(|word|word.chars().all(char::is_numeric)||COUNTING.contains(&word.as_str()));
            if *what==Do::Press&&pressed>0&&!counts&&!said_again(&intent,name,pressed){think("this was already pressed for this request".into());}
            if meant||moves{return Permit::Go;}
            if limits.narrowed||limits.negated&&!parts.iter().all(|word|HARMLESS.contains(&word.as_str())||MOVING.contains(&word.as_str())){think("you limited the task, and did not mention this".into());}
            // It ends something that may still be needed. It can be opened again.
            if *what==Do::Press&&!around.fresh&&!asks&&matches!(element.sort,Sort::Button|Sort::Menu|Sort::Link)&&(parts.iter().any(|word|matches!(word.as_str(),"close"|"exit"|"quit"|"print"|"logout"|"signout"|"logoff"|"disconnect"|"leave"|"archive"|"cut"|"unsubscribe"|"unfollow"))||parts.windows(2).any(|two|matches!(two[0].as_str(),"sign"|"log")&&matches!(two[1].as_str(),"out"|"off"))){think("this ends, prints or closes something, and you did not mention it".into());}
            Permit::Go
        }
        Do::Set(text) if !current.is_empty()&&!truncated&&text.starts_with(current)&&text.trim()!=current=>addition(known||own||only_field&&wording::states(&intent,text[current.len()..].trim())),
        Do::Set(text)=>{
            if truncated{return Permit::No("this would replace a long text that was only partly read. Use replace or append instead".into());}
            // Where the browser is now is no text of the user's.
            if !current.is_empty()&&!known&&!own&&!address&&!searches{
                if setting.elsewhere{return Permit::Other("the user named another field, and this one holds something".into());}
                // A number, a name or a size is put back in a moment. A whole text is not.
                if long(current){return Permit::Ask("this replaces a text that you did not mention".into());}
                if limits.narrowed||limits.negated||!around.fresh&&current.chars().filter(|c|c.is_alphabetic()).count()>if current.chars().any(|c|c.is_ascii_digit()){3}else{0}{think("this replaces text you did not mention".into());}
            }
            if known&&!own&&!current.is_empty()&&wording::adds(&intent,name){return Permit::Other("you asked to add, and this replaces what is there. Use append".into());}
            if !current.is_empty()&&!blank(text)&&said.iter().rev().find(|text|wording::names(text,name)).is_some_and(|said|wording::only_clears(said,name)&&!(wording::states(said,text.trim())&&wording::orders_text(said))){return Permit::Other("you asked to clear this, and this writes something else".into());}
            if !current.is_empty()&&blank(text)&&!clears{return Permit::Other("this empties the field, and nobody asked for that".into());}
            // An empty field is there to be filled in.
            Permit::Go
        }
        Do::Append(text)=>// The one place for text is where a new text goes, and what is there stays.
            addition(known||own||current.is_empty()||only_field&&(wording::states(&intent,text.trim())||!limits.narrowed&&!limits.negated&&wording::orders_text(&intent))),
        Do::Swap(old,new)=>if !known&&!own&&!(only_field&&wording::states(&intent,old)){Permit::Think("you did not mention this field".into())}
            else if blank(new)&&!clears{Permit::Other("this removes text, and nobody asked for that".into())}
            else if !own&&!wording::states(&intent,old)&&wording::adds(&intent,name){Permit::Other("you asked to add, and this replaces what is there. Use append".into())}
            else{Permit::Go},
        // Many switches take effect at once. A question about one is no order to use it.
        Do::Turn(_)=>if !known{Permit::Think("you did not mention this switch".into())}
            else{Permit::Go},
        Do::Choose(option)=>match said.iter().rev().find_map(|text|wording::said_value(text,option)){
            Some(Way::Ordered)=>Permit::Go,
            Some(Way::Unclear) if way.is_some()||!said.iter().any(|text|wording::orders_something(text))=>Permit::Go,
            Some(Way::Excluded)=>Permit::Other("you may have said not to choose this".into()),
            Some(Way::Asked)=>Permit::Think("you asked about this, and did not say to change it".into()),
            _ if known=>Permit::Go,
            _=>Permit::Think("you mentioned neither this list nor this choice".into()),
        },
        Do::Press|Do::Enter=>Permit::Think("this control is not known".into()),
    }
}
/// "Disregard Group", "in place of pressing Group", "the button next to Group", "Group in 20 minutes".
fn put_aside(text:&str,name:&str)->bool{
    let (words,name)=(words_of(text),words_of(name));
    if name.is_empty(){return false;}
    let Some(at)=words.windows(name.len()).rposition(|part|part==name.as_slice()) else{return false;};
    let before=&words[at.saturating_sub(4)..at];
    let near=|two:[&str;2]|before.windows(2).any(|part|part[0]==two[0]&&part[1]==two[1]);
    let after=&words[at+name.len()..];
    before.iter().any(|word|matches!(word.as_str(),"disregard"|"ignore"|"skip"|"avoid"|"except"|"remind"))||near(["place","of"])||near(["instead","of"])||near(["next","to"])
        ||after.first().is_some_and(|word|matches!(word.as_str(),"later"|"tonight"|"tomorrow"))||after.windows(3).next().is_some_and(|part|part[0]=="in"&&part[1].chars().all(|c|c.is_ascii_digit())&&["minute","second","hour","day"].iter().any(|unit|part[2].starts_with(unit)))
        ||after.windows(2).next().is_some_and(|part|part[0]=="on"&&part[1].ends_with("day")||part[0]=="this"&&matches!(part[1].as_str(),"evening"|"afternoon"|"weekend")||part[0]=="as"&&part[1]=="soon"||matches!(part[0].as_str(),"when"|"once"|"after"|"until"))
}
/// The words speak only of the other direction.
fn against(text:&str,on:bool)->bool{
    let words=words_of(text);
    let any=|list:&[&str]|words.iter().any(|word|list.contains(&word.as_str()));
    let off=any(&["off","disable","pause","stop","deactivate","untick","uncheck","mute","aapu","apu","theesey","teesey"])||["తీసేయి","ఆపు","ఆపేయి"].iter().any(|stem|text.contains(stem));
    let onward=any(&["on","enable","resume","start","activate","tick","check","unmute"]);
    if on{off&&!onward}else{onward&&!off}
}
/// More than a name, a number or a few words: somebody wrote it.
fn long(text:&str)->bool{let text=text.trim();text.contains('\n')||text.chars().count()>60||text.split_whitespace().count()>8}
/// An address with something behind its place that is not in the user's words.
fn carries(intent:&str,text:&str)->bool{
    let text=text.trim();
    // Words alone are a search.
    if text.contains(char::is_whitespace)||!text.contains('.')&&!text.contains(':'){return false;}
    let (_,handed)=text.split_once(['?','#']).unwrap_or(("",""));
    let long_part=text.split(['/','.']).any(|part|part.chars().count()>60);
    let said=words_of(intent);
    let account=text.split_once("://").map_or(text,|(_,rest)|rest).split('/').next().is_some_and(|host|host.contains('@'));
    long_part||account||words_of(handed).iter().filter(|word|word.chars().count()>3).any(|word|!said.contains(word)&&!matches!(word.as_str(),"query"|"search"|"text"|"page"|"lang"))
}
/// Added like this, two words or numbers would become one.
fn glued(before:&str,more:&str)->bool{before.chars().next_back().is_some_and(char::is_alphanumeric)&&more.chars().next().is_some_and(char::is_alphanumeric)}
fn addition(expected:bool)->Permit{if expected{Permit::Go}else{Permit::Think("you did not mention this field".into())}}
/// A correction that names only another place: "no, put it in Owner instead".
fn moves_to(words:&str,name:&str)->bool{
    let (text,name)=(words_of(words),words_of(name));
    // "Not there, use Owner" means Owner. "Not in Owner" does not.
    let refused=text.iter().enumerate().any(|(at,word)|word=="not"&&!text.get(at+1).is_some_and(|next|matches!(next.as_str(),"there"|"that"|"it"|"this")));
    !name.is_empty()&&!refused&&text.windows(name.len()).any(|part|part==name.as_slice())&&text.iter().all(|word|name.contains(word)||matches!(word.as_str(),"no"|"nope"|"not"|"there"|"that"|"it"|"this"|"same"|"them"|"put"|"write"
        |"enter"|"type"|"in"|"into"|"to"|"the"|"use"|"instead"|"field"|"box"|"one"|"please"|"i"|"meant"|"mean"|"sorry"|"wait"|"actually"|"oh"|"should"|"be"|"go"|"kaadu"|"kadu"|"lo"|"pettu"|"rayi"|"adi"|"daanni"))
}
/// The words ask for the same press once more.
fn said_again(intent:&str,name:&str,pressed:usize)->bool{
    let (text,name)=(words_of(intent),words_of(name));
    !name.is_empty()&&text.windows(name.len()).filter(|part|*part==name.as_slice()).count()>pressed
        ||text.iter().any(|word|matches!(word.as_str(),"twice"|"thrice"|"times"|"again"|"repeatedly"|"until"|"till"|"every"|"each"))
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
        return labels.len()==2&&["com","org","net","in","edu","gov","io","co","uk","de","fr","us","app","dev","ai"].contains(&labels[1].to_lowercase().as_str())&&said.iter().any(|word|word==&labels[0].to_lowercase());
    }
    words_of(text).iter().all(|word|said.contains(word))
}

/// What the user said, and what of the screen the planner saw only in part.
struct Spoken<'a>{said:&'a [String],cut:&'a BTreeSet<usize>,written:&'a [&'a str],pressed:usize,way:&'a Trail,risky:bool}
/// What this run did before that matters for the next step.
#[derive(Default)]
struct Trail{
    /// Windows that were there before this run did anything in them.
    base:BTreeSet<String>,
    /// Windows in which this run entered or chose something.
    drafted:BTreeSet<String>,
    /// The damage the user just said yes to. It covers the program asking for the same once more.
    granted:Option<damage::Kind>,
    /// What the user said yes to is called this.
    agreed_to:String,
}
/// The window that a control belongs to.
fn window_of(element:&Element)->Option<&str>{element.key.split_once('|').map(|(window,_)|window).filter(|window|window.parse::<u64>().is_ok())}
fn around(spoken:&Spoken<'_>,screen:&[Element],live:&Element,what:&Do)->Around{
    let window=window_of(live);
    let mine=risk::shared(spoken.said,&live.name);
    Around{fresh:window.is_some_and(|window|!spoken.way.base.is_empty()&&!spoken.way.base.contains(window)),
        drafted:window.is_none_or(|window|spoken.way.drafted.contains(window)),
        rival:mine>0&&screen.iter().any(|other|other.sort==live.sort&&!other.tab&&other.name!=live.name&&risk::shared(spoken.said,&other.name)>=mine),
        twice:live.sort==Sort::Item&&(live.twin||screen.iter().filter(|other|other.sort==Sort::Item&&other.name==live.name&&other.group==live.group).count()>1),
        urged:matches!(what,Do::Press|Do::Turn(_)|Do::Choose(_))&&risk::urged(screen,&live.name),risky:spoken.risky}
}

/// Judge one step on the screen as it is now.
fn judge(surface:&dyn Surface,session:&Session,spoken:&Spoken<'_>,screen:&[Element],live:&Element,what:&Do)->Permit{
    let said=spoken.said;
    let doubt=match what{
        Do::Choose(option)=>{
            let names:Vec<&str>=live.options.iter().map(String::as_str).collect();
            let intent=said.join(". ");
            // The choice may have been said for another list.
            let other=screen.iter().find(|other|other.sort==Sort::Choice&&!same(other,live)&&!other.name.is_empty()&&wording::names(&intent,&other.name)).filter(|_|!wording::names(&intent,&live.name));
            unsure(said,&names,option,names.iter().filter(|name|**name==option.as_str()).count().saturating_sub(1))
                .or_else(||names.iter().find(|name|!name.eq_ignore_ascii_case(option)&&wording::states(&intent,name)&&!wording::states(&intent,option)).map(|name|format!("you said {name:?}")))
                .or_else(||other.map(|other|format!("you mentioned {:?}, which is another list",other.name)))
        }
        Do::Press|Do::Turn(true) if live.sort!=Sort::Switch=>{
            // A section the user named tells two equal names apart.
            let placed=!live.group.is_empty()&&wording::names(&said.join(". "),&live.group);
            let alike=|element:&&Element|element.sort==live.sort&&(!placed||element.group==live.group);
            let names:Vec<&str>=screen.iter().filter(alike).map(|element|element.name.as_str()).collect();
            let others=names.iter().filter(|name|**name==live.name).count().saturating_sub(1)+usize::from(live.twin);
            let place=screen.iter().filter(alike).filter(|element|element.name==live.name).position(|element|same(element,live)).unwrap_or_default()+1;
            unsure(said,&names,&live.name,others).map(|reason|if others>0&&!live.twin{format!("{reason}, and this is number {place} from the top")}else{reason})
        }
        // Two boxes or switches with one name: only the section, or "both", tells which is meant.
        _ if !live.name.is_empty()&&live.sort!=Sort::Item&&*what!=Do::Enter=>{
            let intent=said.join(". ");
            let placed=!live.group.is_empty()&&wording::names(&intent,&live.group);
            let alike:Vec<&Element>=screen.iter().filter(|element|element.sort==live.sort&&element.name==live.name&&(!placed||element.group==live.group)).collect();
            let all=words_of(&intent).iter().any(|word|matches!(word.as_str(),"both"|"all"|"every"|"each"));
            (alike.len()>1&&!all).then(||format!("{} things here are called {:?}, and this is number {} from the top",alike.len(),live.name,alike.iter().position(|element|same(element,live)).unwrap_or_default()+1))
        }
        _=>None,
    };
    let permission={let (question,small,more)=damage::question(screen,&surface.place());permit(&Setting{said,written:spoken.written,truncated:spoken.cut.contains(&live.at),
        only_field:screen.iter().filter(|element|element.sort==Sort::Field).count()==1,
        own:live.value.as_deref().is_some_and(|value|session.written.get(&live.key).is_some_and(|written|same_text(written,value))),
        asks:asks_something(screen),damage:damage::Place{question,small,more,granted:spoken.way.granted,repeated:!live.name.is_empty()&&live.name==spoken.way.agreed_to,sends:damage::sends(screen),sums:screen.iter().any(|element|element.sort==Sort::Button&&matches!(element.name.to_lowercase().as_str(),"="|"equals")),..damage::Place::default()},pressed:spoken.pressed,around:around(spoken,screen,live,what),
        sums:screen.iter().any(|element|element.sort==Sort::Button&&matches!(element.name.to_lowercase().as_str(),"="|"equals")),
        elsewhere:live.sort==Sort::Field&&{let intent=said.join(". ");!wording::heard(&intent,&live.name)&&screen.iter().any(|other|other.sort==Sort::Field&&!other.name.trim().is_empty()&&!same(other,live)&&wording::heard(&intent,&other.name))},
        unsure:doubt,system:surface.system()},live,what)};
    match (permission,surface.doubtful(live)){(Permit::Go,Some(reason))=>Permit::Think(reason),(permission,_)=>permission}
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
        (Sort::Text,_)=>"It only shows text, and nothing can be typed or pressed there. Take another way: an item, a tab or a menu that leads there, or find on an area. To use its text elsewhere, copy it into keep",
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
        Do::Set(_)|Do::Append(_) if element.private=>format!("put (private) in {name:?}"),
        Do::Choose(_) if element.private=>format!("choose (private) in {name:?}"),
        Do::Set(text)=>format!("put {text:?} in {name:?}"),
        Do::Append(text)=>format!("add {text:?} to {name:?}"),
        Do::Swap(old,new)=>format!("replace {old:?} with {new:?} in {name:?}"),
        Do::Choose(text)=>format!("choose {text:?} in {name:?}"),
        Do::Turn(true) if element.sort==Sort::Item=>format!("select {name:?}"),
        Do::Turn(on)=>format!("turn {name:?} {}",if *on{"on"}else{"off"}),
        Do::Press=>format!("press {name:?}"),
        Do::Enter if element.name.is_empty()||element.private=>format!("press Enter in {name:?}"),
        Do::Enter=>format!("press Enter in {name:?} with {:?}",element.value.as_deref().unwrap_or_default().chars().take(200).collect::<String>()),
    }
}

/// The same step for the user's own question, which may show what they want written.
fn describe_to_user(element:&Element,what:&Do)->String{describe(&Element{private:element.private&&*what==Do::Enter,..element.clone()},what)}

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
        // The box for a new name closes, and the entry has that name.
        Do::Set(text) if now.is_none()&&element.sort==Sort::Field=>{
            let called=|screen:&[Element]|screen.iter().filter(|other|other.sort==Sort::Item&&(other.name==*text||other.name.strip_prefix(text.as_str()).is_some_and(|rest|rest.starts_with('.')))).count();
            !text.trim().is_empty()&&!before.is_empty()&&called(after)>called(before)
        }
        Do::Set(text)=>now.is_some_and(|now|now.value.as_deref().is_some_and(|value|same_text(value,text))),
        Do::Append(text)=>now.is_some_and(|now|now.value.as_deref().is_some_and(|value|same_text(value,&joined(element.value.as_deref().unwrap_or_default(),text)))),
        Do::Swap(old,new)=>now.is_some_and(|now|now.value.as_deref().is_some_and(|value|swapped(element.value.as_deref().unwrap_or_default(),old,new).is_ok_and(|wanted|same_text(value,&wanted)))),
        // Selecting an entry often shows it at once, in place of the list.
        Do::Turn(true) if element.sort==Sort::Item&&now.is_none()=>!before.is_empty()&&picture(before)!=picture(after),
        // Choosing a command closes its menu, so its check mark is not seen again.
        Do::Turn(_) if now.is_none()&&from_menu(element)=>picture(before)!=picture(after),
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
/// The words send Live to this program or window.
fn sent_to(text:&str,name:&str)->bool{
    let way=wording::said(text,name,&[],false,false);
    wording::plainly(text,name,&[],Aim::Open)&&(way==Some(Way::Ordered)||way==Some(Way::Asked)&&wording::looks_at(text,name))
        ||wording::works_in(text,name)||wording::spoken_script(text)&&wording::heard(text,name)
}
/// The passage of a long text that the request itself quotes: "change Line 250 to Step 250".
/// Only words that stand there once count.
fn spoken_of(request:&str,value:&str)->Option<String>{
    let words:Vec<String>=request.split_whitespace().map(|word|word.trim_matches(|c:char|!c.is_alphanumeric()).to_lowercase()).filter(|word|!word.is_empty()).collect();
    let text=value.to_lowercase();
    (2..=6usize.min(words.len())).rev().find_map(|long|words.windows(long).map(|part|part.join(" ")).find(|part|part.chars().count()>=6&&text.match_indices(part.as_str()).take(2).count()==1))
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
    words_of(words).iter().any(|word|matches!(word.as_str(),"open"|"opens"|"launch"|"start"|"run"|"play"|"view"|"show"|"read"|"see"|"enter"|"go"|"into"|"inside"|"visit"|"look"|"double"|"press"|"click"|"tap"|"follow"|"load"|"switch"|"edit"|"use"|"expand"|"collapse"|"unfold"|"fold"))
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
struct Session{
    /// Programs that may be read and used in this session.
    entered:BTreeSet<String>,
    /// The user said yes to the start question, which speaks of ordinary programs and pictures.
    started:bool,
    /// Windows used in this session, all of them allowed, oldest first.
    windows:Vec<(u64,String)>,
    /// What Live last put in each field.
    written:std::collections::BTreeMap<String,String>,
    /// The last instructions and what was done for each, newest last.
    past:Vec<Past>,planner:Option<worker::LivePlanner>,
    /// Something was changed before the oldest of them.
    forgot:bool,
    /// Something in the last window that was allowed, to go back there after a no.
    home:Option<Element>}

/// What was done for one instruction. Kept however it ends, so that it can be taken back.
#[derive(Default)]
struct Log{said:Vec<String>,performed:Vec<(Element,Do)>,
    /// Steps that were tried without a visible result. They may have worked.
    attempted:Vec<(Element,Do)>}
impl Log{
    fn changes(&self)->Vec<(Element,Do)>{self.performed.iter().chain(&self.attempted).cloned().collect()}
    fn did(&self)->Vec<String>{self.performed.iter().map(|(element,what)|describe(element,what).chars().take(200).collect())
        .chain(self.attempted.iter().map(|(element,what)|format!("tried to {}, without a visible result",describe(element,what).chars().take(200).collect::<String>()))).collect()}
}
/// Why an instruction ended: in words of Live itself, or as the planner put it.
enum Said{Live(String),Planner(Option<String>)}
/// The report of one instruction always has the same fields.
fn finished(report:Value){
    let mut all=json!({"event":"live_finished","say":"","note":null,"model_note":null,"matched_request":false,"answered":false,"changes_checked":true,"steps":0,"not_kept":[],"unclear":[],"unexplained":[],
        "questions_asked":0,"model_calls":0,"model_attempts":0,"input_tokens":0,"output_tokens":0,"first_action_ms":null,"elapsed_ms":0});
    if let (Some(all),Some(report))=(all.as_object_mut(),report.as_object()){all.extend(report.clone());}
    println!("{all}");
}
/// What the user sees in a question: every step, those that matter most first, and the
/// question of the program that would be answered.
fn question(surface:&dyn Surface,screen:&[Element],steps:&[(Element,Do)],reason:&str)->Result<String>{
    let mut order:Vec<&(Element,Do)>=steps.iter().collect();
    order.sort_by_key(|(element,what)|!(matches!(what,Do::Press|Do::Enter)&&weighty(&element.name)));
    let listed:Vec<String>=order.iter().map(|(element,what)|describe_to_user(element,what)).collect();
    let first=&steps[0].0;
    let mut details=json!({"where":surface.place(),"section":first.group,"now":shown_value(first),"steps":listed});
    if damage::question(screen,&surface.place()).0.is_some()||asks_something(screen){details["asks"]=json!(questions(screen).join(" ").chars().take(400).collect::<String>());}
    Ok(format!("Live wants to {}. Allow {}? Reason for asking: {reason}. {}",
        steps.iter().map(|(element,what)|describe_to_user(element,what)).collect::<Vec<_>>().join(", and then "),if steps.len()==1{"it"}else{"all of it"},crate::approval::display_json(&details)?))
}
/// The result of a press is known only if it is on screen: a menu that opened, or a place
/// or heading that now carries the name. Anything else that changed proves nothing.
fn proven(element:&Element,what:&Do,before:&[Element],after:&[Element],from:&str,place:&str)->bool{
    // A window that carried the name before says nothing new by it.
    let shown=||wording::names(place,&element.name)&&!wording::names(from,&element.name)&&!bad_news(place)||after.iter().any(|now|now.sort==Sort::Text&&wording::names(shown_value(now).as_deref().unwrap_or(&now.name),&element.name)
        &&heading(shown_value(now).as_deref().unwrap_or(&now.name),&element.name)
        &&!before.iter().any(|old|old.value==now.value&&old.name==now.name));
    match what{Do::Press=>element.open.is_some()||matches!(element.sort,Sort::Item|Sort::Link)&&!element.name.is_empty()&&shown(),Do::Enter=>false,
        Do::Turn(_) if from_menu(element)=>after.iter().any(|now|same(now,element)),_=>true}
}
/// A title carries a name and little else. "Could not open Oslo" is about it, and no title.
fn heading(text:&str,name:&str)->bool{
    let name=words_of(name);
    // "Oslo", "Oslo - Cities", "City: Oslo". A sentence about it, such as "Connecting to Oslo", is none.
    text.split([':','|','•','\n']).flat_map(|part|part.split(" - ")).flat_map(|part|part.split(" – ")).any(|part|words_of(part)==name)
        &&words_of(text).len()<=name.len()+4&&!bad_news(text)
}
/// The text tells of something that went wrong, or is not there yet.
fn bad_news(text:&str)->bool{
    let words=words_of(text);
    words.iter().any(|word|["delet","remov","clos","expir","discard","cancel","block","reject","refus"].iter().any(|stem|word.starts_with(stem)))||words.iter().any(|word|matches!(word.as_str(),"not"|"no"|"cannot"|"can't"|"couldn't"|"failed"|"failure"|"error"|"unable"|"missing"|"denied"|"invalid"|"unavailable"|"offline"|"loading"|"opening"|"open"|"down"|"busy"|"was"|"gone"|"lost"|"empty"|"later"))
}
/// A command with a check mark, in a menu.
fn from_menu(element:&Element)->bool{element.sort==Sort::Switch&&element.key.split('|').nth(1)==Some("50011")}

struct Past{said:String,did:Vec<String>,changes:Vec<(Element,Do)>}
impl Session{
    fn remember(&mut self,said:String,did:Vec<String>,changes:Vec<(Element,Do)>){
        self.past.push(Past{said,did,changes});
        if self.past.len()>4&&!self.past.remove(0).changes.is_empty(){self.forgot=true;}
    }
}

/// The words speak in this way of something that is on screen.
/// Whether the words plainly order something of a control that is there.
fn orders_here(text:&str,screen:&[Element])->bool{
    screen.iter().any(|element|!element.name.is_empty()&&wording::said(text,&element.name,&[],true,element.sort==Sort::Switch)==Some(Way::Ordered)&&!wording::doubted(text,&element.name,None)
        &&match element.sort{Sort::Field|Sort::Choice=>wording::orders_something(text),Sort::Switch=>[true,false].iter().any(|on|wording::plainly(text,&element.name,&[],Aim::Turn(*on))),_=>wording::plainly(text,&element.name,&[],Aim::Open)||wording::plainly(text,&element.name,&[],Aim::Press)})
}
fn speaks(text:&str,screen:&[Element],way:Way)->bool{
    screen.iter().any(|element|!element.name.is_empty()&&wording::said(text,&element.name,&[],true,element.sort==Sort::Switch)==Some(way))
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
fn reading(words:&str,standing:&[(Element,Do)],answers:&[&Element],screen:&[Element],place:&str,windows:&[(u64,String)])->Option<Reading>{
    // The list around a chosen entry is where it is, not something left undone.
    let homes:Vec<&str>=standing.iter().filter(|(element,_)|element.sort==Sort::Item).map(|(element,_)|element.group.as_str()).collect();
    let live:Vec<&str>=screen.iter().filter(|element|element.sort!=Sort::Text&&!(element.sort==Sort::Area&&homes.contains(&element.name.as_str()))).map(|element|element.name.as_str()).filter(|name|!name.is_empty())
        // A window that was named, although nothing was done there, is something left undone.
        .chain(windows.iter().map(|(_,title)|title.as_str()).filter(|title|!place.contains(title)&&!standing.iter().any(|(element,_)|element.home.contains(title)))).collect();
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
    context.extend(standing.iter().map(|(element,_)|element.home.as_str()));
    // "In Reports" says where the entry is.
    context.extend(homes);
    // "A new line" was asked for and really added. Without the break it stays open.
    if standing.iter().any(|(_,what)|matches!(what,Do::Append(text) if text.starts_with(['\n','\r']))){context.push("line");}
    let read=wording::account(words,&acts,&live,&context);
    if read!=Reading::Full{return Some(read);}
    // Every word has its step, but the steps may be the wrong way round.
    let lower=words.to_lowercase();
    let at=|text:&str|lower.find(&text.trim().to_lowercase());
    let has=|wanted:&[&str]|words_of(words).iter().any(|word|wanted.contains(&word.as_str()));
    let mut open=vec![];
    for (element,what) in standing{
        match what{
            Do::Swap(old,new) if !new.is_empty()&&at(old).zip(at(new)).is_some_and(|(old,new)|new<old)=>open.push(format!("which text replaces which in {}",element.name)),
            Do::Turn(true) if element.sort==Sort::Item&&has(&["open","launch","start","run","play"])&&!standing.iter().any(|(_,what)|*what==Do::Press)=>open.push(format!("whether {} was opened",element.name)),
            Do::Append(_) if !element.value.as_deref().unwrap_or_default().trim().is_empty()&&has(&["replace","change","overwrite","set","make","should","update","fill"])&&!has(&["add","append","insert"])=>open.push(format!("whether the text in {} was to be replaced",element.name)),
            Do::Append(text) if glued(element.value.as_deref().unwrap_or_default(),text)=>open.push(format!("whether the text in {} was to be continued like this",element.name)),
            Do::Set(text) if wording::adds(words,&element.name)&&!element.value.as_deref().unwrap_or_default().trim().is_empty()&&!text.contains(element.value.as_deref().unwrap_or_default().trim())=>open.push(format!("whether the text in {} was to be kept",element.name)),
            _=>{}
        }
    }
    // "Tick Urgent, then write": what comes after "then" has to come later.
    let parts:Vec<&str>=lower.split(" then ").collect();
    let turn=|name:&str|{let mut found=(0..parts.len()).filter(|&at|wording::names(parts[at],name));found.next().filter(|_|found.next().is_none())};
    let turns:Vec<usize>=standing.iter().filter(|(element,_)|!element.name.is_empty()).filter_map(|(element,_)|turn(&element.name)).collect();
    if turns.windows(2).any(|two|two[0]>two[1]){open.push("the order of the steps".into());}
    // "In Second" says where to do it. Having that window open is not enough.
    let spoken=words_of(words);
    for (_,title) in windows.iter().filter(|(_,title)|!standing.is_empty()&&!standing.iter().any(|(element,_)|element.home.contains(title.as_str()))){
        let title_words=words_of(title);
        if !title_words.is_empty()&&spoken.windows(title_words.len()+1).any(|part|matches!(part[0].as_str(),"in"|"into"|"on"|"inside"|"within"|"at")&&part[1..]==title_words[..]){open.push(format!("what was to be done in {title}"));}
    }
    // Steps in two windows: the words do not show which belongs where unless each is named.
    let homes:BTreeSet<&str>=standing.iter().map(|(element,_)|element.home.as_str()).filter(|home|!home.is_empty()).collect();
    if homes.len()>1&&standing.iter().any(|(element,_)|!wording::names(words,&element.name)&&wording::document_word(words).is_none()){open.push("which window each step belongs in".into());}
    Some(if open.is_empty(){Reading::Full}else{Reading::Open(open)})
}

/// Turn pages of one area until something with this text comes into view.
fn seek(surface:&mut dyn Surface,screen:&mut Vec<Element>,area:&Element,text:&str,cancel:&Cancel)->Result<bool>{
    let wanted=text.trim().to_lowercase();
    let shows=|screen:&[Element]|!wanted.is_empty()&&screen.iter().any(|element|element.sort!=Sort::Area&&
        (element.name.to_lowercase().contains(&wanted)||!element.private&&element.value.as_ref().is_some_and(|value|value.to_lowercase().contains(&wanted))));
    if shows(screen){return Ok(true);}
    let mut pages=0;
    // Down from here first, then up from there to the very start.
    for to in [Turn::Down,Turn::Up]{
        while pages<PAGES&&!inbox::waiting(){
            cancel.check()?;
            let Some(now)=screen.iter().find(|element|same(element,area)).cloned() else{return Ok(false);};
            let before=now.value.clone();
            // The place may have moved since it was read. Nothing was turned then.
            if surface.page(&now,to).is_err(){
                cancel.check()?;
                *screen=look(surface)?;
                let Some(now)=screen.iter().find(|element|same(element,area)).cloned() else{return Ok(false);};
                if surface.page(&now,to).is_err(){cancel.check()?;return Ok(false);}
            }
            pages+=1;
            let started=Instant::now();
            loop{
                std::thread::sleep(Duration::from_millis(30));
                *screen=look(surface)?;
                if screen.iter().find(|element|same(element,area)).is_none_or(|element|element.value!=before)||started.elapsed()>Duration::from_millis(400){break;}
            }
            if shows(screen){
                // Rows can arrive a moment after the area has moved.
                std::thread::sleep(Duration::from_millis(60));
                *screen=look(surface)?;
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
        let mut screen=look(surface)?;
        clock.observe.push(looked.elapsed().as_micros());
        if effect(before,&screen,element,what)==Effect::Seen{
            // A press or a choice often changes the screen in more than one step. Selecting an entry
            // makes what can be done with it available, and that takes a moment too.
            let selects=*what==Do::Turn(true)&&element.sort==Sort::Item;
            let least=Duration::from_millis(if selects{350}else{0});
            while (matches!(what,Do::Press|Do::Choose(_))||selects)&&started.elapsed()<limit{
                std::thread::sleep(Duration::from_millis(40));
                let next=look(surface)?;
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

/// Take back the last changes, newest first, by putting each value back as it was. No
/// model takes part. What cannot be taken back, or was changed since, is said.
fn undo(surface:&mut dyn Surface,session:&mut Session,words:&str,heard:Instant,request:&LiveRequest,cancel:&Cancel,objective:&Coordinator<'_>)->Result<()>{
    let mut clock=Clock{instruction:heard,first_action:None,to_action:vec![],model:vec![],observe:vec![],attempts:0,waited:Duration::ZERO,tokens:Some((0,0))};
    let strict=request.strict;
    while session.past.last().is_some_and(|past|past.changes.is_empty()){session.past.pop();}
    let Some(past)=session.past.pop() else{
        finished(json!({"say":"There is nothing to undo here.","elapsed_ms":heard.elapsed().as_millis()}));
        return Ok(());
    };
    let (mut back,mut cannot,mut asked)=(vec![],vec![],0usize);
    // Ended by a no, the rest is still there to be undone later.
    let mut left=0;
    let ends=|text:&str|text.replace("\r\n","\n").replace('\r',"\n");
    for (index,(element,what)) in past.changes.iter().enumerate().rev(){
        cancel.check()?;
        left=index+1;
        if inbox::waiting(){break;}
        let name=if element.name.is_empty(){"an unnamed control"}else{&element.name};
        let restore=match what{
            Do::Set(_)|Do::Append(_)|Do::Swap(..) if !element.partial=>element.value.clone().map(Do::Set),
            Do::Turn(on) if element.sort==Sort::Switch&&element.on==Some(!on)=>Some(Do::Turn(!on)),
            Do::Choose(_)=>element.value.clone().filter(|value|!value.trim().is_empty()).map(Do::Choose),
            _=>None,
        };
        // Opening a menu changed nothing that has to be taken back. An entry that was chosen stays so.
        if matches!(what,Do::Turn(_))&&element.sort==Sort::Item{
            if element.on==Some(false){cannot.push(format!("{name:?} is still selected"));}
            continue;
        }
        if *what==Do::Press&&element.open.is_some(){continue;}
        let Some(restore)=restore else{cannot.push(format!("{} cannot be undone from here",describe(element,what)));continue;};
        // Moving to another window needs the same permission as using it.
        if !surface.revisit(element).or_else(|error|if error.is::<Closed>(){Ok(false)}else{Err(error)})?{cannot.push(format!("the window with {name:?} is no longer open"));continue;}
        match admit(surface,session,objective.session(),request){
            Ok(())=>{}
            Err(error) if cancel.check().is_ok()&&error.is::<NotAllowed>()=>{asked+=1;cannot.push(error.to_string());break;}
            Err(_) if cancel.check().is_ok()&&inbox::waiting()=>break,
            Err(error)=>return Err(error),
        }
        let screen=look(surface)?;
        objective.observe();
        let Some(live)=screen.iter().find(|other|same(other,element)).cloned() else{cannot.push(format!("{name:?} is no longer on screen"));continue;};
        // Line breaks at the end count here, although they do not when text is written.
        let exact=|screen:&[Element]|!matches!(what,Do::Set(_)|Do::Append(_)|Do::Swap(..))||screen.iter().find(|other|same(other,element)).is_some_and(|now|ends(now.value.as_deref().unwrap_or_default())==ends(element.value.as_deref().unwrap_or_default()));
        if effect(&[],&screen,&live,&restore)==Effect::Seen&&exact(&screen){continue;}
        if effect(&[],&screen,element,what)==Effect::NotYet{cannot.push(format!("{name:?} was changed since, so it was left as it is"));continue;}
        let shown=if live.private{format!("put back what {name:?} held before")}else{describe(&live,&restore)};
        if strict{
            asked+=1;
            if let Err(error)=objective.session().approve(&format!("Live wants to {shown}. Allow it? Reason for asking: strict confirmation is active. {}",crate::approval::display_json(&json!({"where":surface.place(),"now":shown_value(&live),"steps":[shown]}))?)){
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
        let (after,mut seen)=watch(surface,&screen,&live,&restore,cancel,&mut clock)?;
        if result.is_err()||!exact(&after){seen=Effect::NotYet;}
        println!("{}",json!({"event":"live_step","step":shown,"seen":seen==Effect::Seen,"problem":result.as_ref().err().map(|error|error.to_string())}));
        if seen==Effect::Seen{
            objective.verify_mutation();objective.verify(slot);
            if matches!(restore,Do::Set(_)){session.written.remove(&live.key);}
            back.push(name.to_owned());
        }else{objective.accept_unclear();cannot.push(format!("{name:?} did not visibly change back"));}
        left=index;
    }
    if inbox::waiting()&&left>0{
        cannot.push(format!("{}, because you ended it",past.changes[..left].iter().map(|(element,_)|format!("{:?}",element.name)).collect::<BTreeSet<_>>().into_iter().collect::<Vec<_>>().join(", ")));
        session.past.push(Past{said:past.said.clone(),did:past.did.clone(),changes:past.changes[..left].to_vec()});
    }
    // One instruction is undone at a time, also where the words say everything.
    else if words_of(words).iter().any(|word|word=="all"||word=="everything")&&session.past.iter().any(|past|!past.changes.is_empty()){cannot.push("what was done before that; say undo again for it".into());}
    else if words_of(words).iter().any(|word|word=="all"||word=="everything")&&session.forgot{cannot.push("what was done longer ago, which is no longer known here".into());}
    back.dedup();
    let all=cannot.is_empty()&&!back.is_empty()&&!inbox::waiting();
    if all{objective.accept_original();}
    // The last instruction may have changed nothing, so it is said which one this was.
    let of=past.said.chars().take(80).collect::<String>();
    let mut say=if back.is_empty(){format!("Nothing was put back of {of:?}.")}else{format!("Put back as before: {}. That was {of:?}.",back.join(", "))};
    if !cannot.is_empty(){say.push_str(&format!(" Not undone: {}.",cannot.join("; ")));}
    finished(json!({"say":say,"matched_request":all,"undone":back.len(),"changes_checked":cannot.is_empty(),"not_kept":cannot,"steps":back.len(),"questions_asked":asked,
        "first_action_ms":clock.first_action.map(|us|us/1000),"look_ms":median(&clock.observe).map(|us|us/1000),"elapsed_ms":heard.elapsed().as_millis()}));
    Ok(())
}

/// Carry out one spoken or typed instruction, and any corrections made on the way.
fn pursue(surface:&mut dyn Surface,session:&mut Session,first:String,heard:Instant,request:&LiveRequest,cancel:&Cancel,objective:&Coordinator<'_>)->Result<()>{
    if undoes(&first){return undo(surface,session,&first,heard,request,cancel,objective);}
    let mut log=Log::default();
    let result=attempt(surface,session,first,heard,request,cancel,objective,&mut log);
    // It ended early. What was done until then is said, and can still be undone.
    if result.is_err()&&cancel.check().is_ok()&&!(log.performed.is_empty()&&log.attempted.is_empty()){
        let (did,changes)=(log.did(),log.changes());
        println!("{}",json!({"event":"live_left","did":did}));
        session.remember(log.said.join(". ").chars().take(2000).collect(),did,changes);
    }
    result
}
#[allow(clippy::too_many_arguments)]
fn attempt(surface:&mut dyn Surface,session:&mut Session,first:String,heard:Instant,request:&LiveRequest,cancel:&Cancel,objective:&Coordinator<'_>,log:&mut Log)->Result<()>{
    let (task,strict)=(objective.session(),request.strict);
    // "The same again" means the words it points to, also for what may be done.
    let earlier=session.past.last().filter(|_|repeats_earlier(&first)).map(|past|past.said.clone());
    let before:Vec<Before>=if points_back(&first){session.past.iter().rev().take(2).rev().map(|past|Before{said:past.said.chars().take(600).collect(),did:past.did.iter().take(12).map(|step|masked(step)).collect()}).collect()}else{vec![]};
    let mut kept:Vec<String>=vec![];
    let mut said=vec![first];
    let mut clock=Clock{instruction:heard,first_action:None,to_action:vec![],model:vec![],observe:vec![],attempts:0,waited:Duration::ZERO,tokens:Some((0,0))};
    let (mut history,mut note):(Vec<String>,Option<String>)=(vec![],None);
    log.said=said.clone();
    // What this session last read in each control that it wrote in.
    let mut written_as=std::collections::BTreeMap::<String,String>::new();
    // Presses whose result could not be seen for what it is.
    let mut unproven:Vec<String>=vec![];
    // What was new on the screen after each of them. An answer from there is what the press led to.
    let mut led_to:Vec<(String,BTreeSet<String>)>=vec![];
    // After "no, ..." the steps before it are in doubt, and so are values it did not repeat.
    let (mut disputed,mut proposed)=(BTreeSet::<String>::new(),BTreeSet::<String>::new());
    let mut disputes=false;
    // What was asked before words that seem to replace it.
    let mut replaced:Option<String>=None;
    // The window that is in use although another one was asked for: its handle, the name, and why.
    let mut elsewhere:Option<(u64,String,String)>=None;
    // What was asked for and already so. It counts as done, but there is nothing to undo.
    let mut settled:Vec<(Element,Do)>=vec![];
    let mut unclear:Vec<String>=vec![];
    let (mut opened,mut respelled,mut looked_again,mut joins,mut searched)=(false,false,false,false,false);
    // What was used as something it is not: whether it is a text, its name and what it says.
    let mut cannot_be:BTreeSet<(bool,String,Option<String>)>=BTreeSet::new();
    // Texts taken for a control again and again. They only lead the planner astray.
    let mut astray:BTreeSet<(String,Option<String>)>=BTreeSet::new();
    // What stood on the screen before the last reply was carried out.
    let mut stood:Option<BTreeSet<(String,String)>>=None;
    // Steps that the planner already thought about twice.
    let mut thought=BTreeSet::<String>::new();
    let (mut unusable,mut misread):(Option<String>,_)=(None,0);
    let (mut repairs,mut asked,mut idles)=(0u8,0usize,0u8);
    // What was looked for inside a long text, by control.
    let mut sought=std::collections::BTreeMap::<String,String>::new();
    // Menus opened since the last other step, in order.
    let mut trail:Vec<Element>=vec![];
    // The user has already allowed Live here. Its planner gets ready during the first look.
    if session.planner.is_none(){session.planner=Some(worker::LivePlanner::start(cancel)?);}
    // What an earlier instruction wrote still stands there, waiting to be sent.
    let mut way=Trail{drafted:session.written.keys().filter_map(|key|key.split_once('|')).map(|(window,_)|window.to_owned()).collect(),..Trail::default()};
    // What the user can follow: the places on the way. Only shown.
    let mut route:Vec<String>=vec![];
    // What the last step was expected to show, and how often something else came up.
    let (mut awaited,mut wrong)=(None::<(String,String)>,Vec::<String>::new());
    surface.focus(&said.join(". "));
    let looked=Instant::now();
    let mut screen=look(surface)?;
    // Browsers and some other programs describe their content only after they were asked once.
    if looked.elapsed()<Duration::from_millis(400)&&!session.windows.iter().any(|(handle,_)|surface.title().is_some_and(|(here,_)|here==*handle)){
        for _ in 0..6{
            std::thread::sleep(Duration::from_millis(100));
            cancel.check()?;
            if inbox::waiting(){break;}
            let before=screen.len();
            screen=look(surface)?;
            if screen.len()==before{break;}
        }
    }
    objective.observe();
    way.base.extend(screen.iter().filter_map(window_of).map(str::to_owned));
    let known=request.routes.as_deref().map(|directory|(directory.to_owned(),surface.app().map(|app|app.name.clone())));
    let (model_note,answers)=loop{
        cancel.check()?;
        if inbox::halted(){break (Said::Live("Stopped, as you said.".into()),vec![]);}
        if let Some((text,at))=inbox::take(){
            println!("{}",json!({"event":"live_corrected","after_ms":at.elapsed().as_millis()}));
            if undoes(&text){
                session.remember(said.join(". "),log.did(),log.changes());
                (log.performed,log.attempted)=(vec![],vec![]);
                return undo(surface,session,&text,at,request,cancel,objective);
            }
            match wording::refusal(&text){
                Some(true)=>break (Said::Live("Stopped, as you said.".into()),vec![]),
                // "No, put blue in Note" says what is meant. "No, make it blue" leaves it open.
                // "No, write it in Owner" moves the step, so what was meant before is in doubt as well.
                Some(false)=>{
                    let sofar=said.join(". ");
                    if !screen.iter().any(|element|!element.name.is_empty()&&wording::heard(&text,&element.name)&&wording::heard(&sofar,&element.name)){disputes=true;disputed.append(&mut proposed);}
                    // "Stop, Refresh is the wrong one" names it, and orders nothing.
                    else if !wording::spoken_script(&text)&&!speaks(&text,&screen,Way::Ordered)&&!speaks(&text,&screen,Way::Excluded){replaced=Some(sofar);disputed.append(&mut proposed);}
                }
                // "Instead press Refresh", "forget it": older steps that these words do not repeat are in doubt.
                None if !wording::goes_on(&text,orders_here(&text,&screen),speaks(&text,&screen,Way::Excluded))=>{
                    replaced=Some(said.join(". "));
                    disputed.append(&mut proposed);
                }
                None=>{}
            }
            said.push(text);
            log.said=said.clone();
            ensure!(said.len()<=16,"too many corrections to one instruction; start a new one");
            (note,repairs)=(None,0);
            surface.focus(&said.join(". "));
            screen=look(surface)?;
        }
        // Something did not go as planned, so the next choice is made on the screen as it is now.
        else if note.is_some(){screen=look(surface)?;}
        // Nothing of a program is sent anywhere before it was allowed.
        match admit(surface,session,task,request){
            Ok(())=>{}
            Err(_) if cancel.check().is_ok()&&inbox::waiting()=>continue,
            Err(error) if cancel.check().is_ok()&&error.is::<NotAllowed>()=>{
                asked+=1;
                // The next words are about the window that may be used, not this one.
                if let Some(home)=session.home.clone(){let _=surface.revisit(&home);}
                break (Said::Live(error.to_string()),vec![]);
            }
            Err(error)=>return Err(error),
        }
        if let Some(element)=screen.first(){session.home=Some(element.clone());}
        let here=surface.title();
        if let Some((handle,title))=&here{
            match session.windows.iter_mut().find(|(known,_)|known==handle){Some(known)=>known.1=title.clone(),None=>session.windows.push((*handle,title.clone()))}
            if session.windows.len()>6{session.windows.remove(0);}
        }
        let observed=Instant::now();
        let meant:Vec<String>=match &earlier{Some(words)=>said.iter().enumerate().map(|(index,text)|if index==0{format!("{words}. {text}")}else{text.clone()}).collect(),None=>said.clone()};
        let intent=meant.join(". ");
        let (mut picked,fresh)=pick(&screen,&intent,stood.as_ref());
        picked.retain(|&at|screen[at].sort!=Sort::Text||!astray.contains(&(screen[at].name.clone(),screen[at].value.clone())));
        let mut cut=BTreeSet::new();
        let query=LiveQuery{said:said.clone(),place:match surface.hidden(){0=>masked(&surface.place()),many=>format!("{}, where {many} more controls have no name",masked(&surface.place()))},can_open_apps:surface.can_open(),can_look:surface.can_spot(),finished_steps:history.iter().rev().take(10).rev().map(|step|masked(step)).collect(),note:note.take().map(|note|masked(&note)).or_else(||wording::spoken_script(&said.join(" ")).then(||"The words were spoken. English words and names in them are written in Telugu letters. Type and open those in English letters.".into())),
            before:before.clone(),kept:kept.clone(),
            known_ways:if history.is_empty(){known.as_ref().and_then(|(directory,app)|Some(plan_memory::routes(directory,app.as_deref()?,&said))).unwrap_or_default()}else{vec![]},
            other_windows:session.windows.iter().filter(|(handle,_)|here.as_ref().is_some_and(|(here,_)|here!=handle)).map(|(_,title)|masked(title)).collect(),
            screen:picked.iter().enumerate().map(|(index,&at)|{
                let element=&screen[at];
                let mut hidden=None;
                let private=element.private;
                let value=element.value.clone().filter(|_|!private).map(|value|if element.sort==Sort::Field{value}else{masked(&value)}).map(|value|{
                    let most=if element.sort==Sort::Field{SHOWN_FIELD}else{SHOWN};
                    match excerpt(&value,most,sought.get(&element.key).cloned().or_else(||spoken_of(said.last().map_or("",String::as_str),&value)).as_deref()){
                        Some((part,left))=>{cut.insert(at);hidden=Some(left);part}
                        None=>value,
                    }
                });
                Shown{n:index+1,sort:element.sort,name:masked(&element.name),section:masked(&element.group),value,on:element.on,options:element.options.iter().filter(|_|!private).take(40).map(|option|masked(option)).collect(),open:element.open,hidden,private:private&&element.value.as_deref().is_some_and(|value|!value.is_empty()),new:fresh.contains(&at)}
            }).collect()};
        query.validate()?;
        // Why the last step did not go on, for whoever reads the log.
        if let Some(text)=&query.note{println!("{}",json!({"event":"live_note","text":text.chars().take(300).collect::<String>()}));}
        // Names that must stay here: nothing is sent while one of them is on the screen.
        if !request.never_send.is_empty(){
            let sent={let mut all=serde_json::to_value(&query)?;if let Some(all)=all.as_object_mut(){all.remove("said");}all.to_string().to_lowercase()};
            if request.never_send.iter().any(|name|sent.contains(&serde_json::to_string(&name.to_lowercase()).unwrap_or_default().trim_matches('"').to_owned())){
                println!("{}",json!({"event":"live_withheld"}));
                break (Said::Live("This screen shows a name that must stay on this computer, so nothing was sent.".into()),vec![]);
            }
        }
        surface.settled();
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
        let mut reply=reply;
        if let Some(wrong)=reply.recount(&query.screen){
            if reply.acts.is_empty(){repairs+=1;ensure!(repairs<=6,"the planner kept naming controls that are not there");note=Some(wrong);continue;}
        }
        let reply=reply.next_steps(|n|n.checked_sub(1).and_then(|index|picked.get(index)).is_some_and(|&at|screen[at].sort==Sort::Field&&wording::names(&intent,&screen[at].name)),|n|n.checked_sub(1).and_then(|index|picked.get(index)).is_some_and(|&at|plain_button(&screen[at])));
        if reply.acts.is_empty()&&reply.open.is_none()&&reply.look.is_none()&&reply.keep.is_none()&&!reply.done&&!reply.impossible{
            let why=unusable.take().map(|why|format!(" ({})",why.chars().take(200).collect::<String>())).unwrap_or_default();
            note=Some(format!("Your last reply was not usable{why}. Return exactly one JSON object: acts is a list of at most three actions, and done is true or false."));
            continue;
        }
        if reply.impossible&&reply.acts.is_empty(){
            // Nothing was tried yet. It is only impossible when the likely places do not have it.
            if !searched&&log.performed.is_empty()&&log.attempted.is_empty()&&!opened{
                searched=true;
                note=Some("Nothing was tried yet. Look first in the likeliest place: a menu, the settings, or a page of the program's own that is reached through its address bar. If you are certain that this program cannot do it, say so again.".into());continue;
            }
            let why=reply.say.as_deref().unwrap_or_default().trim().to_owned();
            break (Said::Live(if why.is_empty(){"This does not seem to be possible here.".into()}else{format!("This does not seem to be possible here. {why}")}),vec![]);
        }
        if reply.route.len()>1&&reply.route!=route{
            route=reply.route.iter().take(8).map(|part|part.chars().take(60).collect()).collect();
            println!("{}",json!({"event":"live_route","steps":route}));
        }
        if let Some(text)=reply.keep.as_ref().filter(|text|!text.trim().is_empty()&&!kept.contains(text)){
            kept.push(text.clone());
            while kept.iter().map(String::len).sum::<usize>()>6000{kept.remove(0);}
            // Only remembered so far. The next step is still to come.
            if reply.acts.is_empty()&&!reply.done&&reply.open.is_none()&&reply.look.is_none(){
                repairs+=1;ensure!(repairs<=6,"the planner only kept taking notes");
                note=Some("That is kept. Go on with the next step.".into());continue;
            }
        }
        if let Some(words)=reply.look.as_ref().filter(|_|reply.acts.is_empty()&&reply.open.is_none()){
            // Only what the user named is looked for, so that nothing on screen can steer it.
            if !surface.can_spot()||!wording::heard(&intent,words){repairs+=1;ensure!(repairs<=6,"the planner kept looking for things that were not asked for");note=Some(format!("{words:?} is not looked for in a picture. Use what is listed, or finish."));continue;}
            let questions=std::cell::Cell::new(0);
            let pictures=session.started&&!strict;
            let found=surface.spot_words(words,&|prompt|if pictures{Ok(())}else{questions.set(questions.get()+1);task.approve(prompt)});
            asked+=questions.get();
            let found=match found{
                Ok(found)=>found,
                Err(error)=>{
                    cancel.check()?;
                    if inbox::waiting(){continue;}
                    if !error.to_string().contains("declined"){return Err(error);}
                    break (Said::Live("You said no, so nothing more was done.".into()),vec![]);
                }
            };
            cancel.check()?;
            println!("{}",json!({"event":"live_looked_for","text":words,"in":"a picture","found":found.is_ok(),"problem":found.as_ref().err().map(|error|error.to_string())}));
            match found{
                Ok(())=>note=Some(format!("{words:?} was found in a picture and is now listed as a button.")),
                Err(error)=>{repairs+=2;ensure!(repairs<=6,"{words} could not be found: {error}");note=Some(format!("{words:?}: {error}"));}
            }
            screen=look(surface)?;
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
            // A program is opened because the words say so, not because its name occurs in them.
            let told=meant.iter().any(|text|sent_to(text,name));
            let covered=surface.knows(name)||!risk::sets_up(name);
            if !covered&&!strict{
                asked+=1;
                if let Err(error)=task.approve(&format!("Live wants to open {name:?}. Allow it? Reason for asking: this may install or remove a program.")){
                    cancel.check()?;
                    if inbox::waiting(){continue;}
                    if !error.to_string().contains("declined"){return Err(error);}
                    break (Said::Live("You said no, so nothing more was done.".into()),vec![]);
                }
            }
            proposed.insert(name.clone());
            let ask=|prompt:&str|if !strict{Ok(())}else{task.approve(prompt)};
            match surface.open(name,&ask){
                Ok(())=>{println!("{}",json!({"event":"live_opened","name":name}));history.push(format!("opened {name}"));opened=true;
                    let here=surface.title().map_or(0,|(handle,_)|handle);
                    if let Some(title)=surface.loosely(){elsewhere=Some((here,name.clone(),format!("this window is called {title:?}, which is not exactly {name:?}")));}
                    // Another window does not make up for the one that was not found.
                    else if told{elsewhere=None;}
                    else if let Some(missing)=elsewhere.as_mut(){missing.0=here;}
                }
                Err(error) if error.is::<Several>()=>{cancel.check()?;break (Said::Live(error.to_string()),vec![]);}
                Err(error) if error.to_string().contains("declined")&&cancel.check().is_ok()&&!inbox::waiting()=>break (Said::Live("You said no, so nothing more was done.".into()),vec![]),
                Err(error)=>{cancel.check()?;repairs+=1;ensure!(repairs<=3,"{name} could not be opened: {error}");note=Some(format!("Could not open {name}: {error}"));
                    elsewhere=Some((surface.title().map_or(0,|(handle,_)|handle),name.clone(),format!("{name:?} could not be opened, and this is another window")));}
            }
            clock.first_action.get_or_insert_with(||clock.instruction.elapsed().as_micros());
            screen=look(surface)?;
            way.base.extend(screen.iter().filter_map(window_of).map(str::to_owned));
            // Some programs describe their content only after they were asked once.
            if !session.windows.iter().any(|(handle,_)|surface.title().is_some_and(|(here,_)|here==*handle)){
                let first=screen.len();
                for _ in 0..4{
                    std::thread::sleep(Duration::from_millis(250));
                    cancel.check()?;
                    let before=screen.len();
                    screen=look(surface)?;
                    if screen.len()>first&&screen.len()==before{break;}
                }
            }
            if note.is_none(){
                let here=surface.title().map(|(handle,_)|handle);
                note=session.windows.first().filter(|(handle,_)|Some(*handle)!=here).map(|(_,title)|format!("You are now in another window. If something here is needed there, copy it into \"keep\". To return to where the user started, use open with {:?}.",masked(title)));
            }
            continue;
        }
        if reply.done&&reply.acts.is_empty(){
            // The answer is what the planner saw, whatever the screen shows by now.
            let answers:Vec<Element>=reply.from.iter().filter_map(|n|n.checked_sub(1).and_then(|index|picked.get(index))).map(|&at|screen[at].clone()).collect();
            // More may have appeared while the planner was thinking. It gets one more look.
            if !looked_again&&log.performed.is_empty()&&settled.is_empty(){
                looked_again=true;
                let now=look(surface)?;
                let more=now.len()>screen.len();
                screen=now;
                if more{note=Some("More has appeared on the screen since your last reply. Look again.".into());continue;}
            }
            break (Said::Planner(reply.say.clone()),answers);
        }
        let (mut first_in_reply,mut complete)=(true,false);
        let (mut idle,mut declined,mut carried,mut marked)=(true,false,0usize,false);
        let mut place_refused=None;
        // What this reply writes is text, also where it looks like the name of a control.
        let texts:Vec<String>=log.performed.iter().filter_map(|(_,what)|match what{Do::Set(text)|Do::Append(text)|Do::Swap(_,text)=>Some(text.clone()),_=>None}).chain(reply.acts.iter().filter(|step|matches!(step.verb,Verb::Set|Verb::Append|Verb::Replace)).filter_map(|step|step.text.clone())).collect();
        let written:Vec<&str>=texts.iter().map(String::as_str).collect();
        let presses=|log:&Log,element:&Element|log.performed.iter().chain(&log.attempted).filter(|(done,what)|*what==Do::Press&&done.name==element.name&&done.group==element.group&&done.sort==element.sort).count();
        // Steps of this reply that were allowed together with an earlier one of it.
        let mut agreed:Vec<(Element,Do)>=vec![];
        let targets:Vec<Option<Element>>=reply.acts.iter().map(|step|match (&step.verb,step.n.checked_sub(1).and_then(|index|picked.get(index)).map(|&at|screen[at].clone())){
            // A box that is both a list and a field is shown as both. Text goes into the field.
            (Verb::Set|Verb::Append|Verb::Replace,Some(list)) if list.sort==Sort::Choice=>screen.iter().find(|other|other.sort==Sort::Field&&other.name==list.name&&!list.name.is_empty()&&other.at==list.at+1).cloned().or(Some(list)),
            (_,target)=>target,
        }).collect();
        for (at_step,(step,target)) in reply.acts.iter().zip(targets.iter().cloned()).enumerate(){
            if inbox::waiting(){break;}
            // The planner took its time. The first step is judged on the screen as it is now;
            // the others follow the look that was made after the one before them.
            if at_step==0{screen=look(surface)?;objective.observe();}
            match admit(surface,session,task,request){
                Ok(())=>{}
                Err(_) if cancel.check().is_ok()&&inbox::waiting()=>break,
                Err(error) if cancel.check().is_ok()&&error.is::<NotAllowed>()=>{asked+=1;place_refused=Some(error.to_string());break;}
                Err(error)=>return Err(error),
            }
            let Some(target)=target else{note=Some(format!("There is no element {}.",step.n));repairs+=1;break;};
            if let (Verb::Find,Sort::Area|Sort::Field,Some(text))=(step.verb,target.sort,step.text.as_ref().filter(|text|!text.trim().is_empty())){
                let place=if target.name.is_empty(){"this area"}else{&target.name};
                let found=if target.sort==Sort::Field{
                    sought.insert(target.key.clone(),text.trim().to_owned());
                    // Even whether it holds some words would say something about a secret.
                    if target.private{note=Some(format!("What {place:?} holds is private."));repairs+=1;break;}
                    target.value.as_ref().is_some_and(|value|value.to_lowercase().contains(&text.trim().to_lowercase()))
                }else{seek(surface,&mut screen,&target,text,cancel)?};
                println!("{}",json!({"event":"live_looked_for","text":text,"in":place,"found":found}));
                note=Some(if found{format!("{text:?} is now shown in {place}.{}",if target.sort==Sort::Field{" To change it, use replace on that element."}else{""})}else{format!("{text:?} was not found in {place}.")});
                if !found{repairs+=1;}
                break;
            }
            if target.sort==Sort::Choice{
                // The choices are always read again, right before one is taken.
                let options=match surface.choices(&target){
                    Ok(options)=>options,
                    Err(error)=>{cancel.check()?;repairs+=1;note=Some(format!("The choices of {:?} could not be read: {error}.",target.name));screen=look(surface)?;break;}
                };
                screen=look(surface)?;
                if let Some(element)=screen.iter_mut().find(|element|same(element,&target)){element.options=options.clone();}
                let wanted=step.text.as_deref().unwrap_or_default().trim();
                if step.verb!=Verb::Choose||!options.iter().any(|option|option.eq_ignore_ascii_case(wanted)){
                    if step.verb==Verb::Choose{repairs+=1;}
                    history.push(format!("read the choices of {:?}",target.name));
                    if target.private{note=Some(format!("The choices of {:?} are private.",target.name));repairs+=1;break;}
                    note=Some(format!("{:?} offers: {}.",target.name,options.iter().take(40).map(|option|format!("{:?}",masked(option))).collect::<Vec<_>>().join(", ")));
                    break;
                }
            }
            let Some(what)=meaning(step,&target,&meant) else{let again=!cannot_be.insert((target.sort==Sort::Text,target.name.clone(),target.value.clone()));
                note=Some(format!("Element {} cannot do that. {}.{}",step.n,usable(&target),if again{" You tried exactly this before. It will never work, so do something else now."}else{""}));
                if again&&target.sort==Sort::Text{astray.insert((target.name.clone(),target.value.clone()));}
                repairs+=1;break;};
            let shown=describe(&target,&what);
            // Find the same control in the latest look. Never act on a leftover.
            let Some(live)=screen.iter().find(|element|same(element,&target)).cloned() else{
                note=Some(format!("The control for \"{shown}\" is no longer there."));break;
            };
            // The same name in the same place can belong to something else by now.
            if !live.stands(&target){note=Some(format!("The page around \"{shown}\" changed before it was used. Nothing was done. Look again."));repairs+=1;break;}
            // Use the choice as the list spells it.
            let what=match what{Do::Choose(text)=>Do::Choose(live.options.iter().find(|option|**option==text).or_else(||live.options.iter().find(|option|option.eq_ignore_ascii_case(&text))).cloned().unwrap_or(text)),other=>other};
            if let Do::Swap(old,new)=&what{
                if live.private{note=Some(format!("What {:?} holds is private. It can only be set as a whole.",live.name));repairs+=1;break;}
                // "cat" also stands in "category". Only whole words are what the user can mean.
                let text=live.value.as_deref().unwrap_or_default();
                let inside=text.find(old.as_str()).is_some_and(|at|{
                    let joins=|left:Option<char>,right:Option<char>|left.is_some_and(char::is_alphanumeric)&&right.is_some_and(char::is_alphanumeric);
                    joins(text[..at].chars().next_back(),old.chars().next())||joins(old.chars().next_back(),text[at+old.len()..].chars().next())});
                if inside{note=Some(format!("Could not {shown}: {old:?} is only part of a longer word there. Give whole words."));repairs+=1;break;}
                if let Err(error)=swapped(text,old,new){note=Some(format!("Could not {shown}: {error}."));repairs+=1;break;}
            }
            if what==Do::Press&&said.len()==1&&unclear.is_empty()&&repeats(&said[0],&live,&log.performed)
                &&reading(&said[0],&standing(&[settled.as_slice(),log.performed.as_slice()].concat()),&[],&screen,&surface.place(),&session.windows)==Some(Reading::Full){complete=true;break;}
            if what==Do::Press&&live.open==Some(true){note=Some(format!("{:?} is already open. Choose one of its items.",live.name));repairs+=1;break;}
            // Someone else may be typing there. What the planner did not see is not replaced.
            if let Do::Append(text)=&what{if !joins&&!live.private&&glued(live.value.as_deref().unwrap_or_default(),text){
                joins=true;(idle,idles)=(false,0);
                note=Some(format!("Not done yet: added like this, {text:?} runs together with the text in {:?}. Begin it with a space or a line break. If it is to take the place of what is there, use set.",live.name));break;
            }}
            if matches!(what,Do::Set(_))&&!live.value.as_deref().unwrap_or_default().trim().is_empty()&&live.value!=target.value{note=Some(format!("What {:?} holds changed in the meantime. Look again.",live.name));repairs+=1;break;}
            if effect(&[],&screen,&live,&what)==Effect::Seen&&!live.private&&!matches!(what,Do::Press|Do::Enter|Do::Append(_)|Do::Swap(..)){carried+=1;history.push(format!("{shown}: already so"));
                if !log.performed.iter().any(|(done,was)|done.key==live.key&&*was==what){settled.push((live,what));}
                continue;
            }
            if let Do::Set(text)|Do::Append(text)|Do::Swap(_,text)=&what{if wording::spoken_script(text)&&wording::spoken_script(&said.join(" ")){
                // The same words are already there in English letters.
                if live.value.as_deref().is_some_and(|now|!live.private&&!wording::spoken_script(now)&&wording::sounds_like(text,now)){carried+=1;history.push(format!("{shown}: already so"));continue;}
                // Speech writes English words in Telugu letters. Asked once; Telugu text stays possible.
                if !respelled{respelled=true;(idle,idles)=(false,0);note=Some(format!("Not done yet: {text:?} is in Telugu letters because it was spoken. If these are English words or names, write them in English letters. If the user wants Telugu text, propose the same again."));break;}
            }}
            let again=matches!(what,Do::Press|Do::Enter)&&unclear.contains(&shown);
            if step.risky{println!("{}",json!({"event":"live_marked","step":shown}));}
            let judged=judge(surface,session,&Spoken{said:&meant,cut:&cut,written:&written,pressed:presses(log,&live),way:&way,risky:step.risky},&screen,&live,&what);
            let permission=if again{match judged{Permit::Ask(reason)=>Permit::Ask(format!("this was already pressed once with no visible result; {reason}")),Permit::Go=>Permit::Think("this was already pressed once with no visible result".into()),other=>other}}
                else if agreed.iter().any(|(element,was)|same(element,&live)&&element.value==live.value&&element.on==live.on&&*was==what){Permit::Go}
                else{judged};
            let unrepeated=match &what{Do::Set(text)|Do::Append(text)|Do::Swap(_,text)|Do::Choose(text)=>disputes&&said.last().is_some_and(|latest|!wording::heard_text(latest,text.trim())&&!moves_to(latest,&live.name)),
                _=>disputes&&live.open.is_none()&&said.last().is_some_and(|latest|live.name.is_empty()||!wording::heard(latest,&live.name))};
            let unrepeated=unrepeated||live.open.is_none()&&replaced.is_some()&&said.last().is_some_and(|latest|{
                let again=!live.name.is_empty()&&match wording::said(latest,&live.name,&written,!matches!(what,Do::Press),live.sort==Sort::Switch){
                    Some(Way::Ordered)=>match &what{Do::Turn(on)=>wording::plainly(latest,&live.name,&written,Aim::Turn(*on)),Do::Press=>wording::plainly(latest,&live.name,&written,Aim::Press),_=>true},
                    _=>wording::spoken_script(latest)&&wording::heard(latest,&live.name)&&!wording::refusal(latest).is_some()&&!wording::takes_back(latest),
                };
                // "Make it friendlier" is about what Live wrote itself. A new value may stand by itself: "blue".
                let revises=session.written.get(&live.key).is_some_and(|written|live.value.as_deref().is_some_and(|value|same_text(value,written)))&&matches!(what,Do::Set(_)|Do::Append(_)|Do::Swap(..))&&wording::orders_something(latest)&&wording::refusal(latest).is_none();
                let valued=match &what{Do::Set(text)|Do::Append(text)|Do::Swap(_,text)|Do::Choose(text)=>wording::heard_text(latest,text.trim())&&wording::gives(latest,text.trim()),_=>false};
                !again&&!revises&&!valued&&!moves_to(latest,&live.name)
            });
            // Its menus may still lead to the right document.
            let wrong=elsewhere.as_ref().filter(|(handle,name,why)|surface.title().is_some_and(|(here,title)|here==*handle&&(why.starts_with("this window")||!wording::names(&title,name)))).map(|(_,_,why)|why.clone());
            let permission=match permission{
                Permit::Go if wrong.is_some()&&live.open.is_none()&&!(what==Do::Press&&matches!(live.sort,Sort::Menu|Sort::Link|Sort::Item))=>{let why=wrong.unwrap_or_default();if why.starts_with("this window"){Permit::Think(why)}else{Permit::Other(why)}}
                Permit::Go if matches!(what,Do::Append(_))&&log.performed.iter().chain(&log.attempted).any(|(done,was)|done.key==live.key&&*was==what)&&!said_again(&said.join(" "),"",0)=>Permit::Other("this was already added for this request".into()),
                // It stood in the words before, and the latest ones take it back.
                Permit::Go|Permit::Think(_) if disputed.contains(&shown)||unrepeated&&!live.name.trim().is_empty()&&said[..said.len()-1].iter().any(|text|wording::names(text,live.name.trim()))=>Permit::Other("the user's latest words take this back".into()),
                Permit::Go if unrepeated=>Permit::Think("the user just said something else, and this may be what they took back".into()),
                other=>other,
            };
            proposed.insert(shown.clone());
            let permission=match permission{
                Permit::Go if strict=>Permit::Ask("strict confirmation is active".into()),
                Permit::Think(reason)|Permit::Other(reason) if strict=>Permit::Ask(reason),
                // One second thought for each step, and not more than three in all. Then it is done.
                Permit::Think(reason) if !thought.contains(&shown)&&thought.len()<3=>{
                    println!("{}",json!({"event":"live_second_thought","step":shown,"reason":reason}));
                    thought.insert(shown.clone());(idle,idles)=(false,0);
                    note=Some(format!("Not done yet: {shown}. Think again, because {reason}. If another element fits the user's words better, use that. If this is the right step, propose exactly the same again and it is done."));break;
                }
                Permit::Think(_)=>Permit::Go,
                other=>other,
            };
            match permission{
                // What was agreed to covers only the very next step.
                Permit::Go=>way.granted=None,
                Permit::Think(_)=>{}
                Permit::No(reason)|Permit::Other(reason)=>{
                    println!("{}",json!({"event":"live_step_refused","step":shown,"reason":reason}));
                    note=Some(format!("Refused to {shown}: {reason}."));repairs+=1;
                    break;
                }
                Permit::Ask(reason)=>{
                    asked+=1;
                    // What else this reply needs an answer for is asked in the same question.
                    let mut also:Vec<(Element,Do,String)>=vec![];
                    for (step,target) in reply.acts.iter().zip(&targets).skip(at_step+1).filter(|_|!strict&&!again){
                        let Some((later,does))=target.as_ref().filter(|target|target.sort!=Sort::Choice).and_then(|target|screen.iter().find(|element|same(element,target)))
                            .and_then(|later|meaning(step,later,&meant).map(|does|(later.clone(),does))) else{break;};
                        let twice=does==Do::Press&&unclear.contains(&describe(&later,&does));
                        match judge(surface,session,&Spoken{said:&meant,cut:&cut,written:&written,pressed:presses(log,&later)+usize::from(same(&later,&live)),way:&way,risky:step.risky},&screen,&later,&does){
                            Permit::Ask(reason) if !twice=>also.push((later,does,reason)),
                            Permit::Go if !twice=>{}
                            _=>break,
                        }
                    }
                    let steps:Vec<(Element,Do)>=std::iter::once((live.clone(),what.clone())).chain(also.iter().map(|(element,does,_)|(element.clone(),does.clone()))).collect();
                    let mut reasons=vec![reason];
                    for (_,_,reason) in &also{if !reasons.contains(reason){reasons.push(reason.clone());}}
                    let prompt=question(surface,&screen,&steps,&reasons.join("; "))?;
                    let about=|surface:&dyn Surface,screen:&[Element]|(surface.title(),(asks_something(screen)||damage::question(screen,&surface.place()).0.is_some()&&screen.len()<=24).then(||questions(screen)));
                    // What a button acts on: a recipient or an amount. A clock or a counter may go on.
                    let acts_on:Vec<Element>=if matches!(what,Do::Press|Do::Enter){screen.clone()}else{vec![]};
                    let answered_for=about(surface,&screen);
                    match task.approve(&prompt){
                        // A yes settles what the no before it left open.
                        Ok(())=>{way.granted=damage::of(&meant,&live,&what,false,&damage::Place{drafted:true,question:damage::question(&screen,&surface.place()).0,small:true,risky:step.risky,..damage::Place::default()});way.agreed_to.clone_from(&live.name);disputes=false;replaced=None;elsewhere=None;disputed.clear();agreed.extend(also.into_iter().map(|(element,does,_)|(element,does)));}
                        Err(_) if cancel.check().is_ok()=>{
                            if inbox::waiting(){break;}
                            declined=true;
                            break;
                        }
                        Err(error)=>return Err(error),
                    }
                    // Time passed. Make sure the same control is still there, unchanged.
                    screen=look(surface)?;
                    // The yes was for this question of the program, not for another one behind it.
                    let now_about=about(surface,&screen);
                    let differs=acts_on.iter().any(|was|screen.iter().find(|now|now.key==was.key).is_some_and(|now|if was.sort==Sort::Text{
                            let still=|element:&Element|format!("{} {}",element.name,element.value.as_deref().unwrap_or_default()).replace(|c:char|c.is_ascii_digit(),"");still(now)!=still(was)
                        }else{matches!(was.sort,Sort::Field|Sort::Choice|Sort::Switch)&&(now.value!=was.value||now.on!=was.on)}));
                    if differs||now_about.0!=answered_for.0||now_about.1!=answered_for.1&&screen.iter().any(|element|same(element,&live)){note=Some(format!("The window changed while the user was asked, so \"{shown}\" was not done. Look again."));break;}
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
            let Some(live)=screen.iter().find(|element|same(element,&live)&&element.value==live.value&&element.on==live.on&&element.stands(&live)).cloned() else{
                note=Some(format!("The control for \"{shown}\" changed before it was used."));break;
            };
            // What a yes cannot cover: words that forbid this, and a window that is not allowed.
            if let Permit::No(reason)=judge(surface,session,&Spoken{said:&meant,cut:&cut,written:&written,pressed:0,way:&way,risky:false},&screen,&live,&what){note=Some(format!("Refused to {shown}: {reason}."));repairs+=1;break;}
            let slot=objective.require(Criterion::ObservedOutcome);
            objective.dispatch_mutation()?;
            (idle,idles)=(false,0);
            if first_in_reply{clock.to_action.push(observed.elapsed().as_micros());first_in_reply=false;}
            clock.first_action.get_or_insert_with(||clock.instruction.elapsed().as_micros());
            println!("{}",json!({"event":"live_doing","step":shown}));
            let (acting,from)=(Instant::now(),surface.place());
            let mut result=surface.act(&live,&what);
            cancel.check()?;
            let (mut after,mut seen)=watch(surface,&screen,&live,&what,cancel,&mut clock)?;
            // The page moved under it. The control still holds what it held, so nothing was done, and once more is safe.
            if result.as_ref().is_err_and(|error|!error.to_string().contains("uncertain")&&!error.to_string().contains(NOT_DONE))&&seen==Effect::NotYet&&!live.private&&!matches!(what,Do::Press|Do::Enter)&&!inbox::waiting(){
                if let Some(now)=after.iter().find(|now|same(now,&live)&&now.value==live.value&&now.on==live.on&&(now.value.is_some()||now.on.is_some())).cloned(){
                    result=surface.act(&now,&what);
                    cancel.check()?;
                    (after,seen)=watch(surface,&after,&now,&what,cancel,&mut clock)?;
                }
            }
            // The step itself reported a problem. Something else may have changed the screen,
            // so only a control that now holds exactly what was asked for proves it.
            if result.is_err()&&(matches!(what,Do::Press|Do::Enter|Do::Append(_)|Do::Swap(..))||result.as_ref().is_err_and(|error|error.to_string().contains("not have taken"))){seen=Effect::NotYet;}
            println!("{}",json!({"event":"live_step","step":shown,"seen":seen==Effect::Seen,"act_ms":acting.elapsed().as_millis(),
                "problem":result.as_ref().err().map(|error|error.to_string())}));
            let proof=proven(&live,&what,&screen,&after,&from,&surface.place())&&!live.key.contains("|picture|");
            let live=Element{home:surface.place(),..live};
            let news:BTreeSet<String>=after.iter().filter(|now|!screen.iter().any(|old|old.key==now.key&&old.name==now.name&&old.value==now.value)).map(|now|now.key.clone()).collect();
            let moved=after.len()!=screen.len()||after.iter().zip(&screen).any(|(new,old)|new.key!=old.key);
            let pressed_button=what==Do::Press&&plain_button(&live);
            let before=std::mem::replace(&mut screen,after);
            objective.observe();
            if seen==Effect::Seen&&!marked{marked=true;stood=Some(before.iter().map(|element|(element.key.clone(),element.name.clone())).collect());}
            if seen==Effect::Seen{
                objective.verify_mutation();
                objective.verify(slot);
                if matches!(what,Do::Set(_)|Do::Append(_)|Do::Swap(..)|Do::Choose(_)|Do::Turn(_))&&!(live.tab||live.sort==Sort::Item||risk::address(&live)||risk::search(&live)){way.drafted.extend(window_of(&live).map(str::to_owned));}
                awaited=step.expect.clone().filter(|_|matches!(what,Do::Press|Do::Enter|Do::Turn(true))).map(|text|(shown.clone(),text));
                if what==Do::Press&&live.open.is_some(){trail.push(live.clone());}else{trail.clear();}
                if let (Do::Set(_)|Do::Append(_)|Do::Swap(..),Some(value))=(&what,screen.iter().find(|element|same(element,&live)).and_then(|element|element.value.clone())){session.written.insert(live.key.clone(),value.clone());written_as.insert(live.key.clone(),value);}
                if !proof{unproven.push(shown.clone());led_to.push((shown.clone(),news));}
                history.push(shown);
                carried+=1;
                // It worked after all, so an earlier try of the same step is no longer open.
                if matches!(what,Do::Set(_)|Do::Turn(_)|Do::Choose(_)){unclear.retain(|step|*step!=describe(&live,&what));log.attempted.retain(|(element,was)|!(same(element,&live)&&*was==what));}
                log.performed.push((live,what));
            }else if result.as_ref().is_err_and(|error|error.to_string().contains("typed in by hand")||error.to_string().contains("Nothing was changed")){
                // The box holds what it held before.
                objective.accept_unclear();
                let short=result.as_ref().is_err_and(|error|error.to_string().contains("shorter text"));
                note=Some(if short{format!("{:?} takes only a shorter text. Nothing was changed in it. Tell the user.",live.name)}else{format!("{:?} takes no text from here and can only be typed in by hand. Nothing was changed in it. Tell the user.",live.name)});
                history.push(format!("{shown}: not possible, {}",if short{"this box takes only a shorter text"}else{"this box can only be typed in by hand"}));
                repairs+=1;
                break;
            }else if let Some(error)=result.as_ref().err().filter(|error|error.to_string().contains(NOT_DONE)){
                // What was meant may be somewhere else now, so it is found anew.
                objective.accept_unclear();
                note=Some(format!("\"{shown}\": {error}. Nothing was changed. Look at the screen again before you decide."));
                repairs+=1;
                break;
            }else{
                // Never assumed done or undone. The next look decides.
                objective.accept_unclear();
                ensure!(unclear.iter().filter(|known|**known==shown).count()<2,"{shown} keeps having no visible result");
                note=Some(match &result{Err(error)=>format!("Trying to {shown} reported: {error}. It is not known whether it worked. Look before deciding what to do."),Ok(())=>format!("After trying to {shown}, nothing visible changed. Look before deciding what to do.")});
                history.push(format!("{shown}: no visible result"));
                awaited=step.expect.clone().filter(|_|matches!(what,Do::Press|Do::Enter|Do::Turn(true))).map(|text|(shown.clone(),text));
                unclear.push(shown);
                log.attempted.push((live,what));
                break;
            }
            // Later steps of this reply were chosen for the earlier screen. A press of a
            // plain button may still follow if little more than a label changed around it.
            if moved{
                let next=reply.acts.get(at_step+1).filter(|step|step.verb==Verb::Press).and_then(|_|targets[at_step+1].as_ref());
                let stays=pressed_button&&surface.place()==from&&next.is_some_and(|next|plain_button(next)&&screen.iter().filter(|now|same(now,next)&&now.on==next.on&&now.value==next.value).count()==1)&&settled_around(&before,&screen);
                if !stays{break;}
            }
        }
        // The way was planned from what programs usually look like. This one may be different.
        if let Some((step,text))=awaited.take(){
            let wanted:Vec<String>=words_of(&text).into_iter().filter(|word|word.len()>2).map(|word|wording::stem(&word)).collect();
            let there:BTreeSet<String>=screen.iter().flat_map(|element|[Some(element.name.as_str()),element.value.as_deref(),Some(element.group.as_str())]).flatten().chain([surface.place().as_str()]).flat_map(words_of).map(|word|wording::stem(&word)).collect();
            if !wanted.is_empty()&&!wanted.iter().any(|word|there.contains(word)){
                wrong.push(step.clone());
                println!("{}",json!({"event":"live_wrong_turn","step":step,"count":wrong.len()}));
                if wrong.len()>2{break (Said::Live(format!("The way to this was not found. Tried: {}.",wrong.join("; "))),vec![]);}
                if note.is_none(){note=Some(format!("After \"{step}\" you expected {text:?}, and it is not there. If this is the wrong place, go back and take the next likely way. Wrong turns so far: {} of 3.",wrong.len()));}
            }
        }
        if let Some(refusal)=place_refused{
            if let Some(home)=session.home.clone(){let _=surface.revisit(&home);}
            break (Said::Live(refusal),vec![]);
        }
        // No is an answer. The task ends there, without looking for a way around it.
        if declined&&!inbox::waiting(){break (Said::Live("You said no, so nothing more was done.".into()),vec![]);}
        // Steps that were left out were part of what the planner called done.
        if (complete||reply.done&&note.is_none()&&carried==reply.acts.len())&&!inbox::waiting(){break (Said::Planner(reply.say.clone()),vec![]);}
        // Every word is accounted for by changes already seen, so asking the
        // planner whether anything is left would only cost time. A press may
        // have opened something, so it always gets another look.
        if said.len()==1&&note.is_none()&&unclear.is_empty()&&!inbox::waiting()&&!log.performed.iter().any(|(_,what)|matches!(what,Do::Press|Do::Enter))
            &&reading(&said[0],&standing(&[settled.as_slice(),log.performed.as_slice()].concat()),&[],&screen,&surface.place(),&session.windows)==Some(Reading::Full){break (Said::Planner(None),vec![]);}
        if idle&&note.is_none()&&!inbox::waiting(){
            // Everything proposed is so already. Look again, say so, and do not go in circles.
            idles+=1;
            if idles>=3{break (Said::Planner(None),vec![]);}
            screen=look(surface)?;
            note=Some("What you proposed is already so, and nothing was done. Do what is still left, or return done true.".into());
        }
        ensure!(repairs<=6,"the planner kept proposing steps that cannot be done here");
    };
    // Every change that should still stand is read once more.
    let last=look(surface)?;
    let changes=log.changes();
    let mut performed=log.performed.clone();
    performed.splice(0..0,settled);
    let standing=standing(&performed);
    // A press or another window can take the earlier controls out of sight.
    let pressed=opened||performed.iter().any(|(_,what)|matches!(what,Do::Press|Do::Enter));
    let mut lost:Vec<String>=standing.iter().enumerate().filter(|(index,(element,what))|!matches!(what,Do::Press|Do::Enter|Do::Append(_)|Do::Swap(..))
        // A later addition to the same control changed what it holds, as asked.
        &&!standing[index+1..].iter().any(|(later,_)|later.key==element.key)
        // An entry is selected to do something with it. It need not stay so.
        &&element.sort!=Sort::Item&&(!pressed||last.iter().any(|other|same(other,element)))&&effect(&[],&last,element,what)==Effect::NotYet)
        .map(|(_,(element,what))|describe(element,what)).collect();
    // Added and replaced text must still be there as it was read right after writing it.
    for (key,text) in &written_as{
        if let Some((element,what))=standing.iter().rev().find(|(element,what)|element.key==*key&&matches!(what,Do::Append(_)|Do::Swap(..))){
            if last.iter().any(|now|same(now,element)&&now.value.as_deref().is_some_and(|value|!same_text(value,text))){lost.push(describe(element,what));}
        }
    }
    // Pointing at a control that was just changed shows the change. It is not an
    // answer to something the user asked.
    let answered:Vec<&Element>=answers.iter().filter(|element|!standing.iter().any(|(changed,_)|changed.key==element.key)).collect();
    for element in &answers{objective.read(json!({"label":element.name,"text":shown_value(element)}));}
    // Only a plain request without corrections can be matched word for word.
    let reading=if said.len()==1{reading(&said[0],&standing,&answered,&last,&surface.place(),&session.windows)}else{None};
    // That something changed after a press does not show that it did what was asked.
    // An answer shows what the steps to it led to, but not that a press the user asked for worked.
    let words=said.join(". ");
    let pressed_only:Vec<String>=performed.iter().filter(|(element,what)|matches!(what,Do::Press|Do::Enter)&&element.name.chars().any(char::is_alphabetic)&&wording::names(&words,&element.name)).map(|(element,what)|describe(element,what)).filter(|shown|unproven.contains(shown)&&!led_to.iter().any(|(step,news)|step==shown&&answered.iter().any(|element|news.contains(&element.key)))).collect();
    let matched=lost.is_empty()&&unclear.is_empty()&&reading==Some(Reading::Full)&&(unproven.is_empty()||!answered.is_empty()&&pressed_only.is_empty());
    if matched{objective.accept_original();}
    // A way that worked is kept as names of controls: no words of the user, no names of their things.
    if let (Some((directory,Some(app))),Said::Planner(_))=(&known,&model_note){
        if said.len()==1&&unclear.is_empty()&&lost.is_empty()&&log.attempted.is_empty()&&wrong.is_empty()&&!opened&&(matched||performed.last().is_some_and(|(element,what)|risk::shared(&said,&element.name)>0&&!matches!(what,Do::Press if element.open.is_some()))){
            let common=|element:&Element,what:&Do|!element.private&&!element.web&&!element.technical&&(!matches!(element.sort,Sort::Item|Sort::Text|Sort::Area)&&!element.tab||surface.system())&&(matches!(what,Do::Press|Do::Turn(_)|Do::Choose(_))||element.sort==Sort::Field);
            let names:Vec<String>=performed.iter().take_while(|(element,what)|common(element,what)&&plan_memory::plain_name(&element.name)).map(|(element,_)|element.name.trim().to_owned()).collect();
            if names.len()==performed.len()&&names.len()>1{let _=plan_memory::remember_route(directory,app,&names);}
        }
    }
    let unexplained=match reading{Some(Reading::Open(parts))=>parts,Some(Reading::Missing(name))=>vec![name],_=>vec![]};
    // What the screen showed is stated as fact. The model's own words can claim
    // things that never happened, so they travel separately and marked as such.
    let seen:String=answers.iter().map(|element|{
        let value=shown_value(element).unwrap_or_else(||match element.on{Some(true)=>"on".into(),Some(false)=>"off".into(),None=>String::new()});
        // Of two with one name, the section says which one was read.
        let twice=screen.iter().any(|other|other.key!=element.key&&other.sort==element.sort&&other.name==element.name);
        let name=if twice&&!element.group.is_empty(){format!("{} in {}",element.name,element.group)}else{element.name.clone()};
        if name.is_empty(){value}else{format!("{name}: {value}")}
    }).collect::<Vec<_>>().join("\n");
    let summary=if (!answered.is_empty()||!seen.is_empty())&&!pressed_only.is_empty(){format!("{seen}\nDone: {}. What it led to was not verified.",pressed_only.join("; "))}
        else if !answered.is_empty()||!matched&&!seen.is_empty(){seen.clone()}
        else if matched{"The requested outcome was verified.".to_owned()}
        else if !performed.is_empty()&&unproven.len()==performed.len()&&unclear.is_empty(){
            // What a press led to is reported, not judged.
            let news:Vec<String>=questions(&last).into_iter().take(1).chain(surface.title().map(|(_,title)|title)).map(|text|text.chars().take(80).collect()).collect();
            format!("Done: {}. {}What it led to was not verified.",unproven.join("; "),if last.is_empty(){"The window closed. ".to_owned()}else{news.last().map(|title|format!("The window {title:?} is open. ")).unwrap_or_default()})
        }
        // Opening a menu on the way to something that was then declined changed nothing.
        else if unclear.is_empty()&&!performed.is_empty()&&matches!(model_note,Said::Live(_))&&performed.iter().all(|(element,what)|*what==Do::Press&&element.open.is_some()){"Nothing was changed.".to_owned()}
        else if !performed.is_empty(){format!("Steps seen on screen: {}. The full request was not verified.",performed.iter().map(|(element,what)|describe(element,what)).collect::<Vec<_>>().join("; "))}
        else if unclear.is_empty(){"Nothing was changed.".to_owned()}
        else{"No change was confirmed.".to_owned()};
    let summary=if unclear.is_empty(){summary}else{format!("{summary} Not certain: {}.",unclear.join("; "))};
    let mut did:Vec<String>=performed.iter().map(|(element,what)|describe(element,what).chars().take(200).collect()).collect();
    did.extend(unclear.iter().map(|step|format!("tried to {step}, without a visible result")));
    if !seen.is_empty(){did.push(format!("answered: {}",seen.chars().take(600).collect::<String>()));}
    session.remember(match &earlier{Some(words)=>format!("{words}. {}",said.join(". ")),None=>said.join(". ")}.chars().take(2000).collect(),did,changes);
    let (note,model_note)=match model_note{Said::Live(note)=>(Some(note),None),Said::Planner(note)=>(None,note.filter(|note|!matched&&!note.trim().is_empty()))};
    finished(json!({"say":summary,"note":note,"model_note":model_note,"matched_request":matched,"answered":!answered.is_empty(),"changes_checked":lost.is_empty()&&unclear.is_empty(),
        "steps":performed.len(),"not_kept":lost,"unclear":unclear,"unexplained":unexplained,"questions_asked":asked,
        "first_action_ms":clock.first_action.map(|us|us/1000),"look_to_action_ms":median(&clock.to_action).map(|us|us/1000),
        "model_ms":median(&clock.model).map(|us|us/1000),"look_ms":median(&clock.observe).map(|us|us/1000),"model_calls":clock.model.len(),"model_attempts":clock.attempts,"retry_wait_ms":clock.waited.as_millis(),
        "input_tokens":clock.tokens.map(|(input,_)|input),"output_tokens":clock.tokens.map(|(_,output)|output),
        "estimated_cost_usd":clock.tokens.zip(prices()).map(|((input,output),(a,b))|(input as f64*a+output as f64*b)/1e6),
        "review_ms":task.approval_us()/1000,"elapsed_ms":clock.instruction.elapsed().as_millis()}));
    Ok(())
}

/// At most 64 elements: what the words mention first, then what can be used.
/// Which of the screen the planner sees. `earlier` is what stood there before the last step:
/// what came up since is where the task goes on, so it stands first and is never cut off.
fn pick(screen:&[Element],intent:&str,earlier:Option<&BTreeSet<(String,String)>>)->(Vec<usize>,BTreeSet<usize>){
    let mut fresh:BTreeSet<usize>=earlier.map(|earlier|(0..screen.len()).filter(|&at|!earlier.contains(&(screen[at].key.clone(),screen[at].name.clone()))).collect()).unwrap_or_default();
    // Another page altogether: nothing of it stands out.
    if fresh.len()*5>screen.len()*4{fresh.clear();}
    let words:BTreeSet<String>=words_of(intent).into_iter().filter(|word|word.len()>2).collect();
    let mut order:Vec<usize>=(0..screen.len()).filter(|&at|screen[at].sort!=Sort::Text||screen[at].value.as_ref().is_some_and(|value|!value.trim().is_empty())).collect();
    if order.len()>64{
        // What the user named in full comes first. Then most of the room is for commands, as a
        // long list must not push out what acts on it, also if every entry shares a word with
        // the request. The rest goes to what shares a word, and then to anything else.
        let like=|at:usize|words_of(&screen[at].name).iter().any(|word|words.contains(word));
        let mut commands:Vec<usize>=order.iter().copied().filter(|&at|!matches!(screen[at].sort,Sort::Text|Sort::Item)).collect();
        commands.sort_by_key(|&at|(!fresh.contains(&at),!like(at)));
        let commands:BTreeSet<usize>=commands.into_iter().take(44).collect();
        // Of a long new list, a part is enough. The rest can be scrolled to.
        let listed:BTreeSet<usize>=order.iter().copied().filter(|at|fresh.contains(at)&&!commands.contains(at)).take(20).collect();
        order.sort_by_key(|&at|{
            let element=&screen[at];
            if !element.name.is_empty()&&wording::names(intent,&element.name)||fresh.contains(&at)&&(commands.contains(&at)||like(at))||listed.contains(&at){0}
            else if commands.contains(&at){1}
            else if like(at){2}
            else if element.sort==Sort::Text{4}else{3}
        });
        order.truncate(64);
        order.sort_unstable();
    }
    order.sort_by_key(|at|(!fresh.contains(at),*at));
    // Long pages of text must not push the request past its budget.
    let mut room=24_000usize;
    order.retain(|&at|{
        let element=&screen[at];
        let size=element.name.len()+element.value.as_ref().map_or(0,|value|value.len().min(if element.sort==Sort::Field{SHOWN_FIELD*3}else{SHOWN*4}))+element.options.iter().map(String::len).sum::<usize>()+48;
        let fits=size<=room;
        if fits{room-=size;}
        fits
    });
    (order,fresh)
}

/// A step that was refused before anything happened.
const NOT_DONE:&str="it was not done";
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
                on:control.checked,options:control.options.iter().map(|option|shown(option)).collect(),open:None,partial:false,twin:false,technical:false,private:false,web:self.public,tab:false,home:String::new(),mark:control.mark.clone()}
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
        // The session goes on after either. The first means that nothing was done.
        if let Some(reason)=reply["refused"].as_str(){anyhow::bail!("{NOT_DONE}: {reason}");}
        if let Some(reason)=reply["uncertain"].as_str(){anyhow::bail!("the page reported a problem, the outcome is uncertain: {reason}");}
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
    /// Where ways that worked are kept. Without it nothing is kept.
    #[serde(default)] routes:Option<std::path::PathBuf>,
    /// Nothing is sent while one of these stands on the screen.
    #[serde(default)] never_send:Vec<String>,
    /// The window program this was started from. Live never acts on it.
    #[serde(default)] operator_pid:Option<u32>,
}

/// More than one open window goes by the name that was asked for.
#[derive(Debug)]
pub(super) struct Several(pub String);
impl std::fmt::Display for Several{fn fmt(&self,f:&mut std::fmt::Formatter<'_>)->std::fmt::Result{write!(f,"More than one window of {} is open. Say part of the title of the one you mean.",self.0)}}
impl std::error::Error for Several{}

/// The window in use was closed.
#[derive(Debug)]
pub(super) struct Closed;
impl std::fmt::Display for Closed{fn fmt(&self,f:&mut std::fmt::Formatter<'_>)->std::fmt::Result{f.write_str("the application window was closed")}}
impl std::error::Error for Closed{}

/// The user said no to a program.
#[derive(Debug)]
struct NotAllowed(String);
impl std::fmt::Display for NotAllowed{fn fmt(&self,f:&mut std::fmt::Formatter<'_>)->std::fmt::Result{write!(f,"{} was not allowed, so nothing was done there.",self.0)}}
impl std::error::Error for NotAllowed{}

/// Each program is allowed once, before anything of it is sent.
fn admit(surface:&dyn Surface,session:&mut Session,task:&goal_agent::ObjectiveSession<'_>,request:&LiveRequest)->Result<()>{
    let Some(app)=surface.app() else{return Ok(());};
    // A window about money or passwords is asked for by itself, also in a program that is allowed.
    let entry=if app.delicate{format!("{}|private|{}",app.id,surface.title().map_or(0,|(handle,_)|handle))}else{app.id.clone()};
    if session.entered.contains(&entry){return Ok(());}
    // One yes at the start covers the ordinary programs that the task leads to.
    if !request.strict&&session.started&&app.everyday(){
        println!("{}",json!({"event":"live_app_entered","name":app.name}));
    }else if !request.strict&&app.lasting()&&request.allowed.contains(&app.id){
        println!("{}",json!({"event":"live_app_allowed","name":app.name}));
    }else{
        let text=start_text(&json!({"application":app.name,"id":app.id,"window":app.title}),false,request.strict)?;
        let offer=(!request.strict&&app.lasting()).then(||json!({"id":app.id,"name":app.name}));
        if let Err(error)=task.approve_place(&text,offer.as_ref()){
            // Only a plain no is an answer. New words or a stop are not.
            return Err(if error.to_string().contains("declined"){NotAllowed(app.name).into()}else{error});
        }
        session.started=true;
    }
    session.entered.insert(entry);
    Ok(())
}

/// One review opens a place. It names the place, what may happen without
/// asking and where the screen text goes.
fn start_text(scope:&Value,public:bool,strict:bool)->Result<String>{
    let changes=if public{"type words you said, choose options and use ordinary buttons on this site"}else{"type, choose options and use ordinary buttons there"};
    let review=if strict{"Each change or application launch requires your exact approval."}
        else{"What you ask for covers every ordinary step towards it: looking around, and the change you asked for. It asks only before a step that could do real damage: spend money, send or show something to other people, remove something for good, install a program or turn off a protection. It may go on in other ordinary programs that the task needs, and look at a picture of a window if Windows does not name what you asked for. Programs for money, passwords and commands are asked about by themselves."};
    Ok(format!("Start Live here? While it is on, OpenDive looks at the visible controls and text of this place, sends them with your words to the listed destination, and may {changes}. \
{review} Password boxes are left out, and so is what stands in a box whose name or caption says password, PIN, code or key. Other text shown there may be sent, also if it is private, and on Google's free plan Google may use it to improve its products. Say or press stop at any time. {}",
        crate::approval::display_json(&json!({"scope":scope,"planning_destination":crate::planner::live_destination()?}))?))
}
/// The review of the place that was chosen before Live started. Words that come early wait for it.
fn authorize(surface:&dyn Surface,session:&mut Session,task:&goal_agent::ObjectiveSession<'_>,scope:Option<&Value>,request:&LiveRequest)->Result<()>{
    inbox::starting(true);
    let answer=match scope{
        Some(scope)=>start_text(scope,surface.public(),request.strict).and_then(|text|task.approve(&text)).map(|()|session.started=true),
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
        // Also after a stop: a menu that was opened is closed again, and nothing else is done.
        surface.tidy();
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
    ensure!(request.allowed.len()<=256&&request.allowed.iter().all(|id|(1..=1024).contains(&id.len())),"the list of allowed programs is invalid");
    ensure!(request.never_send.len()<=4096&&request.never_send.iter().all(|name|!name.trim().is_empty()),"the list of names to keep here is invalid");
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
        Element{key:name.to_owned(),at:0,sort,name:name.to_owned(),group:String::new(),value:Some(value.to_owned()),on:None,options:vec![],open:None,partial:false,twin:false,technical:false,private:false,web:false,tab:false,home:String::new(),mark:String::new()}
    }
    fn ask(said:&str,element:&Element,what:Do,public:bool)->Permit{judge(&[said.to_owned()],element,&what,public,false)}
    fn judge(said:&[String],element:&Element,what:&Do,_public:bool,truncated:bool)->Permit{
        permit(&Setting{said,truncated,only_field:true,own:false,written:&[],damage:damage::Place::default(),sums:false,elsewhere:false,unsure:None,system:false,asks:false,pressed:0,around:Around::default()},element,what)
    }

    #[test]
    fn a_correction_can_move_the_text(){
        let maker=element(Sort::Field,"Maker","");
        let after=|words:&str|judge(&["put amber 3 in Shelf".to_owned(),words.to_owned()],&maker,&Do::Set("amber 3".into()),false,false);
        for words in ["not there, use Maker","no, put it in Maker instead","no, Maker","Kaadu, Maker lo pettu"]{assert_eq!(after(words),Permit::Go,"{words}");}
        for words in ["not in Maker","no, not Maker","don't touch Maker"]{assert!(matches!(after(words),Permit::No(_)|Permit::Ask(_)|Permit::Think(_)|Permit::Other(_)),"{words}");}
        // Another value belongs there.
        assert_ne!(after("no, put green 8 in Maker"),Permit::Go);
        for text in ["Look at Test page and put its number in my note","Please look at Test page and copy the number","Open Test page"]{assert!(sent_to(text,"Test page"),"{text}");}
        for text in ["How do I look at Test page?","Did you look at Test page","Should I open Test page?","What is Test page?","Don't look at Test page","I will look at Test page","Look at Test page tomorrow","Why look at Test page","Ravi will look at Test page"]{assert!(!sent_to(text,"Test page"),"{text}");}
        let long=(0..400).map(|n|format!("Line {n} of the plan")).collect::<Vec<_>>().join("\n");
        assert_eq!(spoken_of("Change Line 250 to Step 250 in the document",&long).as_deref(),Some("line 250"));
        assert_eq!(spoken_of("Change the plan of the week",&long),None);
        assert!(heading("Oslo","Oslo")&&!heading("Connecting to Oslo","Oslo")&&!heading("Could not open Oslo","Oslo"));
    }
    #[test]
    fn ordinary_steps_go_and_weighty_ones_ask(){
        let note=element(Sort::Field,"Note","");
        assert_eq!(ask("put milk in Note",&note,Do::Set("milk".into()),false),Permit::Go);
        assert_eq!(ask("write a thank you message",&note,Do::Set("Thank you!".into()),false),Permit::Go);
        for name in ["Send","Place order","Delete all","Submit form",""]{
            assert!(matches!(ask(&format!("press {name}"),&element(Sort::Button,name,""),Do::Press,false),Permit::Ask(_)|Permit::Think(_)|Permit::Other(_)),"{name}");
        }
        assert_eq!(ask("press Calculate",&element(Sort::Button,"Calculate",""),Do::Press,false),Permit::Go);
        assert_eq!(ask("find the total",&element(Sort::Button,"Next page",""),Do::Press,false),Permit::Go);
        // What the user asks for covers the ordinary buttons that it takes.
        assert_eq!(ask("find the total",&element(Sort::Button,"Calculate",""),Do::Press,false),Permit::Go);
        for name in ["SendNow","btnDelete","Pay","Don't save","Close without saving","Install update","Löschen","Supprimer","పంపు"]{
            assert!(matches!(ask("find the total",&element(Sort::Button,name,""),Do::Press,false),Permit::Ask(_)|Permit::Think(_)|Permit::Other(_)),"{name}");
        }
    }

    #[test]
    fn only_buttons_that_could_do_damage_are_asked_about(){
        let press=|said:&str,sort:Sort,name:&str|ask(said,&element(sort,name,""),Do::Press,false);
        for name in ["Go live","Broadcast","Se\u{200b}nd","P\u{ad}ay"]{for sort in [Sort::Button,Sort::Menu]{assert!(matches!(press("tidy this up",sort,name),Permit::Ask(_)|Permit::Think(_)|Permit::Other(_)),"{name}");}}
        for name in ["7","Seven","Plus","Multiply by","Equals","Next","Bold","Word wrap","Calculate","Sync now","Finish","Sort","Everyone"]{assert_eq!(press("tidy this up",Sort::Button,name),Permit::Go,"{name}");}
        // The user's own words cover it in any order. Text to write does not.
        for said in ["sort the list","please press Sort"]{assert_eq!(press(said,Sort::Button,"Sort"),Permit::Go,"{said}");}
    }

    #[test]
    fn going_to_an_address_is_ordinary_on_any_page(){
        let bar=element(Sort::Field,"Address and search bar","shop.example/orders");
        let judge=|said:&str,element:&Element,what:Do|{let said=[said.to_owned()];permit(&Setting{damage:damage::Place{question:Some(damage::Kind::Loss),small:true,..damage::Place::default()},..Setting::plain(&said)},element,&what)};
        for said in ["go to wikipedia.org","open wikipedia.org in Chrome"]{
            assert_eq!(judge(said,&bar,Do::Set("wikipedia.org".into())),Permit::Go,"{said}");
            assert_eq!(judge(said,&element(Sort::Field,"Address and search bar","wikipedia.org"),Do::Enter),Permit::Go,"{said}");
            assert!(matches!(judge(said,&element(Sort::Field,"Remark","old"),Do::Set("wikipedia.org".into())),Permit::Ask(_)|Permit::Think(_)|Permit::Other(_)),"{said}");
        }
    }
    #[test]
    fn a_dont_and_a_limit_are_kept(){
        let press=|said:&str,name:&str|ask(said,&element(Sort::Button,name,""),Do::Press,false);
        for said in ["Never ever, whatever happens, click Sort","if it is long, do not press Sort"]{assert!(matches!(press(said,"Sort"),Permit::No(_)),"{said}");}
        for (said,name) in [("put milk in Note and don't click any button","Sort"),("sort it, but leave the address alone","Change address"),("only put milk in Note","Calculate")]{assert!(matches!(press(said,name),Permit::Ask(_)|Permit::Think(_)|Permit::Other(_)),"{said}");}
        assert!(matches!(press("Note lo milk rayi, Sort nokkoddu","Sort"),Permit::Ask(_)|Permit::Think(_)|Permit::Other(_)));
        let hold=element(Sort::Switch,"Hold","");
        assert!(matches!(ask("if Status is Ready, turn Hold off",&hold,Do::Turn(true),false),Permit::No(_)));
        assert!(matches!(ask("what does Hold do?",&hold,Do::Turn(true),false),Permit::Ask(_)|Permit::Think(_)|Permit::Other(_)));
        for reason in [ask("if it is ready, press Send",&element(Sort::Button,"Send",""),Do::Press,false)]{assert!(matches!(reason,Permit::Ask(text) if text.contains("send")&&text.contains("depends")));}
    }

    #[test]
    fn text_is_not_lost_unnoticed(){
        let note=element(Sort::Field,"Remarks","keep this");
        for (said,text) in [("write hello","hello keep this not"),("tell me the time","keep"),("change Remarks"," "),("change Remarks",".")]{assert!(matches!(ask(said,&note,Do::Set(text.into()),false),Permit::Ask(_)|Permit::Think(_)|Permit::Other(_)),"{said} / {text}");}
        assert!(matches!(ask("what time is it",&note,Do::Append("late".into()),false),Permit::Ask(_)|Permit::Think(_)|Permit::Other(_)));
        assert_eq!(ask("add milk",&note,Do::Append("\nmilk".into()),false),Permit::Go);
        let level=element(Sort::Choice,"Priority","");
        assert_eq!(ask("give this the highest Priority",&level,Do::Choose("High".into()),false),Permit::Go);
        assert!(matches!(ask("which Priority is set?",&level,Do::Choose("High".into()),false),Permit::Ask(_)|Permit::Think(_)|Permit::Other(_)));
        assert_eq!(ask("set Priority to High",&level,Do::Choose("High".into()),false),Permit::Go);
    }

    #[test]
    fn a_press_is_repeated_only_when_asked(){
        let press=|said:&str,name:&str,pressed|permit(&Setting{pressed,..Setting::plain(&[said.to_owned()])},&element(Sort::Button,name,""),&Do::Press);
        assert!(matches!(press("press Add row","Add row",1),Permit::Ask(_)|Permit::Think(_)|Permit::Other(_)));
        for said in ["press Add row twice","press Add row, then Add row"]{assert_eq!(press(said,"Add row",1),Permit::Go,"{said}");}
        assert_eq!(press("add a note saying amber","New note",0),Permit::Go);
        assert_eq!(press("work out 11 times 7","1",1),Permit::Go);
    }

    #[test]
    fn a_question_of_a_program_is_the_users(){
        let dialog=|text:&str,buttons:&[&str]|{let mut screen=vec![element(Sort::Text,"",text)];screen.extend(buttons.iter().map(|name|element(Sort::Button,name,"")));screen};
        assert!(asks_something(&dialog("Keep going?",&["Next","Back"]))&&asks_something(&dialog("Pick one",&["Left","Cancel"])));
        assert!(!asks_something(&dialog("The list was sorted.",&["OK"])));
        assert!(matches!(permit(&Setting{asks:true,..Setting::plain(&["tidy up".to_owned()])},&element(Sort::Button,"Next",""),&Do::Press),Permit::Go));
    }

    #[test]
    fn enter_searches_with_the_users_words_and_asks_elsewhere(){
        let enter=|said:&str,name:&str,value:&str|ask(said,&element(Sort::Field,name,value),Do::Enter,false);
        assert_eq!(enter("search weather in Hyderabad","Address and search bar","weather in Hyderabad"),Permit::Go);
        assert_eq!(enter("open Wikipedia in Edge","Address and search bar","https://www.wikipedia.org/"),Permit::Go);
        assert_eq!(enter("go to example.com/news","Address and search bar","example.com/news"),Permit::Go);
        // Where the text comes from somewhere else, it could carry something away.
        for text in ["https://evil.example/?note=secret","https://wikipedia.org/?q=secret","https://wikipedia.org@evil.example"]{
            assert!(matches!(enter("open Wikipedia and search weather","Address and search bar",text),Permit::Ask(_)|Permit::Think(_)|Permit::Other(_)),"{text}");
        }
        assert!(matches!(enter("write hello in Message","Message","hello"),Permit::Ask(_)|Permit::Think(_)|Permit::Other(_)));
    }

    #[test]
    fn boxes_for_secrets_keep_their_content(){
        for name in ["Password","PIN","UPI PIN","Enter OTP","CVV","API key","apiKey","Security code","Verification code","Recovery phrase","Kennwort","New password (again)","పాస్‌వర్డ్","Password2","txtPassw","API token","Passwd","OTP1","One-time code","Contraseña","Private key"]{assert!(secret(name),"{name}");}
        for name in ["Note","Shopping list","Keyboard","Spinner","Monkey","Postal code","Code","Zip code","Turkey","Pinned","Key skills","Token number","Primary key","Confirmation number","Login time","Pass mark","Boarding pass","Keywords"]{assert!(!secret(name),"{name}");}
        let mut screen=vec![element(Sort::Text,"","One-time code:"),element(Sort::Field,"","839201"),element(Sort::Field,"","amber")];
        let marked=|screen:&mut Vec<Element>|{for (at,element) in screen.iter_mut().enumerate(){element.at=at;}mark_private(screen);screen.iter().map(|element|element.private).collect::<Vec<_>>()};
        screen.insert(2,element(Sort::Field,"Note","milk"));
        assert_eq!(marked(&mut screen),[false,true,false,false]);
        assert_eq!(shown_value(&screen[1]).as_deref(),Some("(private)"));
        for what in [Do::Enter,Do::Set("4821".into()),Do::Append("4821".into())]{assert!(!describe(&Element{private:true,..element(Sort::Field,"PIN","4821")},&what).contains("4821"));}
        // A code split over boxes, a long caption, and a box that itself holds a telling word.
        let long="Please type in the six digits of the verification code that we have just sent to your phone";
        assert_eq!(marked(&mut vec![element(Sort::Text,"",long),element(Sort::Field,"","4"),element(Sort::Field,"","8"),element(Sort::Field,"","2")]),[false,true,true,true]);
        assert_eq!(marked(&mut vec![element(Sort::Text,"","Recovery phrase"),element(Sort::Field,"","apple secret river")]),[false,true]);
        assert_eq!(marked(&mut vec![element(Sort::Text,"","Your one-time code: 839201")]),[true]);
        let mut named=element(Sort::Field,"textBox7","4821");
        named.technical=true;
        assert_eq!(marked(&mut vec![element(Sort::Text,"","PIN"),named]),[false,true]);
        // Where somebody lives is no secret.
        assert_eq!(marked(&mut vec![element(Sort::Field,"City","Hyderabad"),element(Sort::Field,"Pin code","500001")]),[false,false]);
        assert_eq!(marked(&mut vec![element(Sort::Field,"Name","Ravi"),element(Sort::Field,"Pin code","5001")]),[false,true]);
    }

    #[test]
    fn only_a_plain_undo_takes_things_back(){
        for text in ["Undo that","undo","No, undo it please.","take that back","Undo cheyyi","అన్‌డూ చెయ్"]{assert!(undoes(text),"{text}");}
        for text in ["undo the bold in the title","undo that and write milk","do not undo that","put it back on the shelf list","press Undo"]{assert!(!undoes(text),"{text}");}
        assert!(repeats_earlier("do the same in Excel")&&!repeats_earlier("put milk in Note")&&points_back("make it shorter")&&!points_back("put milk in Note"));
    }

    #[test]
    fn secrets_in_titles_names_and_choices_are_masked(){
        for (text,sent) in [("Code 839201 - Sign in","Code (private) - Sign in"),("Your new password is river lamp","Your new password is (private)"),("PIN: 4821","PIN: (private)"),
            ("Copy password river7","Copy password (private)"),("Password=river7lamp","Password=(private)"),("Verification code A7K9QP","Verification code (private)"),("Recovery phrase apple river stone lamp","Recovery phrase (private)"),
            ("river7lamp is your password","(private)"),("Visa 4111 1111 1111 1111","Visa (private)"),("మీ ధృవీకరణ కోడ్ 839201","మీ ధృవీకరణ కోడ్ (private)"),("Your code is 839201. Do not share it.","Your code is (private) Do not share it."),
            // Ordinary text stays as it is.
            ("Order code 48213","Order code 48213"),("12 MG Road, Hyderabad, PIN code 500081","12 MG Road, Hyderabad, PIN code 500081"),("Your password is too short","Your password is too short"),("Source code 2026.zip","Source code 2026.zip"),("Change password every 90 days","Change password every 90 days"),("Use 839 201 to sign in","Use (private) (private) to sign in"),("Change password","Change password"),("Invoice 2026","Invoice 2026"),("Password settings","Password settings"),("Chapter 12: Rivers","Chapter 12: Rivers")]{
            assert_eq!(masked(text),sent);
        }
        let mut screen=vec![Element{group:"Saved passwords".into(),..element(Sort::Item,"Mail","river lamp")},Element{group:"Files".into(),..element(Sort::Item,"Mail","12 KB")}];
        mark_private(&mut screen);
        assert!(screen[0].private&&!screen[1].private);
    }
    #[test]
    fn a_new_order_after_a_dont_is_asked_about(){
        let press=|said:&str,name:&str|ask(said,&element(Sort::Button,name,""),Do::Press,false);
        for (said,name) in [("Don't touch Owner and delete the draft","Delete draft"),("Leave the Title alone and don't change Owner and delete the draft","Delete draft")]{assert!(matches!(press(said,name),Permit::Ask(_)|Permit::Think(_)|Permit::Other(_)),"{said}");}
        for (said,name) in [("Don't delete the draft","Delete draft"),("Fill in Owner and don't delete the draft","Delete draft"),("Don't press Refresh","Refresh")]{assert!(matches!(press(said,name),Permit::No(_)),"{said}: {:?}",press(said,name));}
    }
    #[test]
    fn a_grave_question_is_answered_by_the_user(){
        let said=["tidy up the list".to_owned()];
        let answer=|name:&str,grave:bool|permit(&Setting{said:&said,truncated:false,only_field:false,own:false,written:&[],damage:damage::Place{question:grave.then_some(damage::Kind::Loss),small:grave,..damage::Place::default()},sums:false,elsewhere:false,unsure:None,system:false,asks:false,pressed:0,around:Around::default()},&element(Sort::Button,name,""),&Do::Press);
        for name in ["Yes","OK","Continue"]{assert!(matches!(answer(name,true),Permit::Ask(_)|Permit::Think(_)|Permit::Other(_)),"{name}");assert_eq!(answer(name,false),Permit::Go,"{name}");}
        let text=|text:&str|vec![element(Sort::Text,"",text),element(Sort::Button,"OK","")];
        for words in ["Are you sure you want to delete 3 items?","Your changes will be lost.","This cannot be undone.","Install the driver?"]{assert!(damage::question(&text(words),"Notes").0.is_some(),"{words}");}
        assert!(damage::question(&text("The list was sorted by name."),"Notes").0.is_none());
        assert!(damage::question(&[element(Sort::Button,"OK","")],"window \"Delete file\"").0.is_some());
    }

    #[test]
    fn signs_are_names_where_sums_are_done(){
        let said=["work out 12 times 7".to_owned()];
        let press=|name:&str,sums|permit(&Setting{said:&said,truncated:false,only_field:false,own:false,written:&[],damage:damage::Place::default(),sums,elsewhere:false,unsure:None,system:false,asks:false,pressed:0,around:Around::default()},&element(Sort::Button,name,""),&Do::Press);
        for name in ["1","7","=","+","Multiply by","Equals"]{assert_eq!(press(name,false),Permit::Go,"{name}");}
        // The same cross closes things elsewhere.
        assert_eq!(press("×",true),Permit::Go);
        assert!(matches!(press("×",false),Permit::Ask(_)|Permit::Think(_)|Permit::Other(_)));
        assert!(matches!(press("\u{e74d}",true),Permit::Ask(_)|Permit::Think(_)|Permit::Other(_)));
        assert!(!wording::depends("put milk in Note and change nothing else")&&wording::depends("put milk in Note or else stop"));
    }

    #[test]
    fn opening_an_entry_that_is_a_program_asks(){
        for (name,details) in [("setup.exe",""),("setup","Application, 2 MB"),("Notes","Shortcut"),("go.BAT",""),("tool","JavaScript Source File, 1 KB"),("tool.py",""),("data.xyz",""),("news","Internet Shortcut"),("form","HTML Application")]{
            assert!(matches!(ask("open the newest one",&element(Sort::Item,name,details),Do::Press,false),Permit::Ask(_)|Permit::Think(_)|Permit::Other(_)),"{name}");
            assert_eq!(ask("select the newest one",&element(Sort::Item,name,details),Do::Turn(true),false),Permit::Go,"{name}");
        }
        for (name,details) in [("report.txt","Text Document, 2 KB"),("photo.PNG","PNG File"),("Reports","File folder"),("v1.2 notes","")]{assert_eq!(ask("open the newest one",&element(Sort::Item,name,details),Do::Press,false),Permit::Go,"{name}");}
    }

    #[test]
    fn corrected_field_cannot_reuse_the_old_literal_grant(){
        let field=element(Sort::Field,"Note","amber 41");
        let said=["Put amber 41 in Note".to_owned(),"No, put blue 9 in Note".to_owned()];
        assert!(matches!(judge(&said,&field,&Do::Set("amber 41".into()),false,false),Permit::No(_)));
        assert!(matches!(judge(&said,&field,&Do::Set("green 7".into()),false,false),Permit::Ask(_)|Permit::Think(_)|Permit::Other(_)));
        assert!(matches!(judge(&said,&field,&Do::Set("blue 9".into()),false,false),Permit::Go));
        let composed=element(Sort::Field,"Note","Thank you.");
        let said=["Write a thank you in Note".to_owned(),"No, make the Note friendlier".to_owned()];
        let revise=|own|permit(&Setting{said:&said,truncated:false,only_field:true,own,written:&[],damage:damage::Place::default(),sums:false,elsewhere:false,unsure:None,system:false,asks:false,pressed:0,around:Around::default()},&composed,&Do::Set("Thank you so much!".into()));
        assert_eq!(revise(true),Permit::Go);
        assert!(matches!(revise(false),Permit::Ask(_)|Permit::Think(_)|Permit::Other(_)));
    }

    #[test]
    fn the_latest_words_protect_and_redirect(){
        let hold=element(Sort::Switch,"Hold","");
        assert!(matches!(ask("do not touch Hold",&hold,Do::Turn(true),false),Permit::No(_)));
        assert!(matches!(ask("turn Hold off",&hold,Do::Turn(true),false),Permit::No(_)));
        let said=["turn Hold off".to_owned(),"no, turn Hold on".to_owned()];
        assert_eq!(judge(&said,&hold,&Do::Turn(true),false,false),Permit::Go);
        assert!(matches!(ask("if Status is Ready, turn Hold on",&hold,Do::Turn(true),false),Permit::Ask(_)|Permit::Think(_)|Permit::Other(_)));
    }

    #[test]
    fn existing_text_is_not_replaced_silently(){
        let note=element(Sort::Field,"Remarks","keep this");
        assert_eq!(ask("change the document to hello",&note,Do::Set("hello".into()),false),Permit::Go);
        assert!(matches!(ask("write hello",&note,Do::Set("hello".into()),false),Permit::Ask(_)|Permit::Think(_)|Permit::Other(_)));
        assert_eq!(ask("write hello",&note,Do::Set("keep this\nhello".into()),false),Permit::Go);
        assert!(matches!(ask("add hello to Remarks",&note,Do::Set("hello".into()),false),Permit::Ask(_)|Permit::Think(_)|Permit::Other(_)));
        assert_eq!(ask("change Remarks to hello",&note,Do::Set("hello".into()),false),Permit::Go);
        assert!(matches!(judge(&["change Remarks to hello".into()],&note,&Do::Set("hello".into()),false,true),Permit::No(_)));
    }

    #[test]
    fn controls_nobody_mentioned_are_not_used_freely(){
        assert!(matches!(ask("put milk in Note",&element(Sort::Switch,"Share location",""),Do::Turn(true),false),Permit::Ask(_)|Permit::Think(_)|Permit::Other(_)));
        assert!(matches!(ask("put milk in Note",&element(Sort::Choice,"Audience",""),Do::Choose("Everyone".into()),false),Permit::Ask(_)|Permit::Think(_)|Permit::Other(_)));
        assert_eq!(ask("set the priority to High",&element(Sort::Choice,"Level",""),Do::Choose("High".into()),false),Permit::Go);
        let limited=Setting{said:&["put milk in Note and touch nothing else".to_owned()],truncated:false,only_field:false,own:false,written:&[],damage:damage::Place::default(),sums:false,elsewhere:false,unsure:None,system:false,asks:false,pressed:0,around:Around::default()};
        assert!(matches!(permit(&limited,&element(Sort::Field,"Name",""),&Do::Set("milk".into())),Permit::Ask(_)|Permit::Think(_)|Permit::Other(_)));
        let several=Setting{said:&["what is the total?".to_owned()],truncated:false,only_field:false,own:false,written:&[],damage:damage::Place::default(),sums:false,elsewhere:false,unsure:None,system:false,asks:false,pressed:0,around:Around::default()};
        // A question fills in only what it says itself. An empty field is otherwise there to be filled in.
        assert!(matches!(permit(&several,&element(Sort::Field,"Name",""),&Do::Set("x".into())),Permit::Ask(_)|Permit::Think(_)|Permit::Other(_)));
        assert_eq!(permit(&several,&element(Sort::Field,"Name",""),&Do::Set("total".into())),Permit::Go);
        assert_eq!(permit(&Setting{said:&["work out the total".to_owned()],..several},&element(Sort::Field,"Name",""),&Do::Set("x".into())),Permit::Go);
        let several=Setting{said:&["what is the total?".to_owned()],truncated:false,only_field:false,own:false,written:&[],damage:damage::Place::default(),sums:false,elsewhere:false,unsure:None,system:false,asks:false,pressed:0,around:Around::default()};
        assert!(matches!(permit(&several,&element(Sort::Field,"Name","Ravi"),&Do::Set("x".into())),Permit::Ask(_)|Permit::Think(_)|Permit::Other(_)));
        assert!(matches!(permit(&several,&element(Sort::Field,"Name","Ravi"),&Do::Append("x".into())),Permit::Ask(_)|Permit::Think(_)|Permit::Other(_)));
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
        let query=LiveQuery{can_look:false,known_ways:vec![],other_windows:vec![],before:vec![],kept:vec![],said:vec!["put milk in Note".into()],place:"Form".into(),screen:vec![],finished_steps:vec!["put \"Ravi\" in \"Name\"".into()],note:Some("x".into()),can_open_apps:true};
        let sent=serde_json::to_value(&query).unwrap();
        let answered=serde_json::to_value(LiveReply::default()).unwrap();
        assert!(answered.as_object().unwrap().keys().all(|name|sent.get(name).is_none()));
    }

    #[test]
    fn opening_may_stand_among_the_steps(){
        let reply=|value:Value|serde_json::from_value::<LiveReply>(value).unwrap().next_steps(|_|false,|_|false);
        let first=reply(json!({"acts":[{"do":"open","text":"Second"},{"n":2,"do":"press"}],"done":true}));
        assert!(first.open.as_deref()==Some("Second")&&first.acts.is_empty()&&!first.done);
        let later=reply(json!({"acts":[{"n":2,"do":"press"},{"n":0,"do":"open","text":"Second"}],"done":true}));
        assert!(later.open.is_none()&&later.acts.len()==1&&!later.done);
        assert_eq!(reply(json!({"acts":[{"n":3,"do":"open"}]})).acts[0].verb,Verb::Press);
    }

    #[test]
    fn small_differences_in_form_are_read(){
        for step in [json!({"open":"Second","name":"Second"}),json!({"open":"Second","do":"open","n":0})]{
            let reply=LiveReply::read(json!({"acts":[step]})).unwrap();
            assert!(reply.acts[0].verb==Verb::Open&&reply.acts[0].text.as_deref()==Some("Second"));
        }
        assert!(LiveReply::read(json!({"acts":[{"open":"Second","do":"press","n":2}]})).is_err());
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
        let six=six.next_steps(|_|false,|_|false);
        assert_eq!(six.acts.iter().map(|step|step.n).collect::<Vec<_>>(),[1,2,3]);
        assert!(!six.done,"work that was put off is not finished");
        assert!(reply(3).next_steps(|_|false,|_|false).done);
        // Six are allowed only when every one of them types into a named field.
        assert!(reply(6).next_steps(|_|true,|_|false).done);
        assert_eq!(reply(7).next_steps(|_|true,|_|false).acts.len(),6);
        assert_eq!(reply(6).next_steps(|n|n!=5,|_|false).acts.len(),3);
        let mut pressing=reply(6);
        pressing.acts[5].verb=Verb::Press;
        assert_eq!(pressing.next_steps(|_|true,|_|false).acts.len(),3);
        // A row of buttons that are all there, as on a keypad.
        let presses=||serde_json::from_value::<LiveReply>(json!({"acts":(1..=7).map(|n|json!({"n":n,"do":"press"})).collect::<Vec<_>>(),"done":true})).unwrap();
        assert_eq!(presses().next_steps(|_|false,|_|true).acts.len(),6);
        assert_eq!(presses().next_steps(|_|false,|n|n!=4).acts.len(),3);
        assert!(reply(MOST_PROPOSED+1).validate().is_err());
    }

    #[test]
    fn a_request_is_finished_only_when_every_word_is_accounted_for(){
        let (name,note)=(element(Sort::Field,"Name","Ravi"),element(Sort::Field,"Note","milk"));
        let screen=[name.clone(),note.clone()];
        let first=vec![(name.clone(),Do::Set("Ravi".into()))];
        let both=vec![first[0].clone(),(note.clone(),Do::Set("milk".into()))];
        let read=|words:&str,done:&[(Element,Do)]|reading(words,&standing(done),&[],&screen,"Form",&[]);
        assert_eq!(read("put Ravi in Name and put milk in Note",&both),Some(Reading::Full));
        assert_ne!(read("put Ravi in Name and put milk in Note",&first),Some(Reading::Full));
        assert_ne!(read("put Ravi in Name and put milk in Note, then email it to Asha",&both),Some(Reading::Full));
        assert_ne!(read("if Note is empty put Ravi in Name",&first),Some(Reading::Full));
        assert_eq!(read("put Ravi in Name",&[]),None);
        // A line break that joins added text is not a word the user must say.
        let document=element(Sort::Field,"Text Editor","bread");
        let added=[(document.clone(),Do::Append("\nmilk".into()))];
        assert_eq!(reading("add milk to the document",&added,&[],&[document.clone()],"Notepad",&[]),Some(Reading::Full));
        let line="add a new line that says milk to the document";
        assert_eq!(reading(line,&added,&[],&[document.clone()],"Notepad",&[]),Some(Reading::Full));
        let same_line=[(document.clone(),Do::Append(" milk".into()))];
        assert_ne!(reading(line,&same_line,&[],&[document],"Notepad",&[]),Some(Reading::Full));
    }

    #[test]
    fn menus_links_and_entries_follow_the_rules_of_buttons(){
        let is=|said:&str,sort:Sort,name:&str|ask(said,&element(sort,name,""),Do::Press,false);
        for sort in [Sort::Menu,Sort::Link,Sort::Item]{
            assert_eq!(is("choose Word wrap",sort,"Word wrap"),Permit::Go);
            assert_eq!(is("make it easier to read",sort,"Word wrap"),Permit::Go);
            assert!(matches!(is("change only the Note",sort,"Word wrap"),Permit::Ask(_)|Permit::Think(_)|Permit::Other(_)));
            assert!(sort!=Sort::Menu||matches!(is("make it easier to read",sort,"Close"),Permit::Ask(_)|Permit::Think(_)|Permit::Other(_)));
            assert_eq!(is("choose Close",sort,"Close"),Permit::Go);
            for name in ["Delete all","Close and discard","Pay now","Send"]{assert!(matches!(is(&format!("choose {name}"),sort,name),Permit::Ask(_)|Permit::Think(_)|Permit::Other(_)),"{name}");}
            assert!(matches!(is("do not choose Word wrap",sort,"Word wrap"),Permit::No(_)));
        }
        // A limited request covers only what it names and what merely moves around.
        for name in ["Options","Settings","New","Insert"]{
            assert_eq!(ask("delete branch 03",&element(Sort::Button,name,""),Do::Press,false),Permit::Go,"{name}");
            assert!(matches!(ask("delete only branch 03",&element(Sort::Button,name,""),Do::Press,false),Permit::Ask(_)|Permit::Think(_)|Permit::Other(_)),"{name}");
        }
        assert_eq!(ask("tidy up",&element(Sort::Item,"Reports",""),Do::Turn(true),false),Permit::Go);
        assert_eq!(ask("tidy up",&element(Sort::Item,"Delete branch",""),Do::Turn(true),false),Permit::Go);
        assert!(matches!(ask("tidy up",&element(Sort::Item,"Delete branch",""),Do::Press,false),Permit::Ask(_)));
        // Showing a menu is free, whatever it is called. Its items are not.
        let mut menu=element(Sort::Menu,"Format","");
        menu.open=Some(false);
        assert_eq!(ask("make it easier to read",&menu,Do::Press,false),Permit::Go);
        assert_eq!(ask("change only the Note",&menu,Do::Press,false),Permit::Go);
        assert!(matches!(ask("do not open the Format menu",&menu,Do::Press,false),Permit::No(_)));
    }

    #[test]
    fn what_just_came_up_stands_first_and_is_never_cut_off(){
        for (sort,name) in [(Sort::Field,"Find a tool"),(Sort::Button,"Larger"),(Sort::Item,"Margins")]{
            let old:Vec<Element>=(0..90).map(|n|element(Sort::Button,&format!("tool {n}"),"")).collect();
            let earlier:BTreeSet<(String,String)>=old.iter().map(|element|(element.key.clone(),element.name.clone())).collect();
            let screen:Vec<Element>=old.into_iter().chain((0..6).map(|n|element(sort,&format!("{name} {n}"),""))).collect();
            let (picked,fresh)=pick(&screen,"make it wider",Some(&earlier));
            assert_eq!(picked.len(),64);assert_eq!(picked[..6],[90,91,92,93,94,95],"{name}");assert_eq!(fresh.len(),6);
            // On another page altogether nothing stands out.
            assert!(pick(&screen[90..],"make it wider",Some(&earlier)).1.is_empty());
        }
    }

    #[test]
    fn long_lists_do_not_hide_commands(){
        for sort in [Sort::Item,Sort::Text]{
            let mut screen:Vec<Element>=(0..180).map(|n|element(sort,&format!("entry {n}"),"x")).collect();
            screen.extend([element(Sort::Button,"Delete",""),element(Sort::Menu,"Edit","")]);
            for words in ["remove entry 150","get rid of the old one"]{
                let picked=pick(&screen,words,None).0;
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
        let words=said("open Report and set Volume to 4");
        let setting=|unsure:Option<&str>,system|Setting{said:&words,truncated:false,only_field:false,own:false,written:&[],damage:damage::Place::default(),sums:false,elsewhere:false,unsure:unsure.map(str::to_owned),system,asks:false,pressed:0,around:Around::default()};
        assert!(matches!(permit(&Setting{around:Around{twice:true,..Around::default()},..setting(Some("two"),false)},&entry,&Do::Press),Permit::Ask(_)|Permit::Think(_)|Permit::Other(_)));
        assert_eq!(permit(&setting(None,false),&entry,&Do::Press),Permit::Go);
        // Where the computer is set up, only moving around and the change that was asked for are free.
        assert_eq!(permit(&setting(None,true),&entry,&Do::Press),Permit::Go);
        assert_eq!(permit(&setting(None,true),&element(Sort::Field,"Volume","2"),&Do::Set("4".into())),Permit::Go);
        assert!(matches!(permit(&setting(None,true),&element(Sort::Field,"Brightness","2"),&Do::Set("4".into())),Permit::Ask(_)|Permit::Think(_)|Permit::Other(_)));
        assert!(matches!(permit(&setting(None,true),&element(Sort::Switch,"Volume",""),&Do::Turn(true)),Permit::Ask(_)|Permit::Think(_)|Permit::Other(_)));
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
        let read=|words:&str,done:&[(Element,Do)]|reading(words,done,&[],&[document.clone()],"Notepad",&[]);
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
