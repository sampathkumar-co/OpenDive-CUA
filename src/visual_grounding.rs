//! Observation-only exact visual text grounding. No input dispatch, model
//! assertions of success, or permission escalation. Coordinates are proposals.
use anyhow::{ensure,Result};
use serde::{Deserialize,Serialize};
use crate::visual_delta::Region;

#[derive(Debug,Clone,Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Word{pub text:String,pub bounds:RegionInput}
#[derive(Debug,Clone,Copy,PartialEq,Eq,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RegionInput{pub x:u32,pub y:u32,pub width:u32,pub height:u32}
impl RegionInput{
    pub fn validate(&self,w:u32,h:u32)->Result<()>{
        ensure!(self.width>0&&self.height>0&&self.x.checked_add(self.width).is_some_and(|r|r<=w)&&self.y.checked_add(self.height).is_some_and(|b|b<=h),"visual box outside frame");Ok(())
    }
}
#[derive(Debug,Clone,Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Line{pub words:Vec<Word>}
#[derive(Debug,Serialize)]
pub struct Grounding{
    pub status:&'static str,
    pub candidates:Vec<Region>,
    pub authorization:&'static str,
    pub input_dispatched:bool,
    pub observation_only:bool,
}
#[cfg(any(all(windows,feature="visual-ocr"),test))]
pub(crate) fn extend_ocr_observation(primary:&mut Grounding, secondary:Grounding) {
    // First lock corroborated occurrences to their primary boxes, then
    // append every distinct second-pass occurrence. Never discard primary
    // evidence or merge separate alternate detections with one another.
    let primary_count=primary.candidates.len();
    let mut corroborated=vec![false;primary_count];
    for candidate in secondary.candidates {
        let same=primary.candidates[..primary_count].iter().enumerate().find(|(i, prior)| {
            if corroborated[*i] { return false; }
            let w=(prior.x+prior.width).min(candidate.x+candidate.width).saturating_sub(prior.x.max(candidate.x));
            let h=(prior.y+prior.height).min(candidate.y+candidate.height).saturating_sub(prior.y.max(candidate.y));
            let overlap=u64::from(w)*u64::from(h);
            let combined=u64::from(prior.width)*u64::from(prior.height)
                +u64::from(candidate.width)*u64::from(candidate.height)-overlap;
            overlap*2>=combined
        });
        if let Some((i,_))=same { corroborated[i]=true; }
        else { primary.candidates.push(candidate); }
    }
    primary.status=match primary.candidates.len(){
        0=>"not_found_in_observed_text",1=>"unique_proposal_requires_review",_=>"ambiguous",
    };
}

