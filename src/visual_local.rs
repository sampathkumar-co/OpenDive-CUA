//! Offline point grounding. A proposal never grants input or proves an outcome.
use crate::{
    engine::Cancel,
    visual_grounding::{RegionInput, VisualSource},
    visual_model::{GroundRequest, Image, Status, REVIEW_CACHE_TTL},
};
use anyhow::{ensure, Context, Result};
use base64::{engine::general_purpose::STANDARD, Engine as _};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    path::PathBuf,
    process::Command,
    time::{Duration, Instant},
};

pub const MODELS: [(&str, &str); 2] = [
    (
        "Qwen/Qwen3-VL-2B-Instruct",
        "89644892e4d85e24eaac8bacfd4f463576704203",
    ),
    (
        "Qwen/Qwen3-VL-4B-Instruct",
        "ebb281ec70b05090aa6165b016eac8ec08e71b17",
    ),
];
const MIN_CONFIDENCE: f64 = 0.9;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PointProposal {
    model: String,
    revision: String,
    png_sha256: String,
    status: Status,
    point: Option<[u32; 2]>,
    confidence: f64,
}
impl PointProposal {
    /// Digest is over decoded PNG bytes. The desktop input digest separately
    /// covers the base64 representation of the complete approved frame.
    pub fn map(&self, model: &str, digest: &str, r: RegionInput) -> Result<Option<[u32; 2]>> {
        r.validate(4096, 4096)?;
        ensure!(
            self.model == model && MODELS.contains(&(model, self.revision.as_str())),
            "unexpected grounding model or revision"
        );
        ensure!(
            digest.len() == 64
                && digest.bytes().all(|b| b.is_ascii_hexdigit())
                && digest == self.png_sha256,
            "wrong inference frame"
        );
        ensure!((0.0..=1.0).contains(&self.confidence), "invalid confidence");
        match (&self.status, self.point) {
            (Status::Target, Some([x, y])) => {
                ensure!(x <= 1000 && y <= 1000, "invalid normalized point");
                if self.confidence < MIN_CONFIDENCE {
                    return Ok(None);
                }
                let axis = |value: u32, size: u32| (value * size / 1000).min(size - 1);
                Ok(Some([r.x + axis(x, r.width), r.y + axis(y, r.height)]))
            }
            (Status::Target, None) | (_, Some(_)) => {
                anyhow::bail!("inconsistent grounding decision")
            }
            (_, None) => Ok(None),
        }
    }
}
pub const SPECIALIZED:[(&str,&str);3]=[
("osunlp/UGround-V1-2B","ea7109f9573e5d8ee5170e425bd1fd73f2020e06"),
("showlab/ShowUI-2B","cabec4fcc48d15ffd3efe0b33ea9bc7d41509d60"),
("osunlp/UGround-V1-7B","db91e9617650940e27f84e04957d5be0ff1f91a4")];
pub const GENERALIST:(&str,&str)=("Qwen/Qwen2.5-VL-7B-Instruct","cc594898137f460bfe9f0759e9844b3ce807cfb5");

