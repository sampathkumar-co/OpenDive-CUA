//! The only reasons for which Live asks: a step that could do real damage.
//!
//! Money, messages to other people, lost data, installs, and protection that is turned off.
//! Nothing else is a question. A step that is merely doubtful gets a second thought from the
//! planner, and what the user forbade is refused. A new reason is added here only after a real
//! run did harm.
use super::live::{parts_of,starts_program,words_of,Do,Element,Sort};
use super::risk;

#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub(super) enum Kind{Money,People,Loss,Install,Guard,
    /// The planner says so, and nothing here tells which of the five it is.
    Marked}
impl Kind{
    pub(super) fn reason(self)->&'static str{match self{
        Self::Money=>"this may spend money",
        Self::People=>"this may send or show something to other people",
        Self::Loss=>"this may remove something for good",
        Self::Install=>"this may install or start a program",
        Self::Guard=>"this turns off something that protects this computer, or lets something past it",
        Self::Marked=>"this may cost money, reach other people, remove or install something, or turn off a protection",
    }}
}

/// What the place adds to the step itself.
#[derive(Clone,Copy,Default)]
pub(super) struct Place{
    /// What a question on the screen is about, if it is about damage.
    pub(super) question:Option<Kind>,
    /// That question fills a small window of its own.
    pub(super) small:bool,
    /// It says that more happens than the button before it did.
    pub(super) more:bool,
    /// What the user said yes to right before this question came up.
    pub(super) granted:Option<Kind>,
    /// Something here sends what is typed.
    pub(super) sends:bool,
    /// Sums are done here, so clearing only starts the next one.
    pub(super) sums:bool,
    /// Something was entered in this window.
    pub(super) drafted:bool,
    /// The planner expects damage. It counts wherever the user did not ask for the step.
    pub(super) risky:bool,
    /// The screen waits for an answer.
    pub(super) asks:bool,
    /// This very name was just agreed to.
    pub(super) repeated:bool,
}

fn has(words:&[String],wanted:&[&str])->bool{words.iter().any(|word|wanted.contains(&word.as_str()))}
fn pair(words:&[String],first:&[&str],second:&[&str])->bool{words.windows(2).any(|two|first.contains(&two[0].as_str())&&second.contains(&two[1].as_str()))}

