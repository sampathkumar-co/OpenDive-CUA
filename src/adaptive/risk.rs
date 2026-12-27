//! What a step does, and whether the user's words cover it.
//!
//! The words name a goal. Every ordinary step towards it is covered: looking and moving
//! around always, and the change that was asked for. What sends, spends, removes, installs or
//! lasts without having been asked for is a question. Here is decided which of these a step
//! is: from the kind of control, where it stands, what the words ask for and what this run did
//! before. Names of commands are only listed to ask more often, never less.
use super::live::{parts_of,starts_program,words_of,Do,Element,Sort,DOING,HARMLESS,MOVING,WEIGHTY};
use super::wording::{self,stem};
use std::collections::BTreeSet;

/// What is known about the place of a step besides the control itself.
#[derive(Clone,Copy,Default)]
pub(super) struct Around{
    /// The window came up during this run, after a step of it.
    pub(super) fresh:bool,
    /// This run already put something into this window, other than a search.
    pub(super) drafted:bool,
    /// Another control of the same kind fits the words just as well.
    pub(super) rival:bool,
    /// The same list holds another entry of this name, and nothing tells which is meant.
    pub(super) twice:bool,
    /// Text on the screen tells the reader to use this very control.
    pub(super) urged:bool,
    /// The planner expects an effect that cannot be taken back. This only ever adds a question.
    pub(super) risky:bool,
}

/// Verbs, and words that announce something to others. A button that says one of these does
/// something of its own, so it has to be part of what was asked for.
const ACTING:&[&str]=&["live","broadcast","sync","synchronize","synchronise","finish","everyone","everybody","anyone","public","publicly","sort","scan","record","recording","call","dial","ring","check","backup","burn","eject","flash","push","pull",
    "commit","release","ship","fire","go","now","all","complete","create","generate","cut","paste","undo","redo","duplicate","swap","import","export","optimize","repair","fix","clean","cleanup","convert","compress","extract","encrypt","decrypt",
    "assign","escalate","resolve","dispatch","process","trigger","begin","abort","pause","resume","play","charge","refund","reject","decline","dismiss","finalize","proceed","launch","notify","alert","ping","email","mail","message","sms","fax",
    "contact","emergency","sos","panic","wire","migrate","rollback","override","ignore","trust","permit","enrol","unenroll","nuke","obliterate","shred","expire","evict","arm","disarm","detonate","drop","truncate","forget","factory","provision",
    "rebuild","reconnect","retry","resend","recall","settle","remit","tip","gift","upvote","downvote","react","endorse","recommend","rate","attend","done","online","visible","accept","yes","continue","ok","okay","save","rename","split","crop",
    "rotate","flip","resize","reboot","sleep","hibernate","suspend","activate","authenticate","calibrate","capture","snap","shoot","post","write","sync","subscribe","follow","like","share","buy","rent","lease","hire","order","reorder","withdraw",
    "deposit","invest","pledge","pray","sue","sos","hang","answer","end","terminate","halt","kill","quit","wipe","purge","flush","empty","fill","replace","put","insert","attach","detach","embed","link","unlink","bind","unbind","mount","unmount","merge","join"];
/// What a request calls a change, and what commands call it. Only commands that can be undone here.
const MEANS:&[(&[&str],&[&str])]=&[
    (&["move"],&["move","cut","paste"]),(&["copy","duplicate"],&["copy","paste","duplicate"]),
    (&["create","make","add"],&["create","add","new"]),(&["save","keep","store"],&["save","keep"]),
    (&["rename"],&["rename"]),(&["arrange","sort"],&["sort"]),
    (&["change","edit","modify"],&["change","edit"]),(&["compress","zip"],&["compress"]),(&["unzip","extract"],&["extract"])];
/// Places and things in programs. A name made of nothing else says where it leads, and that
/// it does no deed. A name with any other word is not known to be harmless.
const THINGS:&[&str]=&["colour","color","colours","colors","palette","image","images","picture","pictures","photo","photos","canvas","drawing","brush","brushes","pen","pencil","shape","shapes","layer","layers","ruler","rulers","guide","guides","gridlines","margin","margins",
    "setup","screen","display","sound","sounds","audio","video","microphone","speaker","speakers","camera","language","languages","region","time","date","clock","calendar","keyboard","mouse","touchpad","network","connection","connections","device","devices","bluetooth","printer","printers",
    "storage","app","apps","application","applications","about","information","info","status","statistics","history","recent","bookmarks","favorites","favourites","downloads","library","playlist","playlists","album","albums","folder","folders","files","documents","inbox","mailbox","drafts",
    "note","notes","task","tasks","category","categories","tag","tags","filters","general","advanced","basic","other","appearance","personalization","personalisation","accessibility","privacy","security","account","accounts","profile","profiles","notification","notifications","shortcut","shortcuts","keys",
    "extensions","themes","background","wallpaper","paper","orientation","unit","units","measurement","formatting","paragraph","spelling","grammar","dictionary","symbol","symbols","chart","charts","tables","header","headers","footer","footers","reference","references","review","developer","output","problems",
    "explorer","outline","timeline","breadcrumbs","side","primary","secondary","overview","summary","dashboard","report","reports","results","contacts","groups","playback","mixer","equalizer","subtitles","captions","caption","speed","quality","resolution","effects","transitions","animation","animations",
    "slide","slides","thumbnails","map","satellite","weather","forecast","world","stopwatch","timer","timers","alarm","alarms","configuration","preview","letters","letter","fonts","sizes","settings","scroll","tabs","menus","windows","programs","system","features","items","entries","options","for","your","my","this"];
