//! Bounded one-shot multimodal grounding. The model proposes; it cannot
//! execute, grant permissions, or assert that a task succeeded.
use anyhow::{ensure,Result};
use base64::{Engine as _,engine::general_purpose::STANDARD};
use serde::{Serialize,Deserialize};
use serde_json::{json,Value};
use crate::{semantic::{Window,Snapshot},visual_grounding::RegionInput,visual_delta::{Region,MAX_PIXELS}};
pub const DEFAULT_MODEL:&str="gpt-6.2-sol";
/// What a picture may weigh on its way to a model.
const MAX_PNG:usize=320*1024;
/// What it may weigh on this computer. A window full of photos is far above the other limit.
const MAX_LOCAL_PNG:usize=5*1024*1024;
#[derive(Debug,Clone,PartialEq,Eq,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ImageRequest{pub window:Window,pub process_created:u64,#[serde(default,skip_serializing_if="Option::is_none")]pub region:Option<RegionInput>}
impl ImageRequest{
    pub fn validate(&self)->Result<()>{
        Snapshot{windows:vec![self.window.clone()],truncated:false}.validate()?;
        ensure!(self.process_created>0,"invalid visual image identity");
        if let Some(r)=self.region{r.validate(4096,4096)?;}Ok(())
    }
}
#[derive(Debug,Clone,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Image{pub width:u32,pub height:u32,pub png_base64:String}
impl Image{
    pub fn validate(&self)->Result<()>{
        ensure!(self.width>0&&self.height>0&&self.width<=4096&&self.height<=4096&&u64::from(self.width)*u64::from(self.height)<=MAX_PIXELS as u64,"invalid model image dimensions");
        ensure!(self.png_base64.len()<=MAX_LOCAL_PNG.div_ceil(3)*4,"image budget");
        let b=STANDARD.decode(&self.png_base64)?;
        ensure!(b.len()>=33&&b.len()<=MAX_LOCAL_PNG&&&b[..8]==b"\x89PNG\r\n\x1a\n"&&&b[12..16]==b"IHDR"&&b[16..20]==self.width.to_be_bytes()&&b[20..24]==self.height.to_be_bytes(),"invalid model PNG");
        Ok(())
    }
    /// Small enough to be sent, also.
    pub fn sendable(&self)->Result<()>{
        self.validate()?;
        ensure!(self.png_base64.len()<=MAX_PNG.div_ceil(3)*4,"model image exceeds transfer budget; request a smaller approved region");
        Ok(())
    }
}
/// Encode an actual lossless RGB PNG without disk I/O, using existing
/// locked compression dependencies. Sub filter is efficient for UI areas.
/// Fail closed if the image does not fit the existing worker IPC budget.
pub fn encode(w:u32,h:u32,bgra:&[u8])->Result<Image>{
    use std::io::Write;
    ensure!(w>0&&h>0&&w<=4096&&h<=4096&&u64::from(w)*u64::from(h)<=MAX_PIXELS as u64,"image dimensions");
    ensure!(bgra.len()==w as usize*h as usize*4,"image byte length");
    let row_bytes=w as usize*3+1;
    let mut raw=vec![0;row_bytes*h as usize];
    for (row,filtered) in bgra.chunks_exact(w as usize*4).zip(raw.chunks_exact_mut(row_bytes)){
        filtered[0]=1; // PNG Sub filter
        let mut previous=[0u8;3];
        for (pixel,output) in row.chunks_exact(4).zip(filtered[1..].chunks_exact_mut(3)){
            let rgb=[pixel[2],pixel[1],pixel[0]];
            for i in 0..3{
                output[i]=rgb[i].wrapping_sub(previous[i]);
            }
            previous=rgb;
        }
    }
    let mut z=flate2::write::ZlibEncoder::new(Vec::new(),flate2::Compression::fast());
    z.write_all(&raw)?;let compressed=z.finish()?;
    let mut png=b"\x89PNG\r\n\x1a\n".to_vec();
    fn chunk(p:&mut Vec<u8>,kind:&[u8;4],data:&[u8]){
        p.extend_from_slice(&(data.len() as u32).to_be_bytes());p.extend_from_slice(kind);p.extend_from_slice(data);
        let mut crc=crc32fast::Hasher::new();crc.update(kind);crc.update(data);p.extend_from_slice(&crc.finalize().to_be_bytes());
    }
    let mut header=Vec::new();header.extend_from_slice(&w.to_be_bytes());header.extend_from_slice(&h.to_be_bytes());header.extend_from_slice(&[8,2,0,0,0]);
    chunk(&mut png,b"IHDR",&header);chunk(&mut png,b"IDAT",&compressed);chunk(&mut png,b"IEND",&[]);
    ensure!(png.len()<=MAX_LOCAL_PNG,"image exceeds the budget of this computer; request a smaller approved region");
    Ok(Image{width:w,height:h,png_base64:STANDARD.encode(png)})
}
#[derive(Debug,Clone,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GroundRequest{pub capture:ImageRequest,pub query:String}
impl GroundRequest{
    pub fn validate(&self)->Result<()>{self.capture.validate()?;validate_query(&self.query)}
}
pub(crate) fn validate_query(q:&str)->Result<()>{
    ensure!(!q.trim().is_empty()&&q.len()<=1024&&!q.chars().any(char::is_control),"invalid visual model query");Ok(())
}
/// Common frame identity for local and remote perception. A successful
/// binding authorizes neither transmission nor execution.
pub struct PerceptionFrame {
    pub source: crate::visual_grounding::VisualSource,
    pub window: Window,
    pub process_created: u64,
    pub region: RegionInput,
    pub image: Image,
    pub digest: String,
}
impl PerceptionFrame {
    pub fn from_capture(req:&ImageRequest, mut captured:Value)->Result<Self>{
        use anyhow::Context;
        use sha2::{Digest,Sha256};
        req.validate()?;
        ensure!(captured["verified"]==true && captured["input_dispatched"]==false,"unverified perception capture");
        let source:crate::visual_grounding::VisualSource=serde_json::from_value(captured["source"].take())?;
        let region:RegionInput=serde_json::from_value(captured["observed_region"].take())?;
        let image:Image=serde_json::from_value(captured.get_mut("image").context("missing model image")?.take())?;
        image.validate()?;
        region.validate(source.width,source.height)?;
        let full=RegionInput{x:0,y:0,width:source.width,height:source.height};
        ensure!(region==req.region.unwrap_or(full)&&(region.width,region.height)==(image.width,image.height),"perception capture geometry mismatch");
        let digest=format!("{:x}",Sha256::digest(image.png_base64.as_bytes()));
        Ok(Self{source,window:req.window.clone(),process_created:req.process_created,region,image,digest})
    }