#[derive(Debug,Clone,PartialEq,Eq,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub struct VisualGroundRequest{
    pub window:crate::semantic::Window,pub process_created:u64,pub query:String,
    #[serde(default,skip_serializing_if="Option::is_none")]
    pub native_target:Option<crate::semantic::UiaTarget>,
    #[serde(default,skip_serializing_if="Option::is_none")]
    pub region:Option<RegionInput>,
}
impl VisualGroundRequest{
    pub fn validate(&self)->Result<()>{
        crate::semantic::Snapshot{windows:vec![self.window.clone()],truncated:false}.validate()?;
        ensure!(self.process_created>0&&valid_text(&self.query)&&(1..=8).contains(&self.query.split_whitespace().count()),"invalid visual grounding request");
        if let Some(region)=&self.region{region.validate(4096,4096)?;}
        if let Some(t)=&self.native_target{
            t.validate()?;
            ensure!(t.root==self.window&&t.process_created==self.process_created&&t.hosted.is_none()&&t.tree_path.is_some(),"visual/native scope mismatch");
        }
        Ok(())
    }
}
pub(crate) fn validate_ground_batch(requests:&[VisualGroundRequest])->Result<()>{
    ensure!((1..=4).contains(&requests.len()),"visual ground batch size");
    let scope=&requests[0];
    for request in requests{
        request.validate()?;
        ensure!(request.window==scope.window&&request.process_created==scope.process_created
            &&request.region.is_none(),"visual ground batch requires one complete window");
    }
    Ok(())
}
/// WinRT OCR reports bounding rectangles in a deskewed coordinate space.
/// Rotate clockwise about the observed crop center to recover source pixels.
/// Never clip an out-of-frame proposal into an apparently executable target.
pub fn ocr_box_to_frame(b:Region,crop:RegionInput,degrees:f64)->Result<Region>{
    crop.validate(4096,4096)?;
    ensure!(degrees.is_finite()&&degrees.abs()<=360.0,"invalid OCR text angle");
    let right=b.x.checked_add(b.width).ok_or_else(||anyhow::anyhow!("OCR box overflow"))?;
    let bottom=b.y.checked_add(b.height).ok_or_else(||anyhow::anyhow!("OCR box overflow"))?;
    ensure!(b.width>0&&b.height>0&&b.x>=crop.x&&b.y>=crop.y&&right<=crop.x+crop.width&&bottom<=crop.y+crop.height,"OCR box outside observed crop");
    if degrees==0.0{return Ok(b);}
    let (sin,cos)=degrees.to_radians().sin_cos();
    let cx=f64::from(crop.x)+f64::from(crop.width)/2.0;
    let cy=f64::from(crop.y)+f64::from(crop.height)/2.0;
    let mut left=f64::INFINITY;let mut top=f64::INFINITY;
    let mut max_x=f64::NEG_INFINITY;let mut max_y=f64::NEG_INFINITY;
    for (x,y) in [(b.x,b.y),(right,b.y),(b.x,bottom),(right,bottom)]{
        let dx=f64::from(x)-cx;let dy=f64::from(y)-cy;
        let x=cx+cos*dx-sin*dy;let y=cy+sin*dx+cos*dy;
        left=left.min(x);top=top.min(y);max_x=max_x.max(x);max_y=max_y.max(y);
    }
    // Snap only numerical noise at integer boundaries, never actual pixels.
    let snap=|v:f64|if (v-v.round()).abs()<1e-9{v.round()}else{v};
    let left=snap(left).floor();let top=snap(top).floor();
    let right=snap(max_x).ceil();let bottom=snap(max_y).ceil();
    ensure!(left>=f64::from(crop.x)&&top>=f64::from(crop.y)&&right<=f64::from(crop.x+crop.width)&&bottom<=f64::from(crop.y+crop.height)&&right>left&&bottom>top,"rotated OCR box outside observed crop");
    Ok(Region{x:left as u32,y:top as u32,width:(right-left) as u32,height:(bottom-top) as u32})
}
#[cfg(test)]
#[test]fn ocr_rotation_uses_crop_center_and_rejects_out_of_scope(){
    let c=RegionInput{x:100,y:200,width:200,height:200};
    let b=Region{x:130,y:250,width:40,height:20};
    assert_eq!(ocr_box_to_frame(b,c,0.0).unwrap(),b);
    assert_eq!(ocr_box_to_frame(b,c,90.0).unwrap(),Region{x:230,y:230,width:20,height:40});
    assert_eq!(ocr_box_to_frame(b,c,-90.0).unwrap(),Region{x:150,y:330,width:20,height:40});
    let a=ocr_box_to_frame(b,c,10.0).unwrap();
    assert!(a.x>130&&a.y<250&&a.width>=40&&a.height>=20);
    assert!(ocr_box_to_frame(b,c,f64::NAN).is_err());
    assert!(ocr_box_to_frame(Region{x:100,y:200,width:10,height:10},c,45.0).is_err());
}
fn valid_text(s:&str)->bool{!s.is_empty()&&s.len()<=256&&!s.chars().any(char::is_control)}
// No fuzzy execution, case folding or cross-line concatenation. Exact word
// sequences produce boxes; duplicate labels remain ambiguous. Large gaps
// between words are not silently joined into a target phrase.
pub fn ground_text(w:u32,h:u32,lines:&[Line],query:&str)->Result<Grounding>{
    ensure!(w>0&&h>0&&w<=4096&&h<=4096&&u64::from(w)*u64::from(h)<=crate::visual_delta::MAX_PIXELS as u64,"invalid visual frame");
    ensure!(valid_text(query)&&lines.len()<=128,"invalid visual query or line budget");
    let q:Vec<_>=query.split_whitespace().collect();
    ensure!(!q.is_empty()&&q.len()<=8,"invalid phrase length");
    let mut candidates=Vec::new();let mut total=0usize;
    for line in lines{
        total=total.checked_add(line.words.len()).ok_or_else(||anyhow::anyhow!("word budget overflow"))?;
        ensure!(total<=2048,"word budget exceeded");
        for word in &line.words{ensure!(valid_text(&word.text)&&word.text.split_whitespace().count()==1,"invalid recognized word");word.bounds.validate(w,h)?;}
        for span in line.words.windows(q.len()){
            if !span.iter().zip(&q).all(|(a,b)|a.text==*b){continue;}
            if !span.windows(2).all(|p|{
                let a=p[0].bounds;let b=p[1].bounds;
                let overlap=(a.y+a.height).min(b.y+b.height).saturating_sub(a.y.max(b.y));
                b.x>=a.x&&b.x.saturating_sub(a.x+a.width)<=a.height.max(b.height)&&overlap*2>=a.height.min(b.height)
            }){continue;}
            let x=span.iter().map(|p|p.bounds.x).min().unwrap();
            let y=span.iter().map(|p|p.bounds.y).min().unwrap();
            let right=span.iter().map(|p|p.bounds.x+p.bounds.width).max().unwrap();
            let bottom=span.iter().map(|p|p.bounds.y+p.bounds.height).max().unwrap();
            ensure!(candidates.len()<64,"visual candidate budget exceeded");
            candidates.push(Region{x,y,width:right-x,height:bottom-y});
        }
    }
    Ok(Grounding{status:match candidates.len(){0=>"not_found_in_observed_text",1=>"unique_proposal_requires_review",_=>"ambiguous"},candidates,authorization:"proposal_only",input_dispatched:false,observation_only:true})
}
#[cfg(test)]
mod tests{
    use super::*;
    fn word(text:&str,x:u32,y:u32)->Word{Word{text:text.into(),bounds:RegionInput{x,y,width:40,height:20}}}
    #[test]fn exact_phrase_ambiguity_missing_and_gap(){
        let mut lines=vec![Line{words:vec![word("Export",20,30),word("PDF",65,30)]}];
        let v=ground_text(640,360,&lines,"Export PDF").unwrap();
        assert_eq!(v.status,"unique_proposal_requires_review");assert_eq!(v.candidates,vec![Region{x:20,y:30,width:85,height:20}]);
        assert!(!v.input_dispatched);
        lines.push(lines[0].clone());assert_eq!(ground_text(640,360,&lines,"Export PDF").unwrap().status,"ambiguous");
        assert!(ground_text(640,360,&lines,"export PDF").unwrap().candidates.is_empty());
        lines.truncate(1);lines[0].words[1].bounds.x=200;
        assert!(ground_text(640,360,&lines,"Export PDF").unwrap().candidates.is_empty());
        lines[0].words[1].bounds.x=u32::MAX;assert!(ground_text(640,360,&lines,"PDF").is_err());
    }
    #[test]fn generated_geometry_transfer(){
        // Tests only geometry of recognized word inputs, not OCR accuracy.
        for i in 0..200u32{
            let x=(i*71)%1400;let y=(i*97)%900;
            let l=Line{words:vec![word("Open",x,y),word("Document",x+45,y)]};
            let v=ground_text(1920,1080,&[l],"Open Document").unwrap();
            assert_eq!(v.candidates,vec![Region{x,y,width:85,height:20}]);
        }
        println!("G4_GROUNDING_GEOMETRY cases=200 qualification=false ocr_measured=false");
    }
}


