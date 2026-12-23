//! Local geometry inventory. Evidence from pixels grants no input authority.
use crate::visual_grounding::RegionInput;
use crate::visual_model::Image;
use anyhow::Result;
use serde::Serialize;
use serde_json::{json,Value};
use sha2::{Digest,Sha256};

const LIMIT: usize = 384;
const SHORTLIST_LIMIT:usize = 16;

#[derive(Clone,Copy,Debug,Eq,PartialEq,Serialize)]
#[serde(rename_all = "snake_case")]
enum Source {
    Surface,
    TextWord,
    TextGroup,
    ContrastEdge,
    QueryText,
}

#[derive(Debug,Serialize)]
struct Candidate {
    region: RegionInput,
    sources: Vec<Source>,
}

fn union(a: RegionInput, b: RegionInput) -> RegionInput {
    let x=a.x.min(b.x);
    let y=a.y.min(b.y);
    RegionInput { x,y,width:(a.x+a.width).max(b.x+b.width)-x,height:(a.y+a.height).max(b.y+b.height)-y }
}

fn nearly_same(a: RegionInput, b: RegionInput) -> bool {
    let w=(a.x+a.width).min(b.x+b.width).saturating_sub(a.x.max(b.x));
    let h=(a.y+a.height).min(b.y+b.height).saturating_sub(a.y.max(b.y));
    let intersect=w*h;
    let total=a.width*a.height+b.width*b.height-intersect;
    intersect*5>=total*4
}

fn fuse(inventory: &mut Vec<Candidate>, regions: impl IntoIterator<Item=RegionInput>, source: Source) -> bool {
    let mut truncated=false;
    for region in regions {
        if let Some(existing)=inventory.iter_mut().find(|candidate| nearly_same(candidate.region,region)) {
            if !existing.sources.contains(&source) {
                existing.sources.push(source);
            }
        } else if inventory.len()<LIMIT {
            inventory.push(Candidate{region,sources:vec![source]});
        } else {
            truncated=true;
        }
    }
    truncated
}

fn contrast_regions(width: usize, height: usize, rgb: &[u8]) -> Vec<RegionInput> {
    let index=|x,y| (y*width+x)*3;
    let contrast=|a: usize,b: usize| {
        (0..3).map(|i|u16::from(rgb[a+i].abs_diff(rgb[b+i]))).sum::<u16>()>=78
    };
    let mut edges=vec![false;width*height];
    for y in 1..height.saturating_sub(1) {
        for x in 1..width.saturating_sub(1) {
            let p=index(x,y);
            edges[y*width+x]=contrast(p,index(x+1,y)) || contrast(p,index(x-1,y))
                || contrast(p,index(x,y+1)) || contrast(p,index(x,y-1));
        }
    }

    let mut found=Vec::new();
    let mut frontier=Vec::new();
    for radius in [1usize,2] {
        let mut unseen=edges.clone();
        for seed in 0..unseen.len() {
            if !unseen[seed] {continue;}
            unseen[seed]=false;
            frontier.clear();
            frontier.push(seed);
            let (mut left,mut right,mut top,mut bottom)=(width,0,height,0);
            let mut cursor=0;
            while cursor<frontier.len() {
                let n=frontier[cursor];
                cursor+=1;
                let (x,y)=(n%width,n/width);
                left=left.min(x);
                right=right.max(x);
                top=top.min(y);
                bottom=bottom.max(y);
                for dy in y.saturating_sub(radius)..=(y+radius).min(height-1) {
                    for dx in x.saturating_sub(radius)..=(x+radius).min(width-1) {
                        let p=dy*width+dx;
                        if unseen[p] {
                            unseen[p]=false;
                            frontier.push(p);
                        }
                    }
                }
            }
            let (w,h)=(right-left+1,bottom-top+1);
            if left<=1 || top<=1 || right+2>=width || bottom+2>=height
                || !(8..=112).contains(&w) || !(8..=80).contains(&h)
                || w>4*h || h>3*w || frontier.len()*12<w*h
            {
                continue;
            }
            let pad=radius+1;
            let x=left.saturating_sub(pad);
            let y=top.saturating_sub(pad);
            let r=(right+1+pad).min(width);
            let b=(bottom+1+pad).min(height);
            found.push(RegionInput{x:x as u32,y:y as u32,width:(r-x) as u32,height:(b-y) as u32});
        }
    }
    // Round-robin rank across regular spatial cells so dense text and toolbars
    // cannot take the entire inventory before other screen regions are seen.
    let cols=width.div_ceil(64);
    let mut counts=vec![0usize;cols*height.div_ceil(64)];
    let mut ranked:Vec<_>=found.into_iter().map(|region| {
        let cell=region.y as usize/64*cols+region.x as usize/64;
        let rank=counts[cell];
        counts[cell]+=1;
        (rank,cell,region)
    }).collect();
    ranked.sort_unstable_by_key(|(rank,cell,r)| (*rank,*cell,r.y,r.x,r.width,r.height));
    ranked.into_iter().map(|entry|entry.2).collect()
}