#[derive(Debug,Clone,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GuiPoint{
    pub model:String,pub revision:String,pub png_sha256:String,pub xy:[f64;2],
}
impl GuiPoint{
    pub fn map(&self,model:&str,digest:&str,r:RegionInput)->Result<[u32;2]>{
        r.validate(4096,4096)?;
        ensure!(model==self.model && SPECIALIZED.contains(&(model,self.revision.as_str())),"wrong specialized model");
        ensure!(digest.len()==64 && digest.bytes().all(|b|b.is_ascii_hexdigit()) && self.png_sha256==digest,"wrong frame");
        let scale=if model==SPECIALIZED[1].0{1.0}else{1000.0};
        let axis=|v:f64,n:u32|->Result<u32>{
            ensure!((0.0..=scale).contains(&v),"invalid specialized coordinate");
            Ok(((v/scale*f64::from(n)).floor() as u32).min(n-1))
        };
        Ok([r.x+axis(self.xy[0],r.width)?,r.y+axis(self.xy[1],r.height)?])
    }
}
pub const DETECTOR:(&str,&str)=("microsoft/OmniParser-v2.0","f55d0750e5b94db2125ef0b45b0fa4a85ddc59b4");
#[derive(Clone,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Detections{
    pub model:String,pub revision:String,pub png_sha256:String,pub side:u32,
    pub detections:Vec<[f64;5]>,
}
impl Detections{
    // Detector confidence concerns object presence only, never query identity.
    pub fn project(&self,digest:&str,r:RegionInput)->Result<Vec<[f64;5]>>{
        r.validate(4096,4096)?;
        ensure!((self.model.as_str(),self.revision.as_str())==DETECTOR && matches!(self.side,640|1280),"unknown detector");
        ensure!(digest.len()==64 && digest.bytes().all(|b|b.is_ascii_hexdigit()) && digest==self.png_sha256,"unbound detection");
        ensure!(self.detections.len()<=512,"candidate overflow");
        let mut boxes=Vec::new();
        for &[l,t,right,bottom,score] in &self.detections{
            ensure!(l>=0. && t>=0. && right>=l && bottom>=t && right<=r.width as f64 && bottom<=r.height as f64 && (0.0..=1.0).contains(&score),"invalid detector result");
            // Clipping to the unpadded image can collapse an edge box.
            if right>l && bottom>t && score>0.05{
                boxes.push([l+r.x as f64,t+r.y as f64,right+r.x as f64,bottom+r.y as f64,score]);
            }
        }
        Ok(boxes)
    }
}
#[derive(Clone,Serialize,Deserialize)]
#[serde(untagged)]
enum Reply { Scored(PointProposal), Gui(GuiPoint), Boxes(Detections), Semantic(SemanticPoint) }