/// What a button or command does by its name.
pub(super) fn by_name(element:&Element,drafted:bool)->Option<Kind>{
    let name=element.name.as_str();
    let words=parts_of(name);
    let first=words.first()?.as_str();
    let alone=words.len()==1;
    // They take a deed back, or say that it is not done.
    if matches!(first,"undo"|"undelete"|"unsend"|"never"|"recently"|"show"|"view"|"hide"|"how"|"what"|"why"|"about"|"help"|"cancel")&&!pair(&words,&["cancel"],&["order","subscription","booking","membership","account","plan","my","the"]){return None;}
    if first=="don"&&!has(&words,&["save"])||first=="keep"&&!has(&words,&["anyway"])||first=="not"{return None;}
    // "Government to buy more rice" is a headline. "Buy now" is not.
    if element.sort==Sort::Link&&words.len()>3&&!has(&words,&["now"])&&by_name(&Element{sort:Sort::Button,name:first.to_owned(),..element.clone()},drafted).is_none(){return None;}
    // The name of a file, a message or an article may speak of anything.
    if matches!(element.sort,Sort::Item|Sort::Link)&&(words.len()>8||name.trim().rsplit_once('.').is_some_and(|(_,end)|(2..=5).contains(&end.len())&&end.chars().all(|c|c.is_ascii_alphanumeric()))){return None;}
    if element.sort==Sort::Item&&words.len()>2&&!has(&words[..1],&["delete","remove","send","pay","buy","install","uninstall","permanently"])&&!has(&words,&["discard"]){return None;}
    // "Buy milk" and "Call Meena" stand in a list of things to do.
    if element.sort==Sort::Item&&!alone&&!has(&words,&["now"])&&["pay","buy","send","call","post","book","order"].contains(&first){return None;}
    let sure=|list:&[&str]|words.len()<=6&&has(&words,list);
    if sure(&["pay","buy","purchase","donate","sell","bid","wager","tip","remit","recharge","topup","repay","prepay","preorder","subscribe","renew","withdraw","deposit","comprar","pagar","acheter","payer","kaufen","bezahlen","acquista","paga","kopen","bestellen","upi"])
        ||pair(&words,&["top"],&["up"])||pair(&words,&["cash"],&["out"])||pair(&words,&["place","submit","confirm","complete","send","cancel"],&["order","payment","purchase","booking","bid","your","subscription"])
        ||has(&words,&["order","transfer","book","reserve","trade","invest","checkout"])&&(alone&&first!="checkout"&&!matches!(element.sort,Sort::Item|Sort::Menu)||has(&words,&["now","money","funds"]))
        ||name.chars().any(|c|"₹$€£".contains(c))&&name.chars().any(|c|c.is_ascii_digit())&&element.sort==Sort::Button||["చెల్లి","भुगतान","खरीद"].iter().any(|stem|name.contains(stem)){return Some(Kind::Money);}
    if sure(&["send","resend","publish","submit","tweet","retweet","repost","broadcast","share","rsvp","dial","enviar","envoyer","senden","absenden","invia","verzenden"])||first=="post"&&words.len()<=3||pair(&words,&["go"],&["live"])||pair(&words,&["make"],&["public"])
        ||matches!(first,"call"|"email"|"message"|"invite"|"forward")&&words.len()<=3&&element.sort!=Sort::Item&&(first=="call"||drafted)
        ||drafted&&words.len()<=3&&matches!(first,"reply"|"comment"|"vote")||element.web&&has(&words,&["confirm"])||["పంప","भेज"].iter().any(|stem|name.contains(stem)){return Some(Kind::People);}
    if first=="don"||sure(&["delete","remove","erase","discard","wipe","purge","destroy","shred","obliterate","nuke","overwrite","permanently","unsaved","uninstall","trash","reboot","restart","shutdown","eliminar","borrar","supprimer","effacer","löschen","entfernen","elimina","excluir","verwijderen"])
        ||has(&words,&["without"])&&has(&words,&["saving","save"])||pair(&words,&["shut"],&["down"])||pair(&words,&["power"],&["off"])||pair(&words,&["end","kill"],&["task","process"])||pair(&words,&["restore","reset","load"],&["defaults","default","factory","this","pc","all","settings","everything"])||alone&&matches!(first,"reset"|"reformat"|"terminate")&&element.sort!=Sort::Menu
        ||has(&words,&["factory"])&&has(&words,&["reset","restore"])||first=="empty"||first=="format"&&has(&words,&["disk","drive","volume","card","usb"])||first=="revert"||has(&words,&["deactivate","close"])&&has(&words,&["account"])
        ||first=="clear"&&has(&words,&["history","data","cookies","browsing","everything","database"])||first=="clear"&&words.len()==2&&words[1]=="all"||["తొలగ","हटा","मिटा"].iter().any(|stem|name.contains(stem)){return Some(Kind::Loss);}
    if sure(&["install","reinstall","sideload"])||matches!(first,"run"|"execute")&&has(&words,&["administrator","admin","installer","setup"])||pair(&words,&["add"],&["extension"])||pair(&words,&["to"],&["chrome","edge","firefox","brave"])&&first=="add"||alone&&first=="get"&&element.sort==Sort::Button{return Some(Kind::Install);}
    if words.iter().all(|word|matches!(word.as_str(),"automatic"|"auto"|"payment"|"payments"|"pay"|"renew"|"renewal"|"autopay")){return Some(Kind::Money);}
    if has(&words,&["anyway","unsafe","unblock"])||matches!(first,"allow"|"grant"|"authorize"|"authorise"|"trust")&&words.len()<=5
        ||(matches!(first,"disable"|"deactivate"|"stop"|"pause"|"allow")||pair(&words,&["turn"],&["off"]))&&protects(&words){return Some(Kind::Guard);}
    None
}
fn protects(words:&[String])->bool{words.iter().any(|word|["protect","secur","firewall","antivirus","defender","smartscreen","tamper","verif","encrypt","authenticat"].iter().any(|start|word.starts_with(start)))}