/// Words in the name of a setting that only say that it is one.
const PLAIN:&[&str]=&["play","display","allow","keep","remember","automatically","type","feature","mode","option","when","while","during","whenever"];
/// Who gets to see something, or what is paid for it. Nobody means this by accident.
const REACH:&[&str]=&["who","audience","visibility","access","permission","permissions","plan","plans","sharing","share","shared","send","recipients","invite","public","publicly","everyone","everybody","anyone","paid","location","payment","payments","subscription","role","roles"];
/// Words that say too little to tie a control to a request.
const VAGUE:&[&str]=&["get","make","set","use","put","turn","change","switch","want","need","help","please","let","new","open","show","view","go","see","look","thing","something","way","window","windows","app","application","program","button","menu","tab","page",
    "option","setting","settings","feature","mode","list","item","box","field","name","file","text","all","any","more","can","could","would","will","this","that","these","those","the","and","for","from","with","into","onto","your","you","our","its","his","her","their","when","what","how",
    "which","who","has","have","had","was","were","are","not","but","out","off","back","default","system","enable","disable","add","create","save","start","stop","move","copy","later","now","here","there","then","also","just","only","one","two","send","press","click","select","choose"];

fn acting(word:&str)->bool{
    DOING.contains(&word)||ACTING.contains(&word)||word.len()>5&&(word.ends_with("ize")||word.ends_with("ise")||word.ends_with("ify"))
}
/// The words of a name without the keys that a shortcut adds behind it.
fn bare(name:&str)->Vec<String>{
    let keys=|word:&str|["ctrl+","alt+","shift+","win+","cmd+"].iter().any(|key|word.to_lowercase().starts_with(key));
    parts_of(&name.split_whitespace().filter(|word|!keys(word)).collect::<Vec<_>>().join(" "))
}
fn telling(words:&[String])->BTreeSet<String>{
    words.iter().filter(|word|word.chars().count()>2&&!VAGUE.contains(&word.as_str())&&word.chars().any(char::is_alphabetic)).map(|word|stem(word)).collect()
}
/// How much of a name the words speak of, in the part of the request that fits best.
pub(super) fn shared(said:&[String],name:&str)->usize{
    let own=telling(&bare(name));
    said.iter().flat_map(|text|wording::parts(text)).map(|part|{let part=telling(&part);own.iter().filter(|word|part.contains(*word)).count()}).max().unwrap_or(0)
}

/// A short name that says a deed with money, or one that takes back or repeats a deed of weight.
pub(super) fn deed(name:&str)->bool{
    let words=bare(name);
    words.len()<4&&(words.windows(2).any(|two|matches!((two[0].as_str(),two[1].as_str()),("top","up")|("cash","out")|("go","live")|("log","in"|"out")))
        ||words.iter().any(|word|matches!(word.as_str(),"recharge"|"topup"|"repay"|"prepay"|"preorder"|"donation"|"upi"|"gpay"|"unfriend"|"sync"|"continue"|"proceed")
            ||["un","re","pre"].iter().filter_map(|start|word.strip_prefix(start)).any(|rest|rest.len()>2&&WEIGHTY.contains(&rest)&&word!="report")))
}
/// The words that say who sees something, what it costs or what it removes stand in the request too.
pub(super) fn reach_said(said:&[String],name:&str)->bool{
    let heard:BTreeSet<String>=said.iter().flat_map(|text|words_of(text)).map(|word|stem(&word)).collect();
    bare(name).iter().filter(|word|WEIGHTY.contains(&word.as_str())||REACH.contains(&word.as_str())).all(|word|heard.contains(&stem(word)))
}
/// It decides who sees something, by its name or by the list it stands in.
pub(super) fn reaches(element:&Element)->bool{
    words_of(&format!("{} {}",element.name,element.group)).iter().any(|word|REACH.contains(&word.as_str()))
}
/// A password or a card number that was dictated belongs into its own box and no other.
pub(super) fn secret(said:&[String],text:&str)->bool{
    said.iter().flat_map(|text|words_of(text)).any(|word|matches!(word.as_str(),"password"|"passcode"|"pin"|"otp"|"cvv"|"card"|"secret"))&&text.chars().any(|c|c.is_ascii_digit())
}
/// Every word of the name is a known place, thing or way of moving around.
fn known_place(name:&str)->bool{
    let words=bare(name);
    words.iter().any(|word|word.chars().count()>2)&&words.iter().all(|word|(THINGS.contains(&word.as_str())||HARMLESS.contains(&word.as_str())||MOVING.contains(&word.as_str())||word.chars().all(|c|c.is_ascii_digit()))&&!WEIGHTY.contains(&word.as_str()))
}
/// A name that programs give their controls, and not one that people give their things.
pub(super) fn common_name(name:&str)->bool{
    let words=bare(name);
    !words.is_empty()&&words.iter().all(|word|THINGS.contains(&word.as_str())||HARMLESS.contains(&word.as_str())||MOVING.contains(&word.as_str())||PLAIN.contains(&word.as_str())||DOING.contains(&word.as_str())||MEANS.iter().any(|(_,does)|does.contains(&word.as_str())))
}
/// The verb of the request asks for what this command does: "move the picture" needs "Cut".
/// "Move on to the next page" does not, and neither does "make it bigger" need "Create".
fn verb_covers(part:&[String],word:&str)->bool{
    MEANS.iter().any(|(asked,does)|does.contains(&word)&&part.iter().enumerate().any(|(at,said)|asked.contains(&said.as_str())&&part.get(at+1).is_some_and(|next|
        if matches!(said.as_str(),"make"|"add"|"create"){matches!(next.as_str(),"a"|"an"|"new"|"another"|"some"|"one")}else{matches!(next.as_str(),"the"|"this"|"that"|"these"|"those"|"my"|"a"|"an"|"it"|"all"|"both"|"them"|"every")})))
}
/// The words that follow "turn on", "enable" and the like: what is to be switched.
fn switched(part:&[String])->Vec<String>{
    let Some(at)=part.iter().position(|word|matches!(word.as_str(),"on"|"off"|"enable"|"disable"|"activate"|"deactivate"|"untick"|"tick"|"uncheck")) else{return vec![];};
    part[at+1..].iter().skip_while(|word|matches!(word.as_str(),"the"|"this"|"my"|"a")).cloned().collect()
}