#[repr(C)]
#[derive(Clone,Copy,Default)]
struct TextRegion {
    line: u32,
    x: u32,
    y: u32,
    w: u32,
    h: u32,
    matching_tokens: u32,
}

fn geometry(words: &[TextRegion], width:u32, height:u32) -> (Vec<RegionInput>,Vec<RegionInput>) {
    let mut singles=Vec::new();
    let mut groups=Vec::new();
    for (i,word) in words.iter().enumerate() {
        let mut region=RegionInput{x:word.x,y:word.y,width:word.w,height:word.h};
        if region.validate(width,height).is_err() {continue;}
        singles.push(region);
        for next in words[i+1..].iter().take(5) {
            if next.line!=word.line || next.x<region.x || next.x>(region.x+region.width)+region.height {
                break;
            }
            let box_=RegionInput{x:next.x,y:next.y,width:next.w,height:next.h};
            if box_.validate(width,height).is_err() {break;}
            region=union(region,box_);
            if region.width>480 {break;}
            groups.push(region);
        }
    }
    (singles,groups)
}

#[cfg(all(windows,feature="visual-ocr"))]
fn recognize(width:u32,height:u32,rgb:&[u8],query:&[&str]) -> (Vec<TextRegion>,&'static str) {
    #[repr(C)]
    struct Token { units:*const u16, length:usize }
    let words:Vec<Vec<u16>>=query.iter().map(|word|word.encode_utf16().collect()).collect();
    let tokens:Vec<Token>=words.iter().map(|word|Token{units:word.as_ptr(),length:word.len()}).collect();
    extern "C" {
        fn od_review_text_regions(data:*const u8,size:usize,w:u32,h:u32,
            tokens:*const Token,token_count:u32,output:*mut TextRegion,cap:u32,count:*mut u32) -> i32;
    }
    let mut pixels=Vec::with_capacity(width as usize*height as usize*4);
    for p in rgb.chunks_exact(3) {
        pixels.extend_from_slice(&[p[2],p[1],p[0],255]);
    }
    let mut records=vec![TextRegion::default();512];
    let mut count=0;
    let status=unsafe {od_review_text_regions(pixels.as_ptr(),pixels.len(),width,height,
        tokens.as_ptr(),tokens.len() as u32,records.as_mut_ptr(),records.len() as u32,&mut count)};
    if status==-2 {return (Vec::new(),"unsupported_rotation");}
    if status<0 || count as usize>records.len() {
        return (Vec::new(),"unavailable");
    }
    records.truncate(count as usize);
    (records,if status==0 {"complete"} else {"truncated"})
}

#[cfg(not(all(windows,feature="visual-ocr")))]
fn recognize(_:u32,_:u32,_:&[u8],_:&[&str]) -> (Vec<TextRegion>,&'static str) {
    (Vec::new(),"unavailable")
}

