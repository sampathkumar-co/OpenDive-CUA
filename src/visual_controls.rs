//! Bounded proposal for flat, rectangular controls with rendered text.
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

// Segment independently of the query. A candidate has a connected flat face
// with a complete rectangular outside edge. Text and unknown icons may form
// holes inside it. Non-flat, clipped and borderless controls are unsupported.
fn discover(w:usize,h:usize,rgb:&[u8])->Result<Vec<RegionInput>>{
    ensure!(w>0&&h>0&&w*h<=crate::visual_delta::MAX_PIXELS&&rgb.len()==w*h*3,"invalid discovery pixels");
    let mut visited=vec![false;w*h];
    let mut queue=Vec::new();
    let mut candidates=Vec::new();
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
        if left==0||top==0||right+1==w||bottom+1==h||
            !(24..=480).contains(&width)||!(18..=128).contains(&height)||
            queue.len()*5<width*height*3{continue;}
        let horizontal=(left..=right).all(|x|color(top*w+x)==color(seed)&&color(bottom*w+x)==color(seed));
        let vertical=(top..=bottom).all(|y|color(y*w+left)==color(seed)&&color(y*w+right)==color(seed));
        if horizontal&&vertical{
            ensure!(candidates.len()<128,"visual candidate budget exceeded");
            candidates.push(RegionInput{x:left as u32,y:top as u32,width:width as u32,height:height as u32});
        }
    }
    Ok(candidates)
}
/// Shape candidates are review-only. Discovery does not use a target label.
pub(crate) fn candidate_inventory(image: &Image) -> Result<Value> {
    let mut regions = discover(image.width as usize, image.height as usize, &decode_capture(image)?)?;
    regions.sort_unstable_by_key(|r| (r.y, r.x, r.width, r.height));
    let candidates: Vec<_> = regions.into_iter().enumerate().map(|(i, r)|
        json!({"id":format!("c{}", i + 1),"region":r})).collect();
    Ok(json!({"image_sha256_base64":format!("{:x}", Sha256::digest(image.png_base64.as_bytes())),
        "width":image.width,"height":image.height,"candidates":candidates,
        "authority":"review_only","input_dispatched":false}))
}

fn contains(outer:RegionInput,inner:RegionInput)->bool{
    inner.x>outer.x && inner.y>outer.y &&
    inner.x+inner.width<outer.x+outer.width && inner.y+inner.height<outer.y+outer.height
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