#[derive(Clone,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
struct SemanticPoint {
    model:String,revision:String,png_sha256:String,
    status:Status,point:Option<[u32;2]>,identity:String,
}
impl SemanticPoint {
    fn map(&self,model:&str,digest:&str,r:RegionInput)->Result<Option<[u32;2]>>{
        r.validate(4096,4096)?;
        ensure!(self.model==model && (model,self.revision.as_str())==GENERALIST && self.png_sha256==digest,
            "semantic point provenance mismatch");
        ensure!(!self.identity.trim().is_empty()&&self.identity.len()<=256&&
            !self.identity.chars().any(char::is_control),"invalid semantic description");
        match (&self.status,self.point){
            (Status::Target,Some([x,y]))=>{
                ensure!(x<=1000&&y<=1000,"semantic point outside normalized image");
                Ok(Some([r.x+(x*r.width/1000).min(r.width-1),r.y+(y*r.height/1000).min(r.height-1)]))
            },
            (Status::Target,None)|(_,Some(_))=>anyhow::bail!("inconsistent semantic point"),
            (_,None)=>Ok(None),
        }
    }
}
pub struct Session {
    #[cfg(windows)] pipe:Option<crate::worker::InferencePipe>,
    python: PathBuf,
    model: &'static str,
    revision: &'static str,
    last: Option<([u8; 32], Instant, Reply)>,
}
impl Session {
    pub fn configured() -> Result<Self> {
        let python = PathBuf::from(
            std::env::var_os("OPENDIVE_LOCAL_PYTHON")
                .context("trusted local Python interpreter required")?,
        );
        ensure!(
            python.is_absolute() && python.is_file(),
            "invalid local Python path"
        );
        let name = std::env::var("OPENDIVE_LOCAL_MODEL").unwrap_or_else(|_| SPECIALIZED[0].0.into());
        let &(model, revision) = MODELS
            .iter()
            .chain(SPECIALIZED.iter()).chain([&DETECTOR,&GENERALIST])
            .find(|(m, _)| *m == name)
            .context("unsupported offline model")?;
        Ok(Self {
            python,
            model,
            revision,
            #[cfg(windows)] pipe:None,
            last: None,
        })
    }
    fn command(&self) -> Command {
        let mut cmd = Command::new(&self.python);
        cmd.args(["-I", "-B", "-c", include_str!("../tools/g4_local_qwen.py")]);
        cmd.env_clear();
        for k in [
            "SYSTEMROOT",
            "WINDIR",
            "USERPROFILE",
            "HOME",
            "TEMP",
            "TMP",
            "LOCALAPPDATA",
            "HF_HOME",
            "HF_HUB_CACHE",
            "CUDA_VISIBLE_DEVICES",
        ] {
            if let Some(v) = std::env::var_os(k) {
                cmd.env(k, v);
            }
        }
        cmd.env("HF_HUB_OFFLINE", "1")
            .env("HF_HUB_DISABLE_TELEMETRY", "1")
            .env("HF_HUB_DISABLE_IMPLICIT_TOKEN", "1");
        cmd
    }
    #[cfg(windows)]
    fn run(&mut self,input:Value,cancel:&Cancel,secs:u64)->Result<Vec<u8>>{
        cancel.check()?;
        let mut pipe=match self.pipe.take(){
            Some(p)=>p,
            None=>{
                let mut command=self.command();
                command.arg("--session");
                crate::worker::InferencePipe::start(command,cancel)?
            }
        };
        let bytes=pipe.exchange(input,cancel,Duration::from_secs(secs))?;
        self.pipe=Some(pipe);
        Ok(bytes)
    }
    #[cfg(not(windows))]
    fn run(&self, input: Value, cancel: &Cancel, secs: u64) -> Result<Vec<u8>> {
        crate::worker::supervise(
            self.command(),
            &serde_json::to_vec(&input)?,
            cancel,
            Duration::from_secs(secs),
        )
    }
    pub fn capabilities(&mut self, cancel: &Cancel) -> Result<Value> {
        let input = json!({"model":self.model,"revision":self.revision,"probe":true});
        let result: Value = serde_json::from_slice(&self.run(input, cancel, 30)?)?;
        Ok(
            json!({"model":self.model,"revision":self.revision,"runtime":result,"region":true,"scored_proposal_floor":MIN_CONFIDENCE,"review_only":true,"offline":true,"input_authorized":false}),
        )
    }
    pub fn clear(&mut self) {
        #[cfg(windows)] {self.pipe=None;}
        self.invalidate_review();
    }
    pub fn invalidate_review(&mut self) {
        self.last = None;
    }
    pub fn ground(
        &mut self,
        request: &GroundRequest,
        source: VisualSource,
        region: RegionInput,
        image: &Image,
        witness: Option<String>,
        cancel: &Cancel,
    ) -> Result<Value> {
        cancel.check()?;
        request.validate()?;
        ensure!(witness.is_none(),"offline model supports review only");
        image.validate()?;
        let full = RegionInput {
            x: 0,
            y: 0,
            width: source.width,
            height: source.height,
        };
        full.validate(4096, 4096)?;
        region.validate(source.width, source.height)?;
        ensure!(
            region == request.capture.region.unwrap_or(full)
                && region.width == image.width
                && region.height == image.height,
            "invalid capture geometry"
        );
        let digest = format!("{:x}", Sha256::digest(STANDARD.decode(&image.png_base64)?));
        let frame_digest = format!("{:x}", Sha256::digest(image.png_base64.as_bytes()));
        let key: [u8; 32] = Sha256::digest(serde_json::to_vec(&(&request.capture, (self.model!=DETECTOR.0).then_some(&request.query), &digest, source))?).into();
        let start = Instant::now();
        let cached=self.last.take().filter(|(cached_key,captured,_)|
            *cached_key==key && start.duration_since(*captured)<=REVIEW_CACHE_TTL);
        let hit=cached.is_some();
        let (captured,proposal)=if let Some((_,captured,proposal))=cached {
            (captured,proposal)
        } else {
            // The local service has no priced usage meter. Its real invocations
            // still consume the objective call allowance; cache hits do not.
            cancel.charge_inference(crate::planner::budget::Surface::LocalVision)?;
            let reply=self.run(json!({"model":self.model,"revision":self.revision,"image":image,"query":request.query}),cancel,120)?;
            ensure!(reply.len() <= if self.model==DETECTOR.0 {98304}else{2048}, "oversize point response");
            (start,serde_json::from_slice(&reply).context("invalid offline proposal")?)
        };
        cancel.check()?;
        if let Reply::Boxes(b)=&proposal{
            ensure!(self.model==DETECTOR.0 && b.side==1280,"unexpected proposal type");
            let boxes=b.project(&digest,region)?;
            self.last=Some((key,captured,proposal.clone()));
            return Ok(json!({"status":"semantic_identity_unavailable","model":self.model,"revision":self.revision,
                "candidate_frame_boxes":boxes,"source":source,"observed_region":region,"image_sha256_base64":frame_digest,
                "cache_hit":hit,"inference_calls":u8::from(!hit),"lookup_and_inference_us":start.elapsed().as_micros(),
                "authorization":"proposal_only","input_dispatched":false,"task_outcome_verified":false}));
        }
        let point=match &proposal{
            Reply::Boxes(_)=>anyhow::bail!("unexpected candidate list"),
            Reply::Gui(p)=>Some(p.map(self.model,&digest,region)?),
            Reply::Semantic(p)=>p.map(self.model,&digest,region)?,
            Reply::Scored(p)=>p.map(self.model,&digest,region)?,
        };
        self.last = Some((key,captured,proposal.clone()));
        let observation = json!({"proposal":proposal,"uncalibrated_point":true,"candidate_frame_point":point,"source":source,"observed_region":region,"image_sha256_base64":frame_digest,"cache_hit":hit,"inference_calls":u8::from(!hit),"lookup_and_inference_us":start.elapsed().as_micros(),"authorization":"proposal_only","input_dispatched":false,"task_outcome_verified":false});
        Ok(observation)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reject_before_model_start() {
        use crate::visual_model::{encode, ImageRequest};
        let mut session = Session {
            python: PathBuf::new(),
            model: MODELS[0].0,
            revision: MODELS[0].1,
            #[cfg(windows)] pipe:None,
            last: None,
        };
        let request = GroundRequest {
            capture: ImageRequest {
                window: crate::semantic::Window {
                    handle: 1,
                    pid: 2,
                    name: "Canvas".into(),
                    class: "Test".into(),
                },
                process_created: 3,
                region: None,
            },
            query: "search icon".into(),
        };
        let source = VisualSource {
            x: -300,
            y: 50,
            width: 16,
            height: 16,
        };
        let region = RegionInput {
            x: 0,
            y: 0,
            width: 16,
            height: 16,
        };
        let image = encode(16, 16, &[255; 1024]).unwrap();
        let cancel = Cancel::default();
        let err=session.ground(&request,source,region,&image,Some("Completed".into()),&cancel).unwrap_err();
        assert_eq!(err.to_string(),"offline model supports review only");
        let err = session
            .ground(
                &request,
                source,
                RegionInput {
                    width: 15,
                    ..region
                },
                &image,
                None,
                &cancel,
            )
            .unwrap_err();
        assert_eq!(err.to_string(), "invalid capture geometry");
        cancel.stop();
        let err = session
            .ground(&request, source, region, &image, None, &cancel)
            .unwrap_err();
        assert_eq!(err.to_string(), "cancelled");
        assert!(session.last.is_none());
    }
    #[test]
    fn normalized_point_contract() {
        let r = RegionInput {
            x: 5,
            y: 6,
            width: 201,
            height: 101,
        };
        let h = "c".repeat(64);
        let m = MODELS[0].0;
        let mut p = PointProposal {
            model: m.into(),
            revision: MODELS[0].1.into(),
            png_sha256: h.clone(),
            status: Status::Target,
            point: Some([500, 1000]),
            confidence: 0.95,
        };
        assert_eq!(p.map(m, &h, r).unwrap(), Some([105, 106]));
        assert!(p.map(m, &"d".repeat(64), r).is_err());
        assert!(p.map(MODELS[1].0, &h, r).is_err());
        p.confidence = 0.8;
        assert_eq!(p.map(m, &h, r).unwrap(), None);
        p.point = Some([0, 1001]);
        assert!(p.map(m, &h, r).is_err());
        p.status = Status::Ambiguous;
        p.confidence = 1.0;
        p.point = Some([1, 2]);
        assert!(p.map(m, &h, r).is_err());
        p.point = None;
        assert_eq!(p.map(m, &h, r).unwrap(), None);
        p.confidence = f64::NAN;
        assert!(p.map(m, &h, r).is_err());
    }
}

#[test]
fn gui_projection(){
    let h="d".repeat(64);
    let r=RegionInput{x:50,y:20,width:100,height:200};
    for (i,(m,rev)) in SPECIALIZED.iter().enumerate(){
        let mut p=GuiPoint{model:m.to_string(),revision:rev.to_string(),png_sha256:h.clone(),xy:if i==1{[0.2,1.]}else{[200.,1000.]}};
        assert_eq!(p.map(m,&h,r).unwrap(),[70,219]);
        assert!(p.map(m,&"a".repeat(64),r).is_err());
        p.xy[0]=f64::NAN;
        assert!(p.map(m,&h,r).is_err());
    }
}
