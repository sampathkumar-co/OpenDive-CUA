//! Local geometry inventory. Evidence from pixels grants no input authority.
use crate::visual_grounding::RegionInput;
use crate::visual_model::Image;
use anyhow::Result;
use serde::Serialize;
use serde_json::{json,Value};
use sha2::{Digest,Sha256};

const LIMIT: usize = 384;

#[derive(Clone,Copy,Debug,Eq,PartialEq,Serialize)]
#[serde(rename_all = "snake_case")]
enum Source {
    Surface,
    TextWord,
    TextGroup,
    ContrastEdge,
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
fn recognize(width:u32,height:u32,rgb:&[u8]) -> (Vec<TextRegion>,&'static str) {
    extern "C" {
        fn od_review_text_regions(data:*const u8,size:usize,w:u32,h:u32,
            output:*mut TextRegion,cap:u32,count:*mut u32) -> i32;
    }
    let mut pixels=Vec::with_capacity(width as usize*height as usize*4);
    for p in rgb.chunks_exact(3) {
        pixels.extend_from_slice(&[p[2],p[1],p[0],255]);
    }
    let mut records=vec![TextRegion::default();512];
    let mut count=0;
    let status=unsafe {od_review_text_regions(pixels.as_ptr(),pixels.len(),width,height,
        records.as_mut_ptr(),records.len() as u32,&mut count)};
    if status<0 || count as usize>records.len() {
        return (Vec::new(),"unavailable");
    }
    records.truncate(count as usize);
    (records,if status==0 {"complete"} else {"truncated"})
}

#[cfg(not(all(windows,feature="visual-ocr")))]
fn recognize(_:u32,_:u32,_:&[u8]) -> (Vec<TextRegion>,&'static str) {
    (Vec::new(),"unavailable")
}

pub(crate) fn review(image: &Image) -> Result<Value> {
    let start=std::time::Instant::now();
    let rgb=crate::visual_controls::decode_capture(image)?;
    let decode_us=start.elapsed().as_micros();
    let (faces,face_limit)=crate::visual_controls::scan_components(image.width as usize,image.height as usize,&rgb,true)?;
    let edges=contrast_regions(image.width as usize,image.height as usize,&rgb);
    let shape_us=start.elapsed().as_micros()-decode_us;
    let (words,ocr_status)=recognize(image.width,image.height,&rgb);
    let (singles,groups)=geometry(&words,image.width,image.height);
    let ocr_us=start.elapsed().as_micros()-decode_us-shape_us;
    let mut inventory=Vec::new();
    let truncated=face_limit
        | fuse(&mut inventory,faces,Source::Surface)
        | fuse(&mut inventory,singles,Source::TextWord)
        | fuse(&mut inventory,edges,Source::ContrastEdge)
        | fuse(&mut inventory,groups,Source::TextGroup);
    let candidates:Vec<_>=inventory.into_iter().enumerate().map(|(i,candidate)|
        json!({"id":format!("c{}",i+1),"region":candidate.region,"sources":candidate.sources})).collect();
    Ok(json!({"image_sha256_base64":format!("{:x}",Sha256::digest(image.png_base64.as_bytes())),
        "width":image.width,"height":image.height,"authority":"review_only","input_dispatched":false,
        "inventory_truncated":truncated||ocr_status=="truncated","ocr_status":ocr_status,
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
    let a=TextRegion{line:0,x:10,y:20,w:20,h:10};
    let words=[a,TextRegion{x:32,..a},TextRegion{x:90,..a},TextRegion{x:112,line:1,..a}];
    let (single,group)=geometry(&words,200,100);
    assert_eq!(single.len(),4);
    assert_eq!(group,vec![RegionInput{x:10,y:20,width:42,height:10}]);
}