/// Resolve a visual phrase against an explicitly approved finite set of
/// native identities. This is observation only, not a coordinate action.
#[derive(Debug,Clone,PartialEq,Eq,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub struct VisualResolveRequest{
    pub window:crate::semantic::Window,pub process_created:u64,pub query:String,
    pub targets:Vec<crate::semantic::UiaTarget>,
}
impl VisualResolveRequest{
    pub fn validate(&self)->Result<()>{
        VisualGroundRequest{window:self.window.clone(),process_created:self.process_created,query:self.query.clone(),native_target:None,region:None}.validate()?;
        ensure!((2..=8).contains(&self.targets.len()),"visual candidate budget");
        let mut ids=std::collections::HashSet::new();
        for t in &self.targets{
            t.validate()?;
            ensure!(t.root==self.window&&t.process_created==self.process_created&&t.hosted.is_none()&&t.tree_path.is_some(),"visual candidate outside scope");
            ensure!(ids.insert(t.runtime.clone()),"duplicate visual candidate identity");
        }
        Ok(())
    }
}


/// Exact physical window bounds observed with the approved frame.
#[derive(Debug,Clone,Copy,PartialEq,Eq,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub struct VisualSource{pub x:i32,pub y:i32,pub width:u32,pub height:u32}
#[derive(Debug,Clone,PartialEq,Eq,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub struct VisualClickRequest{
    /// Explicit one-action opt-in. The cursor must already be on the center.
    #[serde(default,skip_serializing_if="std::ops::Not::not")]
    pub foreground_pointer:bool,
    pub window:crate::semantic::Window,pub process_created:u64,
    pub source:VisualSource,pub frame_sha256_base64:String,
    pub target:RegionInput,pub witness:String,
}
impl VisualClickRequest{
    pub fn validate(&self)->Result<()>{
        VisualGroundRequest{window:self.window.clone(),process_created:self.process_created,query:self.witness.clone(),native_target:None,region:None}.validate()?;
        let s=self.source;
        ensure!(s.width>0&&s.height>0&&s.width<=4096&&s.height<=4096&&u64::from(s.width)*u64::from(s.height)<=crate::visual_delta::MAX_PIXELS as u64,"invalid click frame dimensions");
        ensure!((-131072..=131072).contains(&s.x)&&(-131072..=131072).contains(&s.y),"invalid click frame origin");
        self.target.validate(s.width,s.height)?;
        ensure!(self.target.width>=2&&self.target.height>=2,"visual target too small");
        ensure!(self.frame_sha256_base64.len()==64&&self.frame_sha256_base64.bytes().all(|b|b.is_ascii_digit()||(b'a'..=b'f').contains(&b)),"invalid approved frame digest");
        Ok(())
    }
    pub fn point(&self)->(i32,i32){
        (self.source.x+(self.target.x+self.target.width/2) as i32,self.source.y+(self.target.y+self.target.height/2) as i32)
    }
}
/// One click at a place that was just seen, without a promise of what follows. `near` is
/// the target with its surroundings, which must still look exactly as it did.
#[derive(Debug,Clone,PartialEq,Eq,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub struct VisualPressRequest{
    pub window:crate::semantic::Window,pub process_created:u64,
    pub source:VisualSource,pub target:RegionInput,pub near:RegionInput,pub near_sha256_base64:String,
}
impl VisualPressRequest{
    fn click(&self)->VisualClickRequest{VisualClickRequest{foreground_pointer:false,window:self.window.clone(),process_created:self.process_created,source:self.source,
        frame_sha256_base64:self.near_sha256_base64.clone(),target:self.target,witness:"none".into()}}
    pub fn validate(&self)->Result<()>{
        self.click().validate()?;self.near.validate(self.source.width,self.source.height)?;
        ensure!(self.near.x<=self.target.x&&self.near.y<=self.target.y&&self.near.x+self.near.width>=self.target.x+self.target.width
            &&self.near.y+self.near.height>=self.target.y+self.target.height,"the surroundings do not hold the target");
        Ok(())
    }
    pub fn point(&self)->(i32,i32){self.click().point()}
}
#[cfg(test)]
#[test]fn visual_click_contract_rejects_invalid_frame_or_witness(){
    let mut req=VisualClickRequest{foreground_pointer:false,window:crate::semantic::Window{handle:1,pid:2,name:"Canvas".into(),class:"Fixture".into()},process_created:3,source:VisualSource{x:-200,y:50,width:640,height:480},frame_sha256_base64:"a".repeat(64),target:RegionInput{x:20,y:40,width:100,height:50},witness:"Completed".into()};
    assert!(req.validate().is_ok());assert_eq!(req.point(),(-130,115));
    req.target.x=640;assert!(req.validate().is_err());req.target.x=20;
    req.frame_sha256_base64="bad".into();assert!(req.validate().is_err());req.frame_sha256_base64="a".repeat(64);
    req.witness="".into();assert!(req.validate().is_err());
}