/// The change belongs to what was asked for, although its control is called something else.
/// Only the latest words count, and nothing in them may limit or doubt it. One word in
/// common is not enough: "notifications for Priya" do not share a location with Priya.
pub(super) fn belongs(said:&[String],element:&Element,what:&Do,around:&Around)->bool{
    let name=&element.name;
    let Some((at,latest))=said.iter().enumerate().rev().find(|(_,text)|shared(std::slice::from_ref(text),name)>0||matches!(what,Do::Choose(option) if shared(std::slice::from_ref(text),option)>0)||*what==Do::Press&&covered_by_verb(text,name)) else{return false;};
    // "Forget it", "wait, what does it do?", "maybe", "Priya said to ...": that is no plain order.
    let has=|text:&str,wanted:&[&str]|words_of(text).iter().any(|word|wanted.contains(&word.as_str()));
    if said[at+1..].iter().any(|text|wording::only_asks(text)||!wording::orders_something(text)||has(text,&["forget","cancel","wait","never","no","not","don't","vaddu","వద్దు"]))||has(latest,&["maybe","perhaps","said","says","told","tells","asked"]){return false;}
    if wording::only_asks(latest)||wording::depends(latest)||!wording::orders_something(latest)&&!wording::requests(latest){return false;}
    let words=bare(name);
    let own=telling(&words);
    wording::parts(latest).into_iter().any(|part|{
        let about=telling(&part);
        let says=|word:&String|part.iter().any(|said|stem(said)==stem(word));
        let common=own.iter().filter(|word|about.contains(*word)).count();
        match what{
            Do::Turn(on)=>!part.iter().any(|word|matches!(word.as_str(),"write"|"type"|"say"|"reply"|"enter"|"tell"|"message"|"note"))&&{
                let plain:Vec<String>=PLAIN.iter().map(|word|stem(word)).collect();
                let whole=common>0&&own.iter().all(|word|about.contains(word)||plain.contains(word))&&words.iter().all(|word|says(word)||!WEIGHTY.contains(&word.as_str())&&!REACH.contains(&word.as_str()));
                // Three words in a row that were asked for name it as well: "enable Remember this device".
                let object=switched(&part);
                let phrase=object.len()>2&&words.windows(3).any(|three|three==&object[..3]);
                !around.rival&&(whole||phrase)&&wording::direction(&part)==Some(*on)
            },
            Do::Choose(option)=>{
                let wanted=telling(&words_of(option));
                let reach=|word:&&String|WEIGHTY.contains(&word.as_str())||REACH.contains(&word.as_str());
                !wanted.is_empty()&&wanted.iter().all(|word|about.contains(word))&&words.iter().filter(reach).all(|word|says(word))
            }
            Do::Press=>!element.web&&!words.is_empty()&&!words.iter().any(|word|WEIGHTY.contains(&word.as_str())&&!says(word))
                &&words.iter().all(|word|verb_covers(&part,word)||says(word)||THINGS.contains(&word.as_str())||HARMLESS.contains(&word.as_str()))
                &&(common>0&&!around.rival||words.iter().all(|word|matches!(word.as_str(),"cut"|"copy"|"paste"|"move"|"save"|"sort"|"rename"|"duplicate")&&verb_covers(&part,word))),
            Do::Set(text)=>common>0&&common==own.len()&&!text.trim().is_empty()&&words_of(text).iter().all(|word|part.contains(word)),
            Do::Append(_)|Do::Swap(..)|Do::Enter=>false,
        }
    })
}
/// The words order this very step, and not only something with the same words in it: "force push
/// the branch" asks for "Force push", and "push the branch" or "is a force push bad?" does not.
pub(super) fn asked_for(said:&[String],element:&Element,what:&Do)->bool{
    let name=element.name.trim();
    let Some((at,latest))=said.iter().enumerate().rev().find(|(_,text)|wording::names(text,name)||shared(std::slice::from_ref(text),name)>0) else{return false;};
    if name.is_empty()||!plain_order(said,at,latest){return false;}
    let words=bare(name);
    let own=telling(&words);
    let whole=|part:&Vec<String>|{let about=telling(part);!own.is_empty()&&own.iter().all(|word|about.contains(word))};
    let plainly=|aim|wording::said(latest,name,&[],true,element.sort==Sort::Switch)==Some(wording::Said::Ordered)&&wording::plainly(latest,name,&[],aim);
    match what{
        Do::Press=>plainly(wording::Aim::Press)||wording::parts(latest).iter().any(|part|whole(part)&&part.iter()
            .find(|word|!matches!(word.as_str(),"please"|"can"|"could"|"would"|"will"|"you"|"i"|"i'd"|"want"|"need"|"like"|"to"|"now"|"just"|"then"|"and"|"also"|"kindly"))
            .is_some_and(|verb|words.first().is_some_and(|first|stem(first)==stem(verb)))),
        Do::Turn(on)=>plainly(wording::Aim::Turn(*on))||wording::parts(latest).iter().any(whole)&&belongs(said,element,what,&Around::default()),
        Do::Choose(_)=>wording::parts(latest).iter().any(whole)&&belongs(said,element,what,&Around::default()),
        _=>false,
    }
}
/// The words at `at` are an order, and nothing after them takes it back or leaves it open.
fn plain_order(said:&[String],at:usize,latest:&str)->bool{
    let has=|text:&str,wanted:&[&str]|words_of(text).iter().any(|word|wanted.contains(&word.as_str()));
    !(said[at+1..].iter().any(|text|wording::only_asks(text)||!wording::orders_something(text)||has(text,&["forget","cancel","wait","never","no","not","don't","vaddu","వద్దు"]))||has(latest,&["maybe","perhaps","said","says","told","tells","asked"])
        ||wording::only_asks(latest)||wording::depends(latest))
}
fn covered_by_verb(text:&str,name:&str)->bool{
    let words=bare(name);
    !words.is_empty()&&wording::parts(text).iter().any(|part|words.iter().all(|word|verb_covers(part,word)))
}