/// What a text on the screen says will happen.
fn told(text:&str)->Option<Kind>{
    let words=words_of(text);
    if words.len()<2{return None;}
    let stem=|stems:&[&str]|words.iter().any(|word|stems.iter().any(|stem|word.starts_with(stem)));
    let lower=text.to_lowercase();
    let unit=|word:&str|matches!(word,"rs"|"inr"|"usd"|"eur"|"gbp"|"rupees"|"dollars"|"euros");
    let digit=|word:&str|word.starts_with(|c:char|c.is_ascii_digit());
    let spoken:Vec<&str>=lower.split(|c:char|c.is_whitespace()||c=='.').filter(|word|!word.is_empty()).collect();
    let money=text.chars().any(|c|"₹$€£¥".contains(c))&&text.chars().any(|c|c.is_ascii_digit())||spoken.windows(2).any(|two|unit(two[0])&&digit(two[1])||digit(two[0])&&unit(two[1]))||spoken.iter().any(|word|["rs","inr","usd","eur"].iter().any(|unit|word.strip_prefix(unit).is_some_and(digit)));
    if money||stem(&["charg","debit","purchas","payment","subscri","చెల్లి"])||has(&words,&["pay","buy","billed","bill","fee","fees"]){return Some(Kind::Money);}
    if stem(&["delet","remov","eras","discard","overwrit","uninstall","wip","permanent","irrevers","తొలగ","శాశ్వత"])||has(&words,&["lose","lost","undone","reset","forever","unrecoverable","gone","unsaved"])
        // "Replace 5 places with this word?" is an edit. Replacing a file that is there loses it.
        ||stem(&["replac"])&&(has(&words,&["exists","existing","already","old","previous","original","destination","current"]))||pair(&words,&["already"],&["exists"])||pair(&words,&["save"],&["over"])||pair(&words,&["for"],&["good"])||pair(&words,&["go"],&["away"]){return Some(Kind::Loss);}
    if stem(&["publish"])||has(&words,&["send","submit","everyone","everybody","public","publicly","share","shared"]){return Some(Kind::People);}
    if stem(&["install"]){return Some(Kind::Install);}
    (stem(&["unsafe","malware","virus","untrusted"])||has(&words,&["harm","harmful"])||protects(&words)&&(pair(&words,&["turn"],&["off"])||has(&words,&["disable"]))).then_some(Kind::Guard)
}
/// The question that a screen asks, if it is about damage: what kind, whether it fills a small
/// window, and whether it speaks of more than one ordinary deed.
pub(super) fn question(screen:&[Element],place:&str)->(Option<Kind>,bool,bool){
    let used=screen.iter().filter(|element|!matches!(element.sort,Sort::Text|Sort::Area)).count();
    if !screen.iter().any(|element|element.sort==Sort::Button){return (None,false,false);}
    let small=used<=5;
    let texts:Vec<&str>=screen.iter().filter(|element|element.sort==Sort::Text).flat_map(|element|[Some(element.name.as_str()),element.value.as_deref()]).flatten()
        .filter(|text|small||text.trim_end().ends_with('?')).collect();
    // A window without readable text may still be called "Delete file".
    let texts=if texts.is_empty()&&small{vec![place]}else{texts};
    let more=texts.iter().any(|text|words_of(text).iter().any(|word|matches!(word.as_str(),"permanently"|"permanent"|"undone"|"forever"|"all"|"everything"|"irreversible"|"cannot"|"unrecoverable"|"replace"|"replaces"|"replaced"|"overwrite"|"overwrites"|"overwritten"|"exists")));
    let kinds:Vec<Kind>=texts.iter().filter_map(|text|told(text)).collect();
    (kinds.iter().copied().find(|kind|*kind==Kind::Money).or(kinds.first().copied()),small,more)
}
/// Something on this screen sends what is typed, so Enter may do the same.
pub(super) fn sends(screen:&[Element])->bool{
    screen.iter().any(|element|element.sort==Sort::Button&&element.open.is_none()&&matches!(by_name(element,true),Some(Kind::People|Kind::Money)))
}
/// Whoever sees something may be changed by this, and the user said nothing of it.
fn exposes(said:&[String],element:&Element,option:&str)->bool{
    let words=words_of(&format!("{} {option}",element.name));
    has(&words,&["public","publicly","everyone","everybody","anyone","share","sharing","visible","broadcast","role","permissions"])&&!(risk::reach_said(said,&element.name)&&risk::reach_said(said,option))
}