/// Bounded vertical wheel action on an explicitly approved client surface.
/// No focus transfer, global cursor movement, or arbitrary key injection.
#[derive(Debug,Clone,PartialEq,Eq,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub struct VisualScrollRequest{
    pub surface:VisualClickRequest,
    pub detents:i32,
}
impl VisualScrollRequest{
    pub fn validate(&self)->Result<()>{
        self.surface.validate()?;
        ensure!((-3..=3).contains(&self.detents)&&self.detents!=0,"visual scroll requires one to three signed detents");
        Ok(())
    }
}
#[cfg(test)]
#[test]fn visual_scroll_contract_bounds_direction_and_scope(){
    let mut r=VisualScrollRequest{surface:VisualClickRequest{foreground_pointer:false,window:crate::semantic::Window{handle:1,pid:2,name:"Canvas".into(),class:"Fixture".into()},process_created:3,source:VisualSource{x:-200,y:50,width:640,height:480},frame_sha256_base64:"a".repeat(64),target:RegionInput{x:20,y:40,width:100,height:50},witness:"Next page".into()},detents:1};
    for n in [-3,-2,-1,1,2,3]{r.detents=n;assert!(r.validate().is_ok());}
    for n in [i32::MIN,-4,0,4,i32::MAX]{r.detents=n;assert!(r.validate().is_err());}
    r.detents=1;r.surface.target.x=640;assert!(r.validate().is_err());
}