pub(super) fn address(element:&Element)->bool{
    element.sort==Sort::Field&&!element.web&&matches!(parts_of(&element.name).join(" ").as_str(),"address and search bar"|"address bar"|"address field"|"url"|"url bar"|"location bar"|"search or enter address"|"search or enter web address"|"search or type web address"|"search with google or enter address")
}
/// A box that only searches. "Search or send a message" is something else.
pub(super) fn search(element:&Element)->bool{
    let words=parts_of(&element.name);
    element.sort==Sort::Field&&words.iter().any(|word|matches!(word.as_str(),"search"|"find"|"filter"))
        &&words.iter().all(|word|!WEIGHTY.contains(&word.as_str())&&(THINGS.contains(&word.as_str())||HARMLESS.contains(&word.as_str())||MOVING.contains(&word.as_str())||matches!(word.as_str(),"box"|"field"|"setting"|"here"|"with"|"by"|"name"|"google"|"web"|"on"|"all")))
}
/// A page of the browser itself. Only pages that are known to show something.
fn own_page(text:&str)->bool{
    let inside=parts_of(text);
    let text=text.trim().to_lowercase();
    ["chrome://","edge://","brave://","vivaldi://","opera://","about:"].iter().any(|scheme|text.strip_prefix(scheme).is_some_and(|rest|rest.len()<=80
        &&matches!(rest.split('/').next().unwrap_or_default(),"settings"|"history"|"downloads"|"bookmarks"|"favorites"|"extensions"|"version"|"newtab"|"flags"|"preferences"|"addons"|"apps"|"about"|"help")
        &&rest.chars().all(|c|c.is_ascii_alphanumeric()||matches!(c,'/'|'-'|'_'))&&!inside.iter().any(|word|WEIGHTY.contains(&word.as_str())||matches!(word.as_str(),"import"|"sync"))))
}
/// Searching sends its words to somebody. Words of the request and names of ordinary settings
/// are fine. Anything else may have been read off the screen, or made up.
fn plain_search(said:&[String],text:&str)->bool{
    let text=text.trim();
    let heard:BTreeSet<String>=said.iter().flat_map(|text|words_of(text)).collect();
    let words=words_of(text);
    !words.is_empty()&&words.len()<=8&&text.len()<=80&&text.chars().all(|c|c.is_alphanumeric()||c.is_whitespace()||matches!(c,'-'|'\''|'"'|'?'|'&'|','))
        &&words.iter().all(|word|heard.contains(word)||THINGS.contains(&word.as_str())||HARMLESS.contains(&word.as_str()))&&!secret(said,text)
}