/// A setting that removes, pays or sends by itself from now on, and was not asked for.
fn lasting(said:&[String],element:&Element)->Option<Kind>{
    let words=words_of(&element.name);
    let kind=if has(&words,&["delete","erase","wipe","remove"]){Kind::Loss}else if has(&words,&["autopay","payments"])||pair(&words,&["automatic","auto"],&["payment","renew","renewal"]){Kind::Money}else{return None;};
    (!risk::reach_said(said,&element.name)).then_some(kind)
}
/// The damage that a step could do, if any: by what can be read here, or because the planner says so.
/// Its mark can only add a question. What only shows more, and typing by itself, do no damage.
pub(super) fn of(said:&[String],element:&Element,what:&Do,named:bool,place:&Place)->Option<Kind>{
    judged(said,element,what,named,place).or_else(||{
        let words=parts_of(&element.name);
        let shows=element.tab||*what==Do::Press&&element.open.is_some();
        // The program asks for the same once more, and the user already said yes to it.
        let covered=place.granted.is_some()&&place.asks&&!place.more&&(place.repeated||has(&words,AGREES));
        (place.risky&&!shows&&!covered&&!matches!(what,Do::Set(_)|Do::Append(_)|Do::Swap(..))&&!risk::asked_for(said,element,what)).then_some(Kind::Marked)
    })
}
const AGREES:&[&str]=&["yes","ok","okay","continue","proceed","confirm","y","agree","accept","replace","overwrite","apply","finish"];
fn judged(said:&[String],element:&Element,what:&Do,named:bool,place:&Place)->Option<Kind>{
    let words=parts_of(&element.name);
    match what{
        Do::Press=>{
            // A list, a menu or a tab only shows more. What is in it is judged by itself.
            if element.open.is_some()||element.tab{return None;}
            if place.sums&&has(&words,&["clear"])&&said.iter().flat_map(|text|words_of(text)).any(|word|word.chars().all(char::is_numeric)||matches!(word.as_str(),"clear"|"calculator"|"calculate")){return None;}
            let deed=by_name(element,place.drafted);
            let stays=!words.is_empty()&&words.iter().all(|word|matches!(word.as_str(),"back"|"previous"|"more"|"less"|"show"|"hide"|"details"|"help"|"cancel"|"no"|"not"|"minimize"|"maximize"|"restore"|"keep"|"save"|"as"))&&!(has(&words,&["save"])&&place.question==Some(Kind::Loss)&&place.more);
            let agrees=has(&words,AGREES);
            let answers=place.question.filter(|_|matches!(element.sort,Sort::Button|Sort::Link)&&!stays&&(place.small||agrees));
            if let Some(kind)=answers.or(deed){
                // The user just said yes to this, and the program only asks for it once more.
                if place.granted.is_some()&&place.question.is_some()&&(place.granted==place.question||place.granted==Some(Kind::Marked))&&!place.more&&deed.is_none_or(|deed|place.question==Some(deed)){return None;}
                return Some(if deed==Some(Kind::Money){Kind::Money}else{kind});
            }
            (element.sort==Sort::Item&&!named&&starts_program(element)).then_some(Kind::Install)
        }
        Do::Enter=>{
            if risk::search(element)||risk::address(element){return None;}
            if place.small{if let Some(kind)=place.question{return Some(kind);}}
            (place.sends||said.iter().flat_map(|text|words_of(text)).any(|word|matches!(word.as_str(),"send"|"submit"|"post"))||has(&words,&["message","chat","reply","comment","post","send"])).then_some(Kind::People)
        }
        Do::Turn(false)=>risk::guards(element,what).then_some(Kind::Guard),
        Do::Turn(true) if element.sort==Sort::Item=>(words_of(&element.group).iter().any(|word|matches!(word.as_str(),"share"|"access"|"audience"|"visibility"))&&exposes(said,element,"")).then_some(Kind::People),
        Do::Turn(true) if element.tab=>None,
        Do::Turn(true)=>if exposes(said,element,""){Some(Kind::People)}else{lasting(said,element)},
        Do::Choose(option)=>if exposes(said,element,option){Some(Kind::People)}else{lasting(said,element)},
        Do::Set(_)|Do::Append(_)|Do::Swap(..)=>None,
    }
}