/// An explicitly approved same-client drag, with both endpoints bound to one frame.
/// No cross-window drops, physical cursor injection or implicit permission reuse.
#[derive(Debug,Clone,PartialEq,Eq,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub struct VisualDragRequest{
    pub surface:VisualClickRequest,
    pub destination:RegionInput,
}
impl VisualDragRequest{
    pub fn validate(&self)->Result<()>{
        self.surface.validate()?;
        let s=self.surface.source;
        ensure!(!self.surface.foreground_pointer,"foreground drag is unsupported");
        self.destination.validate(s.width,s.height)?;
        ensure!(self.destination.width>=2&&self.destination.height>=2,"visual drag destination too small");
        let (x,y)=self.surface.point();let (ex,ey)=self.end_point();
        ensure!((x-ex).abs().max((y-ey).abs())>=8,"visual drag endpoints too close");
        Ok(())
    }
    pub fn end_point(&self)->(i32,i32){
        (self.surface.source.x+(self.destination.x+self.destination.width/2) as i32,self.surface.source.y+(self.destination.y+self.destination.height/2) as i32)
    }
}
#[cfg(test)]
#[test]fn visual_drag_contract_bounds_both_endpoints(){
    let mut r=VisualDragRequest{surface:VisualClickRequest{foreground_pointer:false,window:crate::semantic::Window{handle:1,pid:2,name:"Canvas".into(),class:"Fixture".into()},process_created:3,source:VisualSource{x:-200,y:50,width:640,height:480},frame_sha256_base64:"a".repeat(64),target:RegionInput{x:20,y:40,width:100,height:50},witness:"Completed".into()},destination:RegionInput{x:350,y:40,width:100,height:50}};
    assert!(r.validate().is_ok());assert_eq!(r.end_point(),(200,115));
    r.surface.foreground_pointer=true;assert!(r.validate().is_err());r.surface.foreground_pointer=false;
    r.destination=r.surface.target;assert!(r.validate().is_err());
    r.destination.x=640;assert!(r.validate().is_err());
}