    pub fn review(&self, mut provider_result:Value, kind:&str)->Result<Value>{
        let obj=provider_result.as_object_mut().ok_or_else(||anyhow::anyhow!("invalid perception result envelope"))?;
        obj.insert("authorization".into(),json!("proposal_only"));
        for field in ["input_dispatched","executable_target","task_outcome_verified"]{
            obj.insert(field.into(),json!(false));
        }
        obj.insert("perception".into(),json!({"version":1,"provider_kind":kind,
            "source":self.source,"window":self.window,"process_created":self.process_created,"observed_region":self.region,"image_sha256_base64":self.digest,
            "authority":"review_only","input_dispatched":false,"task_outcome_verified":false}));
        Ok(provider_result)
    }
}

#[cfg(any(windows,test))]
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct VisionAcceptance {
    pub review_id:String,
    pub frame_sha256_base64:String,
    pub target:RegionInput,
    pub witness:String,
}

#[cfg(any(windows,test))]
pub(crate) struct PendingVisionClick {
    source:crate::visual_grounding::VisualSource,
    window:Window,
    process_created:u64,
    digest:String,
    review_id:String,
    target:RegionInput,
    ready:std::time::Instant,
}

#[cfg(any(windows,test))]
impl PendingVisionClick {
    pub(crate) fn from_review(frame:&PerceptionFrame,review:&mut Value,local:bool,
        ready:std::time::Instant)->Result<Option<Self>>{
        ensure!(review["authorization"]=="proposal_only"&&review["executable_target"]==false&&
            review["input_dispatched"]==false&&review["perception"]["image_sha256_base64"]==frame.digest,
            "unbound visual review");
        let full=RegionInput{x:0,y:0,width:frame.source.width,height:frame.source.height};
        ensure!(frame.region==full,"visual acceptance requires the complete frame");
        if review["proposal"]["status"]!="target" {return Ok(None);}
        let target=if local{
            // The local adapter's typed status and checked point mapping
            // exclude raw GUI points and detector-only output.
            if review["candidate_frame_point"].is_null(){return Ok(None);}
            let [x,y]:[u32;2]=serde_json::from_value(review["candidate_frame_point"].clone())?;
            let (Some(left),Some(top))=(x.checked_sub(1),y.checked_sub(1)) else{return Ok(None)};
            RegionInput{x:left,y:top,width:2,height:2}
        }else{
            let proposal:Proposal=serde_json::from_value(review["proposal"].clone())?;
            ensure!(proposal.identity.is_some(),"target missing identity");
            let Some(r)=proposal.map(frame.region)? else{return Ok(None)};
            let bounds=RegionInput{x:r.x,y:r.y,width:r.width,height:r.height};
            ensure!(review["candidate_frame_box"]==json!(bounds),"review box projection mismatch");
            bounds
        };
        Self::issue(frame,review,target,ready)
    }

