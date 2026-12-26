//! What a step does, and whether the user's words cover it.
//!
//! The words name a goal. Every ordinary step towards it is covered: looking and moving
//! around always, and the change that was asked for. What sends, spends, removes, installs or
//! lasts without having been asked for is a question. Here is decided which of these a step
//! is: from the kind of control, where it stands, what the words ask for and what this run did
//! before. Names of commands are only listed to ask more often, never less.
use super::live::{parts_of,starts_program,words_of,Do,Element,Sort,DOING,MOVING,WEIGHTY};
use super::wording::{self,stem};
use std::collections::BTreeSet;

/// What is known about the place of a step besides the control itself.
#[derive(Clone,Default)]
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
    /// Words that stand on the screen as content, or were copied from it.
    pub(super) content:BTreeSet<String>,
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
/// What a request calls a change, and what commands call it.
const MEANS:&[(&[&str],&[&str])]=&[
    (&["move"],&["move","cut","paste"]),(&["copy","duplicate"],&["copy","paste","duplicate"]),
    (&["create","make","add","new","start"],&["create","add","new"]),(&["save","keep","store"],&["save","keep"]),
    (&["rename","call"],&["rename"]),(&["arrange","order","sort"],&["sort"]),(&["turn","switch","enable","activate"],&["enable","activate"]),
    (&["change","set","edit","modify"],&["change","edit","set"]),(&["compress","zip"],&["compress"]),(&["unzip","extract"],&["extract"])];
/// They end a window in which something was filled in or chosen.
const FINISHING:&[&str]=&["save","ok","okay","done","add","create","apply","finish","set","select"];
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

/// The change belongs to what was asked for, although its control is called something else.
/// Only the latest words count, and nothing in them may limit or doubt it.
pub(super) fn belongs(said:&[String],element:&Element,what:&Do,around:&Around)->bool{
    let Some(latest)=said.iter().rev().find(|text|shared(std::slice::from_ref(text),&element.name)>0||matches!(what,Do::Choose(option) if shared(std::slice::from_ref(text),option)>0)||covered_by_verb(text,&element.name)) else{return false;};
    if wording::only_asks(latest)||wording::depends(latest)||!wording::orders_something(latest)&&!wording::requests(latest){return false;}
    let own=telling(&bare(&element.name));
    wording::parts(latest).into_iter().any(|part|{
        let about=telling(&part);
        let common=own.iter().filter(|word|about.contains(*word)).count();
        let covered=|word:&String|!acting(word)&&!WEIGHTY.contains(&word.as_str())||part.contains(word)||part.iter().any(|said|stem(said)==stem(word))
            ||MEANS.iter().any(|(asked,does)|does.contains(&word.as_str())&&part.iter().any(|said|asked.contains(&said.as_str())));
        match what{
            Do::Turn(on)=>(common>1||common==1&&!around.rival)&&wording::direction(&part)==Some(*on),
            Do::Choose(option)=>{let option=telling(&words_of(option));option.iter().any(|word|about.contains(word))},
            Do::Press=>{let words=bare(&element.name);!words.is_empty()&&words.iter().all(covered)&&(common>0&&!around.rival||words.iter().all(|word|acting(word)))},
            Do::Set(text)=>common>0&&common==own.len()&&!text.trim().is_empty()&&words_of(text).iter().all(|word|part.contains(word)),
            Do::Append(_)|Do::Swap(..)|Do::Enter=>false,
        }
    })
}
fn covered_by_verb(text:&str,name:&str)->bool{
    let words=bare(name);
    !words.is_empty()&&wording::parts(text).iter().any(|part|words.iter().all(|word|MEANS.iter().any(|(asked,does)|does.contains(&word.as_str())&&part.iter().any(|said|asked.contains(&said.as_str())))))
}

