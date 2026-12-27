//! Bounded visual geometry proposals and strict flat-control OCR routing.
use crate::{engine::Action, visual_grounding::{RegionInput, VisualClickRequest, VisualGroundRequest, VisualSource}, visual_model::{Image, ImageRequest}};
use anyhow::{ensure, Context, Result};
use base64::{engine::general_purpose::STANDARD, Engine as _};
use serde::Deserialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::io::Read;

#[derive(Deserialize)]
#[serde(rename_all="snake_case")]
pub enum Intent { Search, Preferences, Refresh }
impl Intent {
    fn phrases(&self)->[&'static str;2]{
        match self {
            Self::Search=>["Search","Find"],
            Self::Preferences=>["Preferences","Settings"],
            Self::Refresh=>["Refresh","Reload"],
        }
    }
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Goal {
    pub capture:ImageRequest,
    pub intent:Intent,
    pub witness:String,
}

// Decode only the broker's RGB8 PNG with one IDAT chunk and Sub-filter rows.
// No untrusted image format autodetection, disk writes or additional codecs.
pub(crate) fn decode_capture(image:&Image)->Result<Vec<u8>>{
    image.validate()?;
    let png=STANDARD.decode(&image.png_base64)?;
    ensure!(png.len()>=57 && png[24..29]==[8,2,0,0,0] && &png[37..41]==b"IDAT","unexpected capture encoding");
    let len=u32::from_be_bytes(png[33..37].try_into()?) as usize;
    ensure!(45+len+12==png.len() && &png[49+len..53+len]==b"IEND","unexpected PNG chunk layout");
    let stride=image.width as usize*3;
    let count=(stride+1)*image.height as usize;
    let mut raw=Vec::with_capacity(count);
    flate2::read::ZlibDecoder::new(&png[41..41+len]).take((count+1)as u64).read_to_end(&mut raw)?;
    ensure!(raw.len()==count,"capture decompression length mismatch");
    let mut rgb=Vec::with_capacity(stride*image.height as usize);
    for scanline in raw.chunks_exact_mut(stride+1){
        ensure!(scanline[0]==1,"unexpected PNG filter");
        let row=&mut scanline[1..];
        for i in 3..row.len(){row[i]=row[i].wrapping_add(row[i-3]);}
        rgb.extend_from_slice(row);
    }
    Ok(rgb)
}

// Walk each exact-color component once. Existing click-capable callers still
// require the original complete rectangular face.
fn discover(w: usize, h: usize, rgb: &[u8]) -> Result<Vec<RegionInput>> {
    Ok(scan_components(w, h, rgb, false)?.0)
}

pub(crate) fn scan_components(
    w: usize,
    h: usize,
    rgb: &[u8],
    review: bool,
) -> Result<(Vec<RegionInput>, bool)> {
    ensure!(w>0&&h>0&&w*h<=crate::visual_delta::MAX_PIXELS&&rgb.len()==w*h*3,"invalid discovery pixels");
    let mut visited=vec![false;w*h];
    let mut queue=Vec::new();
    let mut faces=Vec::new();
    let mut glyphs=Vec::new();
    let color=|n:usize|&rgb[n*3..n*3+3];
    for seed in 0..w*h{
        if visited[seed]{continue;}
        queue.clear();
        queue.push(seed);
        visited[seed]=true;
        let (mut left,mut top,mut right,mut bottom)=(w,h,0,0);
        let mut i=0;
        while i<queue.len(){
            let n=queue[i];
            i+=1;
            let (x,y)=(n%w,n/w);
            left=left.min(x); right=right.max(x);
            top=top.min(y); bottom=bottom.max(y);
            let neighbors=[
                (x>0).then(||n-1),(x+1<w).then_some(n+1),
                (y>0).then(||n-w),(y+1<h).then_some(n+w)
            ];
            for neighbor in neighbors.into_iter().flatten(){
                if !visited[neighbor]&&color(seed)==color(neighbor){
                    visited[neighbor]=true;
                    queue.push(neighbor);
                }
            }
        }
        let (width,height)=(right-left+1,bottom-top+1);
        if left==0||top==0||right+1==w||bottom+1==h {
            continue;
        }
        let region=RegionInput{x:left as u32,y:top as u32,width:width as u32,height:height as u32};
        let area=width*height;
        if (24..=480).contains(&width) && (18..=128).contains(&height) && queue.len()*5>=area*3 {
            let horizontal=(left..=right).all(|x|color(top*w+x)==color(seed)&&color(bottom*w+x)==color(seed));
            let vertical=(top..=bottom).all(|y|color(y*w+left)==color(seed)&&color(y*w+right)==color(seed));
            if horizontal && vertical {
                if !review {
                    ensure!(faces.len()<128,"visual candidate budget exceeded");
                }
                faces.push(region);
                continue;
            }
        }
        if !review {
            continue;
        }
        if (16..=480).contains(&width) && (16..=128).contains(&height)
            && queue.len() >= 2*(width+height)-8
            && rounded_face(w, region, &queue)
        {
            faces.push(region);
            continue;
        }
        // A compact high-contrast connected mark can be a borderless icon.
        // Geometry alone cannot distinguish it from text or decoration.
        if (16..=64).contains(&width) && (16..=64).contains(&height)
            && width <= 2*height && height <= 2*width
            && queue.len()*10>=area && queue.len()*5<=area*4
            && [(left+right)/2+top*w-w, (left+right)/2+bottom*w+w,
                left-1+(top+bottom)/2*w, right+1+(top+bottom)/2*w]
                .into_iter().filter(|&sample| color(seed).iter().zip(color(sample))
                    .map(|(a,b)| usize::from(a.abs_diff(*b))).sum::<usize>()>=144).count()>=3
        {
            glyphs.push(region);
        }
    }
    if !review {
        return Ok((faces, false));
    }

    // Prioritize complete faces and keep the outer boundary of a close
    // fill/outline pair. Nested controls with appreciable padding survive.
    faces.sort_unstable_by_key(|r| (std::cmp::Reverse(r.width*r.height), r.y, r.x));
    let mut inventory=Vec::new();
    for face in faces {
        if !inventory.iter().any(|outer: &RegionInput| near_contained(*outer, face)) {
            inventory.push(face);
            if inventory.len()==129 {
                inventory.truncate(128);
                return Ok((inventory, true));
            }
        }
    }
    glyphs.sort_unstable_by_key(|r| (std::cmp::Reverse(r.width.min(r.height)), r.y, r.x));
    for glyph in glyphs {
        if inventory.iter().any(|outer| contains(*outer, glyph) || near_contained(*outer, glyph)) {
            continue;
        }
        if inventory.len()==128 {
            return Ok((inventory, true));
        }
        inventory.push(glyph);
    }
    Ok((inventory, false))
}

fn near_contained(outer: RegionInput, inner: RegionInput) -> bool {
    inner.x>=outer.x && inner.y>=outer.y
        && inner.x+inner.width<=outer.x+outer.width && inner.y+inner.height<=outer.y+outer.height
        && u64::from(inner.width)*u64::from(inner.height)*5 >= u64::from(outer.width)*u64::from(outer.height)*4
}

fn rounded_face(stride: usize, region: RegionInput, pixels: &[usize]) -> bool {
    let (width,height)=(region.width as usize,region.height as usize);
    let mut rows=vec![(width,0);height];
    let mut columns=vec![(height,0);width];
    for &pixel in pixels {
        let (x,y)=(pixel%stride-region.x as usize,pixel/stride-region.y as usize);
        let row=&mut rows[y];
        *row=(row.0.min(x),row.1.max(x));
        let column=&mut columns[x];
        *column=(column.0.min(y),column.1.max(y));
    }
    fn symmetric_spans(spans: &[(usize,usize)], cross: usize) -> bool {
        let tolerance=(cross/30).max(2);
        let middle=spans.len()/2;
        let centered=spans.iter().all(|&(start,end)| start<=end && (start+end).abs_diff(cross-1)<=tolerance);
        let almost_full=|&(start,end): &(usize,usize)| end-start+1+tolerance>=cross;
        let tapers=spans.windows(2).enumerate().all(|(i,pair)| {
            let a=pair[0].1-pair[0].0;
            let b=pair[1].1-pair[1].0;
            if i<middle { b+tolerance>=a } else { a+tolerance>=b }
        });
        centered && almost_full(&spans[middle]) && tapers
    }
    symmetric_spans(&rows,width) && symmetric_spans(&columns,height)
}

/// Shape candidates are review-only. Discovery does not use a target label.
pub(crate) fn candidate_inventory(image: &Image) -> Result<Value> {
    let (mut regions, truncated) = scan_components(image.width as usize, image.height as usize, &decode_capture(image)?, true)?;
    regions.sort_unstable_by_key(|r| (r.y, r.x, r.width, r.height));
    let candidates: Vec<_> = regions.into_iter().enumerate().map(|(i, r)|
        json!({"id":format!("c{}", i + 1),"region":r})).collect();
    Ok(json!({"image_sha256_base64":format!("{:x}", Sha256::digest(image.png_base64.as_bytes())),
        "width":image.width,"height":image.height,"candidates":candidates,"inventory_truncated":truncated,
        "authority":"review_only","input_dispatched":false}))
}

fn contains(outer:RegionInput,inner:RegionInput)->bool{
    inner.x>outer.x && inner.y>outer.y &&
    inner.x+inner.width<outer.x+outer.width && inner.y+inner.height<outer.y+outer.height
}

#[cfg(any(windows,test))]
fn associated_target(controls:&[RegionInput],labels:&[RegionInput],anchor:Option<RegionInput>)->Option<RegionInput>{
    let mut matched=None;
    for label in labels {
        let mut faces=controls.iter().filter(|face| contains(**face,*label));
        let face=*faces.next()?;
        if faces.next().is_some(){return None;}
        if let Some(anchor)=anchor {
            let row=anchor.y+anchor.height/2;
            if anchor.x+anchor.width>face.x || row<face.y || row>=face.y+face.height {continue;}
        }
        // Even labels in one region can represent distinct overlapping controls.
        if matched.replace(face).is_some(){return None;}
    }
    matched
}

#[cfg(windows)]
pub(crate) fn review_spatial_label(
    frame:&crate::visual_model::PerceptionFrame,query:&str,anchor:Option<&str>,
    execute:&mut impl FnMut(&Action)->Result<Value>,
)->Result<Value>{
    let mut requests=Vec::new();
    for label in std::iter::once(query).chain(anchor) {
        let request=VisualGroundRequest{window:frame.window.clone(),process_created:frame.process_created,
            query:label.into(),native_target:None,region:None};
        request.validate()?;
        requests.push(request);
    }
    let expected= requests.len();
    let mut observation=execute(&Action::DesktopVisualGroundBatch{requests})?;
    ensure!(observation["verified"]==true&&observation["input_dispatched"]==false&&
        observation["capture_count"]==1,"unverified hybrid OCR batch");
    let rows=observation.get_mut("results").and_then(Value::as_array_mut).context("missing hybrid OCR rows")?;
    ensure!(rows.len()==expected,"hybrid OCR row count differs");
    for row in rows.iter(){
        ensure!(row["verified"]==true&&row["input_dispatched"]==false&&
            row["whole_frame_examined"]==true&&row["frame_sha256_base64"]==frame.digest&&
            row["source"]==json!(frame.source),"hybrid labels and boundaries belong to different frames");
    }
    let bounds=|row:&mut Value|->Result<Vec<RegionInput>>{
        let regions:Vec<RegionInput>=serde_json::from_value(row["candidates"].take())?;
        for region in &regions {region.validate(frame.source.width,frame.source.height)?;}
        Ok(regions)
    };
    let labels=bounds(&mut rows[0])?;
    let anchor_bounds=if anchor.is_some(){
        let values=bounds(&mut rows[1])?;
        let [one]=values.as_slice() else {
            return frame.review(json!({"proposal":{"status":"uncertain"},
                "reason":"row label absent or ambiguous","candidate_frame_box":null}),"local_hybrid");
        };
        Some(*one)
    }else{None};
    let controls=discover(frame.image.width as usize,frame.image.height as usize,&decode_capture(&frame.image)?)?;
    let target=associated_target(&controls,&labels,anchor_bounds);
    frame.review(json!({"proposal":{"status":if target.is_some(){"target"}else if labels.is_empty(){"not_found"}else{"uncertain"}},
        "candidate_frame_box":target,"detected_controls":controls.len(),"observed_labels":labels.len(),
        "row_anchor":anchor_bounds,"relation":anchor.map(|_|"right_of_in_same_row"),
        "global_uniqueness_verified":false}),"local_hybrid")
}

#[test]
fn associates_only_one_same_row_control_and_abstains_on_unknown_geometry(){
    let a=RegionInput{x:120,y:30,width:70,height:25};
    let b=RegionInput{x:120,y:72,width:70,height:25};
    let c=RegionInput{x:210,y:30,width:60,height:25};
    let word=|x,y|RegionInput{x,y,width:22,height:10};
    let row=RegionInput{x:12,y:36,width:38,height:12};
    assert_eq!(associated_target(&[a,b],&[word(130,36),word(130,80)],Some(row)),Some(a));
    assert_eq!(associated_target(&[a,b],&[word(130,36),word(130,80)],None),None);
    assert_eq!(associated_target(&[a,c],&[word(130,36),word(222,36)],Some(row)),None);
    // A second visible label with no detected boundary cannot be discarded.
    assert_eq!(associated_target(&[a],&[word(130,36),word(130,80)],Some(row)),None);
}

impl Goal{
    pub fn run(&self,mut execute:impl FnMut(&Action)->Result<Value>)->Result<Value>{
        ensure!(self.capture.region.is_none(),"visual control goal requires a whole window");
        self.capture.validate()?;
        let request=|query:&str|VisualGroundRequest{
            window:self.capture.window.clone(),process_created:self.capture.process_created,
            query:query.into(),native_target:None,region:None,
        };
        request(&self.witness).validate()?;
        let phrases=self.intent.phrases();
        ensure!(!phrases.contains(&self.witness.as_str()),"identity and outcome must differ");
        let mut observation=execute(&Action::DesktopVisualModelImage{request:self.capture.clone()})?;
        let source:VisualSource=serde_json::from_value(observation["source"].clone())?;
        let image:Image=serde_json::from_value(observation.get_mut("image").context("capture missing")?.take())?;
        ensure!((source.width,source.height)==(image.width,image.height),"whole frame dimensions changed");
        let digest=format!("{:x}",Sha256::digest(image.png_base64.as_bytes()));
        let candidates=discover(image.width as usize,image.height as usize,&decode_capture(&image)?)?;
        ensure!(!candidates.is_empty(),"no supported visual control found");
        let mut labels=Vec::new();
        for phrase in phrases{
            let o=execute(&Action::DesktopVisualGround{request:request(phrase)})?;
            ensure!(o["verified"]==true&&o["input_dispatched"]==false&&o["whole_frame_examined"]==true&&
                o["source"]==observation["source"]&&o["frame_sha256_base64"].as_str()==Some(&digest),
                "visual control OCR frame changed");
            let boxes:Vec<RegionInput>=serde_json::from_value(o["candidates"].clone())?;
            for label in boxes{label.validate(source.width,source.height)?;labels.push(label);}
        }
        let [label]=labels.as_slice() else{anyhow::bail!("visual control identity absent or ambiguous")};
        let matches:Vec<_>=candidates.iter().filter(|c|contains(**c,*label)).collect();
        let [target]=matches.as_slice() else{anyhow::bail!("visual control boundary absent or ambiguous")};
        let click=VisualClickRequest{foreground_pointer:false,window:self.capture.window.clone(),
            process_created:self.capture.process_created,source,frame_sha256_base64:digest,target:**target,
            witness:self.witness.clone()};
        click.validate()?;
        let result=execute(&Action::DesktopVisualClick{request:click})?;
        ensure!(result["verified"]==true&&result["visible_witness_verified"]==true&&result["input_dispatched"]==true,
            "visual control outcome uncertain");
        Ok(json!({"verified":true,"route":"G4","candidate_count":candidates.len(),
            "matched_label_count":1,"task_outcome_verified":false,"result":result}))
    }
}

#[test]
fn discover_rectangles_with_unknown_marks(){
    let(w,h)=(200,120);
    let mut bgra=vec![255;w*h*4];
    for (left,top,color) in [(31,19,44),(103,62,93)]{
        for y in top..top+28{for x in left..left+60{
            let offset=(y*w+x)*4;
            bgra[offset..offset+3].fill(color);
        }}
        bgra[((top+6)*w+left+7)*4..((top+6)*w+left+7)*4+3].fill(0);
    }
    let image=crate::visual_model::encode(w as u32,h as u32,&bgra).unwrap();
    let boxes=discover(w,h,&decode_capture(&image).unwrap()).unwrap();
    assert_eq!(boxes,vec![RegionInput{x:31,y:19,width:60,height:28},RegionInput{x:103,y:62,width:60,height:28}]);
    assert!(contains(boxes[0],RegionInput{x:40,y:24,width:20,height:16}));
    assert!(!contains(boxes[0],RegionInput{x:28,y:24,width:20,height:16}));
}


#[test]
fn review_detects_outlined_round_button_and_borderless_mark() {
    let (width,height)=(240,120);
    let mut rgb=vec![238;width*height*3];
    let mut pixel=|x,y,value| {
        let offset=(y*width+x)*3;
        rgb[offset..offset+3].fill(value);
    };
    // Different colors for the outline and face. The interior is not a
    // second click target. The arrow has no surrounding control chrome.
    let inside=|x: usize,y: usize,w: usize,h: usize,r: usize| {
        let dx=r.saturating_sub(x.min(w-1-x));
        let dy=r.saturating_sub(y.min(h-1-y));
        dx*dx+dy*dy<=r*r
    };
    for y in 0..40 {
        for x in 0..88 {
            if inside(x,y,88,40,9) {
                let inner=(2..86).contains(&x) && (2..38).contains(&y)
                    && inside(x-2,y-2,84,36,7);
                pixel(x+22,y+17,if inner {91} else {32});
            }
        }
    }
    for y in 0..28 {
        let tip=y.min(27-y);
        for x in 0..(13+tip) {
            if x>=10 || (10..18).contains(&y) {
                pixel(x+150,y+61,38);
            }
        }
    }
    let (review,truncated)=scan_components(width,height,&rgb,true).unwrap();
    assert!(!truncated);
    assert_eq!(review,vec![
        RegionInput{x:22,y:17,width:88,height:40},
        RegionInput{x:150,y:61,width:26,height:28},
    ]);
    assert!(discover(width,height,&rgb).unwrap().is_empty());
}

#[test]
fn review_keeps_separate_round_controls_with_same_color() {
    let (width,height)=(150,80);
    let mut rgb=vec![240;width*height*3];
    for cx in [40_i32,96] {
        for y in 12_i32..=48 {
            for x in cx-18..=cx+18 {
                if (x-cx).pow(2)+(y-30).pow(2)<=18_i32.pow(2) {
                    let offset=(y as usize*width+x as usize)*3;
                    rgb[offset..offset+3].fill(24);
                }
            }
        }
    }
    let (review,truncated)=scan_components(width,height,&rgb,true).unwrap();
    assert!(!truncated);
    assert_eq!(review,vec![
        RegionInput{x:22,y:12,width:37,height:37},
        RegionInput{x:78,y:12,width:37,height:37},
    ]);
}