/// Exact printable text on an already-focused custom client surface.
/// No focus transfer, shortcuts, clipboard access, submission, or session grants.
#[derive(Debug,Clone,PartialEq,Eq,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub struct VisualTypeRequest{
    pub surface:VisualClickRequest,
    pub text:String,
}
// WM_CHAR delivers UTF-16 units. Bound the actual number of messages and
// reject controls and invisible direction overrides before showing approval.
fn validate_client_text(text:&str)->Result<()>{
    ensure!((1..=64).contains(&text.encode_utf16().count())&&!text.trim().is_empty()
        &&text.chars().all(|c| !c.is_control() && !matches!(c,
            '\u{ad}'|'\u{61c}'|'\u{200b}'..='\u{200f}'|'\u{2028}'..='\u{202e}'|
            '\u{2060}'..='\u{206f}'|'\u{feff}')),"invalid focused Unicode text");
    Ok(())
}
impl VisualTypeRequest{
    pub fn validate(&self)->Result<()>{
        self.surface.validate()?;
        ensure!(!self.surface.foreground_pointer,"foreground pointer cannot type");
        validate_client_text(&self.text)
    }
}
#[test]
fn visual_type_contract_excludes_control_input(){
    let mut r=VisualTypeRequest{surface:VisualClickRequest{foreground_pointer:false,window:crate::semantic::Window{handle:1,pid:2,name:"Canvas".into(),class:"Fixture".into()},process_created:3,source:VisualSource{x:0,y:0,width:640,height:480},frame_sha256_base64:"a".repeat(64),target:RegionInput{x:20,y:40,width:100,height:50},witness:"Completed".into()},text:"draft 42".into()};
    assert!(r.validate().is_ok());
    r.surface.foreground_pointer=true;assert!(r.validate().is_err());r.surface.foreground_pointer=false;
    for good in ["café 中文","नमस्ते",&"🚀".repeat(32)]{
        r.text=good.into();assert!(r.validate().is_ok());
    }
    for bad in [""," ","draft\n","a\t","\u{1b}","a\u{202e}","a\u{85}",&"🚀".repeat(33),&"x".repeat(65)]{
        r.text=bad.into();assert!(r.validate().is_err());
    }
}

/// A semantic visual goal. Coordinates are compiled locally from a fresh
/// full-window observation and are never accepted from this goal's caller.
#[derive(Debug,Clone,Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct LabelGoal{
    pub window:crate::semantic::Window,pub process_created:u64,
    pub label:String,pub witness:String,pub operation:LabelOperation,
}
#[derive(Debug,Clone,Deserialize)]
#[serde(tag="kind",rename_all="snake_case",deny_unknown_fields)]
pub(crate) enum LabelOperation{
    Click,Scroll{detents:i32},Type{text:String},Drag{destination:String},
}
impl LabelGoal{
    fn request(&self,query:&str)->VisualGroundRequest{
        VisualGroundRequest{window:self.window.clone(),process_created:self.process_created,
            query:query.into(),native_target:None,region:None}
    }
    pub(crate) fn validate(&self)->Result<()>{
        self.request(&self.label).validate()?;
        self.request(&self.witness).validate()?;
        ensure!(self.label!=self.witness,"visual goal target and witness must differ");
        match &self.operation{
            LabelOperation::Click=>{},
            LabelOperation::Scroll{detents}=>ensure!((-3..=3).contains(detents)&&*detents!=0,"invalid wheel detents"),
            LabelOperation::Type{text}=>validate_client_text(text)?,
            LabelOperation::Drag{destination}=>{
                self.request(destination).validate()?;
                ensure!(destination!=&self.label&&destination!=&self.witness,"drag labels must be distinct");
            }
        }
        Ok(())
    }
    pub(crate) fn run(&self,mut execute:impl FnMut(&crate::engine::Action)->Result<serde_json::Value>)->Result<serde_json::Value>{
        use crate::engine::{Action,Plan};
        use anyhow::Context;
        use serde_json::{json,Value};
        self.validate()?;
        let mut checked=|a:Action|->Result<Value>{
            Plan{version:1,steps:vec![a.clone()]}.validate()?;
            let v=execute(&a)?;
            ensure!(v["verified"]==true,"unverified visual goal step");
            Ok(v)
        };
        let mut observe=|label:&str|->Result<VisualClickRequest>{
            let v=checked(Action::DesktopVisualGround{request:self.request(label)})?;
            ensure!(v["authorization"]=="proposal_only"&&v["input_dispatched"]==false
                &&v["executable_target"]==false&&v["whole_frame_examined"]==true
                &&v["status"]=="unique_proposal_requires_review","no unique fresh visual proposal");
            let candidates=v["candidates"].as_array().context("missing visual candidate array")?;
            ensure!(candidates.len()==1,"ambiguous visual proposal");
            let r=VisualClickRequest{foreground_pointer:false,window:self.window.clone(),process_created:self.process_created,
                source:serde_json::from_value(v["source"].clone())?,
                frame_sha256_base64:v["frame_sha256_base64"].as_str().context("missing frame binding")?.into(),
                target:serde_json::from_value(candidates[0].clone())?,witness:self.witness.clone()};
            r.validate()?;Ok(r)
        };
        let surface=observe(&self.label)?;
        let action=match &self.operation{
            LabelOperation::Click=>Action::DesktopVisualClick{request:surface},
            LabelOperation::Scroll{detents}=>Action::DesktopVisualScroll{request:VisualScrollRequest{surface,detents:*detents}},
            LabelOperation::Type{text}=>Action::DesktopVisualType{request:VisualTypeRequest{surface,text:text.clone()}},
            LabelOperation::Drag{destination}=>{
                let end=observe(destination)?;
                ensure!(surface.source==end.source&&surface.frame_sha256_base64==end.frame_sha256_base64,
                    "drag observations belong to different frames");
                Action::DesktopVisualDrag{request:VisualDragRequest{surface,destination:end.target}}
            }
        };
        // Every proposed mutation passes the ordinary exact approval broker.
        // Failure after dispatch is terminal: never re-observe and replay.
        let result=checked(action)?;
        ensure!(result["visible_witness_verified"]==true&&result["input_dispatched"]==true,"visual outcome uncertain; no replay");
        Ok(result)
    }
}

