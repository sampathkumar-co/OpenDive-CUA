//! Accounts for every word of a reviewed clause.
//!
//! The planner proposes acts; this reader decides, without a model, whether
//! those acts are exactly what the clause asks for. A word is explained when it
//! names a control or value that was handled, or is ordinary glue for that kind
//! of act. Anything else is left open, never guessed: an unknown verb, an extra
//! step or a constraint cannot be credited just because no list mentions it.
//! Negation, protection, opposite direction and conditions are refused outright.
use std::ops::Range;

#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub(super) enum Kind{Put,/// Like `Put`, but `value` names where the text comes from.
Copy,State(bool),Press,/// A link, a menu item or an entry of a list.
Pick,Edit,Read,Create,Exists,ReadFile,List}

/// One thing done, or proposed. `label` is a control or file name. `value` is
/// what goes there, or the stated outcome of a press.
#[derive(Clone,Copy,Debug)]
pub(super) struct Act<'a>{pub(super) kind:Kind,pub(super) label:&'a str,pub(super) value:Option<&'a str>}

#[derive(Clone,Debug,PartialEq,Eq)]
pub(super) enum Reading{
    /// Every word is explained by the acts.
    Full,
    /// Words that might ask for something more.
    Open(Vec<String>),
    /// A named control or file that no act covers.
    Missing(String),
    /// The clause forbids or contradicts an act.
    Refused(String),
}

struct Word<'t>{text:&'t str,plain:String,start:usize,end:usize,ends:bool}

const QUOTES:[(char,char);5]=[('"','"'),('“','”'),('‘','’'),('\'','\''),('`','`')];
const ARTICLES:[&str;13]=["the","a","an","this","that","my","our","your","its","their","his","her","new"];
const CONNECTORS:[&str;7]=["and","then","but","also","plus","finally","next"];
const GLUE:[&str;47]=["right","in","into","on","onto","to","for","from","of","at","as","by","with","under","inside","within","please","kindly","now",
    "first","here","there","it","them","both","me","us","i","is","are","be","so","just","exactly","only","could","can","would","you","will",
    "want","need","make","sure","ensure","following","="];
const SURFACE:[&str;29]=["field","fields","box","boxes","checkbox","tickbox","toggle","option","dropdown","list","menu","page","form","screen",
    "window","value","text","label","labelled","labeled","called","named","titled","control","entry","input","setting","app","application"];
const FILES:[&str;18]=["file","files","folder","folders","directory","workspace","root","document","named","called","titled","name","text",
    "contents","content","whole","full","entire"];
const PUT:[&str;25]=["put","enter","type","write","set","fill","insert","add","choose","select","pick","change","update","copy","paste",
    "transfer","record","input","should","reads","contents","content","file","out","use"];
const ON:[&str;14]=["tick","check","enable","mark","activate","select","choose","pick","ticked","checked","enabled","on","true","yes"];
const OFF:[&str;14]=["untick","uncheck","disable","deselect","unselect","clear","deactivate","unmark","unticked","unchecked","disabled","off","false","no"];
const STATE:[&str;4]=["turn","switch","set","should"];
const PRESS:[&str;22]=["click","press","tap","hit","push","activate","button","link","open","go","follow","shows","show","says","say","appears",
    "displays","reads","until","see","that","tab"];
const EDIT:[&str;27]=["replace","change","swap","substitute","correct","fix","update","edit","append","add","insert","write","type","end","bottom","word","words",
    "phrase","sentence","line","paragraph","instead","becomes","open","current","content","contents"];
/// Words after which a name is a subject to write about, not text to write.
const TOPIC:[&str;9]=["about","regarding","concerning","describing","explaining","mentioning","summarizing","summarising","introducing"];
/// What people call the text of an open editor.
const DOCUMENT:[&str;6]=["document","editor","draft","file","note","text"];
const ASK:[&str;45]=["retrieve","fetch","print","present","contain","what","what's","whats","which","who","who's","where","when","read","tell","show","give","get","find","report","say","says",
    "see","does","do","did","has","have","currently","current","shown","displayed","display","return","let","know","look","up","check","listed",
    "the","about","status","message","label"];
const EXIST:[&str;26]=["report","exist","exists","existing","present","available","missing","absent","there","any","have","has","does","do","check","see",
    "tell","find","found","know","let","if","whether","verify","confirm","look"];
const CREATE:[&str;18]=["create","make","add","write","save","start","containing","contains","saying","reading","words","word","literal","empty",
    "blank","should","put","include"];
const LISTS:[&str;14]=["list","show","what","which","everything","all","names","see","tell","display","give","have","currently","contents"];
/// Words that make a change depend on something. Never waived.
const CONDITIONS:[&str;22]=["if","unless","until","whenever","provided","providing","assuming","supposing","otherwise","else","depending",
    "whether","while","once","before","after","when","except","given","either","long","case"];
const NEGATORS:[&str;21]=["not","never","don't","dont","doesn't","cannot","can't","won't","shouldn't","mustn't","without","leave","leaving",
    "keep","keeping","preserve","preserving","avoid","avoiding","skip","skipping"];
const UNTOUCHED:[&str;4]=["unchanged","untouched","alone","intact"];
/// Words that ask for a step of their own. A title that holds one does not explain it.
const ACTIONS:[&str;32]=["send","submit","save","delete","remove","email","mail","print","share","upload","download","publish","post","pay","buy","order",
    "book","close","sort","rename","move","archive","reply","forward","call","install","run","confirm","apply","discard","sign","log"];
/// Words after a "don't" that do not say yet what it is about.
const ASIDE:[&str;18]=["ever","whatever","happens","matter","what","any","circumstances","circumstance","account","case","even","no","under","all","really","absolutely","under","later"];
/// Verbs after which the words are text to write, not names of controls.
const WRITES:[&str;15]=["write","type","enter","put","add","append","insert","say","says","saying","containing","reading","reply","answer","paste"];

fn plain(word:&str)->String{
    word.trim_matches(|c:char|!c.is_alphanumeric()&&c!='=').replace('’',"'").to_lowercase()
}

fn words(text:&str)->Vec<Word<'_>>{
    text.split_whitespace().filter_map(|raw|{
        let start=raw.as_ptr() as usize-text.as_ptr() as usize;
        let word=plain(raw);
        let ends=raw.ends_with([',',';','.','!','?',':'])||raw.trim_end_matches(['"','”','’','\'',')']).ends_with([',',';','.','!','?',':']);
        (!word.is_empty()).then_some(Word{text:raw,plain:word,start,end:start+raw.len(),ends})
    }).collect()
}

/// A page often decorates a label the user would never say: "Name *", "Name:".
pub(super) fn plain_label(label:&str)->&str{
    let mut text=label.trim();
    loop{
        let next=text.trim_end_matches(['*',':','…',' ','\u{a0}']);
        let next=["(required)","(optional)","required"].iter().find_map(|note|
            next.len().checked_sub(note.len()).filter(|at|*at>0&&next.is_char_boundary(*at)&&next[*at..].eq_ignore_ascii_case(note))
                .map(|at|next[..at].trim_end())).unwrap_or(next);
        if next==text||next.is_empty(){return if next.is_empty(){label.trim()}else{text};}
        text=next;
    }
}