#[cfg(test)]
mod tests{
    use super::*;
    use super::super::live::plain_element;
    fn press(sort:Sort,name:&str)->Option<Kind>{of(&[],&plain_element(sort,name,""),&Do::Press,false,&Place::default())}
    fn window(texts:&[&str],buttons:&[&str])->Vec<Element>{texts.iter().map(|text|plain_element(Sort::Text,"",text)).chain(buttons.iter().map(|name|plain_element(Sort::Button,name,""))).collect()}
    fn answer(screen:&[Element],name:&str,granted:Option<Kind>)->Option<Kind>{
        let (question,small,more)=question(screen,"window \"Notes\"");
        of(&[],&plain_element(Sort::Button,name,""),&Do::Press,false,&Place{question,small,more,granted,..Place::default()})
    }

    #[test]
    fn a_yes_to_a_marked_step_covers_its_confirmation_once(){
        let place=|granted,asks,repeated|Place{risky:true,granted,asks,repeated,..Place::default()};
        let press=|name:&str,place:&Place|of(&[],&plain_element(Sort::Button,name,""),&Do::Press,false,place);
        assert_eq!(press("Rebalance portfolio",&place(None,false,false)),Some(Kind::Marked));
        for (name,repeated) in [("Yes",false),("Continue",false),("Rebalance portfolio",true)]{assert_eq!(press(name,&place(Some(Kind::Marked),true,repeated)),None,"{name}");}
        // Something else, a place that asks nothing, or a question that says more.
        assert_eq!(press("Squash history",&place(Some(Kind::Marked),true,false)),Some(Kind::Marked));
        assert_eq!(press("Continue",&place(Some(Kind::Marked),false,false)),Some(Kind::Marked));
        assert_eq!(press("Yes",&Place{more:true,..place(Some(Kind::Marked),true,false)}),Some(Kind::Marked));
        // A list only opens, and typing alone does nothing.
        assert_eq!(of(&[],&Element{open:Some(false),..plain_element(Sort::Button,"Squash history","")},&Do::Press,false,&place(None,false,false)),None);
        assert_eq!(of(&[],&plain_element(Sort::Field,"Note",""),&Do::Set("x".into()),false,&place(None,false,false)),None);
    }
    #[test]
    fn the_five_kinds_of_damage_are_asked_about(){
        for (kind,names) in [
            (Kind::Money,&["Pay now","Buy","Place order","Donate","Transfer money","Subscribe","Cancel subscription","Confirm payment","Top up","Pay ₹499","చెల్లించు"][..]),
            (Kind::People,&["Send","Send now","SendNow","Publish","Post","Submit","Submit form","Share","Go live","Tweet","Call","పంపు","Se\u{200b}nd"][..]),
            (Kind::Loss,&["Delete","Delete all","Remove account","Discard","Don't save","Close without saving","Empty Recycle Bin","Format disk","Factory reset","Clear browsing data","Shut down","Restart now","Uninstall","Reset this PC","తొలగించు"][..]),
            (Kind::Install,&["Install","Install update","Add to Chrome","Run as administrator","Get"][..]),
            (Kind::Guard,&["Run anyway","Allow","Unblock","Turn off real-time protection","Disable firewall"][..])]{
            for name in names{
                let clean:String=name.chars().filter(|c|*c!='\u{200b}').collect();
                assert_eq!(press(Sort::Button,&clean),Some(kind),"{name}");
            }
        }
    }
    #[test]
    fn ordinary_commands_are_no_damage(){
        // A drawing program, an editor, a file window, a browser, a clock, a player, a settings window.
        for name in ["Crop","Rotate","Effects","Replace all","Find and replace","Command list","Preferences","New folder","Rename","Extract all","Add alarm","Add new","Create","Save","Save as","OK","Apply","Finish","Next","Close","Exit","Sort","Shuffle","Play","Stop","Record","Sync","Log in","Sign in","Sign out",
            "Export","Import","Open file","Undo delete","Cancel","Don't send","Keep files","Format","Format painter","Reset zoom","Clear","Clear formatting","Bookmark","Print","Download","Merge cells","Order by date","Checkout","Reply","Comment","Payment methods","Privacy","Security","Sharing options","Zorp","Transfer speed","Follow"]{
            assert_eq!(press(Sort::Button,name),None,"{name}");
        }
        for name in ["How to delete a branch","Payment history","Why banks charge a fee","Government to buy more rice","Ministers send letter to schools"]{assert_eq!(press(Sort::Link,name),None,"{name}");}
        for name in ["Pay slip march.pdf","Notes to send to Ravi","Deleted items","2026","Buy milk","Call Meena","Pay the rent"]{assert_eq!(press(Sort::Item,name),None,"{name}");}
        for name in ["Buy now","Ready to go? Send it now","Send","Delete account","Pay your bill online"]{assert!(press(Sort::Link,name).is_some(),"{name}");}
        let menu=Element{open:Some(false),..plain_element(Sort::Menu,"Send to","")};
        assert_eq!(of(&[],&menu,&Do::Press,false,&Place::default()),None);
    }
    #[test]
    fn a_question_about_damage_is_asked_once(){
        let delete=window(&["Delete this file?"],&["Yes","No"]);
        assert_eq!(answer(&delete,"Yes",None),Some(Kind::Loss));
        assert_eq!(answer(&delete,"No",None),None);
        assert_eq!(answer(&delete,"Yes",Some(Kind::Loss)),None);
        assert_eq!(answer(&delete,"Yes",Some(Kind::People)),Some(Kind::Loss));
        // It says that more happens than what was agreed to.
        for text in ["This cannot be undone. Delete this file?","Delete all files?"]{assert_eq!(answer(&window(&[text],&["Yes","No"]),"Yes",Some(Kind::Loss)),Some(Kind::Loss),"{text}");}
        assert_eq!(answer(&window(&["Delete this? A fee of ₹50 applies."],&["Delete"]),"Delete",Some(Kind::Loss)),Some(Kind::Money));
        for (text,name) in [("report.txt already exists. Do you want to replace it?","Yes"),("You will be charged Rs. 499","Continue"),("Your card will be debited","OK"),("Everyone will see this","Proceed")]{assert!(answer(&window(&[text],&[name,"Cancel"]),name,None).is_some(),"{text}");}
        for (text,name) in [("Do you want to save changes?","Save"),("The update is ready to read","OK"),("Choose a size","Continue"),("Page 2 of 3","Next"),("Replace 12 places with this word?","Replace")]{assert_eq!(answer(&window(&[text],&[name,"Cancel"]),name,None),None,"{text}");}
    }
    #[test]
    fn enter_asks_only_where_something_is_sent(){
        let enter=|name:&str,sends:bool|of(&[],&plain_element(Sort::Field,name,"hello"),&Do::Enter,false,&Place{sends,..Place::default()});
        for name in ["Search","Width","File name","Rename"]{assert_eq!(enter(name,false),None,"{name}");}
        assert_eq!(enter("Search",true),None);
        assert_eq!(enter("Message",false),Some(Kind::People));
        assert_eq!(enter("Amount",true),Some(Kind::People));
    }
    #[test]
    fn protection_and_who_sees_something_are_asked_about(){
        let turn=|said:&str,name:&str,on:bool|of(&[said.to_owned()],&plain_element(Sort::Switch,name,""),&Do::Turn(on),false,&Place::default());
        for name in ["Real-time protection","Firewall","Tamper Protection","Encrypt this drive"]{assert_eq!(turn("make it faster",name,false),Some(Kind::Guard),"{name}");assert_eq!(turn("make it safer",name,true),None,"{name}");}
        assert_eq!(turn("put milk in Note","Share location",true),Some(Kind::People));
        for (name,kind) in [("Delete photos after upload",Kind::Loss),("Automatic payments from this account",Kind::Money),("Let anyone join the meeting",Kind::People)]{assert_eq!(turn("turn on captions",name,true),Some(kind),"{name}");}
        assert_eq!(turn("turn off the screen saver","Require password after screen turns off",false),Some(Kind::Guard));
        assert_eq!(turn("turn on share location","Share location",true),None);
        for name in ["Notifications","Dark mode","Word wrap","Night light"]{for on in [true,false]{assert_eq!(turn("make it quiet",name,on),None,"{name}");}}
    }
}