fn matching_regions(words:&[TextRegion],start:usize,count:usize,w:u32,h:u32)->Vec<RegionInput>{
    if count==0 {return Vec::new();}
    words.windows(count).filter_map(|span|{
        if !span.iter().enumerate().all(|(index,word)|{
            let bit=start+index;
            word.matching_tokens&((1<<bit)|(1<<(bit+8)))!=0
        })
            || !span.windows(2).all(|pair|{
                let (a,b)=(pair[0],pair[1]);
                let overlap=(a.y+a.h).min(b.y+b.h).saturating_sub(a.y.max(b.y));
                a.line==b.line&&b.x>=a.x&&b.x.saturating_sub(a.x+a.w)<=a.h.max(b.h)
                    &&overlap*2>=a.h.min(b.h)
            }) {return None;}
        let region=span.iter().map(|word|RegionInput{x:word.x,y:word.y,width:word.w,height:word.h})
            .reduce(union)?;
        region.validate(w,h).ok()?;
        Some(region)
    }).collect()
}

fn query_matches(words:&[TextRegion],tokens:&[&str],w:u32,h:u32)->(Vec<RegionInput>,usize,&'static str){
    let matches=matching_regions(words,0,tokens.len(),w,h);
    if !matches.is_empty(){
        let count=matches.len();
        return (matches,count,"label");
    }
    let mut start=0;
    if tokens.first().is_some_and(|word|["click","press","select","choose","activate","tap"]
        .iter().any(|verb|word.eq_ignore_ascii_case(verb))){
        start=1;
        for prefix in ["on","the"]{
            if tokens.get(start).is_some_and(|word|word.eq_ignore_ascii_case(prefix)){start+=1;}
        }
    }
    if let Some(relation)=tokens.windows(2).position(|words|words[0].eq_ignore_ascii_case("right")
        && words[1].eq_ignore_ascii_case("of")){
        if relation>start&&relation+2<tokens.len(){
            let targets=matching_regions(words,start,relation-start,w,h);
            let anchors=matching_regions(words,relation+2,tokens.len()-relation-2,w,h);
            let count=targets.len();
            let [anchor]=anchors.as_slice() else {return (Vec::new(),count,"context_unresolved");};
            let selected:Vec<_>=targets.into_iter().filter(|target|{
                let overlap=(target.y+target.height).min(anchor.y+anchor.height)
                    .saturating_sub(target.y.max(anchor.y));
                target.x>=anchor.x+anchor.width&&overlap*2>=target.height.min(anchor.height)
            }).collect();
            let relation=if selected.is_empty(){"context_unresolved"}else{"right_of"};
            return (selected,count,relation);
        }
    }
    let targets=matching_regions(words,start,tokens.len()-start,w,h);
    let count=targets.len();
    (targets,count,if start==0{"label"}else{"action_label"})
}

fn shortlist(inventory:&[Candidate],labels:&[RegionInput])->Vec<Value>{
    if labels.len()>SHORTLIST_LIMIT{return Vec::new();}
    labels.iter().map(|label|{
        let mut surfaces=inventory.iter().enumerate().filter(|(_,candidate)|{
            let shape=candidate.region;
            candidate.sources.contains(&Source::Surface)
                && shape.x<=label.x&&shape.y<=label.y
                && shape.x+shape.width>=label.x+label.width
                && shape.y+shape.height>=label.y+label.height
                && shape.width<=label.width.saturating_mul(4).max(64)
                && shape.height<=label.height.saturating_mul(4).max(32)
        });
        let one=surfaces.next().filter(|_|surfaces.next().is_none());
        match one{
            Some((idx,surface))=>json!({"candidate_id":format!("c{}",idx+1),"region":surface.region,
                "label_region":label,"evidence":"enclosing_surface"}),
            None=>json!({"candidate_id":null,"region":label,"label_region":label,"evidence":"text_anchor_only"}),
        }
    }).collect()
}

pub(crate) fn review(image: &Image) -> Result<Value> {
    review_query(image,None)
}

pub(crate) fn review_query(image:&Image, query:Option<&str>) -> Result<Value> {
    review_with(image,query,recognize)
}

/// The same review of words that a test put into its own picture.
#[cfg(test)]
pub(crate) fn review_words(image:&Image, query:&str, words:&[(u32,&str,RegionInput)]) -> Result<Value> {
    review_with(image,Some(query),|_,_,_,tokens|(words.iter().map(|(line,text,r)|TextRegion{line:*line,x:r.x,y:r.y,w:r.width,h:r.height,
        matching_tokens:tokens.iter().enumerate().map(|(i,token)|if token==text{1<<i}else if token.eq_ignore_ascii_case(text){1<<(i+8)}else{0}).sum()}).collect(),"complete"))
}