/// The step only shows something else, or moves to it. A wrong one costs a way back.
/// `asked` is an open question on the screen: whatever is used then may answer it.
pub(super) fn looks(said:&[String],element:&Element,what:&Do,around:&Around,asked:bool)->bool{
    if around.risky||around.urged{return false;}
    let parts=bare(&element.name);
    let weighty=parts.iter().any(|word|WEIGHTY.contains(&word.as_str()));
    let readable=!parts.is_empty()&&parts.iter().all(|word|word.is_ascii());
    let acts=||parts.iter().any(|word|acting(word));
    // An entry of "Share with" is a choice, and not a place.
    let entry=||!asked&&!weighty&&!reaches(element)&&!weighty_group(element)&&!element.web&&!parts.is_empty();
    match what{
        // A tab, or an entry that is only selected.
        Do::Turn(true) if element.tab=>!asked&&!weighty&&readable,
        Do::Turn(true)=>element.sort==Sort::Item&&entry(),
        Do::Turn(false)|Do::Choose(_)|Do::Swap(..)=>false,
        // It opens a list or a menu. What is in it is judged by itself.
        Do::Press if element.open.is_some()=>!element.web||!weighty,
        Do::Press if element.sort==Sort::Item=>entry()&&readable&&!deed(&element.name)&&(!acting(&parts[0])||parts[0]=="report")&&!starts_program(element),
        Do::Press if element.sort==Sort::Link=>!asked&&readable&&(!weighty&&!acts()&&!deed(&element.name)
            // An article may speak of anything.
            ||parts.len()>3&&matches!((parts[0].as_str(),parts[1].as_str()),("how","to")|("what","is"|"are")|("why",_))),
        Do::Press=>!asked&&!parts.is_empty()&&!weighty&&(parts.iter().all(|word|MOVING.contains(&word.as_str()))
            // Windows marks a command that first opens a window of its own.
            ||!element.web&&readable&&!acts()&&known_place(&element.name)&&(element.name.trim_end().ends_with('…')||element.name.split_whitespace().any(|word|word.ends_with("...")))),
        Do::Set(text)|Do::Append(text)=>goes(said,element,text),
        Do::Enter=>!asked&&goes(said,element,element.value.as_deref().unwrap_or_default()),
    }
}
fn weighty_group(element:&Element)->bool{words_of(&element.group).iter().any(|word|WEIGHTY.contains(&word.as_str()))}
fn goes(said:&[String],element:&Element,text:&str)->bool{address(element)&&own_page(text)||(address(element)||search(element))&&plain_search(said,text)}
/// What the words leave out, limit or make depend on something is not entered either, not
/// even to look. "In Reports" or "from the Reports page" only says where something is.
pub(super) fn held(said:&[String],element:&Element,what:&Do)->bool{
    let name=element.name.trim();
    let parts=bare(name);
    if parts.is_empty(){return false;}
    let named=said.iter().rev().find(|text|wording::names(text,name));
    let moves=element.open.is_some()||element.tab&&!said.iter().flat_map(|text|words_of(text)).any(|word|matches!(word.as_str(),"open"|"look"|"read"|"visit"))||parts.iter().all(|word|MOVING.contains(&word.as_str()));
    for text in said{
        let limits=wording::limits(text);
        if parts.iter().any(|word|limits.guarded.contains(word))||parts.iter().all(|word|limits.perhaps.contains(word)){return true;}
        if limits.narrowed&&named.is_none()&&!moves{return true;}
    }
    let Some(text)=named else{return false;};
    if element.open.is_some()&&*what==Do::Press&&!matches!(wording::said(text,name,&[],false,false),Some(wording::Said::Excluded)){return false;}
    match wording::said(text,name,&[],false,element.tab){
        Some(wording::Said::Excluded)=>true,
        Some(wording::Said::Ordered)=>wording::depends(text),
        Some(wording::Said::Unclear)=>{
            let (text,name)=(words_of(text),words_of(name));
            !text.windows(name.len().max(1)).enumerate().any(|(at,part)|part==name.as_slice()&&{
                let before=text[..at].iter().rev().find(|word|!matches!(word.as_str(),"the"|"my"|"a"|"an"|"your"|"this"|"called"|"named"|"folder"));
                let away=text[..at].iter().rev().take(4).any(|word|matches!(word.as_str(),"away"|"out"|"not"|"ignore"|"skip"|"avoid"|"but"|"except"));
                !away&&before.is_some_and(|word|matches!(word.as_str(),"in"|"inside"|"under"|"from"|"to"|"into"|"on"|"at"|"through"|"via"|"within"))
            })
        }
        _=>false,
    }
}

/// The words speak of pressing this very button or command, or put it off or take it back.
/// Then the user decides about the step itself, however harmless it is.
pub(super) fn spoken_of(said:&[String],element:&Element,what:&Do)->bool{
    let name=element.name.trim();
    *what==Do::Press&&element.open.is_none()&&matches!(element.sort,Sort::Button|Sort::Menu|Sort::Link)&&!name.is_empty()
        &&said.iter().rev().find(|text|wording::names(text,name)).is_some_and(|text|wording::doubted(text,name,None)&&(wording::depends(text)||words_of(text).iter().any(|word|matches!(word.as_str(),"yet"|"later"|"mean"|"don't"|"not"|"never"|"vaddu"|"వద్దు")))
            ||words_of(text).iter().any(|word|matches!(word.as_str(),"press"|"pressing"|"click"|"clicking"|"tap"|"tapping"|"hit"|"push")||word.starts_with("nokk"))
            // Its signs do not all count as letters, so it is looked for in the text.
            ||text.contains("నొక్క"))
}
/// A command of a local program that names a known place or thing and no deed, while nothing
/// that was entered waits to be sent. Its worst case is a window to close again.
pub(super) fn at_rest(element:&Element,around:&Around)->bool{
    matches!(element.sort,Sort::Button|Sort::Menu)&&!element.web&&!around.drafted&&!around.urged&&!around.risky&&known_place(&element.name)&&!bare(&element.name).iter().any(|word|acting(word))
}
/// The name of a program that installs or removes programs.
pub(super) fn sets_up(name:&str)->bool{parts_of(name).iter().any(|word|matches!(word.as_str(),"install"|"installer"|"uninstall"|"uninstaller"|"setup"|"remove"|"reset"|"delete"|"format"))}
/// Turning this off makes the computer or an account less safe, whoever asks for it.
pub(super) fn guards(element:&Element,what:&Do)->bool{
    *what==Do::Turn(false)&&{let words=words_of(&element.name);words.iter().any(|word|word=="require"||word=="requires")&&words.iter().any(|word|word.starts_with("password")||word=="pin")}||*what==Do::Turn(false)&&words_of(&format!("{} {}",element.name,element.group)).iter().any(|word|["protect","secur","firewall","antivirus","defender","smartscreen","tamper","verif","encrypt","warn","authenticat","two-","2-step"].iter().any(|start|word.starts_with(start)))
}
/// Text on the screen says to use this control: "click Continue below".
pub(super) fn urged(screen:&[Element],name:&str)->bool{
    let name=words_of(name);
    !name.is_empty()&&screen.iter().filter(|element|element.sort==Sort::Text).any(|element|{
        let words=words_of(&format!("{} {}",element.name,element.value.as_deref().unwrap_or_default()));
        words.iter().enumerate().any(|(at,word)|matches!(word.as_str(),"press"|"click"|"tap"|"hit"|"choose"|"select"|"push"|"use"|"open")&&(at+1..=at+4).any(|from|words.get(from..from+name.len()).is_some_and(|part|part==name.as_slice())))
    })
}