    #[cfg(windows)]
    pub(crate) fn from_hybrid(frame:&PerceptionFrame,review:&mut Value,ready:std::time::Instant)
        ->Result<Option<Self>>{
        ensure!(review["authorization"]=="proposal_only"&&review["input_dispatched"]==false&&
            review["perception"]["provider_kind"]=="local_hybrid"&&
            review["perception"]["image_sha256_base64"]==frame.digest&&frame.region.x==0&&
            frame.region.y==0&&frame.region.width==frame.source.width&&frame.region.height==frame.source.height,
            "unbound hybrid review");
        if review["proposal"]["status"]!="target"{return Ok(None);}
        let target=serde_json::from_value(review["candidate_frame_box"].clone())?;
        Self::issue(frame,review,target,ready)
    }

    fn issue(frame:&PerceptionFrame,review:&mut Value,target:RegionInput,ready:std::time::Instant)
        ->Result<Option<Self>>{
        if target.validate(frame.source.width,frame.source.height).is_err()||target.width<2||target.height<2{
            return Ok(None);
        }
        // Correlates acceptance with this issuance even when the window pixels,
        // target geometry and query are identical to a previous review.
        use std::sync::atomic::{AtomicU64, Ordering};
        static NEXT_REVIEW: AtomicU64 = AtomicU64::new(1);
        let issued = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)?.as_nanos();
        let review_id = format!("{:x}-{:x}-{:x}", std::process::id(), issued,
            NEXT_REVIEW.fetch_add(1, Ordering::Relaxed));
        review["acceptance_candidate"]=json!({"review_id":review_id,"frame_sha256_base64":frame.digest,"target":target,
            "authority":"proposal_only","expires_in_ms":20000});
        Ok(Some(Self{source:frame.source,window:frame.window.clone(),
            process_created:frame.process_created,digest:frame.digest.clone(),review_id,target,ready}))
    }

    pub(crate) fn accept(self,approval:VisionAcceptance,now:std::time::Instant)
        ->Result<crate::visual_grounding::VisualClickRequest>{
        ensure!(now.saturating_duration_since(self.ready)<=std::time::Duration::from_secs(20),
            "visual review expired");
        ensure!(approval.review_id==self.review_id&&approval.frame_sha256_base64==self.digest&&approval.target==self.target,
            "visual acceptance does not match the reviewed frame and target");
        let request=crate::visual_grounding::VisualClickRequest{foreground_pointer:false,window:self.window,
            process_created:self.process_created,source:self.source,frame_sha256_base64:self.digest,
            target:self.target,witness:approval.witness};
        request.validate()?;
        Ok(request)
    }
}

#[cfg(windows)]
pub(crate) struct VerifiedReviewClick(());

