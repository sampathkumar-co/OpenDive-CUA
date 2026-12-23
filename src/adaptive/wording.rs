//! Conservative checks that a clause asks for no more than was done. They can
//! only withhold credit for an effect; they never authorize or invent one.

const QUOTES:[(char,char);4]=[('"','"'),('“','”'),('‘','’'),('\'','\'')];

fn plain(word:&str)->String{
    word.trim_matches(|c:char|!c.is_alphanumeric()&&c!='\u{0}').to_lowercase()
}

/// Whether the clause states `value` as a complete value, not part of a longer
/// one. "Put amber 9 in Note" states "amber 9", and neither "amber" nor "9".
pub(super) fn states_whole(clause:&str,value:&str,target:&str)->bool{
    const BEFORE:[&str;55]=["put","enter","type","write","set","fill","insert","add","use","choose","select","pick","change","update",
        "copy","paste","transfer","read","from","to","with","as","is","be","of","text","value","option","number","name","code","contents",
        "content","containing","contains","saying","reading","words","word","the","a","an","exactly","only","literal","file","named",
        "called","into","in","for","document","message","make","="];
    const AFTER:[&str;44]=["in","into","as","to","for","on","at","and","then","but","without","using","from","under","inside","within","by",
        "now","please","if","when","while","so","instead","only","exactly","leaving","leave","keep","is","are","does","exists","exist",
        "contents","or","with","unless","otherwise","is","containing","file","document","text"];
    if value.is_empty(){return false;}
    let target=target.to_lowercase();
    clause.match_indices(value).any(|(start,_)|{
        let (before,after)=(&clause[..start],&clause[start+value.len()..]);
        let (last,next)=(before.chars().next_back(),after.chars().next());
        if QUOTES.iter().any(|(open,close)|last==Some(*open)&&next==Some(*close)){return true;}
        // Inside a quotation, only the complete quotation is the value.
        if before.matches('"').count()%2==1||before.matches('“').count()>before.matches('”').count(){return false;}
        if last.is_some_and(|c|!c.is_whitespace()&&!matches!(c,'('|':'|'='))||
            next.is_some_and(|c|!c.is_whitespace()&&!matches!(c,','|';'|'.'|'!'|'?'|':'|')')){return false;}
        // A full stop inside "report.txt.bak" continues the word.
        if after.strip_prefix(['.',',']).is_some_and(|rest|rest.chars().next().is_some_and(|c|!c.is_whitespace())){return false;}
        let before=before.trim_end();
        let begins=before.is_empty()||before.ends_with([',',';',':','.','(','='])||!target.is_empty()&&before.to_lowercase().ends_with(&target)
            ||before.split_whitespace().next_back().is_some_and(|word|BEFORE.contains(&plain(word).as_str()));
        let rest=after.trim_start();
        let ends=rest.is_empty()||rest.starts_with([',',';','.','!','?',':',')'])||!target.is_empty()&&rest.to_lowercase().starts_with(&target)
            ||rest.split_whitespace().next().is_some_and(|word|AFTER.contains(&plain(word).as_str()));
        begins&&ends
    })
}

/// Each instruction part of a clause, and whether it only protects something.
fn parts(clause:&str)->Vec<(String,bool)>{
    const PROTECTS:[&str;14]=["leave","leaving","unchanged","untouched","preserve","preserving","keep","keeping","without","not","don't","never","alone","avoid"];
    const CHANGES:[&str;26]=["put","enter","type","write","set","fill","insert","add","choose","select","pick","change","update","tick","untick",
        "check","uncheck","turn","switch","toggle","copy","paste","enable","disable","mark","clear"];
    let mut found=Vec::new();
    let mut current=String::new();
    let mut close=|current:&mut String|{if !current.trim().is_empty(){found.push(std::mem::take(current));}else{current.clear();}};
    for word in clause.split_whitespace(){
        if matches!(plain(word).as_str(),"and"|"then"|"but"|"also"){close(&mut current);continue;}
        if !current.is_empty(){current.push(' ');}
        current.push_str(word);
        if word.ends_with([',',';','.','!','?']){close(&mut current);}
    }
    close(&mut current);
    let mut protecting=false;
    found.into_iter().map(|part|{
        let has=|list:&[&str]|part.split_whitespace().any(|word|list.contains(&plain(&word.replace('’',"'")).as_str()));
        if has(&PROTECTS){protecting=true;}else if has(&CHANGES){protecting=false;}
        (part,protecting)
    }).collect()
}