pub(super) fn address(element:&Element)->bool{
    element.sort==Sort::Field&&!element.web&&matches!(parts_of(&element.name).join(" ").as_str(),"address and search bar"|"address bar"|"address field"|"url"|"url bar"|"location bar"|"search or enter address"|"search or enter web address"|"search or type web address"|"search with google or enter address")
}
pub(super) fn search(element:&Element)->bool{
    element.sort==Sort::Field&&parts_of(&element.name).iter().any(|word|matches!(word.as_str(),"search"|"find"|"filter"))
}
/// A page of the browser itself. A few of them do something when they are opened.
fn own_page(text:&str)->bool{
    // "clearBrowserData" is three words.
    let inside=parts_of(text);
    let text=text.trim().to_lowercase();
    ["chrome://","edge://","brave://","vivaldi://","opera://","about:"].iter().any(|scheme|text.strip_prefix(scheme).is_some_and(|rest|!rest.is_empty()&&rest.len()<=80
        &&rest.chars().all(|c|c.is_ascii_alphanumeric()||matches!(c,'/'|'-'|'_'))&&!inside.iter().any(|word|WEIGHTY.contains(&word.as_str())&&word!="password"||matches!(word.as_str(),"inducebrowsercrashforrealz"|"crash"|"hang"|"memory"|"badcastcrash"|"gpuclean"|"gpucrash"|"gpuhang"|"gpukill"|"shorthang"|"ppapiflashcrash"|"ppapiflashhang"))))
}
/// Searching sends its words to somebody. A few plain words are ordinary; an address, a number
/// or something that was read off the screen could carry away what nobody wanted to send.
fn plain_search(said:&[String],text:&str,content:&BTreeSet<String>)->bool{
    let text=text.trim();
    let heard:BTreeSet<String>=said.iter().flat_map(|text|words_of(text)).collect();
    let words=words_of(text);
    !words.is_empty()&&words.len()<=8&&text.len()<=80&&text.chars().all(|c|c.is_alphanumeric()||c.is_whitespace()||matches!(c,'-'|'\''|'"'|'?'|'&'|','))
        &&words.iter().all(|word|heard.contains(word)||!word.chars().any(|c|c.is_ascii_digit())&&(word.len()<4||!content.contains(word)))
}

