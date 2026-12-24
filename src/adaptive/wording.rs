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
/// Whether the user asked for this control by name. Text they want written does not count,
/// and neither does what only sounds like it.
pub(super) fn asks_for(clause:&str,label:&str,written:&[&str])->bool{
    let list=words(clause);
    let text=dictated(&list);
    let values:Vec<Range<usize>>=written.iter().flat_map(|value|value_mentions(clause,&list,value.trim())).collect();
    label_mentions(&list,label).into_iter().any(|span|!span.clone().all(|at|text[at])
        &&!values.iter().any(|value|value.len()>span.len()&&value.start<=span.start&&span.end<=value.end))
}
/// The words of a request that are not text to write.
pub(super) fn orders(clause:&str)->Vec<String>{
    let list=words(clause);
    let text=dictated(&list);
    list.iter().zip(text).filter(|(_,text)|!text).map(|(word,_)|word.plain.trim_end_matches("'s").to_owned()).collect()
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
    negates(list,at)&&!is_value(list,at)&&!list.get(at+1).is_some_and(|next|matches!(next.plain.as_str(),"forget"|"forgetting"|"hesitate"))
}
/// Whether a "don't" has said by now what it is about. After "never" and "don't" that takes
/// a verb: "don't, for heaven's sake, press Sort".
fn says_what(negator:&str,word:&str)->bool{
    !aside(word)&&(!matches!(negator,"not"|"never"|"don't"|"dont"|"doesn't"|"cannot"|"can't"|"won't"|"shouldn't"|"mustn't")||verb(word)||word.ends_with("ing")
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
    bare.ends_with("ద్దు")||after_a("కు")||after_a("కండి")||after_a("కుండా")
        ||word.len()>=5&&(["oddu","vaddu","vaddhu","akandi","akunda","akundaa"].iter().any(|end|word.ends_with(end))||word.ends_with("aku")&&word.is_ascii())
}
/// Words that take back what is going on. True if they ask for nothing else.
pub(super) fn refusal(text:&str)->Option<bool>{
    let list=words(text);
    let refuses=|word:&str|matches!(word,"no"|"nope"|"not"|"don't"|"dont"|"stop"|"wait"|"never"|"cancel"|"wrong"|"vaddu"|"vaddhu"|"oddu"|"voddu"|"kaadu"|"kadu"|"aapu"|"aapandi")||telugu_negative(word)||["కాదు","ఆపు","ఆపండి"].contains(&word);
    let first=list.iter().find(|word|!matches!(word.plain.as_str(),"oh"|"ok"|"okay"|"please"|"hey"|"wait"|"just"|"actually"|"opendive"))?;
    if !refuses(&first.plain){return None;}
    Some(list.iter().all(|word|refuses(&word.plain)||matches!(word.plain.as_str(),"oh"|"ok"|"okay"|"please"|"hey"|"just"|"actually"|"opendive"|"do"|"that"|"this"|"it"|"now"|"mind"|"leave"|"thanks"|"thank"|"you"|"at"|"all"|"i"|"said"|"adi"|"idi")))
}
/// Whether a request orders something to change, and does not only ask about it.
pub(super) fn orders_change(clause:&str)->bool{
    !clause.trim_end().ends_with('?')&&words(clause).iter().any(|word|{let word=word.plain.as_str();
        verb(word)||PUT.contains(&word)||ON.contains(&word)||OFF.contains(&word)||STATE.contains(&word)||["chey","pettu","marchu","nokk"].iter().any(|part|word.starts_with(part))||spoken_script(word)})
}
pub(super) fn limits(clause:&str)->Limits{
    let quoteless=without_quotations(clause);
    let list=words(&quoteless);
    let word=|at:usize|list.get(at).map_or("",|word|word.plain.as_str());
    let mut limits=Limits::default();
    let (mut guarding,mut object,mut sentence,mut negator)=(false,false,0,String::new());
    for at in 0..list.len(){
        if at>0&&list[at-1].text.ends_with(['.','!','?',';']){(guarding,sentence)=(false,at);}
        let now=word(at);
        if guarding&&object&&at>0&&(CONNECTORS.contains(&word(at-1))||list[at-1].ends)&&verb(now){guarding=false;}
        limits.narrowed|=matches!(now,"only"|"solely"|"matrame"|"mathrame"|"tappa"|"thappa")||["మాత్రమే","తప్ప"].iter().any(|part|now.contains(part))
            ||matches!(now,"nothing"|"anything"|"any"|"no"|"everything"|"something")&&matches!(word(at+1),"else"|"other"|"more")
            ||matches!(now,"everything"|"rest"|"others")&&(0..at).any(|before|matches!(word(before),"leave"|"keep"|"without"|"not"|"don't"|"dont"));
        if begins_guard(&list,at){
            limits.negated=true;
            negator=now.to_owned();
            (guarding,object)=(true,matches!(now,"leave"|"leaving"|"keep"|"keeping"|"skip"|"skipping"));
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
        object|=guarding&&says_what(&negator,now);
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
    let text=without_quotations(text);
    // Telugu puts "if" and "do not" at the end of a word or phrase, so the parts are looked for.
    if ["ఉంటే","అయితే","లేకపోతే"].iter().any(|part|text.contains(part))
        ||words(&text).iter().any(|word|matches!(word.plain.as_str(),"unte"|"vunte"|"aite"|"aithe"|"ayithe"|"lekapote"|"lekapothe")){return true;}
    condition(&text,false)
}
fn condition(text:&str,limits:bool)->bool{
    let list=words(text);
    list.iter().enumerate().any(|(index,word)|match word.plain.as_str(){
        "when" if asks_when(&list,index)=>false,
        // "Nothing else" limits the request. Only "or else" depends on something.
        "except" if !limits=>false,
        "else" if !limits&&index>0&&matches!(list[index-1].plain.as_str(),"nothing"|"anything"|"something"|"everything"|"nobody"|"anybody"|"somebody"|"nowhere"|"anywhere"|"somewhere"|"one"|"what"|"where"|"who")=>false,
        "should"=>index==0||list[index-1].ends&&!list[index-1].plain.is_empty(),
        // "as long as", "so long as", "in case", "either ... or".
        "long"=>list.get(index+1).is_some_and(|next|next.plain=="as"),
        "case"=>index>0&&list[index-1].plain=="in",
        // "Check whether it exists" asks; it does not decide anything.
        "whether"|"if"=>!(index>0&&matches!(list[index-1].plain.as_str(),"check"|"see"|"verify"|"confirm"|"know"|"tell"|"me"|"report"|"say"|"determine"|"out"|"show")
            &&!list[index..].iter().rev().skip(1).any(|later|later.ends)),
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
        .all(|earlier|CONNECTORS.contains(&list[earlier].plain.as_str())||matches!(list[earlier].plain.as_str(),"please"|"to"));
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
        about|=guarding&&says_what(negator,word);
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
        if named(at)||protected[at]||negates||UNTOUCHED.contains(&word)||is_value(&list,at)||glue(word)&&(word!="both"||acts.len()>1)||!step&&scope.iter().any(|name|name==word)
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
        for (said,name) in [("write press Sort now in Note","Sort"),("Type \"then press Sort\" in Note","Sort"),("put Hold is late in Note","Hold")]{assert!(!asks_for(said,name,&[]),"{said}");}
        for (said,name) in [("write hello in Note, then press Sort","Sort"),("press \"Sort\"","Sort"),("put Hold on","Hold"),("add a row","Add row"),("put milk in Note","Note"),("enter Ravi under Name","Name")]{assert!(asks_for(said,name,&[]),"{said}");}
        // What was really written is known, however it was asked for.
        assert!(!asks_for("Note should be press Sort now","Sort",&["press Sort now"]));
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
