//! Offline point grounding. A proposal never grants input or proves an outcome.
use crate::{
    engine::Cancel,
    visual_grounding::{RegionInput, VisualClickRequest, VisualSource},
    visual_model::{GroundRequest, Image, Status},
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
pub struct Session {
    python: PathBuf,
    model: &'static str,
    revision: &'static str,
    last: Option<([u8; 32], PointProposal)>,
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
        let name = std::env::var("OPENDIVE_LOCAL_MODEL").unwrap_or_else(|_| MODELS[0].0.into());
        let &(model, revision) = MODELS
            .iter()
            .find(|(m, _)| *m == name)
            .context("unsupported offline model")?;
        Ok(Self {
            python,
            model,
            revision,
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
    fn run(&self, input: Value, cancel: &Cancel, secs: u64) -> Result<Vec<u8>> {
        crate::worker::supervise(
            self.command(),
            &serde_json::to_vec(&input)?,
            cancel,
            Duration::from_secs(secs),
        )
    }
    pub fn capabilities(&self, cancel: &Cancel) -> Result<Value> {
        let input = json!({"model":self.model,"revision":self.revision,"probe":true});
        let result: Value = serde_json::from_slice(&self.run(input, cancel, 30)?)?;
        Ok(
            json!({"model":self.model,"revision":self.revision,"runtime":result,"region":true,"confidence_floor":MIN_CONFIDENCE,"offline":true,"input_authorized":false}),
        )
    }
    pub fn clear(&mut self) {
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
    ) -> Result<(Value, Option<VisualClickRequest>)> {
        cancel.check()?;
        request.validate()?;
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
        let key: [u8; 32] = Sha256::digest(serde_json::to_vec(&(request, &digest, source))?).into();
        let start = Instant::now();
        let cached = self.last.as_ref().filter(|(k, _)| k == &key);
        let hit = cached.is_some();
        let proposal = if let Some((_, p)) = cached {
            p.clone()
        } else {
            let reply=self.run(json!({"model":self.model,"revision":self.revision,"image":image,"query":request.query}),cancel,120)?;
            ensure!(reply.len() <= 2048, "oversize point response");
            serde_json::from_slice(&reply).context("invalid offline proposal")?
        };
        cancel.check()?;
        let point = proposal.map(self.model, &digest, region)?;
        self.last = Some((key, proposal.clone()));
        let observation = json!({"proposal":proposal,"candidate_frame_point":point,"source":source,"observed_region":region,"image_sha256_base64":frame_digest,"cache_hit":hit,"inference_calls":u8::from(!hit),"lookup_and_inference_us":start.elapsed().as_micros(),"authorization":"proposal_only","input_dispatched":false,"task_outcome_verified":false});
        let click = if let Some(witness) = witness {
            ensure!(
                request.capture.region.is_none(),
                "full frame required for input"
            );
            let [x, y] = point.context("no confident target")?;
            // 3x3 input footprint centered on the proposed pixel, not a predicted object box.
            ensure!(
                x > 0 && y > 0 && x + 1 < source.width && y + 1 < source.height,
                "edge point cannot support click footprint"
            );
            let action = VisualClickRequest {
                foreground_pointer: false,
                window: request.capture.window.clone(),
                process_created: request.capture.process_created,
                source,
                frame_sha256_base64: frame_digest,
                target: RegionInput {
                    x: x - 1,
                    y: y - 1,
                    width: 3,
                    height: 3,
                },
                witness,
            };
            action.validate()?;
            Some(action)
        } else {
            None
        };
        Ok((observation, click))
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