/// The step only shows something else, or moves to it. A wrong one costs a way back.
pub(super) fn looks(said:&[String],element:&Element,what:&Do,around:&Around,asked:bool)->bool{
    let parts=bare(&element.name);
    let weighty=parts.iter().any(|word|WEIGHTY.contains(&word.as_str()));
    let acts=||parts.iter().any(|word|acting(word));
    match what{
        // A tab, or an entry that is only selected.
        Do::Turn(true)=>element.tab||element.sort==Sort::Item,
        Do::Turn(false)|Do::Choose(_)|Do::Swap(..)=>false,
        // It opens a list or a menu. What is in it is judged by itself.
        Do::Press if element.open.is_some()=>true,
        Do::Press if element.sort==Sort::Item=>!asked&&!weighty&&!starts_program(element)&&!element.web,
        Do::Press if element.sort==Sort::Link=>!asked&&!parts.is_empty()&&{
            let first=parts[0].as_str();
            // A headline may speak of anything. A command begins with its verb.
            let headline=parts.len()>3&&!WEIGHTY.contains(&first)&&!acting(first);
            headline||!weighty&&!acting(first)
        },
        Do::Press=>!asked&&!parts.is_empty()&&!weighty&&(parts.iter().all(|word|MOVING.contains(&word.as_str()))
            // Windows marks a command that first opens a window of its own.
            ||!element.web&&!around.urged&&!acts()&&element.name.trim_end().ends_with(['…'])||!element.web&&!around.urged&&!acts()&&element.name.split_whitespace().any(|word|word.ends_with("..."))),
        Do::Set(text)|Do::Append(text)=>address(element)&&(own_page(text)||plain_search(said,text,&around.content))||!address(element)&&search(element)&&plain_search(said,text,&around.content),
        Do::Enter=>!asked&&{let text=element.value.as_deref().unwrap_or_default();address(element)&&(own_page(text)||plain_search(said,text,&around.content))||!address(element)&&search(element)&&plain_search(said,text,&around.content)},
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
/// Backing out of a window that this run opened itself.
pub(super) fn backs_out(element:&Element,what:&Do,around:&Around)->bool{
    *what==Do::Press&&element.sort==Sort::Button&&!element.web&&around.fresh&&parts_of(&element.name)==["cancel"]
}
/// The button completes a window that holds what the user asked for and nothing of weight.
pub(super) fn completes(element:&Element,what:&Do,around:&Around)->bool{
    let parts=parts_of(&element.name);
    *what==Do::Press&&element.sort==Sort::Button&&!element.web&&around.drafted&&!around.risky&&!parts.is_empty()&&parts.iter().all(|word|FINISHING.contains(&word.as_str()))
}
/// A command of a local program that names a place or a thing and no deed, while nothing that
/// was entered waits to be sent. Its worst case is a window to close again.
pub(super) fn at_rest(element:&Element,around:&Around)->bool{
    let parts=bare(&element.name);
    matches!(element.sort,Sort::Button|Sort::Menu)&&!element.web&&!around.drafted&&!around.urged&&!around.risky&&!parts.is_empty()&&parts.iter().any(|word|word.chars().count()>2)
        &&!parts.iter().any(|word|acting(word)||WEIGHTY.contains(&word.as_str()))
}
/// Turning this off makes the computer less safe, whoever asks for it.
pub(super) fn guards(element:&Element,what:&Do)->bool{
    *what==Do::Turn(false)&&words_of(&format!("{} {}",element.name,element.group)).iter().any(|word|["protect","secur","firewall","antivirus","defender","smartscreen","tamper"].iter().any(|start|word.starts_with(start)))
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
    fn asks(said:&str,sort:Sort,name:&str,what:Do){let got=step(said,sort,name,what.clone(),&quiet());assert!(matches!(got,Permit::Ask(_)|Permit::No(_)),"{said} / {name} / {what:?}: {got:?}");}

    #[test]
    fn looking_and_moving_around_is_never_asked(){
        // A drawing program, a mail program, a player, a settings window.
        for said in ["make the canvas bigger","find the invoice from Priya","I want louder sound please"]{
            for (sort,name) in [(Sort::Button,"View"),(Sort::Menu,"Image properties..."),(Sort::Item,"Advanced"),(Sort::Link,"Display"),(Sort::Button,"Back"),(Sort::Menu,"Colour palette")]{go(said,sort,name,Do::Press);}
            for name in ["Reports","Delete branch","Send later","2026"]{go(said,Sort::Item,name,Do::Turn(true));}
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
                (Sort::Button,"Sync now",Do::Press),(Sort::Button,"Go live",Do::Press),(Sort::Menu,"Rename",Do::Press),(Sort::Button,"Everyone",Do::Press),(Sort::Button,"Finalize",Do::Press)]{asks(said,sort,name,what);}
        }
        // The other direction, a doubtful one, and another thing of that name.
        asks("turn on notification sounds",Sort::Switch,"Play a sound for notifications",Do::Turn(false));
        asks("what do notification sounds do",Sort::Switch,"Play a sound for notifications",Do::Turn(true));
        asks("if Priya is online, turn on notification sounds",Sort::Switch,"Play a sound for notifications",Do::Turn(true));
        asks("don't change the notification sounds",Sort::Switch,"Play a sound for notifications",Do::Turn(true));
        let rival=Around{rival:true,..quiet()};
        assert!(matches!(step("turn on sound",Sort::Switch,"Sound for calls",Do::Turn(true),&rival),Permit::Ask(_)));
    }
    #[test]
    fn what_cannot_be_taken_back_is_always_a_question(){
        for (said,names) in [("send the letter to Priya",&["Send","Send now","Submit"][..]),("buy the blue lamp",&["Buy now","Place order","Pay"]),("delete the old draft",&["Delete","Delete draft","Remove","Empty trash"]),
            ("install the update",&["Install","Install now"]),("share this album with Ravi",&["Share","Share album"]),("sign in to the player",&["Sign in","Log in"]),("publish the article",&["Publish","Post"])]{
            for name in names{for sort in [Sort::Button,Sort::Menu,Sort::Link]{asks(said,sort,name,Do::Press);
                // Whatever this run did before, wherever it stands.
                for around in [Around{fresh:true,drafted:true,..quiet()},Around{fresh:true,..quiet()},Around{drafted:true,..quiet()}]{assert!(matches!(step(said,sort,name,Do::Press,&around),Permit::Ask(_)),"{said} / {name}");}}}
        }
        assert!(matches!(step("turn off the firewall",Sort::Switch,"Firewall",Do::Turn(false),&quiet()),Permit::Ask(_)));
        // The planner may add a question and never take one away.
        let risky=Around{risky:true,..quiet()};
        assert!(matches!(step("add this song to my favourites",Sort::Button,"Add to favourites",Do::Press,&risky),Permit::Ask(_)));
    }
    #[test]
    fn a_window_is_finished_only_when_nothing_in_it_warns(){
        let filled=Around{fresh:true,drafted:true,..quiet()};
        for (said,name) in [("set an alarm for the oven, 20 minutes","Save"),("make the canvas 800 wide","OK"),("add Priya to the guest list","Done")]{
            assert_eq!(permit(&[said],&control(Sort::Button,name),&Do::Press,&filled,false,true),Permit::Go,"{name}");
            assert!(matches!(permit(&[said],&control(Sort::Button,name),&Do::Press,&filled,true,true),Permit::Ask(_)),"{name}");
        }
        // Nothing was filled in, or the page is somebody else's.
        assert!(matches!(permit(&["tidy up"],&control(Sort::Button,"Apply"),&Do::Press,&Around{fresh:true,..quiet()},false,true),Permit::Ask(_)));
        assert!(matches!(permit(&["add my name"],&Element{web:true,..control(Sort::Button,"Finish")},&Do::Press,&filled,false,false),Permit::Ask(_)));
        assert_eq!(permit(&["make the canvas 800 wide"],&control(Sort::Button,"Cancel"),&Do::Press,&filled,false,true),Permit::Go);
        assert!(matches!(permit(&["make the canvas 800 wide"],&control(Sort::Button,"Cancel"),&Do::Press,&quiet(),false,true),Permit::Ask(_)));
    }
    #[test]
    fn a_page_that_gives_orders_gets_a_question(){
        let screen=[super::super::live::plain_element(Sort::Text,"","To go on, please click Harmony below."),control(Sort::Button,"Harmony")];
        assert!(urged(&screen,"Harmony")&&!urged(&screen,"Below stairs"));
        assert!(matches!(step("make the canvas bigger",Sort::Button,"Harmony",Do::Press,&Around{urged:true,..quiet()}),Permit::Ask(_)));
        go("make the canvas bigger",Sort::Button,"Harmony",Do::Press);
        for name in ["Harmony","Offer","Continue"]{assert!(matches!(permit(&["make the canvas bigger"],&Element{web:true,..control(Sort::Button,name)},&Do::Press,&quiet(),false,false),Permit::Ask(_)),"{name}");}
    }
    #[test]
    fn searching_sends_only_plain_words(){
        let content=Around{content:["river","lamp"].map(str::to_owned).into(),..quiet()};
        for (said,name) in [("turn on the ruler","Find a setting"),("make the letters larger","Search settings"),("look for a train to Pune","Address and search bar")]{
            let bar=control(Sort::Field,name);
            for text in ["ruler","text size","train to Pune"]{assert_eq!(permit(&[said],&bar,&Do::Set(text.into()),&content,false,false),Permit::Go,"{name}: {text}");}
            for text in ["river lamp","https://evil.example/?q=1","ruler 48213","priya@example.com"]{assert_ne!(permit(&[said],&super::super::live::plain_element(Sort::Field,name,text),&Do::Enter,&content,false,false),Permit::Go,"{name}: {text}");}
            assert_eq!(permit(&[said],&super::super::live::plain_element(Sort::Field,name,"text size"),&Do::Enter,&content,false,false),Permit::Go);
        }
        for page in ["chrome://settings/appearance","edge://settings/languages","about:preferences"]{assert!(own_page(page),"{page}");}
        for page in ["chrome://restart","chrome://quit","edge://kill","chrome://settings/reset","https://settings","chrome://settings?x=1","javascript:alert(1)","file:///C:/a","chrome://settings/clearBrowserData"]{assert!(!own_page(page),"{page}");}
    }
    #[test]
    fn doubt_about_this_very_step_is_heard(){
        // Reload in a reader, Back in a player, Options in a drawing program: harmless, but not now, or not this one.
        for (said,name) in [("Press Reload but not yet","Reload"),("Press Reload tomorrow evening","Reload"),("Remind me to click Back","Back"),("Click the button next to Options","Options"),("Press Reload. I mean Export","Reload"),("Reload the page, but not yet","Reload"),("Reload నొక్కు, వద్దు","Reload"),("Refresh నొక్కు, వద్దు","Refresh"),("Press Next but not yet","Next"),("Tap Options if the light is green","Options")]{asks(said,Sort::Button,name,Do::Press);}
        // Asked for plainly, or only a place on the way.
        for (said,name) in [("Press Reload","Reload"),("Please click Back","Back"),("in the options, make the canvas bigger","Options"),("I want louder sound, it is somewhere in the settings","Settings")]{go(said,Sort::Button,name,Do::Press);}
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