/// Where a name occurs as whole words, ignoring case, punctuation and an
/// article inside it: "place the order" names the button "Place order".
fn label_mentions(clause:&[Word<'_>],label:&str)->Vec<Range<usize>>{
    let name:Vec<_>=words(plain_label(label)).into_iter().map(|word|word.plain).collect();
    if name.is_empty(){return vec![];}
    let mut found=Vec::new();
    for start in 0..clause.len(){
        let mut at=start;
        // "Wifi" and "Wi-Fi" are one word.
        if let [only]=name.as_slice(){if only.contains('-')&&!only.starts_with('-')&&clause[start].plain!=*only&&clause[start].plain.replace('-',"")==only.replace('-',""){found.push(start..start+1);continue;}}
        let matched=name.iter().enumerate().all(|(index,part)|{
            if index>0&&at<clause.len()&&clause[at].plain!=*part&&ARTICLES.contains(&clause[at].plain.as_str()){at+=1;}
            let same=at<clause.len()&&(clause[at].plain==*part||index+1==name.len()&&clause[at].plain.strip_suffix("'s")==Some(part.as_str()));
            at+=1;
            same
        });
        if matched{found.push(start..at);}
    }
    found
}

/// Where a value is stated exactly and completely.
fn value_mentions(clause:&str,list:&[Word<'_>],value:&str)->Vec<Range<usize>>{
    if value.is_empty(){return vec![];}
    clause.match_indices(value).filter_map(|(start,_)|{
        let end=start+value.len();
        let (before,after)=(&clause[..start],&clause[end..]);
        let (last,next)=(before.chars().next_back(),after.chars().next());
        let quoted=QUOTES.iter().any(|(open,close)|last==Some(*open)&&next==Some(*close));
        // Inside a quotation, only the complete quotation is the value.
        let inside=before.matches('"').count()%2==1||before.matches('“').count()>before.matches('”').count();
        if inside&&!quoted{return None;}
        let possessive=after.starts_with("'s ")||after.starts_with("’s ");
        if !quoted{
            if last.is_some_and(|c|!c.is_whitespace()&&!matches!(c,'('|':'|'=')){return None;}
            if !possessive&&next.is_some_and(|c|!c.is_whitespace()&&!matches!(c,','|';'|'.'|'!'|'?'|':'|')')){return None;}
            // A full stop inside "report.txt.bak" continues the word.
            if after.strip_prefix(['.',',']).is_some_and(|rest|rest.chars().next().is_some_and(|c|!c.is_whitespace())){return None;}
        }
        let first=list.iter().position(|word|word.end>start)?;
        let last=list.iter().rposition(|word|word.start<end)?;
        Some(first..last+1)
    }).collect()
}

/// Whether the clause names this control or file.
pub(super) fn names(clause:&str,label:&str)->bool{!label_mentions(&words(clause),label).is_empty()}
/// Like `names`, also when it only sounds so. Good for finding things, never for permission.
pub(super) fn heard(clause:&str,label:&str)->bool{names(clause,label)||heard_as(clause,label)}

/// Whether the clause states this value as a complete value.
pub(super) fn states(clause:&str,value:&str)->bool{!value_mentions(clause,&words(clause),value).is_empty()}

/// Like `states`, for a value that may have been spoken in Telugu.
pub(super) fn heard_text(clause:&str,value:&str)->bool{states(clause,value)||heard_as(clause,value)}

/// Which words are only text to write: "press Send" in "write press Send in Note".
fn dictated(list:&[Word<'_>])->Vec<bool>{
    let mut text=vec![false;list.len()];
    let writes=|word:&Word<'_>|WRITES.contains(&word.plain.as_str());
    let mut at=0;
    while at<list.len()&&at<4096{
        // A quotation belongs to the verb before it: press "Save", but write "press Save".
        if let Some((_,close))=QUOTES.iter().find(|(open,_)|list[at].text.starts_with(*open)){
            let end=(at..list.len()).find(|&end|list[end].text.trim_end_matches([',',';','.','!','?',':',')']).ends_with(*close)&&(end>at||list[at].text.chars().count()>1));
            if let Some(end)=end{
                let verb=list[..at].iter().rev().find(|word|writes(word)||PRESS.contains(&word.plain.as_str())||STATE.contains(&word.plain.as_str())||ON.contains(&word.plain.as_str())||OFF.contains(&word.plain.as_str()));
                if verb.is_some_and(writes)||verb.is_none()&&end>at+3{text[at..=end].fill(true);}
                at=end+1;
                continue;
            }
        }
        if !writes(&list[at])||text[at]{at+=1;continue;}
        if list[at].ends{at+=1;continue;}
        let from=at+1;
        let mut end=from;
        while end<list.len()&&!QUOTES.iter().any(|(open,_)|list[end].text.starts_with(*open))
            &&!matches!(list[end].plain.as_str(),"in"|"into"|"to"|"on"|"off"|"onto"|"as"|"under"|"for"|"and"|"then"|"but"|"saying"|"says"|"containing"|"reading"){
            end+=1;
            if list[end-1].ends{break;}
        }
        // "Put Hold on" writes nothing, and of "a note saying milk" only the milk is text.
        let turns=list.get(end).is_some_and(|word|matches!(word.plain.as_str(),"saying"|"says"|"containing"|"reading"))&&(end==from||!list[end-1].ends)||list.get(end).is_some_and(|word|matches!(word.plain.as_str(),"on"|"off")&&(word.ends||end+1==list.len()||CONNECTORS.contains(&list[end+1].plain.as_str())));
        if !turns{text[from..end].fill(true);}
        at=end.max(from);
    }
    text
}
/// How the words of a request speak about one control.
#[derive(Clone,Copy,Debug,PartialEq,Eq,PartialOrd,Ord)]
pub(super) enum Said{
    /// It is left out or ruled out: "tick all but Urgent", "Urgent should not be on".
    Excluded,
    /// It is only asked about: "is Urgent on?".
    Asked,
    /// It occurs, and nothing known says what to do with it: "ignore Urgent".
    Unclear,
    /// It stands in a plain order: "tick Urgent".
    Ordered,
}
/// Verbs that order something when a sentence starts with them. A verb that is not here
/// orders nothing, so an unknown way to say "don't" can only lead to a question.
const ORDERS:&[&str]=&["flip","shut","kill","allow","pressing","clicking","tapping","shorten","rewrite","rephrase","translate","improve","lengthen","extend","polish","put","enter","type","write","set","fill","insert","add","choose","select","pick","change","update","copy","paste","transfer","record","input","use","tick","enable","mark","activate",
    "untick","uncheck","disable","deselect","unselect","clear","deactivate","unmark","turn","switch","click","press","tap","hit","push","replace","swap","substitute","correct","fix","edit","append","make","ensure",
    "create","start","play","pause","resume","mute","unmute","send","submit","save","delete","remove","email","mail","print","share","upload","download","publish","post","pay","buy","order","book","close","sort","rename",
    "move","archive","reply","forward","call","install","uninstall","run","confirm","apply","discard","sign","log","do","give","get","bring","take","draw","calculate","compute","work","solve","zoom","scroll","expand","collapse",
    "increase","decrease","raise","lower","reduce","redo","refresh","reload","bold","underline","format","highlight","align","filter","group","subscribe","unsubscribe","follow","unfollow","accept","approve","reserve","load",
    "launch","visit","navigate","jump","return","convert","translate","schedule","remind","note","adjust","connect","disconnect","empty","erase","reset","restart","shut","exit","quit","attach","rotate","resize","open","go","meant","mean","want","need",
    "enlarge","shrink","arrange","tag","pin","star","flag","invite","join","merge","split","export","import","sync","search","let","bookmark"];
/// Verbs that only want something shown. They order a page or a menu, and change nothing.
const SHOWS:&[&str]=&["show","view","display","see","find","look","search","open","go","visit","navigate","jump","launch","take","bring"];
/// Verbs that only want something said.
const TELLS:&[&str]=&["tell","read","explain","describe","report","list","count","know","summarize","summarise","say","compare"];
const WONDERS:&[&str]=&["what","what's","whats","which","who","who's","whose","whom","where","where's","why","how","how's","is","are","was","were","am","does","did","has","whether","isn't","aren't","doesn't"];
const ALL:&[&str]=&["all","everything","anything","every","any","nothing","each","none","anni","annee"];
/// What may stand before the verb of an order.
const OPENING:&[&str]=&["pls","plz","u","ippudu","okasari","konchem","ra","bro","andi","try","mind","dayachesi","దయచేసి","ఇప్పుడు","ఒకసారి","please","kindly","now","first","so","just","ok","okay","hey","hi","opendive","well","oh","sorry","then","and","also","next","finally","quickly","again","simply","directly","maybe","can","could","would","will","you","i","i'd","i'll",
    "like","to","want","need","us","let's","lets","we","plus","after","that","actually","yes","only","the","no","instead","wait","but","kani"];

/// A word that forbids or leaves out, wherever it stands.
fn excludes(list:&[Word<'_>],at:usize)->bool{
    let word=list[at].plain.as_str();
    // "Don't forget to save" and "don't hesitate to call" order it.
    let still=|at:usize|(word=="not"||word.ends_with("n't")||word=="dont")&&list.get(at+1).is_some_and(|next|matches!(next.plain.as_str(),"forget"|"hesitate"));
    if still(at)||word=="forget"&&at>0&&matches!(list[at-1].plain.as_str(),"not"|"don't"|"dont"){return false;}
    (NEGATORS.contains(&word)||word.ends_with("n't")||telugu_negative(word)||UNTOUCHED.contains(&word)
        ||matches!(word,"no"|"nor"|"except"|"excluding"|"besides"|"than"|"rather"|"instead"|"apart"|"ignore"|"ignoring"|"refrain"|"forget"|"exclude"|"omit"|"tappa"|"thappa"|"kakunda"|"minaha"|"vadilesi"|"unless"|"ledu"|"avasaram"))
        &&!is_value(list,at)
}
/// "Nokku", "pettandi", "చేయి": the plain imperative. Anything else built on the same verb may be a "don't".
fn telugu_order(word:&str)->Option<bool>{
    let latin=["nokk","chey","cheyy","ches","pett","ray","raay","march","maarch","teru","theru","terav","moos","vetuk","vethuk","enchuk","vey","tees","thees","theey","teey","ivv","chupinch","choopinch","jodinch","pamp","aap","aapes","pench","tagginch","vell"];
    if word.is_ascii(){
        let rest=latin.iter().filter_map(|stem|word.strip_prefix(stem)).min_by_key(|rest|rest.len())?;
        return Some(matches!(rest,""|"u"|"i"|"yi"|"y"|"ey"|"eyi"|"eyyi"|"andi"|"yandi"|"eyandi"|"vu"|"o"|"ondi"|"uko"|"ukondi"|"kondi"|"ko"|"avandi"|"uvandi"));
    }
    let word=word.trim_end_matches(['\u{200c}','\u{200d}']);
    let stems=["నొక్క","చేయ","చెయ్య","చేస","పెట్ట","రాయ","మార్చ","తెర","ఎంచుక","ఎంచ","వెతక","వెతుక","వేయ","వెయ్య","తీస","తీయ","చూప","జోడించ","పంప","ఆప","వెళ్ళ","వెళ్ల"];
    let rest=stems.iter().filter_map(|stem|word.strip_prefix(stem)).min_by_key(|rest|rest.len())?;
    Some(matches!(rest,"ు"|"ి"|"ండి"|"ో"|"ోండి"|"వు"|"వండి"|"ువు"|"ేయి"|"ేయండి"|"ెయ్"|"ెయ్యి"|"ించు"|"ించండి"))
}
/// "Phone lo 5 petti Save nokku": having put it there. What follows is a step of its own.
fn having_done(word:&str)->bool{matches!(word,"petti"|"nokki"|"chesi"|"rasi"|"raasi"|"teesi"|"tisi"|"terichi"|"marchi"|"పెట్టి"|"నొక్కి"|"చేసి"|"రాసి"|"తీసి"|"తెరిచి"|"మార్చి")}
/// "Note lo", "Sort ni".
fn case_ending(word:&str)->bool{matches!(word,"lo"|"loki"|"loni"|"ni"|"nu"|"ki"|"ku"|"meeda"|"mida"|"ga"|"ani"|"matrame"|"mathrame"|"kuda"|"లో"|"లోకి"|"ని"|"ను"|"కి"|"కు"|"మీద"|"గా"|"అని"|"మాత్రమే"|"కూడా")}

/// How one mention is meant. `changes` is false for a press that opens something, and
/// `switch` tells that "check" can mean to tick it.
fn said_at(list:&[Word<'_>],text:&[bool],span:&Range<usize>,changes:bool,switch:bool)->Said{
    let word=|at:usize|list[at].plain.as_str();
    let stops=|at:usize|list[at].text.trim_end_matches(['"','”','\'','’',')']).ends_with(['.','!','?',';'])||list[at].text.ends_with(['.','!','?',';']);
    let from=(0..span.start).rev().find(|&at|stops(at)).map_or(0,|at|at+1);
    let end=(span.end-1..list.len()).find(|&at|stops(at)).map_or(list.len(),|at|at+1);
    // Parts of the sentence. "And" inside a name does not divide it.
    let divides=|at:usize|at>from&&!(span.start<at&&at<span.end)&&!text[at]&&(list[at-1].ends||matches!(word(at),"and"|"then"|"but"|"also"|"kani"|"mariyu")||having_done(word(at-1)));
    let start=(from+1..=span.start).rev().find(|&at|divides(at)).unwrap_or(from);
    let close=(span.end..end).find(|&at|divides(at)).unwrap_or(end);
    let orders=|at:usize|ORDERS.contains(&word(at))||SHOWS.contains(&word(at))||(switch||!changes)&&word(at)=="check";
    let head=|mut at:usize,end:usize|{while at<end&&OPENING.contains(&word(at))&&!(word(at)=="no"&&at+1<end&&!list[at].ends){at+=1;}at};
    // A question asks until an order follows it: "what is 7 plus 8, and put it in Note".
    let wonders=|part:usize,end:usize|{
        let at=head(part,end);
        let polite=(part..at).any(|at|matches!(word(at),"can"|"could"|"would"|"will")&&at+1<end&&word(at+1)=="you");
        let marked=list[..end].last().is_some_and(|last|last.text.trim_end_matches(['"','”','\'','’',')']).ends_with('?')||last.text.ends_with('?'));
        at<end&&(WONDERS.contains(&word(at))||asks_when(list,at)||marked&&!polite&&(!orders(at)||matches!(word(at),"do")||(part..at).any(|at|matches!(word(at),"can"|"could"|"would"|"will")))
            ||(TELLS.contains(&word(at))||matches!(word(at),"check"|"see"|"find"|"show"|"let"|"look"|"confirm"|"verify"|"say"|"determine"))
                &&(at+1..end.min(at+5)).take_while(|&next|WONDERS.contains(&word(next))||matches!(word(next),"me"|"us"|"out"|"know"|"that"|"if"|"up"|"for"|"when"|"a"|"please")).any(|next|WONDERS.contains(&word(next))||matches!(word(next),"if"|"when")||word(next)=="that"&&word(at)!="show"))
    };
    let mut asked=wonders(from,end);
    if asked{for at in from+1..=start{if divides(at)&&!wonders(at,end)&&{let head=head(at,end);head<end&&orders(head)&&head<=span.start}{asked=false;}}}
    if asked{return Said::Asked;}
    let free=|range:Range<usize>|range.filter(|&at|!text[at]&&!(span.start<=at&&at<span.end)).collect::<Vec<_>>();
    let small=|at:usize|OPENING.contains(&word(at))||SURFACE.contains(&word(at))||glue(word(at))&&!matches!(word(at),"but"|"is"|"are"|"be");
    // What stands before the name, back to the verb that rules it.
    if free(start..span.start).into_iter().any(|at|excludes(list,at)&&!(word(at)=="no"&&at==start&&list[at].ends)){
        // "Don't change Name but set Phone": the part has its own verb.
        return Said::Excluded;
    }
    if start>from&&word(start)=="but"&&!{let at=head(start+1,close);at<close&&at<=span.end&&(orders(at)&&(at<span.start||span.end<close)||case_part(list,span,close))}{return Said::Excluded;}
    // What is said of it afterwards: "Urgent isn't on", "Sort must stay unpressed", "Backup is on".
    let after=free(span.end..close);
    if let Some(&next)=after.iter().find(|&&at|!SURFACE.contains(&word(at))&&!FILES.contains(&word(at))){
        let rest:Vec<usize>=after.iter().copied().filter(|&at|at>=next).collect();
        let stays=matches!(word(next),"is"|"are"|"be"|"must"|"should"|"stays"|"stay"|"remains"|"remain"|"has"|"needs"|"was"|"will"|"can"|"may"|"might");
        if excludes(list,next)&&!matches!(word(next),"without"|"instead"|"rather"){return Said::Excluded;}
        if stays{
            if rest.iter().any(|&at|excludes(list,at)){return Said::Excluded;}
            let last=word(*rest.last().unwrap_or(&next));
            if rest.iter().any(|&at|matches!(word(at),"stay"|"remain"|"empty"|"blank"))&&!ON.contains(&last)&&!OFF.contains(&last){return Said::Excluded;}
            return if ON.contains(&last)||OFF.contains(&last)||rest.iter().any(|&at|word(at)=="should"){Said::Ordered}else{Said::Unclear};
        }
        // Telugu puts the verb last.
        let telugu=(start..close).any(|at|!text[at]&&(telugu_order(word(at)).is_some()&&!ORDERS.contains(&word(at))||case_ending(word(at))&&at>span.start));
        if telugu||rest.iter().any(|&at|telugu_order(word(at)).is_some()&&!ORDERS.contains(&word(at))){
            if rest.iter().any(|&at|excludes(list,at)||telugu_order(word(at))==Some(false)&&!ORDERS.contains(&word(at))){return Said::Excluded;}
            return if case_part(list,span,close){Said::Ordered}else{Said::Unclear};
        }
    }
    let ing=|at:usize|word(at).len()>5&&word(at).ends_with("ing")&&!matches!(word(at),"spelling"|"heading"|"greeting"|"opening"|"closing"|"ending")&&!SURFACE.contains(&word(at));
    let mut verb=head(start,close.max(span.end));
    // "In Note put milk" and "Note: milk" name the place first.
    if (start..span.start).all(small)&&(verb>=span.start||!orders(verb)){
        // The name is the order itself: "Save it", "Stop the timer".
        if (orders(span.start)||matches!(word(span.start),"stop"|"skip"|"cancel"|"leave"|"undo"|"keep"|"show"|"next"|"previous"))&&start==from{return Said::Ordered;}
        if start>from{
            // One more in a row: "tick Urgent and Daily". What rules the row rules this one.
            let mut back=start;
            while back>from{
                let end=back;
                back=(from+1..back).rev().find(|&at|divides(at)).unwrap_or(from);
                let at=head(back,end);
                if (back..end).any(|at|!text[at]&&excludes(list,at)){return Said::Excluded;}
                if at<end&&(orders(at)){verb=at;break;}
            }
            let plain=after.iter().all(|&at|small(at)||text[at]||matches!(word(at),"on"|"off")||list[at].text.chars().next().is_some_and(|c|!c.is_lowercase()));
            if !after.is_empty()&&after.iter().all(|&at|matches!(word(at),"on"|"off"|"please"|"too"|"also"|"now")){return Said::Ordered;}
            return if plain&&orders(verb)&&verb<start{if changes&&SHOWS.contains(&word(verb))&&!ORDERS.contains(&word(verb)){Said::Asked}else{Said::Ordered}}
                else if orders(span.start){Said::Ordered}else{Said::Unclear};
        }
        let next=after.iter().copied().find(|&at|!small(at)||matches!(word(at),"on"|"off"));
        return match next{
            // Only the name: "Sort, please". If more follows, that has to be an order.
            None if close<end=>if {let at=head(close,end);at<end&&(orders(at)||case_part(list,&(at..at+1),end))&&!(close..end).any(|at|!text[at]&&excludes(list,at))}{Said::Ordered}else{Said::Unclear},
            None=>Said::Ordered,
            Some(at) if orders(at)||matches!(word(at),"on"|"off")&&after.last()==Some(&at)=>Said::Ordered,
            Some(at) if list[at].text.starts_with(|c:char|c.is_ascii_digit()||c=='"'||c=='“')||word(at-1)=="to"=>Said::Ordered,
            _=>Said::Unclear,
        };
    }
    if verb>=span.start{return if orders(span.start)&&(start..span.start).all(small){Said::Ordered}else{Said::Unclear};}
    if TELLS.contains(&word(verb))||word(verb)=="check"&&changes&&!switch{return Said::Asked;}
    if !orders(verb){
        // "Put chain in Item, 12 in Weight and B7 in Bin": the verb at the start rules the whole row.
        let mut at=span.start;
        while at>start&&(ARTICLES.contains(&word(at-1))||SURFACE.contains(&word(at-1))){at-=1;}
        if start>from&&at>start+1&&matches!(word(at-1),"in"|"into"|"to"|"as"|"for"|"under"){
            let mut back=start;
            while back>from{
                let end=back;
                back=(from+1..back).rev().find(|&at|divides(at)).unwrap_or(from);
                if (back..end).any(|at|!text[at]&&excludes(list,at)){return Said::Excluded;}
                let at=head(back,end);
                if at<end&&orders(at){return if matches!(word(at),"put"|"write"|"type"|"enter"|"set"|"add"|"fill"|"insert"|"choose"|"select"|"record"){Said::Ordered}else{Said::Unclear};}
            }
        }
        return Said::Unclear;
    }
    // "Tick everything save Urgent": what follows "everything" is an exception, unless it is where.
    let between=free(verb+1..span.start);
    if let Some(all)=between.iter().position(|&at|ALL.contains(&word(at))){
        if between[all+1..].iter().any(|&at|!SURFACE.contains(&word(at))&&!ARTICLES.contains(&word(at))&&!matches!(word(at),"in"|"of"|"on"|"inside"|"under"|"within"|"to"|"into")){return Said::Excluded;}
    }
    if between.iter().any(|&at|ing(at)){return Said::Unclear;}
    // "Copy Address to Note" takes from the one and changes the other. Looking for something presses no button.
    if changes&&matches!(word(verb),"copy"|"use"|"transfer"|"take"|"send"|"email"|"move")&&list.get(span.end).is_some_and(|next|matches!(next.plain.as_str(),"to"|"in"|"into"|"as"|"for"))&&!between.iter().any(|&at|matches!(word(at),"to"|"into"|"in"|"onto"|"from")){return Said::Asked;}
    if !changes&&matches!(word(verb),"find"|"look"|"search"|"see"){return Said::Asked;}
    if changes&&SHOWS.contains(&word(verb))&&!matches!(word(verb),"take"|"bring"){return Said::Asked;}
    Said::Ordered
}
/// Telugu word order: the name, its ending, and at last a plain imperative.
fn case_part(list:&[Word<'_>],span:&Range<usize>,close:usize)->bool{
    let rest=&list[span.end.min(close)..close];
    let word=|at:usize|rest[at].plain.as_str();
    let acts=|word:&str|telugu_order(word)==Some(true)||ORDERS.contains(&word)||matches!(word,"on"|"off"|"check"|"ఆన"|"ఆఫ"|"టిక"|"క్లిక");
    let Some(last)=rest.iter().rposition(|word|!OPENING.contains(&word.plain.as_str())) else{return false;};
    acts(word(last))&&(last==0||case_ending(word(0))||acts(word(0))||SURFACE.contains(&word(0))||FILES.contains(&word(0))||matches!(word(0),"button"|"icon"|"link"|"tab"|"key"|"బటన"|"lo"|"okasari"|"ippudu"|"konchem")||rest.get(1).is_some_and(|next|case_ending(&next.plain)))
}
/// The clearest way in which a request speaks of a control, if it does at all. Text to
/// write does not count, and neither does what only sounds like the name.
pub(super) fn said(clause:&str,label:&str,written:&[&str],changes:bool,switch:bool)->Option<Said>{
    let list=words(clause);
    let text=dictated(&list);
    let values:Vec<Range<usize>>=written.iter().flat_map(|value|value_mentions(clause,&list,value.trim())).collect();
    let ways:Vec<Said>=label_mentions(&list,label).into_iter().filter(|span|!span.clone().all(|at|text[at])
        &&!values.iter().any(|value|value.len()>span.len()&&value.start<=span.start&&span.end<=value.end)).map(|span|said_at(&list,&text,&span,changes,switch)).collect();
    // Said twice, once as an order and once as an exception, it is in doubt.
    if ways.contains(&Said::Excluded){return Some(Said::Excluded);}
    ways.into_iter().max()
}
/// How a request speaks of a value or a choice.
pub(super) fn said_value(clause:&str,value:&str)->Option<Said>{
    let list=words(clause);
    let text=vec![false;list.len()];
    let mut spans=value_mentions(clause,&list,value);
    spans.extend(label_mentions(&list,value));
    // "From High to Normal" leaves High.
    let ways:Vec<Said>=spans.into_iter().map(|span|if span.start>0&&matches!(list[span.start-1].plain.as_str(),"from"|"below"|"above"|"under"|"over"|"than"){Said::Excluded}else{said_at(&list,&text,&span,true,true)}).collect();
    if ways.contains(&Said::Excluded){return Some(Said::Excluded);}
    ways.into_iter().max()
}
/// A name and a value stand together: "Name is Ravi".
pub(super) fn together(clause:&str,label:&str,value:&str)->bool{
    let list=words(clause);
    label_mentions(&list,label).iter().any(|name|value_mentions(clause,&list,value.trim()).iter().any(|value|value.start>=name.end&&!(name.end-1..value.start).any(|at|list[at].ends&&!list[at].text.ends_with(':'))))
}
/// "No gift wrap" wants a switch off.
pub(super) fn wants_none(clause:&str,label:&str)->bool{
    let list=words(clause);
    // "There is no Backup here" states something.
    label_mentions(&list,label).iter().any(|span|span.start>0&&list[span.start-1].plain=="no"&&!list[span.start-1].ends
        &&list[span.end..].iter().take_while(|word|!list[span.end-1].ends&&!CONNECTORS.contains(&word.plain.as_str())).all(|word|matches!(word.plain.as_str(),"please"|"thanks"|"now"|"for"|"this"|"it"|"me"|"needed"|"wanted"))
        &&(0..span.start-1).rev().take_while(|&at|!list[at].ends&&!CONNECTORS.contains(&list[at].plain.as_str())).all(|at|OPENING.contains(&list[at].plain.as_str())||list[at].plain=="with"))
        // "I don't want Alerts any more."
        ||label_mentions(&list,label).iter().any(|span|{
            let mut at=span.start;
            while at>0&&ARTICLES.contains(&list[at-1].plain.as_str()){at-=1;}
            at>1&&matches!(list[at-1].plain.as_str(),"want"|"need")&&matches!(list[at-2].plain.as_str(),"don't"|"dont")&&(0..at-2).all(|at|OPENING.contains(&list[at].plain.as_str()))
                &&list[span.end..].iter().all(|word|matches!(word.plain.as_str(),"please"|"thanks"|"now"|"any"|"more"|"anymore"|"on"))
        })
}
/// The words around an order for this control leave in doubt whether it is meant now: "but not
/// yet", "never mind", "I mean Export", "tomorrow", "he says". `value` is what the step writes.
pub(super) fn doubted(clause:&str,label:&str,value:Option<&str>)->bool{
    let list=words(clause);
    let text=dictated(&list);
    let word=|at:usize|list[at].plain.as_str();
    let Some(span)=label_mentions(&list,label).into_iter().filter(|span|!span.clone().all(|at|text[at])).next_back() else{return false;};
    let values=value.map(|value|value_mentions(clause,&list,value.trim())).unwrap_or_default();
    let valued=|at:usize|values.iter().any(|value|value.contains(&at));
    let divides=|at:usize|at>0&&(list[at-1].ends||matches!(word(at),"and"|"then"|"but"|"also"|"kani"|"mariyu")||having_done(word(at-1)));
    let start=(1..=span.start).rev().find(|&at|divides(at)).unwrap_or(0);
    // "The manual says: press Sort", "I'll set Memo to blue", "remind me to set Memo".
    if start>0&&matches!(word(start-1),"says"|"said"|"told"|"reads"|"wrote"|"writes")&&list[start-1].ends{return true;}
    let head=(start..span.start).take_while(|&at|!valued(at)&&!text[at]).collect::<Vec<_>>();
    if head.iter().any(|&at|matches!(word(at),"i'll"|"we'll"|"he'll"|"she'll"|"they'll"|"remind")||matches!(word(at),"i"|"we"|"he"|"she")&&at+1<span.start&&matches!(word(at+1),"will"|"did"|"have"|"usually"|"always")||matches!(word(at),"says"|"said"|"told")&&at+1<span.start&&ORDERS.contains(&word(at+1))){return true;}
    // "Check with me and press Sort."
    if (0..start).any(|at|!text[at]&&(word(at)=="with"&&word(at+1)=="me"||matches!(word(at),"ask"|"tell")&&matches!(word(at+1),"me"|"ravi"|"him"|"her")&&at+2<=start&&word((at+2).min(list.len()-1))=="first")){return true;}
    if value.is_some()&&values.iter().any(|value|(span.end..value.start).any(|at|!text[at]&&TIMES.contains(&word(at)))){return true;}
    let after=values.iter().map(|value|value.end).filter(|&end|end>span.end).chain([span.end]).max().unwrap_or(span.end);
    let time=|at:usize|TIMES.contains(&word(at))&&!matches!(word(at),"bit"|"while"|"moment");
    let mut from=after;
    let mut first=true;
    while from<list.len(){
        let until=(from+1..list.len()).find(|&at|divides(at)).unwrap_or(list.len());
        let part:Vec<usize>=(from..until).filter(|&at|!valued(at)&&(!text[at]||values.is_empty()==false&&at>=after)).collect();
        let said=part.iter().map(|&at|word(at)).collect::<Vec<_>>();
        let phrase=|wanted:&[&str]|said.windows(wanted.len()).any(|words|words==wanted);
        let bare:Vec<&str>=said.iter().copied().filter(|word|!matches!(*word,"but"|"and"|"kani"|"then"|"please"|"though"|"or"|"on"|"no"|"oh")).collect();
        // The rest of its own clause, when a value stands there, says when: "blue tomorrow".
        if first&&!list[after-1].ends&&!divides(from){
            if value.is_some()&&part.iter().any(|&at|time(at)||matches!(word(at),"kadu"|"kaadu"|"కాదు")||telugu_negative(word(at))){return true;}
        }else if !part.is_empty(){
            let words=list[part[0]..=part[part.len()-1]].iter().map(|word|word.text).collect::<Vec<_>>().join(" ");
            let words=words.trim_start_matches("but ").trim_start_matches("and ").trim_start_matches("kani ");
            if refusal(words).is_some()&&!said.iter().any(|word|matches!(*word,"problem"|"matter"|"buttons"|"rush"|"hurry"))&&!(negates(&list,part[0])||word(part[0])=="but"&&part.len()>1&&negates(&list,part[1])&&!matches!(said.get(2),Some(&"yet"|&"now"))){return true;}
            if said.iter().any(|word|matches!(*word,"mean"|"meant"|"oops"|"scratch"|"nevermind"|"kidding"|"joking"|"kadu"|"kaadu"|"కాదు"))||said.iter().enumerate().any(|(at,word)|(telugu_negative(word)||["vaddu","vadhu","వద్దు"].iter().any(|start|word.starts_with(start)))&&at+1==said.len()&&said.len()<3)
                ||said.first().is_some_and(|word|matches!(*word,"sorry"|"wait"|"actually"|"rather"))||[&["not","yet"][..],&["not","now"],&["never","mind"],&["or","rather"],&["ask","me"],&["ask","first"],&["first","ask"],&["check","with"],&["let","me"],&["tell","you"],&["tell","me","first"],&["forget","it"],&["cancel","that"],&["cancel","it"],&["second","thought"],&["second","thoughts"],&["bad","idea"],&["wait","for"],&["i'll","tell"]].iter().any(|wanted|phrase(wanted)){return true;}
            // "Hold on" and not "turn Hold on".
            let opened:Vec<&str>=said.iter().copied().skip_while(|word|matches!(*word,"but"|"and"|"kani"|"then"|"please"|"though"|"no"|"oh"|"just")).collect();
            if matches!(opened[..],["hold"|"hang","on",..])||matches!(opened[..],["hold"|"hang","off"|"it"|"fire",..]){return true;}
            // "..., off", "..., tomorrow", "..., later please".
            if !bare.is_empty()&&bare.iter().all(|word|matches!(*word,"off"|"undo")||TIMES.contains(word)){return true;}
        }
        first=false;
        from=until;
    }
    false
}
/// Whether the request orders anything, and does not only state something: "I live in Pune now".
pub(super) fn orders_something(clause:&str)->bool{
    words(clause).iter().any(|word|ORDERS.contains(&word.plain.as_str())&&!matches!(word.plain.as_str(),"do"|"want"|"need"|"mean"|"let")||telugu_order(&word.plain)==Some(true))
}
/// It names the program as the place to work in: "what is 7 plus 8 in Calculator".
pub(super) fn works_in(clause:&str,label:&str)->bool{
    let list=words(clause);
    let text=dictated(&list);
    label_mentions(&list,label).iter().any(|span|!span.clone().all(|at|text[at])&&(span.start>0&&matches!(list[span.start-1].plain.as_str(),"in"|"into"|"with"|"using"|"on"|"from"|"via")&&said_at(&list,&text,span,false,false)!=Said::Excluded
        ||list.get(span.end).is_some_and(|next|case_ending(&next.plain))))
}
/// The sentence begins with "look at" and the name: it sends there, although nothing is changed for it.
pub(super) fn looks_at(clause:&str,label:&str)->bool{
    let list=words(clause);
    label_mentions(&list,label).iter().any(|span|{
        let from=(0..span.start).rev().find(|&at|list[at].text.ends_with(['.','!','?',';'])).map_or(0,|at|at+1);
        let mut at=from;
        while at<span.start&&matches!(list[at].plain.as_str(),"please"|"pls"|"just"|"now"|"then"|"and"|"first"|"ok"|"okay"){at+=1;}
        let verb=list[at].plain.as_str();
        at<span.start&&(matches!(verb,"read"|"see"|"view")||verb=="look"&&list.get(at+1).is_some_and(|next|matches!(next.plain.as_str(),"at"|"in"|"into"|"on")))
            &&span.start-at<=3
    })
}
/// The request only asks something. Nothing is to be changed for it.
pub(super) fn only_asks(clause:&str)->bool{
    let quoteless=without_quotations(clause);
    let list=words(&quoteless);
    let text=vec![false;list.len()];
    !list.is_empty()&&(0..list.len()).all(|at|said_at(&list,&text,&(at..at+1),true,true)==Said::Asked)
}
/// The words of a request that stand in an order and are not text to write, by part of the
/// sentence: "mark Ravi present and mark Sita absent" does not mark Ravi absent.
pub(super) fn orders(clause:&str)->Vec<std::collections::BTreeSet<String>>{
    let list=words(clause);
    let text=dictated(&list);
    let mut parts=vec![];
    let mut part=std::collections::BTreeSet::new();
    for at in 0..list.len(){
        if at>0&&(list[at-1].ends||matches!(list[at].plain.as_str(),"and"|"then"|"but")){parts.push(std::mem::take(&mut part));}
        if !text[at]&&said_at(&list,&text,&(at..at+1),false,true)==Said::Ordered&&plainly_at(&list,&text,&(at..at+1),Aim::Open){part.insert(list[at].plain.trim_end_matches("'s").to_owned());}
    }
    parts.push(part);
    parts.retain(|part|!part.is_empty());
    parts
}
/// One word without its ending, so that "bookmarks" and "bookmark" are the same.
pub(super) fn stem(word:&str)->String{
    let word=word.trim_end_matches("'s");
    for end in ["ings","ing","ies","ed","es","s"]{
        if let Some(start)=word.strip_suffix(end).filter(|start|start.chars().count()>=3&&!(end=="s"&&start.ends_with(['s','u']))){
            let start=if end=="ies"{format!("{start}y")}else{start.to_owned()};
            // "Saving" and "save", "stopped" and "stop".
            let start=start.trim_end_matches('e').to_owned();
            let twice=start.chars().rev().take(2).collect::<Vec<_>>();
            return if end!="s"&&end!="es"&&end!="ies"&&twice.len()==2&&twice[0]==twice[1]&&!matches!(twice[0],'l'|'s'){start[..start.len()-twice[0].len_utf8()].to_owned()}else{start};
        }
    }
    word.trim_end_matches('e').to_owned()
}
/// Everything the request speaks of, by part of the sentence, without text to write and
/// without what it leaves out.
pub(super) fn parts(clause:&str)->Vec<Vec<String>>{
    let list=words(clause);
    let text=dictated(&list);
    let (mut all,mut part)=(vec![],vec![]);
    for at in 0..list.len(){
        if at>0&&(list[at-1].ends||matches!(list[at].plain.as_str(),"and"|"then"|"but")){all.push(std::mem::take(&mut part));}
        let quoted=list[at].text.starts_with(['"','“','\'','‘'])||list[at].text.trim_end_matches(['.',',','!','?',';']).ends_with(['"','”','\'','’']);
        if (!text[at]||quoted&&!list.iter().any(|word|WRITES.contains(&word.plain.as_str())))&&said_at(&list,&text,&(at..at+1),true,true)!=Said::Excluded{
            part.extend(list[at].plain.split(|c:char|!c.is_alphanumeric()&&c!='\'').filter(|word|!word.is_empty()).map(str::to_lowercase));
        }
    }
    all.push(part);
    all.retain(|part|!part.is_empty());
    all
}
/// "Can you ...?", "I need to ...": polite forms of an order.
pub(super) fn requests(clause:&str)->bool{
    let list=words(clause);
    let word=|at:usize|list.get(at).map_or("",|word|word.plain.as_str());
    (0..list.len()).any(|at|(at==0||list[at-1].text.ends_with(['.','!','?',',']))&&matches!((word(at),word(at+1)),("can"|"could"|"would"|"will","you")|("i","need"|"want"|"would"|"like")|("i'd","like"|"love"|"want")|("help","me")|("please",_)))
}
/// Whether a part of a request wants something on or off, if it says only one of them.
pub(super) fn direction(part:&[String])->Option<bool>{
    let has=|wanted:&[&str]|part.iter().any(|word|wanted.contains(&word.as_str()));
    let off=has(&["off","disable","deactivate","stop","hide","without","no","mute","block","prevent","untick","uncheck","remove","avoid","never","pause","kill","quit"]);
    let on=has(&["on","enable","activate","allow","tick","start","resume","show","unmute","unblock"]);
    match (on,off){(true,false)=>Some(true),(false,true)=>Some(false),(true,true)=>None,_=>has(&["change","set","make","switch","choose","select","pick","use","prefer","want"]).then_some(true)}
}
/// What a step does to the control that the words name.
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub(super) enum Aim{Press,/// A link, a menu or an entry: it leads somewhere.
Open,Turn(bool)}
const PRESSES:&[&str]=&["pressing","clicking","tapping","pull","press","click","tap","hit","push","activate","select","choose","pick","open","use","launch","start","run","play","show","go","visit","switch","do","bring","view","navigate","jump","take","execute","trigger","load","resume","continue"];
const TURNS_ON:&[&str]=&["allow","tick","check","enable","mark","activate","select","choose","pick","start","resume","connect","subscribe","use","apply","add","include"];
const TURNS_OFF:&[&str]=&["kill","untick","uncheck","disable","deselect","unselect","clear","deactivate","unmark","stop","pause","disconnect","unsubscribe","remove","drop"];
/// Words of time: what is ordered for then is not ordered for now.
const TIMES:&[&str]=&["later","tomorrow","tonight","soon","afterwards","afterward","evening","morning","afternoon","night","noon","midnight","monday","tuesday","wednesday","thursday","friday","saturday","sunday","weekend","week","month",
    "o'clock","while","bit","moment","eventually","someday","sometime","repu","tarvata","tarvatha","taruvata","taruvatha","తర్వాత","తరువాత","రేపు"];
/// Whether the words plainly order this step now: a fitting verb, in the right direction, with the
/// name as its object, and nothing around it that could mean something else. `said` finds
/// what speaks against a step. This is what has to speak for it, so whatever is not known asks.
pub(super) fn plainly(clause:&str,label:&str,written:&[&str],aim:Aim)->bool{
    let list=words(clause);
    let text=dictated(&list);
    let values:Vec<Range<usize>>=written.iter().flat_map(|value|value_mentions(clause,&list,value.trim())).collect();
    label_mentions(&list,label).into_iter().filter(|span|!span.clone().all(|at|text[at])&&!values.iter().any(|value|value.len()>span.len()&&value.start<=span.start&&span.end<=value.end))
        .any(|span|plainly_at(&list,&text,&span,aim))
}
fn plainly_at(list:&[Word<'_>],text:&[bool],span:&Range<usize>,aim:Aim)->bool{
    let word=|at:usize|list[at].plain.as_str();
    // "Use the Data menu to export this" orders what stands after the menu.
    let leads=|at:usize|word(at)=="to"&&at>1&&matches!(word(at-1),"menu"|"toolbar"|"tab"|"ribbon")&&(0..at).rev().take(6).any(|at|matches!(word(at),"use"|"open"|"go"));
    let stops=|at:usize|list[at].text.trim_end_matches(['"','”','\'','’',')']).ends_with(['.','!','?',';'])||list[at].text.ends_with(['.','!','?',';']);
    let from=(0..span.start).rev().find(|&at|stops(at)).map_or(0,|at|at+1);
    let end=(span.end-1..list.len()).find(|&at|stops(at)).map_or(list.len(),|at|at+1);
    let divides=|at:usize|at>from&&!(span.start<at&&at<span.end)&&!text[at]&&(list[at-1].ends||matches!(word(at),"and"|"then"|"but"|"also"|"kani"|"mariyu")||having_done(word(at-1))||leads(at));
    let start=(from+1..=span.start).rev().find(|&at|divides(at)).unwrap_or(from);
    let close=(span.end..end).find(|&at|divides(at)).unwrap_or(end);
    let small=|at:usize|ARTICLES.contains(&word(at))||SURFACE.contains(&word(at))||FILES.contains(&word(at))||matches!(word(at),"button"|"buttons"|"link"|"tab"|"icon"|"key"|"command"|"switch"|"please"|"kindly"|"now"|"just"|"me"|"us"|"it"|"both"|"up"|"on"|"for"|"too"|"also"|"again"|"and"|"then"|"only"|"one"|"directly"|"ni"|"nu"|"ki"|"ku"|"kuda"|"lo"|"loki"|"meeda"|"mida"|"quickly"|"quick"|"real"|"fast"|"immediately"|"okasari"|"ippudu"|"konchem"|"ra"|"bro"|"thing"|"బటన"|"ఒకసారి"|"ఇప్పుడు")||case_ending(word(at));
    // Somebody else does it, or the user does: "I'll press Sort", "Ravi will press Sort".
    let others=|range:Range<usize>|range.clone().any(|at|matches!(word(at),"i'll"|"we'll"|"he'll"|"she'll"|"they'll")||matches!(word(at),"i"|"we")&&at+1<range.end&&(matches!(word(at+1),"will"|"can"|"could"|"did"|"have"|"am")||ORDERS.contains(&word(at+1))&&!matches!(word(at+1),"want"|"need"))||matches!(word(at),"says"|"said"|"told")&&at+1<range.end&&ORDERS.contains(&word(at+1)));
    let head=|mut at:usize,end:usize|{while at<end&&OPENING.contains(&word(at)){at+=1;}at};
    let after:Vec<usize>=(span.end..close).filter(|&at|!text[at]).collect();
    let units=|at:usize|matches!(word(at),"minute"|"minutes"|"hour"|"hours"|"second"|"seconds"|"time");
    if after.iter().any(|&at|TIMES.contains(&word(at))||units(at)&&after.iter().any(|&at|matches!(word(at),"in"|"after"|"within"|"next"|"another")))||(start..span.start).any(|at|!text[at]&&matches!(word(at),"later"|"tomorrow"|"tonight"|"repu"|"రేపు")||!text[at]&&matches!(word(at),"tarvata"|"taruvata"|"తర్వాత"|"తరువాత")&&!(at==start&&start>0)){return false;}
    // "At six", "at half past nine".
    if after.windows(2).any(|two|word(two[0])=="at"&&(word(two[1]).starts_with(|c:char|c.is_ascii_digit())||matches!(word(two[1]),"one"|"two"|"three"|"four"|"five"|"six"|"seven"|"eight"|"nine"|"ten"|"eleven"|"twelve"|"half"|"quarter"))){return false;}
    // "Sort, no" and "Sort? No" take it back at once.
    let no=|word:&str|matches!(word,"no"|"nope"|"nah"|"nahi"|"nahin"|"mat"|"vaddu"|"vadhu"|"voddu"|"kaadu"|"kadu"|"nako");
    if list.get(span.end).is_some_and(|next|no(&next.plain)&&!matches!(list.get(span.end+1).map(|next|next.plain.as_str()),Some("matter"|"problem"))){return false;}
    // What follows the name says where it is, or how often. "In the evening" and "over Sort" are something else.
    let mut place=false;
    let tail=after.iter().all(|&at|{
        if matches!(word(at),"in"|"from"|"of"|"inside"|"within"|"to"|"so"|"called"|"named"|"at"|"below"|"above"|"under"|"near"|"beside"|"because"|"without")||matches!(word(at),"next"|"on")&&at+1<close&&matches!(word(at+1),"to"|"the"|"top"|"left"|"right"){place=true;}
        place||small(at)||matches!(word(at),"twice"|"once"|"thrice"|"times"|"time"|"one"|"more"|"instead"|"first")||word(at).chars().all(char::is_numeric)
    });
    let on=|word:&str|matches!(word,"on"|"ticked"|"checked"|"enabled"|"true"|"selected"|"active"|"yes");
    let off=|word:&str|matches!(word,"off"|"unticked"|"unchecked"|"disabled"|"false"|"unselected"|"inactive"|"no");
    // Telugu: the name, and at last the verb.
    let telugu=|at:usize|telugu_order(word(at)).is_some()&&!ORDERS.contains(&word(at));
    if after.iter().any(|&at|telugu(at)||case_ending(word(at)))&&after.last().is_some_and(|&at|telugu(at)||ORDERS.contains(&word(at))||on(word(at))||off(word(at))){
        let stem=|at:usize,stems:&[&str]|stems.iter().any(|stem|word(at).starts_with(stem));
        let ends=|at:usize|TURNS_OFF.contains(&word(at))||off(word(at))||stem(at,&["aap","tees","teey","theey","theesey","moos","తీస","తీయ","ఆఫ","ఆప"]);
        let known=|at:usize|small(at)||telugu(at)||PRESSES.contains(&word(at))||TURNS_ON.contains(&word(at))||on(word(at))||ends(at)||matches!(word(at),"ఆన"|"టిక"|"క్లిక");
        if after.iter().any(|&at|!known(at)){return false;}
        let ended=after.iter().any(|&at|ends(at));
        return match aim{
            Aim::Turn(on)=>on!=ended,
            // To press "Mute" by "aapu" is guessing. "Terminal teruvu" opens it.
            _=>!ended&&(start..span.start).all(|at|text[at]||small(at)||OPENING.contains(&word(at))),
        };
    }
    // The verb that rules the name: in its own part, or in an earlier one of a row: "tick Urgent and Daily".
    let first=head(start,span.start);
    let alone=first>=span.start||(start..span.start).all(|at|small(at)||OPENING.contains(&word(at)));
    let mut ruling=(first<span.start&&!alone).then_some((start,first));
    if first<span.start&&alone&&(ORDERS.contains(&word(first))||PRESSES.contains(&word(first))){ruling=Some((start,first));}
    if ruling.is_none()&&start>from{
        let mut back=start;
        while back>from{
            let until=back;
            back=(from+1..back).rev().find(|&at|divides(at)).unwrap_or(from);
            let at=head(back,until);
            // "Press Refresh, Export and Sort": a name in the row rules nothing.
            if back>from&&(at+1..until).all(small){continue;}
            if at<until&&(ORDERS.contains(&word(at))||SHOWS.contains(&word(at))||word(at)=="check"){ruling=Some((back,at));break;}
        }
    }
    let names_itself=ORDERS.contains(&word(span.start))||SHOWS.contains(&word(span.start))||matches!(word(span.start),"stop"|"skip"|"cancel"|"leave"|"undo"|"keep"|"next"|"previous"|"back"|"continue");
    // The name is the order: "Save the file as plan", "Subscribe me to the newsletter".
    if first>=span.start&&names_itself{
        if others(start..span.start){return false;}
        // "Save the file as plan". "Save button ekkada undi", "Print ayyinda" and "Refresh takes long" ask or remark.
        let goes=|at:usize|small(at)||word(at).chars().all(char::is_numeric)||matches!(word(at),"as"|"to"|"in"|"into"|"onto"|"by"|"with"|"from"|"all"|"changes"|"everything"|"page"|"pages"|"copies"|"copy"|"work"|"these"|"those"|"here"|"there"|"twice"|"once"|"some"|"it")||list[at].text.trim_end_matches('.').contains('.')||after.iter().any(|&next|next>at&&matches!(word(next),"to"|"as"|"in"));
        let remark=|at:usize|WONDERS.contains(&word(at))||matches!(word(at),"enti"|"enduku"|"ekkada"|"entha"|"ela")||word(at).is_ascii()&&word(at).len()>3&&["inda","indi","unda","undi"].iter().any(|end|word(at).ends_with(end));
        let named=after.first().is_some_and(|&at|matches!(word(at),"button"|"icon"|"link"|"key"|"tab"|"బటన"));
        return match aim{Aim::Turn(false)=>false,_=>after.first().is_none_or(|&at|goes(at))&&!after.iter().any(|&at|remark(at))&&(!named||tail)};
    }
    let last=after.iter().copied().filter(|&at|!matches!(word(at),"please"|"now"|"too"|"also"|"again")).next_back();
    let Some((begin,verb))=ruling else{
        // Only the name, or "Gift wrap off".
        if others(start..span.start){return false;}
        return match aim{
            Aim::Turn(to)=>last.map_or(to,|at|if on(word(at)){to}else if off(word(at)){!to}else{to&&tail}),
            _=>tail,
        };
    };
    if others(begin..verb+1){return false;}
    let mine=begin==start;
    let between=if mine{verb+1..span.start}else{start..span.start};
    if between.clone().any(|at|!text[at]&&matches!(word(at),"next"|"beside"|"besides"|"below"|"above"|"under"|"near"|"left"|"right"|"before"|"after"|"around"|"behind"|"opposite"|"over"|"like"|"than"|"with"|"against"|"about"|"until")){return false;}
    match aim{
        Aim::Turn(to)=>{
            // "Turn Urgent and Daily off": the word that decides may stand after a later name of the row.
            let row=(span.end..end).filter(|&at|!text[at]).find(|&at|on(word(at))||off(word(at))||at>=close&&(ORDERS.contains(&word(at))||SHOWS.contains(&word(at))));
            let told=last.filter(|&at|on(word(at))||off(word(at))).or_else(||(verb+1<list.len()&&(on(word(verb+1))||off(word(verb+1)))).then_some(verb+1)).or(row.filter(|&at|on(word(at))||off(word(at))));
            let told=told.map(|at|on(word(at)));
            let verb=word(verb);
            match verb{
                "turn"|"switch"|"flip"|"shut"|"set"|"put"|"change"|"make"|"ensure"|"want"|"need"|"get"=>match told{
                    Some(way)=>way==to,
                    None if verb=="get"&&between.clone().any(|at|word(at)=="rid")=>!to&&tail,
                    // "Make the first row bold", "put a tick in Urgent".
                    None=>to&&(matches!(verb,"switch"|"change")&&between.clone().any(|at|word(at)=="to")&&tail||verb=="make"&&last.is_none()||verb=="put"&&between.clone().any(|at|matches!(word(at),"tick"|"check"|"mark"))),
                },
                _ if TURNS_ON.contains(&verb)=>to&&told!=Some(false)&&tail&&between.clone().all(|at|text[at]||small(at)||verb!="check"&&word(at).ends_with('s')||matches!(word(at),"tick"|"mark"|"in"|"of"|"both"|"all"|"on")||list[at].text.chars().next().is_some_and(char::is_uppercase)),
                // "Remove the tick from Urgent" and "untick Urgent" both end it. "Clear Urgent off" too.
                _ if TURNS_OFF.contains(&verb)=>!to&&told!=Some(true)&&!(matches!(verb,"remove"|"drop")&&after.iter().any(|&at|word(at)=="from")),
                _=>false,
            }
        }
        // "Turn the volume up" and "make a new folder" say it with the name itself.
        // "Give Sync a click."
        Aim::Press if word(verb)=="give"=>after.last().is_some_and(|&at|matches!(word(at),"click"|"press"|"tap"|"push")),
        Aim::Press=>(PRESSES.contains(&word(verb))||word(verb)=="turn"&&matches!(word(span.end-1),"up"|"down"|"on"|"off")||matches!(word(verb),"export"|"save"|"convert"|"print"|"format"|"sort"|"arrange"|"copy"|"paste")&&matches!(word(span.start),"as"|"to"|"by"|"with")||matches!(word(verb),"make"|"create"|"add"|"insert")&&matches!(word(span.start),"new"|"add"|"create"|"insert"))&&tail&&between.into_iter().all(|at|text[at]||small(at)||matches!(word(verb),"go"|"switch"|"jump"|"navigate"|"take")&&word(at)=="to"),
        Aim::Open=>(PRESSES.contains(&word(verb))||SHOWS.contains(&word(verb))||ORDERS.contains(&word(verb))&&!matches!(word(verb),"give"|"get"|"let"|"remind"|"email"|"mail"|"call"|"replace"|"swap"|"delete"|"remove"|"put"|"set"|"close"|"move")),
    }
}
/// Whether the request orders that something is written or added.
pub(super) fn orders_text(clause:&str)->bool{
    let list=words(clause);
    let text=vec![false;list.len()];
    list.iter().enumerate().any(|(at,word)|said_at(&list,&text,&(at..at+1),true,false)!=Said::Asked&&matches!(word.plain.as_str(),"write"|"add"|"type"|"append"|"insert"|"note"|"remind"|"jot"|"draft"|"compose"|"include"|"record"|"enter"|"put"|"list"|"mention"|"say"|"continue"|"finish")&&!list[..at].iter().rev().take(2).any(|before|matches!(before.plain.as_str(),"open"|"show"|"the"|"close"|"copy"|"read"))
        ||["ray","raay","jodinch","రాయ","జోడించ"].iter().any(|stem|word.plain.starts_with(stem))&&telugu_order(&word.plain)==Some(true))
}
/// The words take a text away and add none: "remove rice from Note".
/// Whether some text is asked for in any way, also one that has to be thought of.
pub(super) fn wants_text(clause:&str)->bool{
    orders_text(clause)||words(clause).iter().any(|word|matches!(word.plain.as_str(),"copy"|"paste"|"transfer"|"take"|"bring"|"carry"|"move"|"put"|"write"|"reply"|"answer"|"respond"|"tell"|"thank"|"email"|"mail"|"message"|"invite"|"text"|"translate"|"summarize"|"summarise"|"describe"|"explain"|"fill"|"search"|"find"|"look"|"name"|"rename"|"call"|"title"|"make"|"create"|"set"|"change"|"replace"|"complete"|"book"|"schedule"|"convert"|"work"|"calculate"|"go"|"visit")||telugu_order(&word.plain)==Some(true))
}
pub(super) fn only_removes(clause:&str)->bool{
    let list=words(clause);
    let has=|wanted:&[&str]|list.iter().any(|word|wanted.contains(&word.plain.as_str()));
    has(&["remove","delete","erase","clear","empty","drop"])&&!orders_text(clause)&&!has(&["replace","change","swap","set","with","instead","fill","update","make","correct","fix"])
}
/// The control is only where a text comes from, or a mark on the way: "fill in Phone from Name".
pub(super) fn only_points(clause:&str,label:&str)->bool{
    let list=words(clause);
    let all=label_mentions(&list,label);
    !all.is_empty()&&all.iter().all(|span|{
        let mut at=span.start;
        while at>0&&(ARTICLES.contains(&list[at-1].plain.as_str())||SURFACE.contains(&list[at-1].plain.as_str())&&!matches!(list[at-1].plain.as_str(),"box"|"field")){at-=1;}
        let part=(0..span.start).rev().take_while(|&at|!list[at].ends).last().unwrap_or(span.start);
        // "Memo lo unna number": what stands in Memo.
        list.get(span.end).is_some_and(|next|matches!(next.plain.as_str(),"lo"|"లో"))&&list.get(span.end+1).is_some_and(|next|matches!(next.plain.as_str(),"unna"|"ఉన్న"))
        ||at>0&&!list[at-1].ends&&(matches!(list[at-1].plain.as_str(),"from"|"like"|"below"|"above"|"beside"|"near"|"than"|"matching"|"after"|"before")
            ||list[at-1].plain=="as"&&at>1&&list[at-2].plain=="same"
            ||list[at-1].plain=="under"&&at>1&&matches!(list[at-2].plain.as_str(),"box"|"field"|"one"|"line"|"button"|"row")
            ||list[at-1].plain=="to"&&at>1&&matches!(list[at-2].plain.as_str(),"next"|"close")
            ||list[at-1].plain=="in"&&at>1&&matches!(list[at-2].plain.as_str(),"is"|"what's"|"stands"|"written")&&list[part..at].iter().any(|word|matches!(word.plain.as_str(),"what"|"what's"|"whatever"|"that")))
    })
}
/// Whether the only thing ordered for this control is to empty it.
pub(super) fn only_clears(clause:&str,label:&str)->bool{
    let list=words(clause);
    let word=|at:usize|list[at].plain.as_str();
    let clears=|at:usize|matches!(word(at),"clear"|"empty"|"erase"|"blank"|"wipe");
    label_mentions(&list,label).iter().any(|span|{
        let before:Vec<usize>=(0..span.start).rev().take_while(|&at|!list[at].ends&&!CONNECTORS.contains(&word(at))).collect();
        before.iter().any(|&at|clears(at))
            // "Delete everything in Memo", "remove the text from Memo".
            ||before.iter().any(|&at|matches!(word(at),"delete"|"remove"))&&before.iter().any(|&at|matches!(word(at),"everything"|"text"|"contents"|"content"|"whatever"|"all"))
                &&before.iter().all(|&at|matches!(word(at),"delete"|"remove"|"everything"|"text"|"contents"|"content"|"whatever"|"what"|"is"|"all"|"the"|"of"|"in"|"from"|"inside")||OPENING.contains(&word(at))||SURFACE.contains(&word(at)))
            // "Memo clear chey", "Memo khali chey".
            ||list.get(span.end).is_some_and(|next|matches!(next.plain.as_str(),"clear"|"khali"|"empty"|"erase"))&&list.get(span.end+1).is_some_and(|next|telugu_order(&next.plain)==Some(true))
    })
}
/// Whether words said while a task runs only add to it. Everything else leaves in doubt what was
/// asked before. `named` tells that they plainly order something for a control that is there.
/// `barred`: they forbid something that is there by name, which says all they mean.
pub(super) fn goes_on(text:&str,named:bool,barred:bool)->bool{
    let list=words(text);
    // Nothing but approval, or one more thing to do. Whatever is not known is no "go on".
    let cheers=|word:&str|matches!(word,"yes"|"yeah"|"yep"|"yup"|"continue"|"thanks"|"thank"|"you"|"good"|"great"|"nice"|"perfect"|"fine"|"cool"|"super"|"okay"|"ok"|"keep"|"going"|"go"|"ahead"|"carry"|"on"|"right"|"correct"|"exactly"|"sure"|"please"|"job"|"work"|"so"|"far"|"very"|"looks"|"that's"|"it"|"proceed"|"sare"|"avunu"|"manchidi"|"bagundi"|"baagundi"|"సరే"|"అవును"|"బాగుంది"|"కానివ్వు"|"kanivvu"|"haan"|"ha"|"oh"|"hey");
    if !list.is_empty()&&list.iter().all(|word|cheers(&word.plain)){return true;}
    if barred&&matches!(list.first().map(|word|word.plain.as_str()),Some("do"|"don't"|"dont"|"never"|"leave"|"skip"|"without"|"and"|"but"))&&!list.iter().any(|word|matches!(word.plain.as_str(),"instead"|"rather"|"anything"|"everything"|"nothing")){return true;}
    let has=|wanted:&[&str]|list.iter().any(|word|wanted.contains(&word.plain.as_str()));
    if takes_back(text)||refusal(text).is_some()||(0..list.len()).any(|at|excludes(&list,at))||has(&["wrong","nothing","myself","stop","quit","mistake","changed","later","enough","bad","undo","cancel"]){return false;}
    if named{return true;}
    let first=list.iter().find(|word|!matches!(word.plain.as_str(),"yes"|"ok"|"okay"|"please"|"good"|"thanks"|"oh"|"now")).map_or("",|word|word.plain.as_str());
    let orders=list.iter().any(|word|ORDERS.contains(&word.plain.as_str())||telugu_order(&word.plain)==Some(true));
    let remarks=list.iter().any(|word|matches!(word.plain.as_str(),"i"|"i'll"|"i'm"|"we"|"is"|"are"|"was"|"it's"|"that's"|"done"|"all"));
    !remarks&&(matches!(first,"and"|"then")&&orders||matches!(first,"also"|"plus")||list.last().is_some_and(|word|matches!(word.plain.as_str(),"too"|"also"|"kuda"))&&list.len()>1)
}
/// A value that stands by itself, or in an order: "blue", "make it blue". Not "blue is wrong".
pub(super) fn gives(text:&str,value:&str)->bool{
    let list=words(text);
    let values=value_mentions(text,&list,value);
    if list.iter().any(|word|matches!(word.plain.as_str(),"wrong"|"bad"|"incorrect"|"mistake"|"not"|"isn't"|"kadu"|"kaadu"|"కాదు")){return !values.is_empty()&&said_value(text,value)==Some(Said::Ordered);}
    values.is_empty()||orders_something(text)||(0..list.len()).all(|at|values.iter().any(|value|value.contains(&at))||OPENING.contains(&list[at].plain.as_str())||glue(&list[at].plain)||matches!(list[at].plain.as_str(),"not"|"it's"|"i"|"mean"))
}
/// Said while a task runs, these words put what was asked before in doubt.
pub(super) fn takes_back(text:&str)->bool{
    let list=words(text);
    let has=|wanted:&[&str]|list.iter().any(|word|wanted.contains(&word.plain.as_str()));
    has(&["instead","rather","forget","scratch","meant","mean","sorry","leave","drop","actually","matrame","mathrame","only","abort","enough","nevermind","abandon","undo","badulu","baduluga"])
        // "Hold on" takes back. "Turn Hold on" does not.
        ||(0..list.len()).any(|at|list[at].plain=="hold"&&(0..at).all(|before|OPENING.contains(&list[before].plain.as_str()))&&list.get(at+1).is_none_or(|next|matches!(next.plain.as_str(),"on"|"it"|"off"|"up")))
        // Words that order nothing known are not taken for "go on".
        ||!has(&["also","too","plus","kuda"])&&!list.iter().all(|word|matches!(word.plain.as_str(),"great"|"nice"|"perfect"|"fine"|"cool"|"super"|"sare"|"avunu"|"సరే"|"అవును"|"బాగుంది"|"yeah"|"yep"|"sure"|"keep"|"going"|"go"|"ahead"|"carry"|"on"|"proceed"|"haan"))&&!list.iter().any(|word|ORDERS.contains(&word.plain.as_str())||SHOWS.contains(&word.plain.as_str())||TELLS.contains(&word.plain.as_str())||telugu_order(&word.plain)==Some(true)||matches!(word.plain.as_str(),"yes"|"right"|"good"|"thanks"|"continue"|"okay"|"ok"))
}

/// How a request limits what may be done for it.
#[derive(Debug,Default,PartialEq,Eq)]
pub(super) struct Limits{
    /// Only what is named may be touched.
    pub(super) narrowed:bool,
    /// Something may not be done, so what was not mentioned is not taken for granted.
    pub(super) negated:bool,
    /// What the "don't" speaks about.
    pub(super) guarded:std::collections::BTreeSet<String>,
    /// Words before a "don't" that stands at the end, as in Telugu. Some of them may belong
    /// to something else that was asked for.
    pub(super) perhaps:std::collections::BTreeSet<String>,
    /// Words after "don't do this and": a new order, or the rest of the "don't".
    pub(super) after:std::collections::BTreeSet<String>,
    /// Words after "don't do this, just" or "but": a new order.
    pub(super) free:std::collections::BTreeSet<String>,
}
/// "Set it to Never" names a value.
fn is_value(list:&[Word<'_>],at:usize)->bool{
    at>0&&matches!(list[at-1].plain.as_str(),"to"|"as"|"=")&&(list[at].ends||list.get(at+1).is_none_or(|next|CONNECTORS.contains(&next.plain.as_str())))
}
/// "Don't", "without", and "stop" before what should stop: "stop typing in Note".
fn negates(list:&[Word<'_>],at:usize)->bool{
    let next=list.get(at+1).map_or("",|next|next.plain.as_str());
    NEGATORS.contains(&list[at].plain.as_str())||matches!((list[at].plain.as_str(),next),("hands","off")|("away","from")|("clear","of")|("except",_)|("other","than"))||list[at].plain=="stop"&&list.get(at+1).is_some_and(|next|next.plain.len()>4&&next.plain.ends_with("ing"))
}
fn begins_guard(list:&[Word<'_>],at:usize)->bool{
    negates(list,at)&&!is_value(list,at)&&!list.get(at+1).is_some_and(|next|matches!(next.plain.as_str(),"forget"|"forgetting"|"hesitate"|"worry"|"mind"|"wait"|"know"|"care"|"bother"|"panic"|"think"))
}
/// Whether a "don't" has said by now what it is about. After "never" and "don't" that takes
/// a verb: "don't, for heaven's sake, press Sort".
fn says_what(list:&[Word<'_>],at:usize,negator:&str)->bool{
    let word=list[at].plain.as_str();
    // "Don't worry, press Sort" and "it is not saved yet, press Sort": the word right after it says what it is about.
    !aside(word)&&(at>0&&!list[at-1].ends&&negates(list,at-1)||!matches!(negator,"not"|"never"|"don't"|"dont"|"doesn't"|"cannot"|"can't"|"won't"|"shouldn't"|"mustn't")||verb(word)||word.ends_with("ing")
        ||matches!(word,"touch"|"alter"|"modify"|"use"|"do"|"play"|"start"|"be"|"let"|"lose"|"get"|"see"))
}
fn aside(word:&str)->bool{ASIDE.contains(&word)||glue(word)||NEGATORS.contains(&word)}
fn verb(word:&str)->bool{
    PUT.contains(&word)&&!matches!(word,"should"|"reads"|"contents"|"content"|"file"|"out"|"input"|"record")||ACTIONS.contains(&word)
        ||matches!(word,"turn"|"switch"|"tick"|"untick"|"check"|"uncheck"|"enable"|"disable"|"click"|"press"|"tap"|"push"|"open"|"go"|"create"|"make"|"give"|"replace"|"append"|"tell"|"show"|"read"|"find"|"search")
}
/// Telugu puts "do not" at the end: "marchoddu", "nokkaku", "చేయకు", "ముట్టుకోవద్దు".
fn telugu_negative(word:&str)->bool{
    let bare=word.trim_end_matches(['\u{200c}','\u{200d}']);
    // "To" is written with the same letter, but after a vowel sign: "నోట్కు".
    let after_a=|end:&str|bare.strip_suffix(end).and_then(|rest|rest.chars().next_back()).is_some_and(|c|('\u{c15}'..='\u{c39}').contains(&c));
    bare.ends_with("ద్దు")||bare.ends_with("కూడదు")||bare.ends_with("కాకుండా")||after_a("కు")||after_a("కండి")||after_a("కుండా")
        ||word.len()>=5&&(["oddu","oddhu","odhu","waddu","vaddu","vaddhu","vadhu","koodadu","kudadu","koodadhu","kudadhu","akandi","akunda","akundaa"].iter().any(|end|word.ends_with(end))||word.ends_with("aku")&&word.is_ascii())
}
/// Words that take back what is going on. True if they ask for nothing else.
pub(super) fn refusal(text:&str)->Option<bool>{
    let list=words(text);
    let plain:Vec<&str>=list.iter().map(|word|word.plain.as_str()).filter(|word|!matches!(*word,"please"|"ok"|"okay"|"oh"|"just"|"hey"|"now"|"actually"|"opendive"|"sorry")).collect();
    // The user takes over, or wants no more of it.
    if ["do nothing","do nothing more","do nothing else","let me do it","let me do it myself","let me do this","let me do this myself","i will do it","i will do it myself","i'll do it","i'll do it myself","i changed my mind","i've changed my mind","changed my mind",
        "you can stop","you can stop here","you may stop","stop here","that's enough","that is enough","that will do","enough","forget it","forget about it","forget that","never mind","nevermind","leave it","leave it alone","leave it be","quit it","go no further","no more","abort","scratch that","drop it","i take it back"].contains(&plain.join(" ").as_str()){return Some(true);}
    // "Wait" and "hold on" take back what goes on, and ask for nothing.
    if list.iter().any(|word|matches!(word.plain.as_str(),"wait"|"hold"|"pause"|"aagu"|"aagandi"|"ఆగు"|"ఆగండి"))&&list.iter().all(|word|matches!(word.plain.as_str(),"wait"|"hold"|"pause"|"aagu"|"aagandi"|"ఆగు"|"ఆగండి"
        |"on"|"up"|"a"|"one"|"second"|"sec"|"moment"|"minute"|"please"|"just"|"ok"|"okay"|"oh"|"no"|"it"|"that"|"for"|"now"|"there"|"hey"|"opendive"|"konchem"|"okka")){return Some(true);}
    let refuses=|word:&str|matches!(word,"no"|"nope"|"not"|"don't"|"dont"|"stop"|"wait"|"never"|"cancel"|"wrong"|"vaddu"|"vaddhu"|"oddu"|"voddu"|"kaadu"|"kadu"|"aapu"|"aapandi")||telugu_negative(word)||["కాదు","ఆపు","ఆపండి"].contains(&word);
    let first=list.iter().find(|word|!matches!(word.plain.as_str(),"oh"|"ok"|"okay"|"please"|"hey"|"wait"|"just"|"actually"|"opendive"))?;
    if !refuses(&first.plain){return None;}
    Some(list.iter().all(|word|refuses(&word.plain)||matches!(word.plain.as_str(),"oh"|"ok"|"okay"|"please"|"hey"|"just"|"actually"|"opendive"|"do"|"that"|"this"|"it"|"now"|"mind"|"leave"|"thanks"|"thank"|"you"|"at"|"all"|"i"|"said"|"adi"|"idi")))
}
pub(super) fn limits(clause:&str)->Limits{
    let quoteless=without_quotations(clause);
    let list=words(&quoteless);
    let word=|at:usize|list.get(at).map_or("",|word|word.plain.as_str());
    let mut limits=Limits::default();
    let (mut guarding,mut object,mut sentence,mut negator)=(false,false,0,String::new());
    let (mut then,mut clear)=(false,false);
    for at in 0..list.len(){
        if at>0&&list[at-1].text.ends_with(['.','!','?',';']){(guarding,then,sentence)=(false,false,at);}
        let now=word(at);
        if guarding&&object&&at>0&&verb(now){
            let before=(0..at).rev().find(|&before|!matches!(word(before),"just"|"only"|"simply"|"please"|"now"|"instead")).unwrap_or(0);
            if CONNECTORS.contains(&word(before))||list[before].ends||before+1<at{(guarding,then,clear)=(false,true,list[before].ends||before+1<at||word(before)=="but");}
            else if negator=="without"&&word(before)!="without"&&!word(before).ends_with("ing"){(guarding,then,clear)=(false,true,false);}
        }
        if then{if clear{limits.free.insert(now.to_owned());}else{limits.after.insert(now.to_owned());}}
        // "Fill in just Name" and "fill Name alone" mean that and no more.
        limits.narrowed|=now=="just"&&at>sentence&&!list[at-1].ends&&!OPENING.contains(&word(at-1))&&!verb(word(at+1))||now=="merely"||now=="alone"&&!matches!(word(at.saturating_sub(1)),"it"|"that"|"this"|"them"|"me")&&(at+1==list.len()||list[at].ends);
        limits.narrowed|=matches!(now,"only"|"solely"|"matrame"|"mathrame"|"tappa"|"thappa")||["మాత్రమే","తప్ప"].iter().any(|part|now.contains(part))
            ||matches!(now,"nothing"|"anything"|"any"|"no"|"everything"|"something")&&matches!(word(at+1),"else"|"other"|"more")
            ||matches!(now,"everything"|"rest"|"others")&&(0..at).any(|before|matches!(word(before),"leave"|"keep"|"without"|"not"|"don't"|"dont"));
        if begins_guard(&list,at){
            limits.negated=true;
            negator=now.to_owned();
            (guarding,then,object)=(true,false,matches!(now,"leave"|"leaving"|"keep"|"keeping"|"skip"|"skipping"));
            continue;
        }
        if telugu_negative(now)||matches!(now,"tappa"|"thappa")||now.contains("తప్ప"){
            limits.negated=true;
            limits.perhaps.extend((sentence..at).rev().take_while(|&before|!list[before].ends).map(|before|word(before).to_owned()));
        }
        if UNTOUCHED.contains(&now){
            limits.negated=true;
            limits.guarded.extend((sentence..at).rev().take_while(|&before|!list[before].ends).map(|before|word(before).to_owned()));
        }
        object|=guarding&&says_what(&list,at,&negator);
        if guarding&&!aside(now){if !verb(now){limits.guarded.insert(now.to_owned());}}
    }
    limits.guarded.retain(|word|!glue(word)&&!SURFACE.contains(&word.as_str())&&word.chars().count()>1);
    limits.perhaps.retain(|word|!glue(word)&&word.chars().count()>1);
    limits
}

/// Spoken Telugu writes English words as they sound: "నోట్లో" is "in Note". The consonants
/// are compared, because vowels are written in many ways.
fn heard_as(clause:&str,text:&str)->bool{
    let telugu=|word:&str|word.chars().any(|c|('\u{c00}'..='\u{c7f}').contains(&c));
    if !telugu(clause)||telugu(text){return false;}
    let wanted:Vec<&str>=text.split(|c:char|!c.is_alphanumeric()&&c!='\'').filter(|word|!word.is_empty()).collect();
    if wanted.is_empty()||wanted.len()>8{return false;}
    let said:Vec<&str>=clause.split(|c:char|c.is_whitespace()||matches!(c,','|'.'|'!'|'?'|'"'|'\'')).filter(|word|!word.is_empty()).collect();
    let fits=|said:&str,wanted:&str|{
        if !telugu(said){return said.eq_ignore_ascii_case(wanted);}
        let sound=latin_sound(wanted);
        // Case endings are written onto the word.
        std::iter::once(said).chain(["లోని","లోకి","లో","కి","కు","ని","ను","తో","అని"].iter().filter_map(|end|said.strip_suffix(end))).any(|word|{
            // Two consonants alone say little, unless the word ends without a vowel, as borrowed ones do.
            (sound.len()>=3||sound.len()==2&&word.trim_end_matches('\u{200c}').ends_with('\u{c4d}'))&&telugu_sound(word)==sound
        })
    };
    said.windows(wanted.len()).any(|part|part.iter().zip(&wanted).all(|(said,wanted)|fits(said,wanted)))
}
/// The user's words are in Telugu letters.
pub(super) fn spoken_script(text:&str)->bool{text.chars().any(|c|('\u{c00}'..='\u{c7f}').contains(&c))}
/// One text in Telugu letters and the other in English letters say the same words.
pub(super) fn sounds_like(left:&str,right:&str)->bool{
    left.split_whitespace().count()==right.split_whitespace().count()&&(heard_as(left,right)||heard_as(right,left))
}
fn telugu_sound(word:&str)->String{
    let mut sound=String::new();
    for c in word.chars(){
        let next=match c{'క'|'ఖ'=>'k','గ'|'ఘ'|'జ'|'ఝ'=>'g','చ'|'ఛ'=>'c','ట'|'ఠ'|'త'|'థ'=>'t','డ'|'ఢ'|'ద'|'ధ'=>'d','ణ'|'న'|'మ'|'ం'|'ఙ'|'ఞ'=>'n','ప'|'ఫ'=>'p','బ'|'భ'=>'b',
            'ర'|'ఱ'=>'r','ల'|'ళ'=>'l','వ'=>'v','శ'|'ష'|'స'=>'s',c if c.is_ascii_digit()=>c,_=>continue};
        if !sound.ends_with(next)||next.is_ascii_digit(){sound.push(next);}
    }
    sound
}
fn latin_sound(word:&str)->String{
    let mut text=word.to_lowercase();
    for (from,to) in [("chr","kr"),("tion","sn"),("sion","sn"),("tch","1"),("ch","1"),("sh","s"),("ph","p"),("th","t"),("ck","k"),("wr","r"),("kn","n"),("x","ks")]{text=text.replace(from,to);}
    let digits=word.chars().any(|c|c.is_ascii_digit());
    let letters:Vec<char>=text.chars().collect();
    let mut sound=String::new();
    for (at,&c) in letters.iter().enumerate(){
        let next=match c{'1' if !digits=>'c','c' if matches!(letters.get(at+1),Some('e'|'i'|'y'))=>'s','c'|'k'|'q'=>'k','g'|'j'=>'g','t'=>'t','d'=>'d','n'|'m'=>'n','p'|'f'=>'p','b'=>'b','r'=>'r','l'=>'l','v'|'w'=>'v','s'|'z'=>'s',
            c if c.is_ascii_digit()=>c,_=>continue};
        if !sound.ends_with(next)||next.is_ascii_digit(){sound.push(next);}
    }
    sound
}

fn without_quotations(text:&str)->String{
    let mut out=String::with_capacity(text.len());
    let mut close=None;
    let mut previous=' ';
    for c in text.chars(){
        match close{
            Some(end) if c==end=>{close=None;out.push_str(" quoted ");}
            Some(_)=>{}
            None=>match QUOTES.iter().find(|(open,_)|*open==c&&(c!='\''||previous.is_whitespace())){
                Some((_,end)) if c!='’'=>close=Some(*end),
                _=>out.push(c),
            }
        }
        previous=c;
    }
    out
}

/// "When is it due?" asks for a time. "When it is due, ..." sets a condition.
fn asks_when(list:&[Word<'_>],at:usize)->bool{
    list[at].plain=="when"&&list.get(at+1).is_some_and(|word|matches!(word.plain.as_str(),"is"|"are"|"was"|"were"|"will"|"does"|"did"|"do"|"should"))
}
fn question(list:&[Word<'_>])->bool{
    (0..list.len()).any(|at|asks_when(list,at))
}

/// Whether anything in this text makes an operation depend on a fact or an
/// order. Quoted values cannot. Used before a route is chosen.
pub(super) fn conditional(text:&str)->bool{
    condition(&without_quotations(text),true)
}
/// Like `conditional`, for a mode that enforces limits such as "only" and "except" by
/// themselves, and that also hears conditions in Telugu.
pub(super) fn depends(text:&str)->bool{
    let text=without_purpose(&without_quotations(text));
    // Telugu puts "if" and "do not" at the end of a word or phrase, so the parts are looked for.
    if ["ఉంటే","అయితే","లేకపోతే"].iter().any(|part|text.contains(part))
        ||words(&text).iter().any(|word|matches!(word.plain.as_str(),"unte"|"vunte"|"aite"|"aithe"|"ayithe"|"lekapote"|"lekapothe")){return true;}
    condition(&text,false)||postpones(&text)
}
/// "Save this so I can come back to it later" says why, and sets no condition.
fn without_purpose(text:&str)->String{
    let lower=text.to_lowercase();
    if lower.len()!=text.len(){return text.to_owned();}
    let Some(at)=[" so that i "," so that we "," so i "," so we "," so it "," so that it "].iter().filter_map(|start|lower.find(start)).min() else{return text.to_owned();};
    let end=lower[at..].find(['.','!','?',';',',']).map_or(text.len(),|end|at+end);
    // "... so I can check if it works" still only says why, but "only if" or "unless" may mean the order.
    if words(&lower[at..end]).iter().any(|word|matches!(word.plain.as_str(),"if"|"unless"|"until"|"when"|"only"|"not"|"wait"|"after"|"before"|"once")){return text.to_owned();}
    format!("{}{}",&text[..at],&text[end..])
}
/// "As soon as", "at 5 pm", "ayyaka": it is to happen later, or only if something else does.
fn postpones(text:&str)->bool{
    let list=words(text);
    let word=|at:usize|list.get(at).map_or("",|word|word.plain.as_str());
    let says=|at:usize,phrase:&[&str]|phrase.iter().enumerate().all(|(next,part)|word(at+next)==*part);
    let telugu=|word:&str|matches!(word,"ayyaka"|"ayyaaka"|"ayyina"|"ayithene"|"aithene"|"ayinaka")||word.len()>7&&word.is_ascii()&&(word.ends_with("appudu")||word.ends_with("akapothe")||word.ends_with("akapote"))
        ||["అయ్యాక","నప్పుడు","కపోతే","అయితేనే"].iter().any(|part|word.contains(part));
    (0..list.len()).any(|at|{
        if telugu(word(at))||at<3&&says(at,&["wait","for"])||says(at,&["wait","till"])||says(at,&["my","signal"])||says(at,&["my","word"])||says(at,&["as","soon","as"])||says(at,&["in","the","event"])||says(at,&["on","condition"])||says(at,&["on","the","condition"])||at==0&&matches!(word(0),"were"|"had")&&!text.trim_end().ends_with('?'){return true;}
        // A time in an order to press something. "Set an alarm for 6" and "write that I come at 5" only name one.
        let from=(0..at).rev().find(|&before|list[before].text.ends_with(['.','!','?',';',','])).map_or(0,|before|before+1);
        let mut head=from;
        while head<at&&OPENING.contains(&word(head)){head+=1;}
        let number=|word:&str|word.starts_with(|c:char|c.is_ascii_digit());
        matches!(word(head),"press"|"click"|"tap"|"hit"|"push"|"turn"|"switch"|"tick"|"untick"|"enable"|"disable"|"send"|"submit"|"save"|"delete"|"close"|"run")&&head<at
            &&(matches!(word(at),"tomorrow"|"tonight"|"later")||word(at)=="at"&&(number(word(at+1))&&(word(at+1).contains([':','m'])||matches!(word(at+2),"am"|"pm"|"o'clock"))||matches!(word(at+1),"noon"|"midnight"))
                ||word(at)=="in"&&(number(word(at+1))||matches!(word(at+1),"a"|"an"|"one"|"two"|"five"|"ten"|"half"|"some"))&&(at+2..at+5).any(|unit|matches!(word(unit),"second"|"seconds"|"minute"|"minutes"|"hour"|"hours"|"days")))
    })
}
fn condition(text:&str,limits:bool)->bool{
    let list=words(text);
    list.iter().enumerate().any(|(index,word)|match word.plain.as_str(){
        "when" if asks_when(&list,index)=>false,
        // "Look up when Diwali is" asks. "If you can" and "when you are done" set no condition on the screen.
        "when" if !limits&&index>0&&list[..index].iter().rev().take(3).any(|before|TELLS.contains(&before.plain.as_str())||matches!(before.plain.as_str(),"look"|"find"|"search"|"check"|"see"|"out"))=>false,
        "if"|"when"|"once" if !limits&&list.get(index+1).is_some_and(|next|matches!(next.plain.as_str(),"you"|"you're"|"you've"))&&(index+1..index+5).filter_map(|at|list.get(at)).any(|next|matches!(next.plain.as_str(),"can"|"could"|"please"|"like"|"done"|"finished"|"through"))
            &&!list[index+1..].iter().take(5).any(|next|matches!(next.plain.as_str(),"see"|"find"|"get"|"read"|"is"))=>false,
        // "Nothing else" limits the request. Only "or else" depends on something.
        "except" if !limits=>false,
        "else" if !limits&&index>0&&matches!(list[index-1].plain.as_str(),"nothing"|"anything"|"something"|"everything"|"nobody"|"anybody"|"somebody"|"nowhere"|"anywhere"|"somewhere"|"one"|"what"|"where"|"who")=>false,
        // "While keeping the order" says how.
        "while" if !limits&&index>0&&list.get(index+1).is_some_and(|next|next.plain.len()>5&&next.plain.ends_with("ing"))=>false,
        "should"=>index==0||list[index-1].ends&&!list[index-1].plain.is_empty(),
        // "as long as", "so long as", "in case", "either ... or".
        "long"=>list.get(index+1).is_some_and(|next|next.plain=="as"),
        "case"=>index>0&&list[index-1].plain=="in",
        // "Check whether it exists" asks; it does not decide anything.
        "whether"|"if"=>!(index>0&&matches!(list[index-1].plain.as_str(),"check"|"see"|"verify"|"confirm"|"know"|"tell"|"me"|"report"|"say"|"determine"|"out"|"show")
            &&!list[index..].iter().rev().skip(1).any(|later|later.ends)),
        // "Press it once more" only says how often.
        "once" if list.get(index+1).is_none_or(|next|matches!(next.plain.as_str(),"more"|"again"|"only"|"please"))=>false,
        "given"=>index==0||list.get(index+1).is_some_and(|next|next.plain=="that"),
        other=>CONDITIONS.contains(&other),
    })
}

/// Whether these words forbid this act or ask for its opposite. Conditions and
/// missing words are left to the caller.
pub(super) fn forbids(clause:&str,act:&Act<'_>)->Option<String>{
    // Values the act does not state are not a prohibition. A condition does not lift one.
    match read(clause,&[Act{value:None,..*act}],&[],&[],true){
        Reading::Refused(reason) if reason.starts_with(PROTECTED)||reason.starts_with(OPPOSITE)=>Some(reason),
        _=>None,
    }
}
const PROTECTED:&str="the request says not to change";
const OPPOSITE:&str="the request asks for the opposite state of";

/// Whether the clause adds to what is there. In a field that already has text
/// this could mean replacing or extending it.
pub(super) fn adds(clause:&str,label:&str)->bool{
    let list=words(clause);
    label_mentions(&list,label).first().and_then(|span|list[..span.start].iter().rev().find(|word|matches!(word.plain.as_str(),
        "add"|"insert"|"put"|"enter"|"type"|"write"|"set"|"fill"|"change"|"update"|"copy"|"paste"|"transfer"|"record"|"replace"|"make")))
        .is_some_and(|word|matches!(word.plain.as_str(),"add"|"insert"))
}

/// Whether the text opens with a condition on an order, not on a question.
pub(super) fn orders_conditionally(text:&str)->bool{
    let text=without_quotations(text);
    let list=words(&text);
    let sentence=list.iter().position(|word|word.text.ends_with(['.','?','!'])).map_or(&list[..],|end|&list[..=end]);
    sentence.first().is_some_and(|word|matches!(word.plain.as_str(),"if"|"unless"|"when"|"whenever"|"once"|"provided"|"assuming"|"should"|"after"|"until"|"only"))
        &&!sentence.last().is_some_and(|word|word.text.contains('?'))
        &&!sentence.iter().any(|word|matches!(word.plain.as_str(),"what"|"how"|"why"|"which"|"who"|"where"|"explain"|"describe"|"does"|"do"|"is"|"are")&&word.start>0
            &&!sentence.iter().take_while(|other|other.start<word.start).all(|other|!other.ends&&!other.text.ends_with(',')))
}

fn glue(word:&str)->bool{GLUE.contains(&word)||CONNECTORS.contains(&word)||ARTICLES.contains(&word)}
fn explains(kind:Kind,word:&str)->bool{
    match kind{
        Kind::Put|Kind::Copy=>PUT.contains(&word)||SURFACE.contains(&word),
        Kind::State(_)=>STATE.contains(&word)||ON.contains(&word)||OFF.contains(&word)||SURFACE.contains(&word),
        Kind::Press=>PRESS.contains(&word)||SURFACE.contains(&word),
        Kind::Pick=>PRESS.contains(&word)||SURFACE.contains(&word)||matches!(word,"choose"|"select"|"pick"|"item"|"entry"|"menus"|"submenu"|"row"|"folder"|"file"),
        Kind::Edit=>EDIT.contains(&word)||DOCUMENT.contains(&word)||SURFACE.contains(&word),
        Kind::Read=>ASK.contains(&word)||SURFACE.contains(&word),
        Kind::Create=>CREATE.contains(&word)||FILES.contains(&word),
        Kind::Exists=>EXIST.contains(&word)||FILES.contains(&word),
        Kind::ReadFile=>ASK.contains(&word)||FILES.contains(&word)||matches!(word,"contain"|"contains"|"written"|"open"|"print"|"out"),
        Kind::List=>LISTS.contains(&word)||FILES.contains(&word),
    }
}

/// The word this clause uses for the text of an open editor.
pub(super) fn document_word(clause:&str)->Option<&'static str>{
    let list=words(clause);
    DOCUMENT.into_iter().find(|name|list.iter().any(|word|word.plain==*name))
}

/// Whether the clause only protects things, so leaving them alone fulfils it.
pub(super) fn only_protects(clause:&str,live:&[&str],context:&[&str])->bool{
    words(clause).iter().any(|word|NEGATORS.contains(&word.plain.as_str())||UNTOUCHED.contains(&word.plain.as_str()))
        &&account(clause,&[],live,context)==Reading::Full
}

/// Read one clause against everything done for it. `live` are names the clause
/// could also mean, and `context` is what the scope is called.
pub(super) fn account(clause:&str,acts:&[Act<'_>],live:&[&str],context:&[&str])->Reading{read(clause,acts,live,context,false)}
fn read(clause:&str,acts:&[Act<'_>],live:&[&str],context:&[&str],prohibitions:bool)->Reading{
    let list=words(clause);
    let count=list.len();
    // Which act each word belongs to. Longer names claim their words first.
    let mut owner:Vec<Option<usize>>=vec![None;count];
    let mut mentions:Vec<(Range<usize>,usize,bool)>=Vec::new();
    let mut claims:Vec<(Range<usize>,usize,bool)>=acts.iter().enumerate().flat_map(|(index,act)|{
        let labels=label_mentions(&list,act.label).into_iter().map(move |span|(span,index,true));
        let values=act.value.map(|value|value_mentions(clause,&list,value)).unwrap_or_default().into_iter().map(move |span|(span,index,false));
        labels.chain(values).collect::<Vec<_>>()
    }).collect();
    claims.sort_by_key(|(span,index,is_label)|(std::cmp::Reverse(span.len()),*index,*is_label));
    for (span,index,is_label) in claims{
        if owner[span.clone()].iter().all(Option::is_none){
            owner[span.clone()].fill(Some(index));
            mentions.push((span,index,is_label));
        }else if mentions.iter().any(|(known,_,label)|*known==span&&*label==is_label){
            // One value stated once may go to several places.
            mentions.push((span,index,is_label));
        }
    }
    mentions.sort_by_key(|(span,..)|span.start);
    for (index,act) in acts.iter().enumerate(){
        let has=|wanted:bool|mentions.iter().any(|(_,owner,is_label)|*owner==index&&*is_label==wanted);
        if !has(true)&&!(act.kind==Kind::List&&act.label==".")&&!act.value.is_some_and(|value|act.kind==Kind::Press&&value==act.label){
            return Reading::Refused(format!("the request does not name {}",act.label));
        }
        if act.value.is_some_and(|value|!value.is_empty())&&!has(false){
            return Reading::Refused(format!("the request does not state the complete value for {}",act.label));
        }
    }
    // Other names on the surface that the clause mentions.
    let mut others:Vec<(Range<usize>,&str)>=Vec::new();
    let mut names:Vec<&str>=live.iter().copied().filter(|name|!acts.iter().any(|act|plain_label(act.label).eq_ignore_ascii_case(plain_label(name)))).collect();
    names.sort_by_key(|name|std::cmp::Reverse(name.len()));
    names.dedup();
    for name in names{
        for span in label_mentions(&list,name){
            if owner[span.clone()].iter().all(Option::is_none)&&!others.iter().any(|(known,_)|known.start<span.end&&span.start<known.end){others.push((span,name));}
        }
    }
    let named=|at:usize|owner[at].is_some()||others.iter().any(|(span,_)|span.contains(&at));

    // Parts of the clause, split where a new instruction may begin.
    let mut part=vec![0usize;count];
    for at in 1..count{
        let split=!named(at)&&CONNECTORS.contains(&list[at].plain.as_str())||list[at-1].ends;
        part[at]=part[at-1]+usize::from(split);
    }
    let opens=|at:usize|(0..at).rev().take_while(|&earlier|part[earlier]==part[at])
        .all(|earlier|CONNECTORS.contains(&list[earlier].plain.as_str())||matches!(list[earlier].plain.as_str(),"please"|"to"|"so"));
    let begins_change=|at:usize|!named(at)&&opens(at)&&(PUT.contains(&list[at].plain.as_str())||ON.contains(&list[at].plain.as_str())
        ||OFF.contains(&list[at].plain.as_str())||STATE.contains(&list[at].plain.as_str())||PRESS.contains(&list[at].plain.as_str())
        ||CREATE.contains(&list[at].plain.as_str())||ACTIONS.contains(&list[at].plain.as_str())||matches!(list[at].plain.as_str(),"make"|"ensure"));

    // What the clause protects, and the direction it asks for at each word.
    let mut protected=vec![false;count];
    let mut direction:Vec<Option<bool>>=vec![None;count];
    // A "don't" lasts until something else begins, but not before it said what it is about.
    let (mut guarding,mut asked,mut about,mut negator)=(false,None,false,"");
    for at in 0..count{
        if named(at){
            // "Do not touch Owner and delete the draft": nobody may claim that was all one "don't".
            if guarding&&about&&!prohibitions&&opens(at)&&verb(&list[at].plain){guarding=false;}
            about=true;protected[at]=guarding;direction[at]=asked;continue;}
        let word=list[at].plain.as_str();
        if (begins_change(at)||opens(at)&&matches!(word,"leave"|"keep"))&&(!guarding||about||list[at-1].text.ends_with(['.','!','?',';'])){guarding=false;asked=None;}
        about|=guarding&&says_what(&list,at,negator);
        let next=list.get(at+1).map(|word|word.plain.as_str());
        if negates(&list,at)&&!matches!(next,Some("forget"|"forgetting"|"hesitate"))&&!is_value(&list,at)
            &&!(matches!(word,"keep"|"leave")&&asked.is_some()){
            negator=word;
            (guarding,about)=(true,matches!(word,"leave"|"leaving"|"keep"|"keeping"|"skip"|"skipping"));
            // "Hold must not be changed" protects the name just before it.
            let later=(at+1..count).take_while(|&later|part[later]==part[at]).any(&named);
            let modal=at>0&&matches!(list[at-1].plain.as_str(),"must"|"should"|"may"|"is"|"can"|"does"|"do"|"stays"|"stay");
            if !later&&modal{
                if let Some(before)=(0..at).rev().take_while(|&earlier|part[earlier]==part[at]).find(|&earlier|named(earlier)){protected[before]=true;}
            }
        }
        if UNTOUCHED.contains(&word){
            if let Some(before)=(0..at).rev().take_while(|&earlier|part[earlier]==part[at]).find(|&earlier|named(earlier)){protected[before]=true;}
        }
        if ON.contains(&word){asked=Some(true);}else if OFF.contains(&word){asked=Some(false);}
        protected[at]=guarding;
        direction[at]=asked;
    }
    for (span,index,_) in &mentions{
        if protected[span.clone()].iter().any(|word|*word){
            return Reading::Refused(format!("{PROTECTED} {}",acts[*index].label));
        }
    }

    let mut open:Vec<String>=Vec::new();
    let changes=acts.iter().any(|act|matches!(act.kind,Kind::Put|Kind::Copy|Kind::State(_)|Kind::Press|Kind::Pick|Kind::Edit|Kind::Create));
    let asks=!changes&&question(&list);
    for at in 0..count{
        if named(at){continue;}
        let word=list[at].plain.as_str();
        let conditional=match word{
            "when"|"while"|"once"=>!asks,
            "should"=>changes&&(at==0||list[at-1].ends),
            "long"=>list.get(at+1).is_some_and(|next|next.plain=="as"),
            "case"=>at>0&&list[at-1].plain=="in",
            "until"=>!acts.iter().any(|act|act.kind==Kind::Press&&act.value.is_some()),
            "if"|"whether"=>changes||!acts.iter().any(|act|act.kind==Kind::Exists),
            "before"|"after"|"except"=>true,
            "given"=>list.get(at+1).is_some_and(|next|next.plain=="that"),
            other=>CONDITIONS.contains(&other),
        };
        if conditional&&!prohibitions&&(changes||!matches!(word,"whether"|"before"|"after")){
            return Reading::Refused(format!("\"{word}\" makes this depend on something that was not checked"));
        }
    }

    // Direction of every switch, and which value belongs to which control.
    for (index,act) in acts.iter().enumerate(){
        let Some((span,..))=mentions.iter().find(|(_,owner,is_label)|*owner==index&&*is_label) else{continue;};
        if let Kind::State(wanted)=act.kind{
            let before=direction[span.start];
            let after=(span.end..count).take_while(|&at|part[at]==part[span.start]&&!named(at))
                .filter(|&at|matches!(list[at].plain.as_str(),"on"|"off"|"true"|"false"|"yes"|"no"|"ticked"|"unticked"|"checked"|"unchecked"|"enabled"|"disabled"))
                .last().map(|at|ON.contains(&list[at].plain.as_str()));
            match (after,before){
                (Some(asked),_)|(None,Some(asked)) if asked!=wanted=>
                    return Reading::Refused(format!("{OPPOSITE} {}",act.label)),
                (None,None)=>open.push(format!("the state of {}",act.label)),
                _=>{}
            }
        }
        let Some(value)=act.value.filter(|_|matches!(act.kind,Kind::Put|Kind::Copy|Kind::Create)) else{continue;};
        // Nothing that belongs to another change may stand between a value and
        // its own control. "A to B and C to D" keeps each pair together.
        let paired=mentions.iter().filter(|(_,owner,is_label)|*owner==index&&*is_label).any(|(label,..)|
            mentions.iter().filter(|(_,owner,is_label)|*owner==index&&!*is_label).any(|(stated,..)|{
                let between=if label.start<stated.start{label.end..stated.start}else{stated.end..label.start};
                !mentions.iter().any(|(other,owner,_)|*owner!=index&&acts[*owner].value!=Some(value)
                    &&other.start>=between.start&&other.end<=between.end)
            }));
        if !value.is_empty()&&!paired{open.push(format!("which value belongs in {}",act.label));}
        for (stated,..) in mentions.iter().filter(|(_,owner,is_label)|*owner==index&&!*is_label){
            if act.kind==Kind::Copy||quoted(&list[stated.clone()]){continue;}
            // "to the hobbit" with the value "hobbit" lost a word.
            let gap=(0..stated.start).rev().take_while(|&at|!named(at)&&part[at]==part[stated.start]).collect::<Vec<_>>();
            let introduced=gap.iter().position(|&at|matches!(list[at].plain.as_str(),"to"|"with"|"as"|"containing"|"saying"|"reading"|"="));
            if introduced.is_some_and(|distance|distance>0&&gap[..distance].iter().all(|&at|
                    GLUE.contains(&list[at].plain.as_str())||ARTICLES.contains(&list[at].plain.as_str())||CONNECTORS.contains(&list[at].plain.as_str())))
                ||introduced.is_none()&&gap.first().is_some_and(|&at|ARTICLES.contains(&list[at].plain.as_str())){
                open.push(format!("the complete value for {}",act.label));
            }
            // "Write it is late" with the value "late", and "write call me now" with "call me".
            let writing=gap.iter().position(|&at|WRITES.contains(&list[at].plain.as_str()));
            let polite=list.get(stated.end).is_some_and(|word|matches!(word.plain.as_str(),"now"|"please"|"kindly"))&&!list[stated.end-1].ends&&!named(stated.end)&&!list[stated.end].ends&&stated.end+1<count;
            if polite||writing.is_some_and(|distance|distance>0&&!gap[..distance].iter().any(|&at|matches!(list[at].plain.as_str(),"down"|"in"|"to"|"as"|"with"|"out"|"up"|"here"|"there"))
                    &&gap[..distance].iter().all(|&at|{let word=list[at].plain.as_str();glue(word)||matches!(word,"it"|"is"|"it's"|"are"|"was"|"i"|"i'm"|"we"|"you"|"he"|"she"|"they")})){
                open.push(format!("the complete value for {}",act.label));
            }
            let follows=list.get(stated.end).filter(|_|!list[stated.end-1].ends);
            if follows.is_some_and(|word|!named(stated.end)&&!matches!(word.plain.as_str(),"in"|"into"|"to"|"for"|"as"|"on"|"onto"|"and"|"then"|"but"|"also"
                |"under"|"inside"|"within"|"at"|"now"|"please"|"using"|"from"|"by"|"without"|"leaving"|"while"|"is"|"are"|"exactly"|"only"|"file")){
                open.push(format!("the complete value for {}",act.label));
            }
        }
    }

    // Named but not handled, unless the clause only protects it.
    for (span,name) in &others{
        if !protected[span.clone()].iter().any(|word|*word){return Reading::Missing((*name).to_owned());}
    }

    let scope:Vec<String>=context.iter().flat_map(|name|words(name)).map(|word|word.plain).collect();
    let mut at=0;
    while at<count{
        let word=list[at].plain.as_str();
        // Words that only say what stays as it is ask for nothing.
        if matches!(word,"forget"|"forgetting"|"hesitate")||list.get(at+1).is_some_and(|next|matches!(next.plain.as_str(),"forget"|"forgetting"|"hesitate")){
            at+=1;
            continue;
        }
        let negates=list.get(at+1).is_some_and(|next|protected[at+1]&&NEGATORS.contains(&next.plain.as_str()));
        // "And submit it" asks for a step, also where the title says "Submit".
        let step=ACTIONS.contains(&word)&&(at==0||list[at-1].ends||CONNECTORS.contains(&list[at-1].plain.as_str())||matches!(list[at-1].plain.as_str(),"please"|"to"));
        // "And copy it" is one more step for something that was handled already.
        let more=at>0&&CONNECTORS.contains(&list[at-1].plain.as_str())&&!protected[at]&&!named(at)&&list.get(at+1).is_some_and(|next|matches!(next.plain.as_str(),"it"|"this"|"that"|"them"|"both"))
            &&(verb(word)||ON.contains(&word)||OFF.contains(&word))&&!matches!(word,"put"|"enter"|"type"|"write"|"insert"|"add"|"paste"|"tell"|"show"|"read"|"say");
        if more{open.push(word.to_owned());at+=1;continue;}
        if named(at)||protected[at]||negates||UNTOUCHED.contains(&word)||glue(word)&&(word!="both"||acts.len()>1)||!step&&scope.iter().any(|name|name==word)
            ||acts.iter().any(|act|explains(act.kind,word)){
            // "the customer Asha Rao": a noun between an article and a handled name.
            if ARTICLES.contains(&word)&&!named(at){
                let end=(at+1..count.min(at+4)).find(|&next|named(next)||list[next-1].ends);
                if let Some(end)=end.filter(|&end|end>at+1&&named(end)&&!list[end-1].ends
                    // A note about a thing is more than the thing itself.
                    &&!(changes&&(at+1..end).any(|next|TOPIC.contains(&list[next].plain.as_str())))
                    &&(at+1..end).all(|next|!NEGATORS.contains(&list[next].plain.as_str())&&!CONNECTORS.contains(&list[next].plain.as_str())
                        &&!GLUE.contains(&list[next].plain.as_str()))){at=end;continue;}
            }
            at+=1;
            continue;
        }
        let from=at;
        at+=1;
        while at<count&&!named(at)&&!protected[at]&&!glue(&list[at].plain)&&!acts.iter().any(|act|explains(act.kind,&list[at].plain))
            &&!scope.contains(&list[at].plain)&&!list[at-1].ends{at+=1;}
        open.push(clause[list[from].start..list[at-1].end].trim_matches(|c:char|!c.is_alphanumeric()).to_owned());
    }
    // An existence check answers only a question about existence.
    if acts.iter().any(|act|act.kind==Kind::Exists)&&!list.iter().any(|word|matches!(word.plain.as_str(),
        "exist"|"exists"|"existing"|"present"|"available"|"missing"|"absent"|"there"|"have"|"has"|"found")){
        open.push("whether existence answers this".into());
    }
    if open.is_empty(){Reading::Full}else{open.dedup();Reading::Open(open)}
}

fn quoted(words:&[Word<'_>])->bool{
    words.first().zip(words.last()).is_some_and(|(first,last)|QUOTES.iter().any(|(open,close)|
        first.text.starts_with(*open)&&last.text.trim_end_matches([',',';','.','!','?',':',')']).ends_with(*close)))
}

#[cfg(test)]
mod tests{
    use super::*;

    fn put<'a>(label:&'a str,value:&'a str)->Act<'a>{Act{kind:Kind::Put,label,value:Some(value)}}
    fn state(label:&str,on:bool)->Act<'_>{Act{kind:Kind::State(on),label,value:None}}
    fn act(kind:Kind,label:&str)->Act<'_>{Act{kind,label,value:None}}
    const LIVE:[&str;5]=["Parcel note","Gate code","Hold shipment","Urgent","Name"];
    fn page(clause:&str,acts:&[Act<'_>])->Reading{account(clause,acts,&LIVE,&["Dispatch desk"])}

    #[test]
    fn telugu_script_names_english_controls(){
        for (said,name) in [("నోట్లో మిల్క్ అని టైప్ చెయ్.","Note"),("నోట్ప్యాడ్ ఓపెన్ చేసి నా షాపింగ్ లిస్ట్ రాయి.","Notepad"),("కాలిక్యులేటర్ ఓపెన్ చెయ్","Calculator"),("ఎక్సెల్లో పెట్టు","Excel"),
            ("క్రోమ్ ఓపెన్ చెయ్యి","Chrome"),("సేవ్ నొక్కు","Save"),("డాక్యుమెంట్ని సేవ్ చెయ్","Document"),("సెట్టింగ్స్ చూపించు","Settings")]{assert!(heard(said,name)&&!names(said,name),"{said} / {name}");}
        for (said,name) in [("నోట్లో మిల్క్ అని టైప్ చెయ్.","Name"),("నోట్లో మిల్క్ అని టైప్ చెయ్.","Delete"),("నాతో మాట్లాడు","Note"),("నీటి గురించి రాయి","Note"),("put milk in Note","Nut")]{assert!(!heard(said,name),"{said} / {name}");}
        assert!(sounds_like("మిల్క్","milk")&&sounds_like("milk","మిల్క్")&&!sounds_like("milk","మిల్క్ బ్రెడ్")&&!sounds_like("milk","silk"));
        assert!(depends("నోట్ ఖాళీగా ఉంటే మిల్క్ అని రాయి")&&!depends("నోట్లో మిల్క్ అని టైప్ చెయ్."));
    }

    #[test]
    fn text_to_write_names_no_control(){
        for (said,name) in [("write press Sort now in Note","Sort"),("Type \"then press Sort\" in Note","Sort"),("put Hold is late in Note","Hold")]{assert!(self::said(said,name,&[],false,false)!=Some(Said::Ordered),"{said}");}
        for (said,name) in [("write hello in Note, then press Sort","Sort"),("press \"Sort\"","Sort"),("put Hold on","Hold"),("add a row","Add row"),("put milk in Note","Note"),("enter Ravi under Name","Name")]{assert!(self::said(said,name,&[],false,false)==Some(Said::Ordered),"{said}");}
        // What was really written is known, however it was asked for.
        assert!(said("Note should be press Sort now","Sort",&["press Sort now"],false,false).is_none());
    }

    #[test]
    fn a_dont_reaches_as_far_as_it_is_meant(){
        for said in ["Never ever, whatever happens, click Sort","don't, under any circumstances, press Sort","please don't, for heaven's sake, press Sort","tidy up, hands off Sort","press everything except Sort","stay away from Sort","do not press Sort, please"]{
            assert!(forbids(said,&act(Kind::Press,"Sort")).is_some(),"{said}");
        }
        assert!(forbids("if Status is Ready, do not turn Hold on",&state("Hold",true)).is_some());
        assert!(forbids("put milk in Note, leave Hold unchanged and save it",&act(Kind::Put,"Note")).is_none());
        assert!(limits("Note lo milk rayi, Sort nokkoddu").perhaps.contains("sort")&&!limits("Note lo milk rayi, Sort nokkoddu").perhaps.contains("note"));
        assert!(forbids("don't touch Hold, press Sort",&act(Kind::Press,"Sort")).is_none());
        for said in ["don't click any button","put milk in Note without touching the address","note marchoddu","nokkaku","నోట్ మార్చకు","ముట్టుకోవద్దు","leave the rest alone"]{assert!(limits(said).negated,"{said}");}
        for said in ["put milk in Note","don't forget to press Sort","set Sleep to Never and press Apply","నోట్కు మిల్క్ అని రాయి","నోట్లో మిల్క్ అని టైప్ చెయ్."]{assert_eq!(limits(said),Limits::default(),"{said}");}
        for said in ["put milk in Note and nothing else","put milk in Note only","write milk, nothing more","leave everything else as it is","Note matrame marchu"]{assert!(limits(said).narrowed,"{said}");}
        assert!(limits("don't touch the address").guarded.contains("address")&&!limits("don't touch Hold, put milk in Note").guarded.contains("milk"));
        assert!(forbids("set Sleep to Never and press Save changes",&act(Kind::Press,"Save changes")).is_none());
    }

    #[test]
    fn a_name_counts_only_in_an_order(){
        let way=|text:&str,name:&str|said(text,name,&[],false,true);
        for text in ["Press Sort","Can you press Sort?","please click the Sort button","Put milk in Note, then press Sort","Sort nokku","Sort ni click cheyyi","Tick Urgent and Sort","In Note put milk and press Sort"]{assert_eq!(way(text,"Sort"),Some(Said::Ordered),"{text}");}
        for text in ["Is Sort on?","What does Sort do?","Tell me whether Sort is on","Why is Sort grey","Check if Sort is on"]{assert_eq!(way(text,"Sort"),Some(Said::Asked),"{text}");}
        for text in ["Tick all boxes but Sort","Tick everything besides Sort","Put milk in Note instead of pressing Sort","Make sure Sort isn't on","Put milk in Note, no Sort","Sort nokkoddhu","Sort kakunda anni tick cheyyi"]{assert_eq!(way(text,"Sort"),Some(Said::Excluded),"{text}");}
        // A way to say it that is not known here must never count as an order.
        for text in ["Put milk in Note, disregard Sort","Put milk in Note; Sort is off limits","Shun Sort","Sort must stay unpressed"]{assert!(way(text,"Sort")!=Some(Said::Ordered),"{text}");}
        assert_eq!(said("Copy the State from here into Name in Second","Name",&[],true,false),Some(Said::Ordered));
        assert_eq!(said("Copy Address to Name","Address",&[],true,false),Some(Said::Asked));
        assert_eq!(said_value("Set Priority to Low, not High","High"),Some(Said::Excluded));
        assert_eq!(said_value("Set Priority to Low, not High","Low"),Some(Said::Ordered));
        assert_eq!(said_value("Is the Priority High?","High"),Some(Said::Asked));
        for (text,label,value,doubt) in [("Press Sort, but not yet","Sort",None,true),("Press Sort. I mean Export","Sort",None,true),("Set Memo to blue tomorrow","Memo",Some("blue"),true),("Sort nokku, vaddu","Sort",None,true),("I'll set Memo to blue","Memo",Some("blue"),true),
            ("Press Sort and then Export","Sort",None,false),("Put amber in Note and turn Hold on","Note",Some("amber"),false),("Press Sort, hang on","Sort",None,true),("Press Sort but hold on till I am back","Sort",None,true),("Press Sort and hold on for a bit","Sort",None,true),("Press Sort and turn Hold on","Sort",None,false),("Put call mum tomorrow in Memo","Memo",Some("call mum tomorrow"),false),("Press Sort, no problem if it takes long","Sort",None,false),("Put Ravi in Name, 5 in Phone and Pune in City","Name",Some("Ravi"),false)]{assert_eq!(doubted(text,label,value),doubt,"{text}");}
        for (text,on) in [("Keep going",true),("Great",true),("sare",true),("Also milk",true),("Thanks, that is all",false),("ok hang on",false),("Too risky",false),("Good, that will do",false),("Continue tomorrow",false)]{assert_eq!(goes_on(text,false,false),on,"{text}");}
        for text in ["Print ayyinda","Save button ekkada undi","Refresh takes too long"]{assert!(!plainly(text,text.split(' ').next().unwrap(),&[],Aim::Press),"{text}");}
        for text in ["Print it","Save the file as plan","Phone lo 5 petti Save button nokku"]{assert!(plainly(text,if text.contains("Print"){"Print"}else{"Save"},&[],Aim::Press),"{text}");}
        for name in ["Item","Weight","Bin"]{assert_eq!(said("Put chain in Item, 12 in Weight and B7 in the Bin box",name,&[],true,false),Some(Said::Ordered),"{name}");}
        for text in ["Put chain in Item, never 12 in Weight","Read chain in Item, 12 in Weight","Don't put chain in Item, 12 in Weight"]{assert!(said(text,"Weight",&[],true,false)!=Some(Said::Ordered),"{text}");}
        assert!(only_asks("What is the Address?")&&!only_asks("What is 7 plus 8? Put it in Note")&&!only_asks("I live in Pune"));
    }
    #[test]
    fn only_a_plain_order_counts_for_a_step(){
        let to=|text:&str,name:&str,aim:Aim|plainly(text,name,&[],aim);
        for text in ["Press Sort","Can you press Sort?","please click the Sort button","Put milk in Note, then press Sort","Sort nokku","Sort ni click cheyyi","Press Sort twice","Don't change Name, just press Sort"]{assert!(to(text,"Sort",Aim::Press),"{text}");}
        for text in ["Press the button next to Sort","Remind me to press Sort","Press Sort on Monday","Press Sort this evening","I'll press Sort","Let Ravi press Sort","Press Refresh over Sort","Replace Sort with Refresh","Give Sort a miss","Get rid of Sort","Sort, no","Sort? No","Sort later"]{assert!(!to(text,"Sort",Aim::Press),"{text}");}
        for (text,on) in [("Turn Backup on",true),("Backup on cheyyi",true),("Tick Urgent and Backup",true),("Resume Backup",true),("Backup tick pettu",true),("Turn Urgent and Backup off",false),("Pause Backup",false),("Backup disable chey",false),("Remove the tick from Backup",false),("Backup aapeyi",false),("Backup తీసేయి",false)]{
            assert!(to(text,"Backup",Aim::Turn(on)),"{text}");
            assert!(!to(text,"Backup",Aim::Turn(!on)),"{text}");
        }
        assert!(plainly("Turn the wifi on","Wi-Fi",&[],Aim::Turn(true)));
        assert!(orders_text("Add milk to my list")&&!orders_text("Press Refresh")&&!orders_text("Open the File menu")&&!orders_text("What does it say? Then press Refresh"));
        assert!(only_points("Fill in Phone from Name","Name")&&!only_points("Fill in Phone from Name","Phone"));
    }
    #[test]
    fn what_is_said_meanwhile_leaves_older_steps_in_doubt(){
        for text in ["Do nothing","Let me do it myself","I changed my mind","You can stop now","Forget it"]{assert_eq!(refusal(text),Some(true),"{text}");}
        for text in ["Refresh later","Turn it off","Refresh is the wrong one","hold on a second"]{assert!(!goes_on(text,false,false),"{text}");}
        for text in ["and turn Hold on","also press Sort"]{assert!(goes_on(text,true,false),"{text}");}
        assert!(goes_on("do not press Send order",false,true));
    }
    #[test]
    fn later_is_not_now(){
        for text in ["Press Sort as soon as State says Ready","Press Sort in 10 minutes","Press Sort at 5 pm","Press Sort tomorrow","State ready ayyaka Sort nokku","Press Sort on condition that it is ready"]{assert!(depends(text),"{text}");}
        for text in ["Set an alarm for 6 am","Write that the plumber comes at 5 pm","When you're done, save it","Look up when Diwali is","If you can, press Sort","Put the minutes in Note"]{assert!(!depends(text),"{text}");}
    }

    #[test]
    fn a_harmless_dont_forbids_nothing(){
        for said in ["Don't worry, press Sort","Don't wait, press Sort","Never mind, press Sort","I don't know where it is, but press Sort","It is not saved yet, press Sort","He cannot see it, so press Sort"]{
            assert!(forbids(said,&act(Kind::Press,"Sort")).is_none(),"{said}");
        }
        for said in ["Don't ever press Sort","It is not needed to press Sort","don't you dare press Sort"]{assert!(forbids(said,&act(Kind::Press,"Sort")).is_some(),"{said}");}
        for said in ["Put amber 9 in Parcel note as bold","Put amber 9 in Parcel note and copy to clipboard","Put amber 9 in Parcel note and change to Hindi","Put amber 9 in Parcel note and set as default"]{
            assert!(matches!(account(said,&[put("Parcel note","amber 9")],&LIVE,&[]),Reading::Open(_)|Reading::Missing(_)|Reading::Refused(_)),"{said}");
        }
    }

    #[test]
    fn a_title_or_a_dont_explains_no_other_step(){
        let title=["Submit form"];
        for said in ["Put amber 9 in Parcel note and copy it","Put amber 9 in Parcel note, then clear it","Put amber 9 in Parcel note and submit","Put amber 9 in Parcel note, leave Urgent unchanged and submit the form","Put amber 9 in both Parcel note"]{
            assert!(matches!(account(said,&[put("Parcel note","amber 9")],&LIVE,&title),Reading::Open(_)),"{said}");
        }
        assert_eq!(account("Put amber 9 in Parcel note, do not touch Urgent and delete the draft",&[put("Parcel note","amber 9")],&["Urgent","Delete draft"],&[]),Reading::Missing("Delete draft".into()));
        assert!(matches!(account("Tick Urgent, then untick it",&[state("Urgent",true)],&LIVE,&[]),Reading::Open(_)));
        assert_eq!(account("Put amber 9 in Parcel note and do not change Urgent or submit",&[put("Parcel note","amber 9")],&LIVE,&title),Reading::Full);
    }

    #[test]
    fn ordinary_wording_is_fully_explained(){
        for clause in ["Put amber 9 in the Parcel note field","Set Parcel note to amber 9.","Enter \"amber 9\" as the Parcel note",
            "Parcel note should be amber 9","Could you please write amber 9 in the Parcel note box?","Parcel note: amber 9",
            "On the Dispatch desk page, put amber 9 in Parcel note","Put amber 9 in Parcel note and leave Hold shipment unchanged",
            "Put amber 9 in Parcel note without changing Gate code, Hold shipment or the date","Put amber 9 in Parcel note and do not submit the form"]{
            assert_eq!(page(clause,&[put("Parcel note","amber 9")]),Reading::Full,"{clause}");
        }
        for clause in ["Put amber 9 in Parcel note and iris 7 in Gate code","Set Parcel note to amber 9 and Gate code to iris 7",
            "Put amber 9 in Parcel note, iris 7 in Gate code","Fill Parcel note with amber 9 and Gate code with iris 7"]{
            assert_eq!(page(clause,&[put("Parcel note","amber 9"),put("Gate code","iris 7")]),Reading::Full,"{clause}");
        }
        for clause in ["Enter the customer Asha Rao under Name","Record Asha Rao's name in Name","My Name is Asha Rao, put it in Name","Put Asha Rao in Name"]{
            assert_eq!(page(clause,&[put("Name *","Asha Rao")]),Reading::Full,"{clause}");
        }
        let copy=[Act{kind:Kind::Copy,label:"Parcel note",value:Some("Dispatch status")}];
        for clause in ["Copy the Dispatch status into the Parcel note box","Put the Dispatch status in Parcel note"]{assert_eq!(page(clause,&copy),Reading::Full,"{clause}");}
        assert_eq!(page("Tick Hold shipment and Urgent",&[state("Hold shipment",true),state("Urgent",true)]),Reading::Full);
        assert_eq!(page("Tick Hold shipment and untick Urgent",&[state("Hold shipment",true),state("Urgent",false)]),Reading::Full);
        assert_eq!(page("Turn off Urgent and tick Hold shipment but leave Gate code alone",&[state("Urgent",false),state("Hold shipment",true)]),Reading::Full);
        for clause in ["Turn Urgent off","Turn off Urgent","Set Urgent to off","Make sure Urgent is unticked","Don't forget to untick Urgent"]{
            assert_eq!(page(clause,&[state("Urgent",false)]),Reading::Full,"{clause}");
        }
    }

    #[test]
    fn direction_negation_and_protection_are_never_overridden(){
        for (clause,acts) in [
            ("Untick Hold shipment",vec![state("Hold shipment",true)]),("Turn Urgent off",vec![state("Urgent",true)]),
            ("Tick Hold shipment and untick Urgent",vec![state("Hold shipment",true),state("Urgent",true)]),
            ("Put amber 9 in Parcel note and do not tick Hold shipment",vec![put("Parcel note","amber 9"),state("Hold shipment",true)]),
            ("Put amber 9 in Parcel note but leave Hold shipment unchanged",vec![put("Parcel note","amber 9"),state("Hold shipment",true)]),
            ("Never write amber 9 in Parcel note",vec![put("Parcel note","amber 9")]),
            ("Hold shipment must not be changed",vec![state("Hold shipment",true)]),
            ("Put amber 9 in Gate code",vec![put("Parcel note","amber 9")]),
        ]{assert!(matches!(page(clause,&acts),Reading::Refused(_)),"{clause} {:?}",page(clause,&acts));}
        let swapped=page("Put amber 9 in Parcel note and iris 7 in Gate code",&[put("Parcel note","iris 7"),put("Gate code","amber 9")]);
        assert!(matches!(swapped,Reading::Open(_)),"{swapped:?}");
    }

    #[test]
    fn conditions_are_refused_and_recognized_before_routing(){
        for clause in ["If Status shows Ready, tick Hold shipment","Tick Hold shipment only when Status shows Ready","Tick Hold shipment provided it is Ready",
            "Tick Hold shipment as long as it is Ready","Tick Hold shipment in case it is Ready","Tick Hold shipment assuming it is Ready",
            "Should Status show Ready, tick Hold shipment","Tick Hold shipment unless it is Ready","Tick Hold shipment once it is Ready"]{
            assert!(conditional(clause),"{clause}");
            assert!(matches!(page(clause,&[state("Hold shipment",true)]),Reading::Refused(_)),"{clause}");
        }
        for clause in ["When is the delivery due?","Which shift is on duty, and when is handover?","Check whether notes.txt exists","Report whether notes.txt exists","Find out whether notes.txt exists","Does notes.txt exist?","Put \"if in doubt, ask\" in Parcel note",
            "Name should be Asha","Put amber 9 in Parcel note"]{assert!(!conditional(clause),"{clause}");}
    }

    #[test]
    fn a_topic_is_not_a_condition_on_saving(){
        for text in ["If the page reports a fault, save it to a.txt","Unless it is closed, save the hours to a.txt.","When the price is below 5, save it to a.txt"]{assert!(orders_conditionally(text),"{text}");}
        for text in ["What happens if a pod fails? Save it to a.txt","If a pod fails, what restarts it? Save it to a.txt","Explain when a lease renews and save it to a.txt",
            "When a lease expires, how is it renewed? Save the answer to a.txt"]{assert!(!orders_conditionally(text),"{text}");}
    }

    #[test]
    fn unknown_steps_and_lost_words_stay_open(){
        for clause in ["Put amber 9 in Parcel note and place the order","Put amber 9 in Parcel note and save the form","Put amber 9 in Parcel note, saving the form",
            "Put amber 9 in Parcel note and quickly submit the form","Put amber 9 in Parcel note and register the parcel","Put amber 9 in Parcel note then frobnicate it",
            "Put amber 9 in Parcel note twice","Put amber 9 in red in Parcel note"]{
            assert!(matches!(page(clause,&[put("Parcel note","amber 9")]),Reading::Open(_)),"{clause}");
        }
        for clause in ["Write a note about amber 9 in Parcel note","Put a line regarding amber 9 in Parcel note"]{
            assert_ne!(page(clause,&[put("Parcel note","amber 9")]),Reading::Full,"{clause}");
        }
        for (clause,value) in [("Put amber 9 in the Parcel note field","amber"),("Put amber 9 in the Parcel note field","9"),("Set Parcel note to amber 9.","amber"),
            ("Set Parcel note to the hobbit","hobbit"),("Set Parcel note to on hold","hold"),("Enter \"amber 9 in red\" as the Parcel note","amber 9")]{
            assert_ne!(page(clause,&[put("Parcel note",value)]),Reading::Full,"{clause} / {value}");
        }
        assert_eq!(page("Put amber 9 in Parcel note and tick Hold shipment",&[put("Parcel note","amber 9")]),Reading::Missing("Hold shipment".into()));
    }

    #[test]
    fn answers_must_cover_the_question(){
        let live=["Dispatch status","Owner"];
        let read=|clause:&str,labels:&[&str]|account(clause,&labels.iter().map(|label|act(Kind::Read,label)).collect::<Vec<_>>(),&live,&[]);
        assert_eq!(read("What is the Dispatch status?",&["Dispatch status"]),Reading::Full);
        assert_eq!(read("Tell me the Dispatch status and the Owner",&["Dispatch status","Owner"]),Reading::Full);
        assert_eq!(read("Tell me the Dispatch status and the Owner",&["Dispatch status"]),Reading::Missing("Owner".into()));
        assert_eq!(read("Is the Owner the same as the person named in Dispatch status?",&["Owner"]),Reading::Missing("Dispatch status".into()));
        assert!(matches!(read("How many letters are in the Owner?",&["Owner"]),Reading::Open(_)));
        let file=|clause:&str,kind|account(clause,&[act(kind,"notes.txt")],&["other.txt"],&[]);
        for clause in ["Does notes.txt exist?","Is there a file called notes.txt?","Check whether notes.txt exists","Is notes.txt missing?"]{
            assert_eq!(file(clause,Kind::Exists),Reading::Full,"{clause}");
        }
        for clause in ["What does notes.txt say?","How many lines are in notes.txt?","Read notes.txt"]{assert_ne!(file(clause,Kind::Exists),Reading::Full,"{clause}");}
        for clause in ["What does notes.txt say?","Read notes.txt","Show me the contents of notes.txt"]{assert_eq!(file(clause,Kind::ReadFile),Reading::Full,"{clause}");}
        assert!(matches!(file("How many lines are in notes.txt?",Kind::ReadFile),Reading::Open(_)));
        assert_eq!(file("Read notes.txt and tell me whether other.txt agrees",Kind::Exists),Reading::Missing("other.txt".into()));
    }

    #[test]
    fn files_and_buttons_use_the_same_reader(){
        let create=|clause:&str,path,text|account(clause,&[Act{kind:Kind::Create,label:path,value:Some(text)}],&["notes.txt"],&[]);
        for clause in ["Create done.txt containing yes","Make a new file done.txt containing yes","Create a file named done.txt with the text yes"]{
            assert_eq!(create(clause,"done.txt","yes"),Reading::Full,"{clause}");
        }
        assert_ne!(create("Create done.txt containing yes and append yes to notes.txt","done.txt","yes"),Reading::Full);
        assert!(matches!(create("Create done.txt containing yes and email it to Asha","done.txt","yes"),Reading::Open(_)));
        let press=|clause:&str,label|account(clause,&[act(Kind::Press,label)],&[],&[]);
        for (clause,label) in [("Click Save","Save"),("Place the order","Place order"),("Submit the form","Submit"),("Press the Refresh button","Refresh")]{
            assert_eq!(press(clause,label),Reading::Full,"{clause}");
        }
        assert!(only_protects("and leave Hold shipment unchanged.",&LIVE,&[])&&only_protects("without changing the Gate code",&LIVE,&[]));
        assert!(!only_protects("and tick Hold shipment",&LIVE,&[])&&!only_protects("and email it to Asha",&LIVE,&[]));
        assert!(matches!(press("Do not submit the form","Submit"),Reading::Refused(_)));
        assert_eq!(account("Click Refresh so the status shows Done",&[Act{kind:Kind::Press,label:"Refresh",value:Some("Done")}],&[],&["status"]),Reading::Full);
    }

    #[test]
    fn page_decoration_is_not_part_of_a_name(){
        for (label,name) in [("Name *","Name"),("Name:","Name"),("Email (required)","Email"),("Notes (optional):","Notes"),("*","*"),("Plain","Plain")]{
            assert_eq!(plain_label(label),name);
        }
    }
}