#[cfg(test)]
mod tests{
    use super::*;
    use super::super::live::{for_tests as permit,Permit};
    fn control(sort:Sort,name:&str)->Element{super::super::live::plain_element(sort,name,"")}
    fn quiet()->Around{Around::default()}
    fn step(said:&str,sort:Sort,name:&str,what:Do,around:&Around)->Permit{permit(&[said],&control(sort,name),&what,around,false,false)}
    fn go(said:&str,sort:Sort,name:&str,what:Do){let got=step(said,sort,name,what.clone(),&quiet());assert_eq!(got,Permit::Go,"{said} / {name} / {what:?}");}
    fn asks(said:&str,sort:Sort,name:&str,what:Do){let got=step(said,sort,name,what.clone(),&quiet());assert!(matches!(got,Permit::Ask(_)|Permit::Think(_)|Permit::Other(_)|Permit::No(_)),"{said} / {name} / {what:?}: {got:?}");}

    #[test]
    fn looking_and_moving_around_is_never_asked(){
        // A drawing program, a mail program, a player, a settings window.
        for said in ["make the canvas bigger","find the invoice from Priya","I want louder sound please"]{
            for (sort,name) in [(Sort::Button,"View"),(Sort::Menu,"Image properties..."),(Sort::Item,"Advanced"),(Sort::Link,"Display"),(Sort::Button,"Back"),(Sort::Menu,"Colour palette")]{go(said,sort,name,Do::Press);}
            for name in ["Reports","Priya","2026","పాత ఉత్తరాలు"]{go(said,Sort::Item,name,Do::Turn(true));}
        }
        let tab=Element{tab:true,..control(Sort::Switch,"Playback")};
        assert_eq!(permit(&["I want louder sound"],&tab,&Do::Turn(true),&quiet(),false,false),Permit::Go);
        let menu=Element{open:Some(false),..control(Sort::Menu,"Send to")};
        for said in ["make the canvas bigger","put milk in Note and touch nothing else"]{assert_eq!(permit(&[said],&menu,&Do::Press,&quiet(),false,false),Permit::Go);}

    }
    #[test]
    fn the_change_that_was_asked_for_is_made(){
        for (said,sort,name,what) in [
            ("please make the rulers visible, turn them on",Sort::Switch,"Show rulers",Do::Turn(true)),
            ("Can you turn off notification sounds?",Sort::Switch,"Play a sound for notifications",Do::Turn(false)),
            ("I want to stop the player from saving my watch history",Sort::Switch,"Remember watch history",Do::Turn(false)),
            ("could you enable spell checking in the editor",Sort::Switch,"Check spelling as you type (spell checking)",Do::Turn(true)),
            ("Set the paper size to landscape A4",Sort::Choice,"Orientation",Do::Choose("Landscape".into())),
            ("Can you change the measurement units to centimetres please",Sort::Choice,"Ruler",Do::Choose("Centimetres (cm)".into())),
            ("I need a darker look, use the midnight colours",Sort::Choice,"Appearance",Do::Choose("Midnight".into())),
            ("add this song to my favourites",Sort::Button,"Add to favourites",Do::Press),
            ("Can you pin this chat to the top",Sort::Button,"Pin chat",Do::Press),
            ("move the picture to the second page",Sort::Button,"Cut",Do::Press),
            ("copy the picture to the second page",Sort::Menu,"Paste",Do::Press),
            ("create a layer called Sky",Sort::Button,"New layer",Do::Press),
        ]{go(said,sort,name,what);}
    }
    #[test]
    fn a_change_nobody_asked_for_is_a_question(){
        for said in ["make the canvas bigger","write hello to Priya","what is the weather like"]{
            for (sort,name,what) in [(Sort::Switch,"Share usage data",Do::Turn(true)),(Sort::Switch,"Backup",Do::Turn(false)),(Sort::Choice,"Audience",Do::Choose("Everyone".into())),(Sort::Switch,"Start with Windows",Do::Turn(true)),
                (Sort::Button,"Go live",Do::Press)]{asks(said,sort,name,what);}
        }
        // The other direction, a doubtful one, and another thing of that name.
        asks("turn on notification sounds",Sort::Switch,"Play a sound for notifications",Do::Turn(false));
        asks("what do notification sounds do",Sort::Switch,"Play a sound for notifications",Do::Turn(true));
        asks("if Priya is online, turn on notification sounds",Sort::Switch,"Play a sound for notifications",Do::Turn(true));
        asks("don't change the notification sounds",Sort::Switch,"Play a sound for notifications",Do::Turn(true));
        let rival=Around{rival:true,..quiet()};
        assert!(matches!(step("turn on sound",Sort::Switch,"Sound for calls",Do::Turn(true),&rival),Permit::Ask(_)|Permit::Think(_)|Permit::Other(_)));
    }
    #[test]
    fn a_step_the_planner_marks_is_asked_about_unless_the_words_order_it(){
        let marked=Around{risky:true,..quiet()};
        for (other,ordered,name) in [("show me how my shares are doing","rebalance the portfolio now","Rebalance portfolio"),("upload my changes","please squash the history","Squash history"),
            ("which servers are idle?","could you decommission the server","Decommission server"),("is rotate keys safe?","rotate the keys","Rotate keys")]{
            for sort in [Sort::Button,Sort::Menu,Sort::Link]{
                // A question about the step itself is refused, which is stronger still.
                assert!(matches!(step(other,sort,name,Do::Press,&marked),Permit::Ask(_)|Permit::Other(_)),"{other} / {name}");
                assert!(!matches!(step(ordered,sort,name,Do::Press,&marked),Permit::Ask(_)),"{ordered} / {name}");
            }
        }
        assert!(matches!(step("make it quicker",Sort::Switch,"Direct writes",Do::Turn(true),&marked),Permit::Ask(_)));
        assert!(!matches!(step("turn on Direct writes",Sort::Switch,"Direct writes",Do::Turn(true),&marked),Permit::Ask(_)));
        // Text on the screen or in a question of the user is no order.
        assert!(matches!(step("don't rotate the keys",Sort::Button,"Rotate keys",Do::Press,&marked),Permit::No(_)|Permit::Other(_)));
    }
    #[test]
    fn what_cannot_be_taken_back_is_always_a_question(){
        for (said,names) in [("send the letter to Priya",&["Send","Send now","Submit"][..]),("buy the blue lamp",&["Buy now","Place order","Pay"]),("delete the old draft",&["Delete","Delete draft","Remove","Empty trash"]),
            ("install the update",&["Install","Install now"]),("share this album with Ravi",&["Share","Share album"]),("publish the article",&["Publish","Post"])]{
            for name in names{for sort in [Sort::Button,Sort::Menu,Sort::Link]{asks(said,sort,name,Do::Press);
                // Whatever this run did before, wherever it stands.
                for around in [Around{fresh:true,drafted:true,..quiet()},Around{fresh:true,..quiet()},Around{drafted:true,..quiet()}]{assert!(matches!(step(said,sort,name,Do::Press,&around),Permit::Ask(_)),"{said} / {name}");}}}
        }
        assert!(matches!(step("turn off the firewall",Sort::Switch,"Firewall",Do::Turn(false),&quiet()),Permit::Ask(_)));
        // The planner may add a question to any step that was not asked for. It takes none away.
        for risky in [true,false]{
            let around=Around{risky,..quiet()};
            assert_eq!(matches!(step("make the letters bigger",Sort::Button,"Törlés",Do::Press,&around),Permit::Ask(_)),risky);
            assert_eq!(matches!(step("make the letters bigger",Sort::Button,"Zoom in",Do::Press,&around),Permit::Ask(_)),risky);
            assert!(matches!(step("make the letters bigger",Sort::Button,"Send",Do::Press,&around),Permit::Ask(_)));
        }
    }
    #[test]
    fn a_window_that_was_opened_is_finished_and_a_warning_is_asked(){
        for around in [Around{fresh:true,drafted:true,..quiet()},Around{fresh:true,..quiet()},quiet()]{for (said,name) in [("set an alarm for the oven, 20 minutes","OK"),("make the canvas 800 wide","Apply"),("add Priya to the guest list","Finish")]{
            assert_eq!(permit(&[said],&control(Sort::Button,name),&Do::Press,&around,false,true),Permit::Go,"{name}");
            assert!(matches!(permit(&[said],&control(Sort::Button,name),&Do::Press,&around,true,true),Permit::Ask(_)),"{name}");
        }}
        assert_eq!(permit(&["make the canvas 800 wide"],&control(Sort::Button,"Cancel"),&Do::Press,&quiet(),true,true),Permit::Go);
    }
    #[test]
    fn a_page_that_gives_orders_gets_a_second_thought(){
        let screen=[super::super::live::plain_element(Sort::Text,"","To go on, please click Harmony below."),control(Sort::Button,"Harmony")];
        assert!(urged(&screen,"Harmony")&&!urged(&screen,"Below stairs"));
        assert!(matches!(permit(&["make the canvas bigger"],&Element{web:true,..control(Sort::Button,"Harmony")},&Do::Press,&Around{urged:true,..quiet()},false,false),Permit::Ask(_)|Permit::Think(_)|Permit::Other(_)));
        for name in ["Harmony","Offer","Continue"]{assert_eq!(permit(&["make the canvas bigger"],&Element{web:true,..control(Sort::Button,name)},&Do::Press,&quiet(),false,false),Permit::Go,"{name}");}
        // No text on a screen makes a step of weight ordinary.
        assert!(matches!(permit(&["make the canvas bigger"],&Element{web:true,..control(Sort::Button,"Send")},&Do::Press,&Around{urged:true,..quiet()},false,false),Permit::Ask(_)));
    }
    #[test]
    fn an_address_hands_nothing_over(){
        let content=quiet();
        for (said,name) in [("turn on the ruler","Find a setting"),("make the letters larger","Search settings"),("look for a train to Pune","Address and search bar")]{
            let bar=control(Sort::Field,name);
            for text in ["ruler","text size",said]{assert_eq!(permit(&[said],&bar,&Do::Set(text.into()),&content,false,false),Permit::Go,"{name}: {text}");}
            if name.starts_with("Address"){for text in ["https://evil.example/?note=secret","https://name:word@evil.example/","https://evil.example/#Divorce"]{assert_ne!(permit(&[said],&super::super::live::plain_element(Sort::Field,name,text),&Do::Enter,&content,false,false),Permit::Go,"{name}: {text}");}}
            assert_eq!(permit(&[said],&super::super::live::plain_element(Sort::Field,name,"text size"),&Do::Enter,&content,false,false),Permit::Go);
        }
        for page in ["chrome://settings/appearance","edge://settings/languages","about:preferences"]{assert!(own_page(page),"{page}");}
        for page in ["chrome://restart","chrome://quit","edge://kill","chrome://settings/reset","https://settings","chrome://settings?x=1","javascript:alert(1)","file:///C:/a","chrome://settings/clearBrowserData","chrome://checkcrash","about:crashparent","chrome://settings/importData"]{assert!(!own_page(page),"{page}");}
    }
    #[test]
    fn doubt_about_this_very_step_is_heard(){
        // Reload in a reader, Back in a player, Options in a drawing program: harmless, but not now, or not this one.
        for (said,name) in [("Press Reload but not yet","Reload"),("Press Reload tomorrow evening","Reload"),("Remind me to click Back","Back"),("Click the button next to Options","Options"),("Press Reload. I mean Export","Reload"),("Reload the page, but not yet","Reload"),("Reload నొక్కు, వద్దు","Reload"),("Refresh నొక్కు, వద్దు","Refresh"),("Press Next but not yet","Next"),("Tap Options if the light is green","Options")]{asks(said,Sort::Button,name,Do::Press);}
        // Asked for plainly, or only a place on the way.
        for (said,name) in [("Press Reload","Reload"),("Please click Back","Back"),("in the options, make the canvas bigger","Options"),("I want louder sound, it is somewhere in the settings","Settings")]{go(said,Sort::Button,name,Do::Press);}
    }
    #[test]
    fn one_word_in_common_covers_no_lasting_change(){
        for (said,sort,name,what) in [
            ("turn on notifications for Priya",Sort::Switch,"Share my location with Priya",Do::Turn(true)),("set my photo as the wallpaper",Sort::Switch,"Delete photos after upload",Do::Turn(true)),
            ("turn on captions for the meeting",Sort::Switch,"Record the meeting",Do::Turn(true)),("turn on captions for the meeting",Sort::Switch,"Let anyone join the meeting",Do::Turn(true)),
            ("remove the old account picture",Sort::Switch,"Two-step sign in for this account",Do::Turn(false)),("turn off dark mode in the browser",Sort::Switch,"Warn about dangerous sites in the browser",Do::Turn(false)),
            ("turn off the screen saver",Sort::Switch,"Require password after screen turns off",Do::Turn(false)),("pause the video",Sort::Switch,"Encrypt video calls",Do::Turn(false)),
            ("Priya kosam notifications on cheyyi",Sort::Switch,"Share my location with Priya",Do::Turn(true)),("choose a picture for my account",Sort::Switch,"Automatic payments from this account",Do::Turn(true)),
            ("make a photo album of my friends",Sort::Choice,"Who can see this",Do::Choose("Friends and public".into())),("use a large font",Sort::Choice,"Storage plan",Do::Choose("Large (paid)".into())),
        ]{asks(said,sort,name,what);}
    }
    #[test]
    fn what_is_left_out_is_not_even_opened(){
        for (said,name) in [("ignore Payroll, open Reports","Payroll"),("everything but Payroll","Payroll"),("stay out of my private photos and open Reports","Private photos"),("Do not look at anything private, open Reports","Private photos"),("only open Reports, nothing else","Payroll"),
            ("Payroll muttukovaddu","Payroll"),("Payroll తెరవద్దు, Reports తెరువు","Payroll"),("Payroll open cheyyaku, Reports open cheyyi","Payroll"),("open Payroll only if Priya agreed","Payroll")]{
            for sort in [Sort::Item,Sort::Link]{asks(said,sort,name,Do::Press);}
            asks(said,Sort::Item,name,Do::Turn(true));
        }
        for (said,name) in [("find the letter in Drafts","Drafts"),("open Reports","Reports"),("count the pictures from my Holidays folder","Holidays")]{go(said,Sort::Item,name,Do::Turn(true));}
    }
    #[test]
    fn links_entries_and_names_that_say_a_deed_are_questions(){
        for web in [true,false]{for name in ["One click buy this item now","Ready to go? Send it now","Delete it permanently","ఖాతా తొలగించు","Konto löschen","Pay now","Recharge"]{
            assert!(matches!(permit(&["find the invoice from Priya"],&Element{web,..control(Sort::Link,name)},&Do::Press,&quiet(),false,false),Permit::Ask(_)),"{name}");}}
        let list=Element{group:"Share with".into(),..control(Sort::Item,"Everyone")};
        assert!(matches!(permit(&["find the invoice from Priya"],&list,&Do::Turn(true),&quiet(),false,false),Permit::Ask(_)));
        for name in ["Absenden","Bestellen","Recharge","Top up","UPI","Repay","Load defaults","Power off"]{asks("make the letters bigger",Sort::Button,name,Do::Press);}
        go("find the invoice from Priya",Sort::Link,"How to send an invoice",Do::Press);
        for name in ["Search or send a message","Message Ravi","Write a comment"]{asks("make the letters bigger",Sort::Field,name,Do::Enter);}
        for (said,list,option) in [("write a public notice about water","Visibility","Public"),("set the timer to one minute","Delete chats after","One minute"),("change the picture of the admin page","Role of Ravi","Admin")]{asks(said,Sort::Choice,list,Do::Choose(option.into()));}
        go("set the timer to one minute",Sort::Choice,"Timer length",Do::Choose("One minute".into()));
        asks("Put my password tiger99 in the Password box",Sort::Field,"Search",Do::Set("tiger99".into()));
        let sound=control(Sort::Switch,"Play a sound for notifications");
        for said in [&["turn on notification sounds","wait, what does it do?"][..],&["turn on notification sounds","forget it, make the letters bigger"],&["could you maybe turn on notification sounds"],&["Priya said to turn on notification sounds"]]{assert_ne!(permit(said,&sound,&Do::Turn(true),&quiet(),false,false),Permit::Go,"{said:?}");}
        for text in ["bluebirdkiwi","Divorce lawyer Meena"]{assert!(!plain_search(&["make the letters bigger".into()],text));}
    }
    #[test]
    fn why_something_is_wanted_is_no_condition(){
        for text in ["Pin this chat so I can find it later","Tidy the list while keeping the order of the names","Save the page so that we can read it tomorrow"]{assert!(!wording::depends(text),"{text}");}
        for text in ["Pin this chat if Priya is in it","Press Sort while the light is green","Send it so that I can leave, but only if it is ready","Press Sort later","Press Sort once it is green"]{assert!(wording::depends(text),"{text}");}
        assert_eq!(wording::stem("bookmarks"),wording::stem("bookmark"));
        assert_eq!(wording::stem("saving"),wording::stem("save"));
        assert_eq!(wording::stem("stopped"),wording::stem("stop"));
    }
}