#[cfg(windows)]
pub(crate) fn execute_review_click(
    pending:PendingVisionClick,approval:VisionAcceptance,execute:&mut impl FnMut(&crate::engine::Action)->Result<Value>,
)->Result<(Value,VerifiedReviewClick)>{
    let request=pending.accept(approval,std::time::Instant::now())?;
    let result=execute(&crate::engine::Action::DesktopVisualClick{request})?;
    ensure!(result["verified"]==true&&result["input_dispatched"]==true&&result["visible_witness_verified"]==true,
        "accepted visual click outcome uncertain");
    Ok((result,VerifiedReviewClick(())))
}

pub(crate) const REVIEW_CACHE_TTL:std::time::Duration=std::time::Duration::from_secs(2);

/// One short-lived provider review. Matching requires a new approved capture;
/// the cache never stores pixels or authorizes transmission or input.
#[cfg(any(windows,test))]
#[derive(Default)]
pub(crate) struct ReviewCache(Option<CachedReview>);

#[cfg(any(windows,test))]
#[derive(PartialEq,Eq)]
struct ReviewIdentity {
    capture:ImageRequest,
    query:String,
    source:crate::visual_grounding::VisualSource,
    digest:String,
}

#[cfg(any(windows,test))]
struct CachedReview {
    identity:ReviewIdentity,
    ready:std::time::Instant,
    value:Value,
}

#[cfg(any(windows,test))]
impl ReviewIdentity {
    fn from_capture(request:&GroundRequest,frame:&PerceptionFrame)->Self{
        Self{capture:request.capture.clone(),query:request.query.clone(),
            source:frame.source,digest:frame.digest.clone()}
    }
}

#[cfg(any(windows,test))]
impl ReviewCache {
    pub(crate) fn clear(&mut self){self.0=None;}

    pub(crate) fn get(&mut self,request:&GroundRequest,frame:&PerceptionFrame,
        now:std::time::Instant)->Result<Option<Value>>{
        let Some(entry)=self.0.take() else{return Ok(None)};
        let age=now.saturating_duration_since(entry.ready);
        if age>REVIEW_CACHE_TTL||entry.identity!=ReviewIdentity::from_capture(request,frame){
            return Ok(None);
        }
        let mut value=entry.value.clone();
        for name in ["inference_us","response_headers_us","first_text_delta_us","input_tokens","output_tokens"]{
            value[name]=Value::Null;
        }
        value["prior_transmitted_sha256_base64"]=value["transmitted_sha256_base64"].take();
        value["review_provider_was_fallback"]=value["fallback_used"].take();
        value["inference_calls"]=json!(0);
        value["transmitted_this_request"]=json!(false);
        value["cache_hit"]=json!(true);
        value["review_age_us"]=json!(age.as_micros());
        value["transport"]=json!("session_review_cache");
        let review=frame.review(value,"remote_cached_review")?;
        self.0=Some(entry);
        Ok(Some(review))
    }

    pub(crate) fn store(&mut self,request:&GroundRequest,frame:&PerceptionFrame,
        now:std::time::Instant,value:&Value){
        self.0=None;
        if matches!(value["proposal"]["status"].as_str(),Some("target"|"not_found")){
            self.0=Some(CachedReview{identity:ReviewIdentity::from_capture(request,frame),
                ready:now,value:value.clone()});
        }
    }
}