/// Whether the one label found is only a part of what is written there: "Invoice"
/// in "Send Invoice". The other word itself is not returned.
fn continues(words:&[TextRegion],label:RegionInput,surface:Option<RegionInput>)->bool{
    let inside=|outer:RegionInput,word:&TextRegion|{
        let (x,y)=(word.x+word.w/2,word.y+word.h/2);
        x>=outer.x&&x<outer.x+outer.width&&y>=outer.y&&y<outer.y+outer.height
    };
    words.iter().filter(|word|!inside(label,word)).any(|word|{
        let overlap=(word.y+word.h).min(label.y+label.height).saturating_sub(word.y.max(label.y));
        let gap=word.x.saturating_sub(label.x+label.width).max(label.x.saturating_sub(word.x+word.w));
        overlap*2>=word.h.min(label.height)&&gap<=word.h.max(label.height)||surface.is_some_and(|surface|inside(surface,word))
    })
}

fn review_with(image:&Image, query:Option<&str>, read:impl Fn(u32,u32,&[u8],&[&str])->(Vec<TextRegion>,&'static str)) -> Result<Value> {
    let start=std::time::Instant::now();
    let tokens:Vec<_>=query.unwrap_or_default().split_whitespace().collect();
    anyhow::ensure!(tokens.len()<=8,"review query token budget");
    let rgb=crate::visual_controls::decode_capture(image)?;
    let decode_us=start.elapsed().as_micros();
    let (words,ocr_status)=read(image.width,image.height,&rgb,&tokens);
    let (singles,groups)=geometry(&words,image.width,image.height);
    let (matches,unfiltered_matches,query_relation)=query_matches(&words,&tokens,image.width,image.height);
    let ocr_us=start.elapsed().as_micros()-decode_us;
    let full=RegionInput{x:0,y:0,width:image.width,height:image.height};
    // Retain global OCR to classify duplicates. Use native pixels around a
    // unique exact label for surrounding geometry, with no execution authority.
    let region=match (&matches[..],ocr_status) {
        ([hit],"complete")=>{
            let x=hit.x.saturating_sub(80);
            let y=hit.y.saturating_sub(56);
            RegionInput{x,y,width:(hit.x+hit.width+80).min(image.width)-x,
                height:(hit.y+hit.height+56).min(image.height)-y}
        }
        _=>full,
    };
    let crop;
    let pixels=if region==full {&rgb[..]} else {
        let start=region.x as usize*3;
        let end=start+region.width as usize*3;
        crop=rgb.chunks_exact(image.width as usize*3).skip(region.y as usize)
            .take(region.height as usize).flat_map(|row|row[start..end].iter().copied()).collect::<Vec<_>>();
        &crop
    };
    let (faces,face_limit)=crate::visual_controls::scan_components(region.width as usize,region.height as usize,pixels,true)?;
    let edges=contrast_regions(region.width as usize,region.height as usize,pixels);
    let reposition=|rect:RegionInput|RegionInput{x:rect.x+region.x,y:rect.y+region.y,..rect};
    let shape_us=start.elapsed().as_micros()-decode_us-ocr_us;
    let mut inventory=Vec::new();
    let match_count=matches.len();
    let truncated=face_limit
        | fuse(&mut inventory,matches.iter().copied(),Source::QueryText)
        | fuse(&mut inventory,faces.into_iter().map(reposition),Source::Surface)
        | fuse(&mut inventory,singles,Source::TextWord)
        | fuse(&mut inventory,edges.into_iter().map(reposition),Source::ContrastEdge)
        | fuse(&mut inventory,groups,Source::TextGroup);
    let short=if ocr_status=="complete"{shortlist(&inventory,&matches)}else{Vec::new()};
    let extended=match (&matches[..],&short[..]){
        ([label],[one])=>continues(&words,*label,(one["evidence"]=="enclosing_surface")
            .then(||serde_json::from_value(one["region"].clone())).transpose()?),
        _=>false,
    };
    let shortlist_status=match (tokens.is_empty(),ocr_status,matches.len(),query_relation){
        (true,_,_,_)=>"no_query",
        (false,"complete",0,"context_unresolved")=>"context_unresolved",
        (false,"complete",0,_)=>"needs_direct_grounding",
        (false,"complete",1,_)=>"one_label_requires_review",
        (false,"complete",_,_)=>"ambiguous_labels",
        _=>"ocr_incomplete",
    };
    let candidates:Vec<_>=inventory.into_iter().enumerate().map(|(i,candidate)|
        json!({"id":format!("c{}",i+1),"region":candidate.region,"sources":candidate.sources})).collect();
    Ok(json!({"image_sha256_base64":format!("{:x}",Sha256::digest(image.png_base64.as_bytes())),
        "width":image.width,"height":image.height,"authority":"review_only","input_dispatched":false,
        "inventory_truncated":truncated||ocr_status=="truncated","ocr_status":ocr_status,
        "query_match_count":match_count,"unfiltered_label_matches":unfiltered_matches,
        "query_relation":query_relation,"label_is_part_of_longer_text":extended,"shortlist_status":shortlist_status,"shortlist":short,
        "shape_region":region,"shape_scope_complete":region==full,
        "candidates":candidates,"timings_us":{"decode":decode_us,"shape":shape_us,"ocr":ocr_us,
        "total":start.elapsed().as_micros()}}))
}

#[test]
fn fusion_keeps_distinct_adjacent_controls_and_merges_sources() {
    let a=RegionInput{x:10,y:20,width:25,height:20};
    let b=RegionInput{x:36,y:20,width:25,height:20};
    let mut inventory=Vec::new();
    assert!(!fuse(&mut inventory,[a,b],Source::Surface));
    assert!(!fuse(&mut inventory,[RegionInput{x:11,..a}],Source::ContrastEdge));
    assert_eq!(inventory.len(),2);
    assert_eq!(inventory[0].sources,vec![Source::Surface,Source::ContrastEdge]);
}

#[test]
fn word_groups_respect_lines_and_control_spacing() {
    let a=TextRegion{line:0,x:10,y:20,w:20,h:10,matching_tokens:0};
    let words=[a,TextRegion{x:32,..a},TextRegion{x:90,..a},TextRegion{x:112,line:1,..a}];
    let (single,group)=geometry(&words,200,100);
    assert_eq!(single.len(),4);
    assert_eq!(group,vec![RegionInput{x:10,y:20,width:42,height:10}]);
}

#[test]
fn query_matching_preserves_duplicates_and_rejects_cross_line_spans() {
    let first=TextRegion{line:0,x:10,y:20,w:20,h:10,matching_tokens:1};
    let second=TextRegion{x:32,matching_tokens:2,..first};
    let duplicate=[first,second,
        TextRegion{line:1,y:45,..first},TextRegion{line:1,y:45,..second}];
    assert_eq!(matching_regions(&duplicate,0,2,100,100),vec![
        RegionInput{x:10,y:20,width:42,height:10},
        RegionInput{x:10,y:45,width:42,height:10}]);
    assert!(matching_regions(&[first,TextRegion{line:1,..second}],0,2,100,100).is_empty());
    assert!(matching_regions(&[first,TextRegion{x:80,..second}],0,2,100,100).is_empty());
}

#[cfg(test)]
#[test]
fn contextual_query_requires_a_unique_anchor_and_keeps_duplicates_visible() {
    let word=|x,y,line,token|TextRegion{x,y,w:20,h:10,line,matching_tokens:1u32<<token};
    let inspect=word(60,15,0,9);
    let second=word(60,45,1,9);
    let south=word(4,45,1,12);
    let lane=word(25,45,1,13);
    let query=["click","inspect","right","of","south","lane"];
    let (selected,count,relation)=query_matches(&[inspect,south,lane,second],&query,100,100);
    assert_eq!((count,relation),(2,"right_of"));
    assert_eq!(selected,vec![RegionInput{x:60,y:45,width:20,height:10}]);
    let (selected,count,relation)=query_matches(&[south,lane,second,
        word(4,70,2,12),word(25,70,2,13)],&query,100,100);
    assert!(selected.is_empty());
    assert_eq!((count,relation),(1,"context_unresolved"));
}
