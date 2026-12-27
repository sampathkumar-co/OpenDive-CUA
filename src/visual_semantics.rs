//! Session-local perception. Motion and events can schedule fresh evidence;
//! only the existing approved visual action path can dispatch.
use crate::{
    engine::{Action, Cancel},
    semantic::UiaTarget,
    visual_delta::VisualWatchRequest,
    visual_features::{Seed, WatchRequest},
    visual_grounding::{RegionInput, VisualClickRequest, VisualGroundRequest, VisualSource},
    visual_model::{GroundRequest, ImageRequest, PerceptionFrame},
};
use anyhow::{ensure, Context, Result};
use serde::Deserialize;
use serde_json::{json, Value};
use std::time::{Duration, Instant};

pub(crate) const MAX_CONTROLS: usize = 4;
const SESSION_IDLE_LIMIT: Duration = Duration::from_secs(20);

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Enrollment {
    scope: ImageRequest,
    controls: Vec<Control>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Control {
    id: String,
    label: Option<String>,
    native: Option<UiaTarget>,
    seed: Option<RegionInput>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Observe {
    duration_ms: u32,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Reflex {
    pub duration_ms: u32,
    target: String,
    trigger: String,
    outcome: String,
    wake_region: Option<RegionInput>,
}

#[derive(Default)]
pub(crate) struct Tracker(Option<WindowState>);

struct WindowState {
    scope: ImageRequest,
    tracks: Vec<Track>,
    last_digest: String,
    source: VisualSource,
    last_observation: Instant,
}

struct Track {
    control: Control,
    evidence: Evidence,
    generation: u32,
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Evidence {
    LabelMissing,
    #[default]
    RefreshRequired,
    Feature(RegionInput),
    Native(RegionInput),
    Ocr(RegionInput),
    Fused(RegionInput),
}

impl Evidence {
    fn bounds(self) -> Option<RegionInput> {
        match self {
            Self::LabelMissing | Self::RefreshRequired => None,
            Self::Feature(r) | Self::Native(r) | Self::Ocr(r) | Self::Fused(r) => Some(r),
        }
    }

    fn state(self) -> &'static str {
        match self {
            Self::LabelMissing => "label_not_observed",
            Self::RefreshRequired => "fresh_perception_required",
            Self::Feature(_) => "visual_candidate_requires_review",
            Self::Native(_) => "fresh_native_hit",
            Self::Ocr(_) => "fresh_unique_label",
            Self::Fused(_) => "fresh_label_and_native_hit",
        }
    }

    fn label_confirmed(self) -> bool {
        matches!(self, Self::Ocr(_) | Self::Fused(_))
    }
}

fn overlap(region: RegionInput, b: RegionInput) -> bool {
    region.x < b.x + b.width
        && b.x < region.x + region.width
        && region.y < b.y + b.height
        && b.y < region.y + region.height
}

fn validate_label(scope: &ImageRequest, label: &str, native: Option<UiaTarget>) -> Result<()> {
    VisualGroundRequest {
        window: scope.window.clone(),
        process_created: scope.process_created,
        query: label.to_owned(),
        native_target: native,
        region: None,
    }
    .validate()
}

impl Enrollment {
    fn validate(&self) -> Result<()> {
        self.scope.validate()?;
        ensure!(
            self.scope.region.is_none(),
            "semantic observation requires the full window"
        );
        ensure!(
            (1..=MAX_CONTROLS).contains(&self.controls.len()),
            "semantic control budget"
        );
        for (i, control) in self.controls.iter().enumerate() {
            ensure!(
                !control.id.is_empty()
                    && control.id.len() <= 64
                    && control
                        .id
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
                    && self.controls[..i]
                        .iter()
                        .all(|earlier| earlier.id != control.id),
                "invalid or duplicate semantic ID"
            );
            ensure!(
                control.label.is_some() || control.seed.is_some(),
                "control needs a label or visual seed"
            );
            if let Some(native) = &control.native {
                native.validate()?;
                ensure!(
                    native.root == self.scope.window
                        && native.process_created == self.scope.process_created
                        && native.hosted.is_none()
                        && native.tree_path.is_some(),
                    "native identity outside semantic scope"
                );
                ensure!(
                    !self.controls[..i].iter().any(|c| c
                        .native
                        .as_ref()
                        .is_some_and(|t| t.runtime == native.runtime)),
                    "duplicate native semantic identity"
                );
            }
            if let Some(label) = &control.label {
                validate_label(&self.scope, label, control.native.clone())?;
            }
            if let Some(seed) = control.seed {
                seed.validate(4096, 4096)?;
            }
        }
        Ok(())
    }
}

fn label_request(
    scope: &ImageRequest,
    query: &str,
    native: Option<&UiaTarget>,
) -> VisualGroundRequest {
    VisualGroundRequest {
        window: scope.window.clone(),
        process_created: scope.process_created,
        query: query.to_owned(),
        native_target: native.cloned(),
        region: None,
    }
}

#[derive(Clone)]
struct FrameBinding {
    source: VisualSource,
    digest: String,
}

impl From<&PerceptionFrame> for FrameBinding {
    fn from(frame: &PerceptionFrame) -> Self {
        Self {
            source: frame.source,
            digest: frame.digest.clone(),
        }
    }
}

fn grounding_batch(
    requests: Vec<VisualGroundRequest>,
    execute: &mut impl FnMut(&Action) -> Result<Value>,
) -> Result<Value> {
    let count = requests.len();
    let result = execute(&Action::DesktopVisualGroundBatch { requests })?;
    ensure!(
        result["verified"] == true
            && result["authorization"] == "proposal_only"
            && result["input_dispatched"] == false
            && result["capture_count"] == 1
            && result["results"]
                .as_array()
                .is_some_and(|rows| rows.len() == count),
        "unbound batch OCR response"
    );
    Ok(result["results"].clone())
}

fn labels(
    requests: Vec<VisualGroundRequest>,
    frame: &PerceptionFrame,
    execute: &mut impl FnMut(&Action) -> Result<Value>,
) -> Result<Vec<Evidence>> {
    if requests.is_empty() {
        return Ok(Vec::new());
    }
    let native: Vec<_> = requests.iter().map(|r| r.native_target.is_some()).collect();
    let rows = grounding_batch(requests, execute)?;
    let binding = FrameBinding::from(frame);
    rows.as_array()
        .context("missing batch OCR results")?
        .iter()
        .zip(native)
        .map(|(row, native)| label_evidence(row, native, &binding))
        .collect()
}

/// A mutation candidate and its trigger must come from exactly one fresh,
/// digest-bound full observation. Worker click authorization remains separate.
fn reflex_labels(
    requests: [VisualGroundRequest; 2],
    execute: &mut impl FnMut(&Action) -> Result<Value>,
) -> Result<(Option<FrameBinding>, [Evidence; 2], Option<u64>)> {
    let native = requests.each_ref().map(|r| r.native_target.is_some());
    let rows = grounding_batch(Vec::from(requests), execute)?;
    let target = &rows[0];
    let trigger = &rows[1];
    let capture = target["capture_us"].as_u64();
    let Some(digest) = target["frame_sha256_base64"].as_str().filter(|d| {
        d.len() == 64
            && d.bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    }) else {
        return Ok((None, [Evidence::RefreshRequired; 2], capture));
    };
    if trigger["frame_sha256_base64"].as_str() != Some(digest)
        || trigger["source"] != target["source"]
    {
        anyhow::bail!("reflex OCR results belong to different frames");
    }
    let source: VisualSource = serde_json::from_value(target["source"].clone())?;
    RegionInput {
        x: 0,
        y: 0,
        width: source.width,
        height: source.height,
    }
    .validate(4096, 4096)?;
    let binding = FrameBinding {
        source,
        digest: digest.to_owned(),
    };
    let evidence = [
        label_evidence(target, native[0], &binding)?,
        label_evidence(trigger, native[1], &binding)?,
    ];
    Ok((Some(binding), evidence, capture))
}

fn label_evidence(result: &Value, native: bool, frame: &FrameBinding) -> Result<Evidence> {
    if result["verified"] != true
        || result["authorization"] != "proposal_only"
        || result["input_dispatched"] != false
        || result["whole_frame_examined"] != true
        || result["frame_sha256_base64"].as_str() != Some(&frame.digest)
        || serde_json::from_value::<VisualSource>(result["source"].clone())? != frame.source
    {
        return Ok(Evidence::RefreshRequired);
    }
    let candidates = result["candidates"]
        .as_array()
        .context("invalid OCR candidate response")?;
    match (result["status"].as_str(), candidates.as_slice()) {
        (Some("not_found_in_observed_text"), []) => Ok(Evidence::LabelMissing),
        (Some("unique_proposal_requires_review"), [candidate]) => {
            let bounds: RegionInput = serde_json::from_value(candidate.clone())?;
            bounds.validate(frame.source.width, frame.source.height)?;
            Ok(match (native, result["native_hit_verified"] == true) {
                (true, true) => Evidence::Fused(bounds),
                (true, false) => Evidence::RefreshRequired,
                (false, _) => Evidence::Ocr(bounds),
            })
        }
        _ => Ok(Evidence::RefreshRequired),
    }
}

fn native_hit(
    native: &UiaTarget,
    bounds: RegionInput,
    frame: &PerceptionFrame,
    execute: &mut impl FnMut(&Action) -> Result<Value>,
) -> Result<bool> {
    let x = frame
        .source
        .x
        .checked_add((bounds.x + bounds.width / 2) as i32)
        .context("visual x overflow")?;
    let y = frame
        .source
        .y
        .checked_add((bounds.y + bounds.height / 2) as i32)
        .context("visual y overflow")?;
    crate::semantic::validate_hit(native, x, y)?;
    match execute(&Action::DesktopUiaHit {
        target: native.clone(),
        x,
        y,
    }) {
        Ok(value) => Ok(value["verified"] == true
            && value["authorization"] == "observation_only"
            && value["input_dispatched"] == false
            && value["physical_pixels"] == true
            && value["point"]["x"] == x
            && value["point"]["y"] == y),
        Err(err)
            if matches!(
                err.to_string().as_str(),
                "UIA hit verification: point outside live target bounds"
                    | "UIA hit verification: point resolves to a different actionable element"
                    | "UIA hit verification: point does not identify the approved control"
            ) =>
        {
            Ok(false)
        }
        Err(err) => Err(err),
    }
}

fn to_frame(bounds: [i32; 4], source: VisualSource) -> Option<RegionInput> {
    let [left, top, right, bottom] = bounds.map(i64::from);
    let bounds = RegionInput {
        x: u32::try_from(left - i64::from(source.x)).ok()?,
        y: u32::try_from(top - i64::from(source.y)).ok()?,
        width: u32::try_from(right - left).ok()?,
        height: u32::try_from(bottom - top).ok()?,
    };
    bounds.validate(source.width, source.height).ok()?;
    Some(bounds)
}

fn reanchor_native(
    native: &UiaTarget,
    source: VisualSource,
    execute: &mut impl FnMut(&Action) -> Result<Value>,
) -> Result<Evidence> {
    let value = match execute(&Action::DesktopUiaVisualBounds {
        target: native.clone(),
    }) {
        Ok(value) => value,
        Err(err) if err.to_string().starts_with("UIA visual bounds: ") => {
            return Ok(Evidence::RefreshRequired)
        }
        Err(err) => return Err(err),
    };
    ensure!(
        value["verified"] == true
            && value["physical_pixels"] == true
            && value["input_dispatched"] == false
            && value["authorization"] == "observation_only",
        "unverified visual bounds response"
    );
    let bounds: [i32; 4] = serde_json::from_value(value["bounds"].clone())?;
    Ok(to_frame(bounds, source).map_or(Evidence::RefreshRequired, Evidence::Native))
}

struct Episode {
    tiles: Vec<RegionInput>,
    evidence: Option<Value>,
    watch_us: u128,
}

impl Episode {
    fn matched(&self, frame: &FrameBinding) -> bool {
        self.evidence.as_ref().is_some_and(|value| {
            value["feature_review"]["last_frame_sha256_base64"].as_str() == Some(&frame.digest)
                && serde_json::from_value::<VisualSource>(value["source"].clone()).ok()
                    == Some(frame.source)
        })
    }

    fn changes(&self, bounds: RegionInput) -> usize {
        self.tiles
            .iter()
            .filter(|t| {
                overlap(
                    bounds,
                    RegionInput {
                        x: t.x,
                        y: t.y,
                        width: t.width,
                        height: t.height,
                    },
                )
            })
            .count()
    }
}

impl WindowState {
    fn watch(
        &self,
        duration_ms: u32,
        wake_region: Option<RegionInput>,
        execute: &mut impl FnMut(&Action) -> Result<Value>,
    ) -> Result<Episode> {
        ensure!(
            (250..=3000).contains(&duration_ms),
            "semantic observation duration must be 250 to 3000 ms"
        );
        let watch = VisualWatchRequest {
            window: self.scope.window.clone(),
            process_created: self.scope.process_created,
            duration_ms,
            state_events: true,
        };
        let mut targets: Vec<Seed> = Vec::new();
        for track in &self.tracks {
            if let Some(bounds) = track.evidence.bounds() {
                if (12..=128).contains(&bounds.width)
                    && (12..=128).contains(&bounds.height)
                    && targets.iter().all(|s| !overlap(s.bounds, bounds))
                {
                    targets.push(Seed {
                        id: track.control.id.clone(),
                        bounds,
                    });
                }
            }
        }
        let start = Instant::now();
        let action = if targets.is_empty() && wake_region.is_none() {
            Action::DesktopVisualWatch { request: watch }
        } else {
            Action::DesktopVisualFeatureWatch {
                request: WatchRequest {
                    watch,
                    initial_sha256_base64: self.last_digest.clone(),
                    targets,
                    wake_region,
                },
            }
        };
        let value = match execute(&action) {
            Ok(value) => value,
            // Only known evidence failures permit reacquisition. This branch
            // never authorizes a reflex in the same observation.
            Err(err)
                if matches!(
                    err.to_string().as_str(),
                    "feature enrollment frame changed"
                        | "feature has insufficient contrast or structure"
                ) =>
            {
                return Ok(Episode {
                    tiles: Vec::new(),
                    evidence: None,
                    watch_us: start.elapsed().as_micros(),
                });
            }
            Err(err) => return Err(err),
        };
        ensure!(
            value["verified"] == true
                && value["authorization"] == "observation_only"
                && value["input_dispatched"] == false,
            "unverified continuous observation"
        );
        let tiles: Vec<RegionInput> = serde_json::from_value(value["changed_regions"].clone())?;
        let source: VisualSource = serde_json::from_value(value["source"].clone())?;
        ensure!(
            tiles.len() <= 2048,
            "semantic change region budget exceeded"
        );
        for t in &tiles {
            RegionInput {
                x: t.x,
                y: t.y,
                width: t.width,
                height: t.height,
            }
            .validate(source.width, source.height)?;
        }
        Ok(Episode {
            tiles,
            evidence: Some(value),
            watch_us: start.elapsed().as_micros(),
        })
    }

    fn index(&self, id: &str) -> Result<usize> {
        self.tracks
            .iter()
            .position(|t| t.control.id == id)
            .context("unknown semantic ID")
    }
}

impl Tracker {
    pub(crate) fn clear(&mut self) {
        self.0 = None;
    }

    pub(crate) fn review_request(&self, id: &str, query: String) -> Result<GroundRequest> {
        let state = self.0.as_ref().context("no enrolled semantic window")?;
        ensure!(
            state.last_observation.elapsed() <= SESSION_IDLE_LIMIT,
            "semantic observation expired"
        );
        let control = &state.tracks[state.index(id)?];
        ensure!(
            needs_review(control),
            "current local identity does not need model review"
        );
        let request = GroundRequest {
            capture: state.scope.clone(),
            query,
        };
        request.validate()?;
        Ok(request)
    }

    pub(crate) fn enroll(
        &mut self,
        enrollment: Enrollment,
        cancel: &Cancel,
        mut execute: impl FnMut(&Action) -> Result<Value>,
    ) -> Result<Value> {
        self.clear();
        enrollment.validate()?;
        let start = Instant::now();
        let frame = crate::visual_tracking::observe(&enrollment.scope, &mut execute)?;
        let capture_us = start.elapsed().as_micros();
        let start = Instant::now();
        let mut tracks = Vec::new();
        let requests = enrollment
            .controls
            .iter()
            .filter_map(|control| {
                control
                    .label
                    .as_deref()
                    .map(|query| label_request(&enrollment.scope, query, control.native.as_ref()))
            })
            .collect();
        let mut recognized = labels(requests, &frame, &mut execute)?.into_iter();
        for control in enrollment.controls {
            cancel.check()?;
            let evidence = match (control.label.as_deref(), control.seed, &control.native) {
                (Some(_), _, _) => recognized.next().context("missing enrolled label result")?,
                (None, Some(bounds), native) => {
                    bounds.validate(frame.source.width, frame.source.height)?;
                    match native {
                        Some(native) if native_hit(native, bounds, &frame, &mut execute)? => {
                            Evidence::Native(bounds)
                        }
                        Some(_) => Evidence::RefreshRequired,
                        None => Evidence::Feature(bounds),
                    }
                }
                _ => unreachable!("validated semantic control"),
            };
            tracks.push(Track {
                control,
                evidence,
                generation: u32::from(evidence.bounds().is_some()),
            });
        }
        invalidate_overlaps(&mut tracks);
        for track in &mut tracks {
            track.generation = u32::from(track.evidence.bounds().is_some());
        }
        let response = frame.review(json!({"semantic_status":"enrolled","controls":describe(&tracks,None),
            "capture_wall_us":capture_us,"semantic_update_wall_us":start.elapsed().as_micros(),"model_calls":0}),"local_semantics")?;
        self.0 = Some(WindowState {
            scope: enrollment.scope,
            tracks,
            last_digest: frame.digest,
            source: frame.source,
            last_observation: Instant::now(),
        });
        Ok(response)
    }

    pub(crate) fn observe(
        &mut self,
        request: Observe,
        cancel: &Cancel,
        execute: impl FnMut(&Action) -> Result<Value>,
    ) -> Result<Value> {
        self.advance(request.duration_ms, None, cancel, execute)
    }

    pub(crate) fn react(
        &mut self,
        rule: Reflex,
        cancel: &Cancel,
        execute: impl FnMut(&Action) -> Result<Value>,
    ) -> Result<Value> {
        self.advance(rule.duration_ms, Some(rule), cancel, execute)
    }

    fn advance(
        &mut self,
        duration_ms: u32,
        rule: Option<Reflex>,
        cancel: &Cancel,
        mut execute: impl FnMut(&Action) -> Result<Value>,
    ) -> Result<Value> {
        let mut state = self.0.take().context("no enrolled semantic window")?;
        ensure!(
            state.last_observation.elapsed() <= SESSION_IDLE_LIMIT,
            "semantic observation expired"
        );
        let reflex = if let Some(rule) = &rule {
            let target = state.index(&rule.target)?;
            let trigger = state.index(&rule.trigger)?;
            let target_label = state.tracks[target]
                .control
                .label
                .as_deref()
                .context("reflex target needs witnessed text")?;
            let trigger_label = state.tracks[trigger]
                .control
                .label
                .as_deref()
                .context("reflex trigger needs witnessed text")?;
            validate_label(&state.scope, &rule.outcome, None)?;
            ensure!(
                target != trigger
                    && target_label != trigger_label
                    && rule.outcome != target_label
                    && rule.outcome != trigger_label,
                "reflex action, trigger and outcome must be distinct"
            );
            ensure!(
                state.tracks[trigger].evidence == Evidence::LabelMissing,
                "reflex requires a previously unobserved trigger label"
            );
            Some((target, trigger))
        } else {
            None
        };
        cancel.check()?;
        let total = Instant::now();
        let wake = reflex.and_then(|(_, trigger)| {
            rule.as_ref()
                .and_then(|rule| rule.wake_region)
                .or(state.tracks[trigger].control.seed)
        });
        if let Some(region) = wake {
            region.validate(state.source.width, state.source.height)?;
        }
        let episode = state.watch(duration_ms, wake, &mut execute)?;
        if let (Some((target, trigger)), Some(rule)) = (reflex, rule) {
            return run_reflex(
                state, target, trigger, rule, wake, episode, total, cancel, execute,
            );
        }
        let capture = Instant::now();
        let frame = crate::visual_tracking::observe(&state.scope, &mut execute)?;
        let capture_us = capture.elapsed().as_micros();
        let semantic = Instant::now();
        let matched = episode.matched(&FrameBinding::from(&frame));
        let observation = episode.evidence.as_ref();
        let event_refresh = observation.is_some_and(|v| v["state_refresh_required"] == true);
        let wake_sample =
            observation.and_then(|v| v["feature_review"]["wake_sample_100ns"].as_u64());
        let feature_targets = observation.and_then(|v| v["feature_review"]["targets"].as_array());
        let geometry_changed = frame.source != state.source;
        let mut pending = Vec::new();
        for (index, track) in state.tracks.iter_mut().enumerate() {
            cancel.check()?;
            let previous = track.evidence;
            let candidate = if matched {
                feature_targets
                    .and_then(|list| list.iter().find(|v| v["id"] == track.control.id))
                    .and_then(|v| {
                        serde_json::from_value::<RegionInput>(v["local_candidate_bounds"].clone())
                            .ok()
                    })
            } else if frame.digest == state.last_digest && !event_refresh {
                track.evidence.bounds()
            } else {
                None
            };
            if let Some(bounds) = candidate {
                bounds.validate(frame.source.width, frame.source.height)?;
            }
            let refresh_label = track.control.label.is_some()
                && (candidate.is_none()
                    || geometry_changed
                    || event_refresh
                    || candidate.is_some_and(|b| episode.changes(b) > 0)
                    || previous == Evidence::LabelMissing);
            if refresh_label {
                pending.push((
                    index,
                    previous,
                    label_request(
                        &state.scope,
                        track.control.label.as_deref().context("missing label")?,
                        track.control.native.as_ref(),
                    ),
                ));
                continue;
            }
            track.evidence = if let Some(bounds) = candidate {
                match &track.control.native {
                    Some(native) if native_hit(native, bounds, &frame, &mut execute)? => {
                        Evidence::Native(bounds)
                    }
                    Some(_) => Evidence::RefreshRequired,
                    None => Evidence::Feature(bounds),
                }
            } else if let Some(native) = &track.control.native {
                reanchor_native(native, frame.source, &mut execute)?
            } else {
                Evidence::RefreshRequired
            };
            if previous.bounds().is_none() && track.evidence.bounds().is_some() {
                track.generation = track
                    .generation
                    .checked_add(1)
                    .context("semantic generation overflow")?;
            }
        }
        let (slots, requests): (Vec<_>, Vec<_>) = pending
            .into_iter()
            .map(|(index, old, request)| ((index, old), request))
            .unzip();
        let recognized = labels(requests, &frame, &mut execute)?;
        for ((index, previous), evidence) in slots.into_iter().zip(recognized) {
            let track = &mut state.tracks[index];
            track.evidence = evidence;
            if previous.bounds().is_none() && track.evidence.bounds().is_some() {
                track.generation = track
                    .generation
                    .checked_add(1)
                    .context("semantic generation overflow")?;
            }
        }
        invalidate_overlaps(&mut state.tracks);
        let semantic_us = semantic.elapsed().as_micros();
        let response=frame.review(json!({"semantic_status":"observed","controls":describe(&state.tracks,Some(&episode)),
            "reflex_triggered":false,"watch_end_bound_to_fresh_frame":matched,"event_refresh_required":event_refresh,
            "events_prove_pixels":false,"geometry_changed":geometry_changed,"watch_wall_us":episode.watch_us,
            "capture_wall_us":capture_us,"semantic_update_wall_us":semantic_us,"wake_sample_100ns":wake_sample,
            "frame_delivery_age_p95_us":observation.and_then(|v|v["delivery_age_p95_us"].as_u64()),
            "model_calls":0}),"local_semantics")?;
        state.last_digest = frame.digest;
        state.source = frame.source;
        state.last_observation = Instant::now();
        self.0 = Some(state);
        Ok(response)
    }
}

fn run_reflex(
    state: WindowState,
    target: usize,
    trigger: usize,
    rule: Reflex,
    wake: Option<RegionInput>,
    episode: Episode,
    total: Instant,
    cancel: &Cancel,
    mut execute: impl FnMut(&Action) -> Result<Value>,
) -> Result<Value> {
    let requests = [target, trigger].map(|i| {
        let control = &state.tracks[i].control;
        label_request(
            &state.scope,
            control.label.as_deref().expect("validated reflex label"),
            control.native.as_ref(),
        )
    });
    let start = Instant::now();
    cancel.check()?;
    let (binding, [target, trigger], capture_us) = reflex_labels(requests, &mut execute)?;
    let identity_us = start.elapsed().as_micros();
    let matched = binding.as_ref().is_some_and(|frame| episode.matched(frame));
    let trigger_changed = trigger.label_confirmed()
        && trigger.bounds().is_some_and(|bounds| {
            episode.changes(bounds) > 0 && wake.is_none_or(|r| overlap(bounds, r))
        });
    let wake_sample = episode
        .evidence
        .as_ref()
        .and_then(|v| v["feature_review"]["wake_sample_100ns"].as_u64());
    let (Some(frame), true, true) = (binding, matched, trigger_changed) else {
        return Ok(
            json!({"semantic_status":"reflex_not_dispatched","reflex_triggered":false,
            "action_consumed":true,"watch_end_bound_to_fresh_frame":matched,
            "trigger_evidence":trigger.state(),"target_evidence":target.state(),
            "watch_wall_us":episode.watch_us,"capture_us":capture_us,"fresh_identity_wall_us":identity_us,
            "authorization":"proposal_only","input_dispatched":false,"model_calls":0}),
        );
    };
    ensure!(
        target.label_confirmed(),
        "reflex target needs fresh visual identity"
    );
    let bounds = target.bounds().context("missing current target")?;
    ensure!(
        !overlap(bounds, trigger.bounds().context("missing trigger bounds")?),
        "reflex target overlaps trigger witness"
    );
    let click = VisualClickRequest {
        foreground_pointer: false,
        window: state.scope.window,
        process_created: state.scope.process_created,
        source: frame.source,
        frame_sha256_base64: frame.digest,
        target: bounds,
        witness: rule.outcome,
    };
    click.validate()?;
    cancel.check()?;
    let dispatch = Instant::now();
    let result = execute(&Action::DesktopVisualClick { request: click })?;
    ensure!(
        result["verified"] == true
            && result["input_dispatched"] == true
            && result["visible_witness_verified"] == true,
        "reflex action outcome uncertain"
    );
    Ok(
        json!({"route":"G4","trigger":"newly_observed_label_with_sampled_tile_change",
        "action_consumed":true,"verified":true,"model_calls":0,"watch_wall_us":episode.watch_us,
        "capture_us":capture_us,"wake_sample_100ns":wake_sample,"fresh_identity_wall_us":identity_us,
        "approval_dispatch_and_outcome_wall_us":dispatch.elapsed().as_micros(),
        "reflex_request_total_us":total.elapsed().as_micros(),"result":result}),
    )
}

fn invalidate_overlaps(tracks: &mut [Track]) {
    let mut conflict = [false; MAX_CONTROLS];
    for i in 0..tracks.len() {
        for j in i + 1..tracks.len() {
            if tracks[i]
                .evidence
                .bounds()
                .zip(tracks[j].evidence.bounds())
                .is_some_and(|(a, b)| overlap(a, b))
            {
                conflict[i] = true;
                conflict[j] = true;
            }
        }
    }
    for (track, conflict) in tracks.iter_mut().zip(conflict) {
        if conflict {
            track.evidence = Evidence::RefreshRequired;
        }
    }
}

fn needs_review(track: &Track) -> bool {
    matches!(
        track.evidence,
        Evidence::Feature(_) | Evidence::RefreshRequired | Evidence::LabelMissing
    ) || matches!(track.evidence, Evidence::Native(_)) && track.control.label.is_none()
}

fn describe(tracks: &[Track], episode: Option<&Episode>) -> Vec<Value> {
    tracks
        .iter()
        .map(|track| {
            json!({"id":track.control.id,"generation":track.generation,
        "evidence":track.evidence.state(),"review_bounds":track.evidence.bounds(),
        "relevant_sampled_tiles":track.evidence.bounds().zip(episode).map(|(b,e)|e.changes(b)),
        "fresh_perception_suggested":needs_review(track)})
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::semantic::Window;

    const PANEL: RegionInput = RegionInput {
        x: 10,
        y: 20,
        width: 60,
        height: 20,
    };
    const TRIGGER: RegionInput = RegionInput {
        x: 22,
        y: 62,
        width: 72,
        height: 16,
    };
    const ICON: RegionInput = RegionInput {
        x: 124,
        y: 24,
        width: 22,
        height: 22,
    };

    fn scope() -> ImageRequest {
        ImageRequest {
            window: Window {
                handle: 55,
                pid: 31,
                class: "OwnedProbe".into(),
                name: "Example".into(),
            },
            process_created: 71,
            region: None,
        }
    }

    fn native() -> UiaTarget {
        let scope = scope();
        UiaTarget {
            root: scope.window,
            process_created: scope.process_created,
            runtime: vec![42, 17],
            role: 50000,
            name: "".into(),
            automation_id: "camera-mode".into(),
            tree_path: Some(vec![1, 0]),
            hosted: None,
            native_handle: None,
            selection_container_handle: None,
        }
    }

    fn goal() -> Enrollment {
        Enrollment {
            scope: scope(),
            controls: vec![
                Control {
                    id: "panel".into(),
                    label: Some("Expand preview".into()),
                    native: None,
                    seed: None,
                },
                Control {
                    id: "trigger".into(),
                    label: Some("Preview ready".into()),
                    native: None,
                    seed: Some(TRIGGER),
                },
                Control {
                    id: "icon".into(),
                    label: None,
                    native: Some(native()),
                    seed: Some(ICON),
                },
            ],
        }
    }

    fn rule() -> Reflex {
        Reflex {
            duration_ms: 800,
            target: "panel".into(),
            trigger: "trigger".into(),
            outcome: "Preview expanded".into(),
            wake_region: Some(TRIGGER),
        }
    }

    struct Fixture {
        output: Value,
        digest: String,
        hit: RegionInput,
        trigger: bool,
        trigger_on_watch: bool,
        wrong_watch_digest: bool,
        mixed_batch_digest: bool,
        reference_captures: usize,
        no_sampled_edge: bool,
        icon_lost: bool,
        fail_dispatch: bool,
        dispatches: usize,
        watch_requests: usize,
        ocr_batch_sizes: Vec<usize>,
    }

    impl Fixture {
        fn new() -> Self {
            let mut fixture = Self {
                output: Value::Null,
                digest: String::new(),
                hit: ICON,
                trigger: false,
                trigger_on_watch: true,
                wrong_watch_digest: false,
                mixed_batch_digest: false,
                reference_captures: 0,
                no_sampled_edge: false,
                icon_lost: false,
                fail_dispatch: false,
                dispatches: 0,
                watch_requests: 0,
                ocr_batch_sizes: Vec::new(),
            };
            fixture.paint();
            fixture
        }

        fn paint(&mut self) {
            let mut pixels = vec![233; 180 * 120 * 4];
            if self.trigger {
                pixels[4 * (70 * 180 + 32)] = 0;
            }
            let image = crate::visual_model::encode(180, 120, &pixels).unwrap();
            self.output = json!({"verified":true,"input_dispatched":false,
                "source":{"x":-1280,"y":0,"width":180,"height":120},
                "observed_region":{"x":0,"y":0,"width":180,"height":120},"image":image});
            self.digest = PerceptionFrame::from_capture(&scope(), self.output.clone())
                .unwrap()
                .digest;
        }

        fn action(&mut self, action: &Action) -> Result<Value> {
            match action {
                Action::DesktopVisualModelImage { .. } => {
                    self.reference_captures += 1;
                    Ok(self.output.clone())
                }
                Action::DesktopVisualGroundBatch { requests } => {
                    self.ocr_batch_sizes.push(requests.len());
                    let results:Vec<Value>=requests.iter().map(|request|{
                    let bounds = match request.query.as_str() {
                        "Expand preview" => Some(PANEL),
                        "Preview ready" if self.trigger => Some(TRIGGER),
                        "Preview ready" => None,
                        _ => panic!("unexpected OCR query"),
                    };
                    json!({"verified":true,"authorization":"proposal_only","input_dispatched":false,
                        "whole_frame_examined":true,"source":self.output["source"],
                        "frame_sha256_base64":if self.mixed_batch_digest&&request.query=="Preview ready"{"different"}else{&self.digest},"candidates":bounds.into_iter().collect::<Vec<_>>(),
                        "status":if bounds.is_some(){"unique_proposal_requires_review"}else{"not_found_in_observed_text"}})
                    }).collect();
                    Ok(
                        json!({"verified":true,"authorization":"proposal_only","input_dispatched":false,
                        "capture_count":1,"results":results}),
                    )
                }
                Action::DesktopUiaHit { target, x, y } => {
                    assert_eq!(*target, native());
                    assert_eq!(*x, -1280 + (self.hit.x + self.hit.width / 2) as i32);
                    assert_eq!(*y, (self.hit.y + self.hit.height / 2) as i32);
                    Ok(
                        json!({"verified":true,"authorization":"observation_only","input_dispatched":false,
                        "physical_pixels":true,"point":{"x":x,"y":y}}),
                    )
                }
                Action::DesktopUiaVisualBounds { target } => {
                    assert_eq!(*target, native());
                    let b = self.hit;
                    Ok(
                        json!({"verified":true,"authorization":"observation_only","physical_pixels":true,
                        "input_dispatched":false,"bounds":[-1280+b.x as i32,b.y as i32,
                            -1280+(b.x+b.width) as i32,(b.y+b.height) as i32]}),
                    )
                }
                Action::DesktopVisualFeatureWatch { request } => {
                    assert_eq!(request.initial_sha256_base64, self.digest);
                    assert!(!request
                        .targets
                        .iter()
                        .any(|t| t.id == "trigger" && !self.trigger));
                    self.watch_requests += 1;
                    self.trigger = self.trigger_on_watch;
                    self.hit.x += 4;
                    self.paint();
                    Ok(
                        json!({"verified":true,"authorization":"observation_only","input_dispatched":false,
                        "source":self.output["source"],"state_refresh_required":true,"delivery_age_p95_us":1950,
                        "changed_regions":if self.no_sampled_edge{vec![ICON]}else{vec![TRIGGER,ICON]},
                        "feature_review":{"last_frame_sha256_base64":if self.wrong_watch_digest{"stale"}else{&self.digest},
                            "wake_sample_100ns":request.wake_region.map(|_|23456),
                            "targets":[{"id":"panel","local_candidate_bounds":PANEL},{"id":"icon","local_candidate_bounds":(!self.icon_lost).then_some(self.hit)}]}}),
                    )
                }
                Action::DesktopVisualClick { request } => {
                    assert_eq!(request.frame_sha256_base64, self.digest);
                    assert_eq!(request.witness, "Preview expanded");
                    assert_eq!(request.target, PANEL);
                    self.dispatches += 1;
                    if self.fail_dispatch {
                        anyhow::bail!("independent readback failed; outcome uncertain");
                    }
                    Ok(
                        json!({"verified":true,"input_dispatched":true,"visible_witness_verified":true,
                        "dispatch_us":140,"outcome_us":4500}),
                    )
                }
                _ => panic!("unexpected broker action"),
            }
        }
    }

    #[test]
    fn sampled_appearance_supports_one_consumed_local_reflex() {
        let cancel = Cancel::default();
        for fail_dispatch in [false, true] {
            let mut tracker = Tracker::default();
            let mut fixture = Fixture::new();
            fixture.fail_dispatch = fail_dispatch;
            let enrolled = tracker
                .enroll(goal(), &cancel, |a| fixture.action(a))
                .unwrap();
            assert_eq!(enrolled["controls"][1]["evidence"], "label_not_observed");
            assert_eq!(enrolled["controls"][2]["evidence"], "fresh_native_hit");
            let review = tracker
                .review_request("icon", "Identify the symbol".into())
                .unwrap();
            assert_eq!(review.capture, scope());
            assert!(tracker
                .review_request("panel", "Find the already named button".into())
                .is_err());

            let result = tracker.react(rule(), &cancel, |a| fixture.action(a));
            if fail_dispatch {
                assert!(result
                    .unwrap_err()
                    .to_string()
                    .contains("outcome uncertain"));
            } else {
                let value = result.unwrap();
                assert_eq!(value["wake_sample_100ns"], 23456);
                assert_eq!(value["action_consumed"], true);
                assert_eq!(value["model_calls"], 0);
            }
            assert_eq!(fixture.dispatches, 1);
            assert_eq!(fixture.ocr_batch_sizes, vec![2, 2]);
            assert_eq!(fixture.reference_captures, 1);
            assert!(tracker
                .react(rule(), &cancel, |_| panic!("one-shot replay"))
                .is_err());
        }
    }

    #[test]
    fn stale_or_unobserved_trigger_cannot_dispatch() {
        let cancel = Cancel::default();
        for (wrong_digest, no_sampled_edge) in [(true, false), (false, true)] {
            let mut tracker = Tracker::default();
            let mut fixture = Fixture::new();
            fixture.wrong_watch_digest = wrong_digest;
            fixture.no_sampled_edge = no_sampled_edge;
            tracker
                .enroll(goal(), &cancel, |a| fixture.action(a))
                .unwrap();
            let result = tracker
                .react(rule(), &cancel, |a| fixture.action(a))
                .unwrap();
            assert_eq!(result["trigger_evidence"], "fresh_unique_label");
            assert_eq!(result["watch_end_bound_to_fresh_frame"], !wrong_digest);
            assert_eq!(result["reflex_triggered"], false);
            assert_eq!(fixture.dispatches, 0);
        }
    }

    #[test]
    fn reflex_rejects_mixed_batch_identity_before_any_click() {
        let mut fixture = Fixture::new();
        let mut tracker = Tracker::default();
        let cancel = Cancel::default();
        tracker
            .enroll(goal(), &cancel, |a| fixture.action(a))
            .unwrap();
        fixture.mixed_batch_digest = true;
        let error = tracker
            .react(rule(), &cancel, |a| fixture.action(a))
            .unwrap_err();
        assert!(error.to_string().contains("different frames"));
        assert_eq!(fixture.reference_captures, 1);
        assert_eq!(fixture.dispatches, 0);
        assert!(tracker
            .react(rule(), &cancel, |_| panic!("replayed failed reflex"))
            .is_err());
    }

    #[test]
    fn loses_visual_anchor_then_reacquires_native_icon_using_physical_bounds() {
        let cancel = Cancel::default();
        let mut tracker = Tracker::default();
        let mut fixture = Fixture::new();
        fixture.icon_lost = true;
        fixture.trigger_on_watch = false;
        tracker
            .enroll(goal(), &cancel, |a| fixture.action(a))
            .unwrap();
        let result = tracker
            .observe(Observe { duration_ms: 280 }, &cancel, |a| fixture.action(a))
            .unwrap();
        assert_eq!(result["controls"][2]["review_bounds"]["x"], ICON.x + 4);
        assert_eq!(result["controls"][2]["evidence"], "fresh_native_hit");
        assert_eq!(result["executable_target"], false);
        assert_eq!(fixture.dispatches, 0);
    }

    #[test]
    fn physical_bounds_preserve_offset_and_refuse_partial_or_overflowing_boxes() {
        let source = VisualSource {
            x: -1920,
            y: 180,
            width: 900,
            height: 600,
        };
        let bounds = to_frame([-1910, 195, -1850, 255], source).unwrap();
        assert_eq!(
            bounds,
            RegionInput {
                x: 10,
                y: 15,
                width: 60,
                height: 60
            }
        );
        assert!(to_frame([-1921, 195, -1850, 255], source).is_none());
        assert!(to_frame([i32::MIN, 195, i32::MAX, 255], source).is_none());
        assert!(to_frame([-1910, 195, -1910, 255], source).is_none());
    }

    #[test]
    fn native_icon_identity_and_generation_survive_two_bursts() {
        let cancel = Cancel::default();
        let mut tracker = Tracker::default();
        let mut fixture = Fixture::new();
        fixture.trigger_on_watch = false;
        tracker
            .enroll(goal(), &cancel, |a| fixture.action(a))
            .unwrap();
        for offset in [4, 8] {
            let state = tracker
                .observe(Observe { duration_ms: 280 }, &cancel, |a| fixture.action(a))
                .unwrap();
            assert_eq!(state["watch_end_bound_to_fresh_frame"], true);
            assert_eq!(state["controls"][2]["review_bounds"]["x"], ICON.x + offset);
            assert_eq!(state["controls"][2]["generation"], 1);
            assert_eq!(state["controls"][2]["evidence"], "fresh_native_hit");
            assert_eq!(state["input_dispatched"], false);
        }
        assert_eq!(fixture.watch_requests, 2);
        tracker.clear();
        assert!(tracker
            .observe(Observe { duration_ms: 280 }, &cancel, |_| panic!(
                "revoked observation"
            ))
            .is_err());
    }
}