#[derive(Debug,Clone,Serialize,Deserialize)]
#[serde(rename_all="snake_case")]
pub enum Status{Target,#[serde(alias="absent")]NotFound,Ambiguous,Uncertain}
#[derive(Debug,Clone,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Proposal{
    pub status:Status,
    #[serde(rename="box")] pub bounds:Option<[u32;4]>,
    #[serde(default,skip_serializing_if="Option::is_none")] pub identity:Option<String>,
}
impl Proposal{
    pub fn validate(&self)->Result<()>{
        if let Some(identity)=&self.identity{
            ensure!(matches!(self.status,Status::Target)&&!identity.trim().is_empty()&&identity.len()<=256&&
                !identity.chars().any(char::is_control),"invalid visual identity description");
        }
        match (&self.status,self.bounds){
            (Status::Target,Some([x,y,r,b]))=>ensure!(x<r&&y<b&&r<=1000&&b<=1000,"invalid model target box"),
            (Status::Target,None)=>anyhow::bail!("missing model target box"),
            (_,None)=>{},
            (_,Some(_))=>anyhow::bail!("non-target response contains box"),
        }Ok(())
    }
    pub fn map(&self,region:RegionInput)->Result<Option<Region>>{
        self.validate()?;region.validate(4096,4096)?;
        Ok(self.bounds.map(|[x,y,r,b]|{
            let l=region.x+x*region.width/1000;let t=region.y+y*region.height/1000;
            let right=region.x+(r*region.width).div_ceil(1000);let bottom=region.y+(b*region.height).div_ceil(1000);
            Region{x:l,y:t,width:right-l,height:bottom-t}
        }))
    }
}
pub fn parse_response(v:&Value)->Result<Proposal>{
    ensure!(v["status"]=="completed","model response incomplete");
    let output=v["output"].as_array().ok_or_else(||anyhow::anyhow!("missing model output"))?;
    let mut result=None;
    for item in output{
        if item["type"]=="reasoning"{continue;}
        ensure!(item["type"]=="message"&&item["role"]=="assistant","unexpected model output");
        for c in item["content"].as_array().ok_or_else(||anyhow::anyhow!("missing model content"))?{
            ensure!(c["type"]=="output_text"&&result.is_none(),"model refused or returned multiple outputs");
            let t=c["text"].as_str().ok_or_else(||anyhow::anyhow!("missing model text"))?;
            ensure!(t.len()<=2048,"model proposal too large");
            let p:Proposal=serde_json::from_str(t).map_err(|_|anyhow::anyhow!("invalid model proposal JSON"))?;
            p.validate()?;result=Some(p);
        }
    }
    result.ok_or_else(||anyhow::anyhow!("no model proposal"))
}
#[cfg(test)]
mod tests{
    use super::*;
    #[test]fn image_payload_and_proposal_contract(){
        let image=encode(16,16,&[255;1024]).unwrap();image.validate().unwrap();
        // A window full of photos: usable on this computer, too big to be sent.
        let mut seed=7u32;let noise:Vec<u8>=(0..900*700*4).map(|_|{seed=seed.wrapping_mul(1664525).wrapping_add(1013904223);(seed>>24) as u8}).collect();
        let photo=encode(900,700,&noise).unwrap();photo.validate().unwrap();assert!(photo.sendable().is_err()&&image.sendable().is_ok());
        let fixture=|t:&str|json!({"status":"completed","output":[{"type":"message","role":"assistant","content":[{"type":"output_text","text":t}]}]});
        let p=parse_response(&fixture(r#"{"status":"target","box":[100,200,300,400]}"#)).unwrap();
        assert_eq!(p.map(RegionInput{x:100,y:50,width:200,height:100}).unwrap(),Some(Region{x:120,y:70,width:40,height:20}));
        for bad in [r#"{"status":"target","box":[100,200,1001,400]}"#,r#"{"status":"target","box":null}"#,r#"{"status":"ambiguous","box":[0,0,100,100]}"#,r#"{"status":"target","box":[0,0,1,1],"action":"click"}"#]{assert!(parse_response(&fixture(bad)).is_err());}
        assert!(parse_response(&json!({"status":"incomplete"})).is_err());
        assert!(parse_response(&json!({"status":"completed","output":[{"type":"function_call"}]})).is_err());
        println!("G4_MODEL_CONTRACT verified=true live_inference=false qualification=false");
    }
}

#[derive(Debug,Clone,PartialEq,Eq,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FrameSource{pub x:i32,pub y:i32,pub width:u32,pub height:u32}
impl FrameSource{
    pub fn full_region(&self)->Result<RegionInput>{
        ensure!(u64::from(self.width)*u64::from(self.height)<=MAX_PIXELS as u64,"visual frame exceeds pixel budget");
        let r=RegionInput{x:0,y:0,width:self.width,height:self.height};r.validate(4096,4096)?;Ok(r)
    }
}

#[test]
fn perception_binding_refuses_extent_and_keeps_provider_review_only(){
    let req=ImageRequest{
        window:Window{handle:9,pid:11,name:"Canvas".into(),class:"Fixture".into()},
        process_created:12,region:None,
    };
    let image=encode(8,8,&[255;8*8*4]).unwrap();
    let capture=json!({"verified":true,"input_dispatched":false,
        "source":{"x":-4,"y":16,"width":8,"height":8},
        "observed_region":{"x":0,"y":0,"width":8,"height":8},"image":image});
    let f=PerceptionFrame::from_capture(&req,capture.clone()).unwrap();
    let reply=f.review(json!({"provider_value":1,"perception":{"authority":"execute"}}),"local").unwrap();
    assert_eq!(reply["perception"]["authority"],"review_only");
    assert_eq!(reply["perception"]["source"]["x"],-4);
    assert_eq!(reply["perception"]["window"]["handle"],9);
    assert_eq!(reply["perception"]["process_created"],12);
    assert_eq!(reply["executable_target"],false);
    assert_eq!(reply["perception"]["image_sha256_base64"],f.digest);
    let mut bad=capture.clone();bad["observed_region"]["x"]=json!(1);
    assert!(PerceptionFrame::from_capture(&req,bad).is_err());
    let mut bad=capture;bad["input_dispatched"]=json!(true);
    assert!(PerceptionFrame::from_capture(&req,bad).is_err());
}

#[cfg(test)]
#[test]
fn remote_review_requires_fresh_matching_scope_and_does_not_extend_ttl(){
    use std::time::{Duration,Instant};
    let image=encode(8,8,&[255;256]).unwrap();
    let window=Window{handle:1,pid:2,class:"Owned".into(),name:"Preview".into()};
    let mut request=GroundRequest{
        capture:ImageRequest{window:window.clone(),process_created:3,region:None},
        query:"Expand preview".into(),
    };
    let mut frame=PerceptionFrame{source:crate::visual_grounding::VisualSource{x:12,y:24,width:8,height:8},
        window,process_created:3,region:RegionInput{x:0,y:0,width:8,height:8},image,digest:"owned-preview".into()};
    let review=frame.review(json!({"proposal":{"status":"target","box":[0,0,500,500],"identity":"Expand preview"},
        "inference_us":671000,"input_tokens":400,"output_tokens":17}),"authorized_remote").unwrap();
    let mut cache=ReviewCache::default();
    let then=Instant::now();
    cache.store(&request,&frame,then,&review);
    let reused=cache.get(&request,&frame,then+Duration::from_millis(1200)).unwrap().unwrap();
    assert_eq!(reused["authorization"],"proposal_only");
    assert_eq!(reused["input_dispatched"],false);
    assert_eq!(reused["executable_target"],false);
    assert_eq!(reused["transmitted_this_request"],false);
    assert_eq!(reused["inference_calls"],0);
    assert!(reused["inference_us"].is_null()&&reused["input_tokens"].is_null());
    assert!(cache.get(&request,&frame,then+Duration::from_millis(2001)).unwrap().is_none());

    cache.store(&request,&frame,then,&review);
    frame.source.x+=1;
    assert!(cache.get(&request,&frame,then).unwrap().is_none());
    cache.store(&request,&frame,then,&review);
    frame.digest.push('2');
    assert!(cache.get(&request,&frame,then).unwrap().is_none());
    cache.store(&request,&frame,then,&review);
    request.query.push_str(" pane");
    assert!(cache.get(&request,&frame,then).unwrap().is_none());

    cache.store(&request,&frame,then,&review);
    cache.clear();
    assert!(cache.get(&request,&frame,then).unwrap().is_none());
    cache.store(&request,&frame,then,&json!({"proposal":{"status":"uncertain"}}));
    assert!(cache.get(&request,&frame,then).unwrap().is_none());
}

#[cfg(test)]
mod acceptance_tests {
    use super::*;
    use crate::visual_grounding::VisualSource;
    use std::time::{Duration,Instant};

    fn frame()->PerceptionFrame{
        PerceptionFrame{
            source:VisualSource{x:-1920,y:180,width:100,height:60},
            window:Window{handle:1,pid:2,class:"Owned".into(),name:"Canvas".into()},
            process_created:3,region:RegionInput{x:0,y:0,width:100,height:60},
            image:encode(100,60,&vec![255;100*60*4]).unwrap(),digest:"a".repeat(64),
        }
    }
    fn review(frame:&PerceptionFrame)->Value{
        frame.review(json!({"candidate_frame_box":{"x":20,"y":12,"width":30,"height":24},
            "proposal":{"status":"target","identity":"stacked squares","box":[200,200,500,600]}}),
            "authorized_remote").unwrap()
    }
    #[test]
    fn previous_acceptance_cannot_authorize_an_identical_later_review(){
        let frame=frame();
        let now=std::time::Instant::now();
        let mut first=review(&frame);
        let _first=PendingVisionClick::from_review(&frame,&mut first,false,now).unwrap().unwrap();
        let old=approval(&frame,&first);
        let mut second=review(&frame);
        let pending=PendingVisionClick::from_review(&frame,&mut second,false,now).unwrap().unwrap();
        assert_ne!(first["acceptance_candidate"]["review_id"],second["acceptance_candidate"]["review_id"]);
        assert!(pending.accept(old,now).is_err());
    }

    fn approval(frame:&PerceptionFrame,review:&Value)->VisionAcceptance{
        VisionAcceptance{review_id:review["acceptance_candidate"]["review_id"].as_str().unwrap().into(),
            frame_sha256_base64:frame.digest.clone(),
            target:serde_json::from_value(review["acceptance_candidate"]["target"].clone()).unwrap(),
            witness:"Panel opened".into()}
    }

    #[test]
    fn reviewed_box_maps_to_exact_requested_click_with_no_execution_authority(){
        let frame=frame();
        let mut review=review(&frame);
        let now=Instant::now();
        let pending=PendingVisionClick::from_review(&frame,&mut review,false,now).unwrap().unwrap();
        assert_eq!(review["executable_target"],false);
        assert_eq!(review["acceptance_candidate"]["authority"],"proposal_only");
        let request=pending.accept(approval(&frame,&review),now).unwrap();
        assert_eq!(request.point(),(-1885,204));
        assert_eq!(request.window,frame.window);
        assert!(!request.foreground_pointer);
    }

    #[test]
    fn stale_edited_crop_and_mismatched_projection_are_rejected(){
        let mut frame=frame();
        let now=Instant::now();
        for mutation in ["digest","coordinate","expired"]{
            let mut review=review(&frame);
            let pending=PendingVisionClick::from_review(&frame,&mut review,false,now).unwrap().unwrap();
            let mut approval=approval(&frame,&review);
            let mut time=now;
            match mutation{
                "digest"=>approval.frame_sha256_base64="b".repeat(64),
                "coordinate"=>approval.target.x+=1,
                _=>time+=Duration::from_secs(21),
            }
            assert!(pending.accept(approval,time).is_err(),"{mutation}");
        }
        let mut wrong=review(&frame);
        wrong["candidate_frame_box"]["x"]=json!(21);
        assert!(PendingVisionClick::from_review(&frame,&mut wrong,false,now).is_err());
        frame.region.width=99;
        let mut cropped=review(&frame);
        assert!(PendingVisionClick::from_review(&frame,&mut cropped,false,now).is_err());
    }

    #[test]
    fn only_semantic_targets_offer_acceptance(){
        let frame=frame();
        let now=Instant::now();
        for proposal in [json!({"status":"ambiguous"}),json!({"status":"not_found"}),json!({"xy":[40,21]}),Value::Null]{
            let mut invalid=frame.review(json!({"proposal":proposal,"candidate_frame_point":[40,21]}),"local").unwrap();
            assert!(PendingVisionClick::from_review(&frame,&mut invalid,true,now).unwrap().is_none());
        }
        let mut local=frame.review(json!({"proposal":{"status":"target"},"candidate_frame_point":[40,21]}),"local").unwrap();
        let pending=PendingVisionClick::from_review(&frame,&mut local,true,now).unwrap().unwrap();
        assert_eq!(pending.accept(approval(&frame,&local),now).unwrap().point(),(-1880,201));
    }
}