#[cfg(test)]
#[test]
fn label_goals_compile_all_visual_operations_and_reject_stale_drag(){
    use crate::engine::Action;
    use serde_json::json;
    let mut g=LabelGoal{window:crate::semantic::Window{handle:1,pid:2,name:"Canvas".into(),class:"Fixture".into()},
        process_created:3,label:"Source".into(),witness:"Completed".into(),operation:LabelOperation::Click};
    for (i,operation) in [LabelOperation::Click,LabelOperation::Scroll{detents:-2},
        LabelOperation::Type{text:"draft".into()},LabelOperation::Drag{destination:"Destination".into()}].into_iter().enumerate(){
        g.operation=operation;
        for stale in [false,true]{
            let mut writes=0;let mut reads=0;
            let result=g.run(|a|match a{
                Action::DesktopVisualGround{request}=>{
                    reads+=1;let dest=request.query=="Destination";
                    Ok(json!({"verified":true,"authorization":"proposal_only","input_dispatched":false,
                        "executable_target":false,"whole_frame_examined":true,"status":"unique_proposal_requires_review",
                        "source":{"x":0,"y":0,"width":640,"height":480},"frame_sha256_base64":if stale&&dest{"b".repeat(64)}else{"a".repeat(64)},
                        "candidates":[{"x":if dest{300}else{20},"y":40,"width":100,"height":50}]}))
                },
                _=>{
                    writes+=1;
                    assert!(match i{0=>matches!(a,Action::DesktopVisualClick{..}),1=>matches!(a,Action::DesktopVisualScroll{..}),
                        2=>matches!(a,Action::DesktopVisualType{..}),_=>matches!(a,Action::DesktopVisualDrag{..})});
                    Ok(json!({"verified":true,"visible_witness_verified":true,"input_dispatched":true}))
                }
            });
            assert_eq!(result.is_ok(),!(i==3&&stale));assert_eq!(reads,if i==3{2}else{1});
            assert_eq!(writes,usize::from(!(i==3&&stale)));
        }
    }
}

#[test]
fn alternate_ocr_keeps_unmatched_duplicates_and_primary_ambiguity() {
    use crate::visual_delta::Region;
    let first=Region{x:40,y:30,width:60,height:24};
    let same=Region{x:41,y:31,width:59,height:24};
    let second=Region{x:215,y:60,width:62,height:22};
    let make=|candidates| Grounding{status:"unique_proposal_requires_review",candidates,
        authorization:"proposal_only",input_dispatched:false,observation_only:true};
    let mut observed=make(vec![first]);
    extend_ocr_observation(&mut observed,make(vec![same,second]));
    assert_eq!(observed.candidates,vec![first,second]);
    assert_eq!(observed.status,"ambiguous");
    extend_ocr_observation(&mut observed,make(vec![same]));
    assert_eq!(observed.candidates,vec![first,second]);
    assert_eq!(observed.status,"ambiguous");
}
