use crate::{
    engine::{Action, Cancel},
    visual_delta::{changed_tiles, Region},
    visual_grounding::{RegionInput, VisualClickRequest, VisualGroundRequest, VisualSource},
    visual_model::{ImageRequest, PerceptionFrame},
};
use anyhow::{ensure, Context, Result};
use serde::Deserialize;
use serde_json::{json, Value};
use std::time::{Duration, Instant};

const MAX_AGE: Duration = Duration::from_secs(20);

/// One session-local visual target. No stored authorization or model result.
#[derive(Default)]
pub(crate) struct Tracker(Option<Anchor>);

struct Anchor {
    scope: ImageRequest,
    label: String,
    template: Vec<u8>,
    target: RegionInput,
    patch: RegionInput,
    previous: Previous,
    last_seen: Instant,
}

struct Previous {
    digest: String,
    source: VisualSource,
    rgb: Vec<u8>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Enrollment {
    pub scope: ImageRequest,
    pub label: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Activation {
    pub witness: String,
}

pub(crate) fn observe(
    scope: &ImageRequest,
    execute: &mut impl FnMut(&Action) -> Result<Value>,
) -> Result<PerceptionFrame> {
    ensure!(scope.region.is_none(), "tracking requires a full window");
    let captured = execute(&Action::DesktopVisualModelImage {
        request: scope.clone(),
    })?;
    PerceptionFrame::from_capture(scope, captured)
}

fn ground(
    scope: &ImageRequest,
    label: &str,
    frame: &PerceptionFrame,
    execute: &mut impl FnMut(&Action) -> Result<Value>,
) -> Result<RegionInput> {
    let request = VisualGroundRequest {
        window: scope.window.clone(),
        process_created: scope.process_created,
        query: label.to_owned(),
        native_target: None,
        region: None,
    };
    request.validate()?;
    let result = execute(&Action::DesktopVisualGround { request })?;
    ensure!(
        result["verified"] == true
            && result["authorization"] == "proposal_only"
            && result["input_dispatched"] == false
            && result["executable_target"] == false
            && result["whole_frame_examined"] == true
            && result["status"] == "unique_proposal_requires_review",
        "tracking label absent or ambiguous"
    );
    ensure!(
        result["frame_sha256_base64"].as_str() == Some(&frame.digest)
            && serde_json::from_value::<VisualSource>(result["source"].clone())? == frame.source,
        "tracking label and pixels belong to different frames"
    );
    let boxes = result["candidates"]
        .as_array()
        .context("tracking label candidates missing")?;
    let [candidate] = boxes.as_slice() else {
        anyhow::bail!("tracking requires a unique label")
    };
    let target: RegionInput = serde_json::from_value(candidate.clone())?;
    target.validate(frame.source.width, frame.source.height)?;
    Ok(target)
}

fn extract(source: VisualSource, target: RegionInput, pixels: &[u8]) -> Vec<u8> {
    let mut patch = Vec::with_capacity(target.width as usize * target.height as usize * 3);
    for y in target.y..target.y + target.height {
        let start = (y as usize * source.width as usize + target.x as usize) * 3;
        patch.extend_from_slice(&pixels[start..start + target.width as usize * 3]);
    }
    patch
}

impl Tracker {
    pub(crate) fn clear(&mut self) {
        self.0 = None;
    }

    pub(crate) fn enroll(
        &mut self,
        goal: Enrollment,
        cancel: &Cancel,
        mut execute: impl FnMut(&Action) -> Result<Value>,
    ) -> Result<Value> {
        self.clear();
        let frame = observe(&goal.scope, &mut execute)?;
        let target = ground(&goal.scope, &goal.label, &frame, &mut execute)?;
        ensure!(
            (8..=64).contains(&target.height) && target.width >= 8,
            "tracking label cannot provide a bounded visual anchor"
        );
        cancel.check()?;
        let start = Instant::now();
        let width = target.width.min(64);
        let patch = RegionInput {
            x: target.x + (target.width - width) / 2,
            width,
            ..target
        };
        let rgb = crate::visual_controls::decode_capture(&frame.image)?;
        let template = extract(frame.source, patch, &rgb);
        let matches = crate::visual_reference::match_rgb(
            frame.source.width,
            frame.source.height,
            &rgb,
            patch.width,
            patch.height,
            &template,
        )?;
        ensure!(
            matches.len() == 1 && (matches[0].x, matches[0].y) == (patch.x, patch.y),
            "tracking anchor absent or ambiguous"
        );
        cancel.check()?;
        let response = frame.review(
            json!({"tracking_status":"enrolled","label":goal.label,
            "tracked_bounds":target,"tracking_us":start.elapsed().as_micros(),"model_calls":0}),
            "local_tracking",
        )?;
        self.0 = Some(Anchor {
            scope: goal.scope,
            label: goal.label,
            template,
            target,
            patch,
            previous: Previous {
                digest: frame.digest.clone(),
                source: frame.source,
                rgb,
            },
            last_seen: Instant::now(),
        });
        Ok(response)
    }

    pub(crate) fn update(
        &mut self,
        activation: Option<Activation>,
        cancel: &Cancel,
        mut execute: impl FnMut(&Action) -> Result<Value>,
    ) -> Result<Value> {
        let mut anchor = self.0.take().context("no active visual track")?;
        ensure!(
            anchor.last_seen.elapsed() <= MAX_AGE,
            "visual track expired"
        );
        let frame = observe(&anchor.scope, &mut execute)?;
        let start = Instant::now();
        let found = anchor.follow(&frame)?;
        let tracking_us = start.elapsed().as_micros();
        cancel.check()?;
        let Some(change) = found else {
            ensure!(
                activation.is_none(),
                "tracked activation requires one fresh target"
            );
            return frame.review(
                json!({"tracking_status":"anchor_lost_or_ambiguous",
                "tracking_us":tracking_us,"model_calls":0}),
                "local_tracking",
            );
        };
        if let Some(activation) = activation {
            let start = Instant::now();
            let current = ground(&anchor.scope, &anchor.label, &frame, &mut execute)?;
            ensure!(
                current == change.target,
                "fresh visual label disagrees with tracked target"
            );
            let verification_us = start.elapsed().as_micros();
            ensure!(
                activation.witness != anchor.label,
                "target label cannot be its own outcome witness"
            );
            let click = VisualClickRequest {
                foreground_pointer: false,
                window: anchor.scope.window.clone(),
                process_created: anchor.scope.process_created,
                source: frame.source,
                frame_sha256_base64: frame.digest,
                target: current,
                witness: activation.witness,
            };
            click.validate()?;
            cancel.check()?;
            let dispatched = execute(&Action::DesktopVisualClick { request: click })?;
            ensure!(
                dispatched["verified"] == true
                    && dispatched["input_dispatched"] == true
                    && dispatched["visible_witness_verified"] == true,
                "tracked action outcome uncertain"
            );
            return Ok(json!({"route":"G4","verified":true,"input_dispatched":true,
                "model_calls":0,"tracking_us":tracking_us,"fresh_identity_us":verification_us,
                "result":dispatched}));
        }
        let response = frame.review(json!({"tracking_status":"tracked","label":anchor.label,
            "tracked_bounds":change.target,"geometry_changed":change.geometry_changed,
            "target_tiles_changed":change.target_tiles_changed,"other_tiles_changed":change.other_tiles_changed,
            "tracking_us":tracking_us,"model_calls":0}),"local_tracking")?;
        anchor.last_seen = Instant::now();
        self.0 = Some(anchor);
        Ok(response)
    }
}

struct Change {
    target: RegionInput,
    geometry_changed: bool,
    target_tiles_changed: Option<usize>,
    other_tiles_changed: Option<usize>,
}

impl Anchor {
    fn follow(&mut self, frame: &PerceptionFrame) -> Result<Option<Change>> {
        ensure!(
            frame.window == self.scope.window
                && frame.process_created == self.scope.process_created,
            "tracked window identity changed"
        );
        let source = frame.source;
        if frame.digest == self.previous.digest {
            let old = self.previous.source;
            ensure!(
                (old.width, old.height) == (source.width, source.height),
                "reused image has different dimensions"
            );
            self.previous.source = source;
            return Ok(Some(Change {
                target: self.target,
                geometry_changed: old != source,
                target_tiles_changed: Some(0),
                other_tiles_changed: Some(0),
            }));
        }
        let rgb = crate::visual_controls::decode_capture(&frame.image)?;
        let old = self.previous.source;
        let tiles = if (old.width, old.height) == (source.width, source.height) {
            Some(changed_tiles(source.width as usize, source.height as usize, &self.previous.rgb, &rgb)?)
        } else {
            None
        };
        let matches = if let Some(tiles) = &tiles {
            match_changed_anchor(source.width, source.height, &rgb, self.patch, &self.template, tiles)?
        } else {
            crate::visual_reference::match_rgb(source.width, source.height, &rgb,
                self.patch.width, self.patch.height, &self.template)?
        };
        let [found] = matches.as_slice() else {
            return Ok(None);
        };
        let dx = self.patch.x - self.target.x;
        let dy = self.patch.y - self.target.y;
        let (Some(x), Some(y)) = (found.x.checked_sub(dx), found.y.checked_sub(dy)) else {
            return Ok(None);
        };
        let target = RegionInput {
            x,
            y,
            ..self.target
        };
        if target.validate(source.width, source.height).is_err() {
            return Ok(None);
        }
        let (target_tiles_changed, other_tiles_changed) =
            if let Some(tiles) = tiles {
                let overlaps = |r: &Region, b: RegionInput| {
                    r.x < b.x + b.width
                        && b.x < r.x + r.width
                        && r.y < b.y + b.height
                        && b.y < r.y + r.height
                };
                let relevant = tiles
                    .iter()
                    .filter(|r| overlaps(r, self.target) || overlaps(r, target))
                    .count();
                (Some(relevant), Some(tiles.len() - relevant))
            } else {
                (None, None)
            };
        self.previous = Previous {
            digest: frame.digest.clone(),
            source,
            rgb,
        };
        self.target = target;
        self.patch = RegionInput {
            x: found.x,
            y: found.y,
            ..self.patch
        };
        Ok(Some(Change {
            target,
            geometry_changed: old != source,
            target_tiles_changed,
            other_tiles_changed,
        }))
    }
}

/// An unchanged occurrence of the previous template is already known.
/// Every new occurrence must contain a changed pixel, so all of its pixels
/// fit within the bounds of the changed tiles expanded by the template size.
fn match_changed_anchor(
    width: u32,
    height: u32,
    pixels: &[u8],
    patch: RegionInput,
    template: &[u8],
    tiles: &[Region],
) -> Result<Vec<Region>> {
    let previous = Region { x: patch.x, y: patch.y, width: patch.width, height: patch.height };
    let [first, rest @ ..] = tiles else {
        return Ok(vec![previous]);
    };
    let (left, top, right, bottom) = rest.iter().fold(
        (first.x, first.y, first.x + first.width, first.y + first.height),
        |(left, top, right, bottom), tile| (left.min(tile.x), top.min(tile.y),
            right.max(tile.x + tile.width), bottom.max(tile.y + tile.height)),
    );
    let left = left.saturating_sub(patch.width - 1);
    let top = top.saturating_sub(patch.height - 1);
    let right = (right + patch.width - 1).min(width);
    let bottom = (bottom + patch.height - 1).min(height);
    let crop_area = u64::from(right - left) * u64::from(bottom - top);
    if crop_area * 2 >= u64::from(width) * u64::from(height) {
        return crate::visual_reference::match_rgb(width, height, pixels, patch.width, patch.height, template);
    }
    let crop: Vec<_> = pixels.chunks_exact(width as usize * 3)
        .skip(top as usize).take((bottom - top) as usize)
        .flat_map(|row| row[left as usize * 3..right as usize * 3].iter().copied())
        .collect();
    let mut matches = crate::visual_reference::match_rgb(right - left, bottom - top,
        &crop, patch.width, patch.height, template)?;
    for item in &mut matches {
        item.x += left;
        item.y += top;
    }
    // A prior occurrence outside this crop cannot overlap any changed tile.
    // Count it alongside new occurrences so new duplicates remain ambiguous.
    if patch.x < left || patch.y < top || patch.x + patch.width > right || patch.y + patch.height > bottom {
        matches.push(previous);
    }
    Ok(matches)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::semantic::Window;

    fn scope() -> ImageRequest {
        ImageRequest {
            window: Window {
                handle: 42,
                pid: 10,
                class: "Fixture".into(),
                name: "Review".into(),
            },
            process_created: 99,
            region: None,
        }
    }
    fn bounds(x: u32, y: u32) -> RegionInput {
        RegionInput {
            x,
            y,
            width: 24,
            height: 12,
        }
    }
    fn fixture(origin: i32, w: u32, h: u32, targets: &[RegionInput], change: bool) -> Value {
        let mut bgra = vec![240; w as usize * h as usize * 4];
        for target in targets {
            for dy in 0..target.height {
                for dx in 0..target.width {
                    let n = ((target.y + dy) * w + target.x + dx) as usize * 4;
                    bgra[n..n + 3].copy_from_slice(&[
                        (dx * 7) as u8,
                        (dy * 13) as u8,
                        (dx * dy) as u8,
                    ]);
                }
            }
        }
        if change {
            bgra[0] = 0;
        }
        let image = crate::visual_model::encode(w, h, &bgra).unwrap();
        json!({"verified":true,"input_dispatched":false,"source":{"x":origin,"y":12,"width":w,"height":h},
            "observed_region":{"x":0,"y":0,"width":w,"height":h},"image":image})
    }
    fn executor(
        image: Value,
        label: RegionInput,
        clicks: &mut usize,
        stale_ocr: bool,
    ) -> impl FnMut(&Action) -> Result<Value> + '_ {
        let f = PerceptionFrame::from_capture(&scope(), image.clone()).unwrap();
        move |a| match a {
            Action::DesktopVisualModelImage { .. } => Ok(image.clone()),
            Action::DesktopVisualGround { .. } => {
                Ok(json!({"verified":true,"authorization":"proposal_only",
                "input_dispatched":false,"executable_target":false,"whole_frame_examined":true,
                "status":"unique_proposal_requires_review","source":f.source,
                "frame_sha256_base64":if stale_ocr{"unrelated"}else{&f.digest},"candidates":[label]}))
            }
            Action::DesktopVisualClick { request } => {
                assert_eq!(request.frame_sha256_base64, f.digest);
                assert_eq!(request.target, label);
                assert_eq!(request.source, f.source);
                *clicks += 1;
                Ok(json!({"verified":true,"visible_witness_verified":true,"input_dispatched":true}))
            }
            _ => panic!("unexpected tracking action"),
        }
    }

    #[test]
    fn retains_an_anchor_across_changes_and_requires_fresh_independent_activation() {
        let mut tracker = Tracker::default();
        let cancel = Cancel::default();
        let mut clicks = 0;
        let original = bounds(43, 44);
        let same = fixture(0, 200, 140, &[original], false);
        let enrollment = || Enrollment {
            scope: scope(),
            label: "Expand preview".into(),
        };
        tracker
            .enroll(
                enrollment(),
                &cancel,
                executor(same.clone(), original, &mut clicks, false),
            )
            .unwrap();
        let moved_window = tracker
            .update(
                None,
                &cancel,
                executor(
                    fixture(-1900, 200, 140, &[original], false),
                    original,
                    &mut clicks,
                    false,
                ),
            )
            .unwrap();
        assert_eq!(moved_window["geometry_changed"], true);
        assert_eq!(moved_window["target_tiles_changed"], 0);
        let changed = tracker
            .update(
                None,
                &cancel,
                executor(
                    fixture(-1900, 200, 140, &[original], true),
                    original,
                    &mut clicks,
                    false,
                ),
            )
            .unwrap();
        assert_eq!(changed["target_tiles_changed"], 0);
        assert_eq!(changed["other_tiles_changed"], 1);
        let shifted = bounds(120, 70);
        let resized = fixture(-1900, 260, 180, &[shifted], true);
        let result = tracker
            .update(
                None,
                &cancel,
                executor(resized.clone(), shifted, &mut clicks, false),
            )
            .unwrap();
        assert_eq!(result["tracked_bounds"], json!(shifted));
        assert!(result["target_tiles_changed"].is_null());
        assert_eq!(result["input_dispatched"], false);
        let activation = || Activation {
            witness: "Preview expanded".into(),
        };
        assert!(tracker
            .update(
                Some(activation()),
                &cancel,
                executor(resized.clone(), shifted, &mut clicks, true)
            )
            .is_err());
        assert_eq!(clicks, 0);
        assert!(tracker
            .update(None, &cancel, |_| panic!(
                "invalidated track performed capture"
            ))
            .is_err());
        tracker
            .enroll(
                enrollment(),
                &cancel,
                executor(resized.clone(), shifted, &mut clicks, false),
            )
            .unwrap();
        tracker
            .update(
                Some(activation()),
                &cancel,
                executor(resized, shifted, &mut clicks, false),
            )
            .unwrap();
        assert_eq!(clicks, 1);
        assert!(tracker
            .update(Some(activation()), &cancel, |_| panic!(
                "tracked click replay"
            ))
            .is_err());
    }

    #[test]
    fn refuses_duplicate_or_missing_anchors_and_never_renews_an_expired_track() {
        let mut tracker = Tracker::default();
        let cancel = Cancel::default();
        let mut clicks = 0;
        let target = bounds(43, 44);
        for candidates in [vec![], vec![target, bounds(100, 100)]] {
            tracker
                .enroll(
                    Enrollment {
                        scope: scope(),
                        label: "Preview".into(),
                    },
                    &cancel,
                    executor(
                        fixture(0, 200, 140, &[target], false),
                        target,
                        &mut clicks,
                        false,
                    ),
                )
                .unwrap();
            let result = tracker
                .update(
                    None,
                    &cancel,
                    executor(
                        fixture(0, 200, 140, &candidates, false),
                        target,
                        &mut clicks,
                        false,
                    ),
                )
                .unwrap();
            assert_eq!(result["tracking_status"], "anchor_lost_or_ambiguous");
            assert_eq!(result["executable_target"], false);
            assert!(tracker.0.is_none());
        }
        tracker
            .enroll(
                Enrollment {
                    scope: scope(),
                    label: "Preview".into(),
                },
                &cancel,
                executor(
                    fixture(0, 200, 140, &[target], false),
                    target,
                    &mut clicks,
                    false,
                ),
            )
            .unwrap();
        tracker.0.as_mut().unwrap().last_seen = Instant::now() - MAX_AGE - Duration::from_millis(1);
        assert!(tracker
            .update(None, &cancel, |_| panic!("expired track performed capture"))
            .is_err());
        let goal = Enrollment {
            scope: scope(),
            label: "Preview".into(),
        };
        tracker
            .enroll(
                goal,
                &cancel,
                executor(
                    fixture(0, 200, 140, &[target], false),
                    target,
                    &mut clicks,
                    false,
                ),
            )
            .unwrap();
        assert!(tracker
            .update(
                Some(Activation {
                    witness: "Preview expanded".into()
                }),
                &cancel,
                executor(fixture(0, 200, 140, &[], false), target, &mut clicks, false)
            )
            .is_err());
        assert_eq!(clicks, 0);
    }

    #[test]
    fn changed_tile_preserves_prior_occurrence_and_finds_boundary_duplicate() {
        let (w, h) = (160, 128);
        let original = bounds(4, 12);
        let duplicate = bounds(73, 52);
        let mut before = vec![240; w as usize * h as usize * 3];
        let template: Vec<_> = (0..original.width * original.height * 3)
            .map(|value| (value % 251) as u8).collect();
        for target in [original, duplicate] {
            for row in 0..target.height as usize {
                let width = target.width as usize * 3;
                let pos = ((target.y as usize + row) * w as usize + target.x as usize) * 3;
                before[pos..pos + width].copy_from_slice(&template[row * width..(row + 1) * width]);
            }
        }
        let after = before.clone();
        before[((duplicate.y * w + duplicate.x + duplicate.width - 1) * 3) as usize] ^= 1;
        let tiles = changed_tiles(w as usize, h as usize, &before, &after).unwrap();
        assert_eq!(tiles.len(), 1);
        assert_eq!(tiles[0].x, 96);
        let mut tracked = match_changed_anchor(w, h, &after, original, &template, &tiles).unwrap();
        tracked.sort_by_key(|r| (r.y, r.x));
        assert_eq!(tracked, crate::visual_reference::match_rgb(w, h, &after,
            original.width, original.height, &template).unwrap());
        assert_eq!(tracked.len(), 2);
    }

    #[test]
    fn profile_cpu_tracking_on_generated_full_hd_frames() {
        let cancel = Cancel::default();
        let mut tracker = Tracker::default();
        let mut clicks = 0;
        let target = bounds(80, 80);
        let first = fixture(0, 1920, 1080, &[target], false);
        let modified = fixture(0, 1920, 1080, &[target], true);
        tracker
            .enroll(
                Enrollment {
                    scope: scope(),
                    label: "Preview".into(),
                },
                &cancel,
                executor(first.clone(), target, &mut clicks, false),
            )
            .unwrap();
        let mut changed_samples = Vec::new();
        let mut unchanged_samples = Vec::new();
        for _ in 0..20 {
            for image in [&modified, &first] {
                let changed = tracker
                    .update(
                        None,
                        &cancel,
                        executor(image.clone(), target, &mut clicks, false),
                    )
                    .unwrap();
                assert_eq!(changed["tracking_status"], "tracked");
                changed_samples.push(changed["tracking_us"].as_u64().unwrap());
                let same = tracker
                    .update(
                        None,
                        &cancel,
                        executor(image.clone(), target, &mut clicks, false),
                    )
                    .unwrap();
                unchanged_samples.push(same["tracking_us"].as_u64().unwrap());
            }
        }
        changed_samples.sort_unstable();
        unchanged_samples.sort_unstable();
        println!(
            "G4_TRACKING_DEVELOPMENT {}",
            json!({"changed_cpu_p95_us":changed_samples[37],
            "unchanged_cpu_p95_us":unchanged_samples[37],"samples_each":40,"model_calls":0,
            "capture_included":false,"qualification":false})
        );
    }
}