/// Remove what was handled, so the names and values of finished work are not
/// read as further requests. Longer names go first.
fn without(clause:&str,handled:&[&str])->String{
    let mut text=clause.to_lowercase();
    let mut handled:Vec<String>=handled.iter().map(|item|item.to_lowercase()).filter(|item|!item.is_empty()).collect();
    handled.sort_by_key(|item|std::cmp::Reverse(item.len()));
    for item in handled{text=text.replace(&item," \u{0} ");}
    text
}

/// A live control the clause asks to change that no handled item covers.
pub(super) fn names_unhandled(clause:&str,handled:&[&str],label:&str)->bool{
    parts(&without(clause,handled)).iter().any(|(part,protecting)|!protecting&&super::goal_agent::names_output(part,&label.to_lowercase()))
}

/// An operation no scoped adapter performs, asked for in its own words.
pub(super) fn unsupported_operation(clause:&str,handled:&[&str])->Option<String>{
    const UNSUPPORTED:[&str;32]=["submit","send","email","mail","delete","remove","erase","rename","move","print","upload","download","publish",
        "post","share","click","press","run","launch","install","login","pay","buy","archive","refresh","reload","restart","navigate","scroll",
        "drag","confirm","overwrite"];
    parts(&without(clause,handled)).into_iter().filter(|(_,protecting)|!protecting).find_map(|(part,_)|{
        let first=part.split_whitespace().map(plain).find(|word|!matches!(word.as_str(),""|"please"|"finally"|"next"|"to"))?;
        UNSUPPORTED.contains(&first.as_str()).then_some(first)
    })
}

#[cfg(test)]
mod tests{
    use super::*;

    #[test]
    fn a_value_is_whole_or_it_is_not_stated(){
        for (clause,value,target) in [
            ("Put amber 9 in the Parcel note field","amber 9","Parcel note"),("Set Parcel note to amber 9.","amber 9","Parcel note"),
            ("Enter \"amber 9 in red\" as the note","amber 9 in red","note"),("Enter K-204 as the Reference","K-204","Reference"),
            ("set Loading bay to South and tick Hold","South","Loading bay"),("Reference: K-204","K-204","Reference"),
            ("Set Reference K-204","K-204","Reference"),("create done.txt with the text copied","copied","done.txt"),
            ("Copy the contents of notes.txt into the note","notes.txt","note"),("Enter 7731 as the Gate code","7731","Gate code"),
        ]{assert!(states_whole(clause,value,target),"{clause} / {value}");}
        for (clause,value,target) in [
            ("Put amber 9 in the Parcel note field","amber","Parcel note"),("Put amber 9 in the Parcel note field","9","Parcel note"),
            ("Set Parcel note to amber 9.","amber","Parcel note"),("Enter \"amber 9 in red\" as the note","amber 9","note"),
            ("Enter K-204 as the Reference","K","Reference"),("Enter 1.25 as the Rate","1","Rate"),
            ("Copy quarterly report.txt into the note","report.txt","note"),("Copy report.txt.bak into the note","report.txt","note"),
        ]{assert!(!states_whole(clause,value,target),"{clause} / {value}");}
    }

    #[test]
    fn unhandled_controls_count_unless_they_are_protected(){
        let handled=["Parcel note","amber 9"];
        assert!(names_unhandled("Put amber 9 in the Parcel note field and tick Hold shipment",&handled,"Hold shipment"));
        assert!(names_unhandled("Put amber 9 in Parcel note, tick Hold shipment and leave Loading bay unchanged",&handled,"Hold shipment"));
        for clause in ["Put amber 9 in the Parcel note field and leave Hold shipment unchanged","Put amber 9 in the Parcel note field",
            "Put amber 9 in Parcel note without changing Loading bay, Hold shipment or the date"]{
            assert!(!names_unhandled(clause,&handled,"Hold shipment"),"{clause}");
        }
        assert!(!names_unhandled("Put amber 9 in the Parcel note field",&handled,"Note"));
    }

    #[test]
    fn extra_operations_are_noticed_only_when_requested(){
        for clause in ["Put amber 9 in Parcel note and submit the form","Put amber 9 in Parcel note, then click Save","Read the status and email it to Asha"]{
            assert!(unsupported_operation(clause,&["Parcel note","amber 9"]).is_some(),"{clause}");
        }
        for clause in ["Put amber 9 in Parcel note without submitting","Put amber 9 in Parcel note and do not submit the form",
            "What is the last email address?","Read the Send status","Set Action to delete"]{
            assert!(unsupported_operation(clause,&["Parcel note","amber 9","Send status","delete"]).is_none(),"{clause}");
        }
    }
}
