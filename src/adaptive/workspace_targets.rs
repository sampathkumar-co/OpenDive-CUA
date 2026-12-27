//! Bind proposed workspace names to exact references in a reviewed clause.
use std::ops::Range;

fn close_quote(c:char)->Option<char>{
    match c{
        '"'|'\''=>Some(c),
        '\u{60}'=>Some(c),
        '“'=>Some('”'),
        '‘'=>Some('’'),
        _=>None,
    }
}

fn boundary_before(text:&str)->bool{
    text.trim_end_matches(['(','[','{']).chars().next_back().is_none_or(char::is_whitespace)
}

fn boundary_after(text:&str)->bool{
    let rest=text.trim_start_matches(['.',',',';',':','!','?',')',']','}']);
    rest.chars().next().is_none_or(char::is_whitespace)
}

fn quoted_references(mut text:&str)->Vec<(Range<usize>,&str)>{
    let mut offset=0;
    let mut out=Vec::new();
    while let Some((start,open_len,end,close_len))=text.char_indices().find_map(|(start,c)|{
        let close=close_quote(c)?;
        if !boundary_before(&text[..start]){return None;}
        let open_len=c.len_utf8();
        let close_len=close.len_utf8();
        let end=text[start+open_len..].match_indices(close)
            .map(|(end,_)|start+open_len+end)
            .find(|&end|boundary_after(&text[end+close_len..]))?;
        Some((start,open_len,end,close_len))
    }){
        let after=end+close_len;
        out.push((offset+start..offset+after,&text[start+open_len..end]));
        text=&text[after..];
        offset+=after;
    }
    out
}

fn bare_mentions(clause:&str,name:&str,quotes:&[(Range<usize>,&str)])->Vec<Range<usize>>{
    clause.match_indices(name).filter_map(|(start,_)|{
        let end=start+name.len();
        (boundary_before(&clause[..start])&&boundary_after(&clause[end..])
            &&!quotes.iter().any(|(span,_)|start<span.end&&span.start<end)).then_some(start..end)
    }).collect()
}

fn overlap(left:&[Range<usize>],right:&[Range<usize>])->bool{
    left.iter().any(|a|right.iter().any(|b|a.start<b.end&&b.start<a.end))
}

pub(super) fn competing_reference(clause:&str,target:&str,inventory:&[String])->bool{
    let quotes=quoted_references(clause);
    let target_spans=bare_mentions(clause,target,&quotes);
    inventory.iter().filter(|name|name.as_str()!=target).any(|name|
        overlap(&target_spans,&bare_mentions(clause,name,&quotes)))
}

// Include the proposed name even when absent, for negative existence and creation.
// Existing names can disambiguate otherwise identical bare references.
pub(super) fn binds(clause:&str,target:&str,inventory:&[String],unique:bool)->bool{
    let quotes=quoted_references(clause);
    let quoted=quotes.iter().any(|(_,value)|*value==target);
    let proposed=bare_mentions(clause,target,&quotes);
    if !quoted&&proposed.is_empty(){return false;}
    for alternative in inventory.iter().filter(|name|name.as_str()!=target){
        let matches=bare_mentions(clause,alternative,&quotes);
        if unique&&(!matches.is_empty()||quotes.iter().any(|(_,value)|*value==alternative)){
            return false;
        }
        if !quoted&&overlap(&proposed,&matches){return false;}
    }
    true
}

#[cfg(test)]
mod tests{
    use super::*;

    fn inventory(names:&[&str])->Vec<String>{
        names.iter().map(|name|name.to_string()).collect()
    }

    #[test]
    fn workspace_names_preserve_punctuation_and_spaces(){
        for (request,target) in [
            ("Could you see whether index.txt?", "index.txt"),
            ("Read index.txt; then summarize.", "index.txt"),
            ("Open “quarterly report.txt”!", "quarterly report.txt"),
            ("Is quarterly report.txt present?", "quarterly report.txt"),
            ("Read \"a,b;v2!.txt\" and report it.", "a,b;v2!.txt"),
            ("Check whether John's index.txt exists.", "John's index.txt"),
            ("Can you read (index.txt)?", "index.txt"),
        ]{
            assert!(binds(request,target,&inventory(&[target]),true),"{request}");
        }
    }

    #[test]
    fn workspace_name_ambiguity_requires_disambiguation(){
        let names=inventory(&["index.txt","index.txt,","old index.txt","second.txt"]);
        assert!(!binds("Read index.txt, please.","index.txt",&names,true));
        assert!(!binds("Read index.txt, please.","index.txt,",&names,true));
        assert!(binds("Read \"index.txt\", please.","index.txt",&names,true));
        assert!(binds("Read “index.txt,” please.","index.txt,",&names,true));
        assert!(!binds("Read index.txt or second.txt.","index.txt",&names,true));
        assert!(!binds("Read \"old index.txt\".","index.txt",&names,true));
        assert!(!binds("Read old index.txt.","index.txt",&names,false));
        assert!(!binds("Read index.txt.bak.","index.txt",&names,true));
        assert!(!binds("Read sub/index.txt.","index.txt",&names,true));
        assert!(!binds("Read index.txt,continued.","index.txt",&names,true));
        assert!(!binds("Read scratch,index.txt.","index.txt",&names,true));
        assert!(!binds("Read scratch(index.txt).","index.txt",&names,true));
        assert!(competing_reference("Exists index.txt,","index.txt",&names));
        assert!(!competing_reference("Read \"index.txt\", please.","index.txt",&names));
    }
}

