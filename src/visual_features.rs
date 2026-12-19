//! Bounded local visual feature observations for one approved capture stream.
use crate::{visual_delta::VisualWatchRequest, visual_grounding::RegionInput};
use anyhow::{ensure, Result};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct WatchRequest {
    pub watch: VisualWatchRequest,
    pub initial_sha256_base64: String,
    pub targets: Vec<Seed>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wake_region: Option<RegionInput>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Seed {
    pub id: String,
    pub bounds: RegionInput,
}

impl WatchRequest {
    pub fn validate(&self) -> Result<()> {
        self.watch.validate()?;
        if let Some(region) = self.wake_region {
            region.validate(4096, 4096)?;
        }

        ensure!(
            self.watch.duration_ms <= 3000,
            "feature watch duration exceeds limit"
        );
        ensure!(
            self.initial_sha256_base64.len() == 64
                && self
                    .initial_sha256_base64
                    .bytes()
                    .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)),
            "invalid feature reference digest"
        );
        ensure!(
            self.targets.len() <= 4 && (!self.targets.is_empty() || self.wake_region.is_some()),
            "feature target count exceeds limit"
        );
        for (index, seed) in self.targets.iter().enumerate() {
            ensure!(
                !seed.id.is_empty()
                    && seed.id.len() <= 64
                    && seed
                        .id
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_')),
                "invalid feature ID"
            );
            ensure!(
                !self.targets[..index]
                    .iter()
                    .any(|other| other.id == seed.id || intersects(other.bounds, seed.bounds)),
                "duplicate or overlapping feature seed"
            );
            seed.bounds.validate(4096, 4096)?;
            ensure!(
                (12..=128).contains(&seed.bounds.width) && (12..=128).contains(&seed.bounds.height),
                "feature bounds exceed limits"
            );
        }
        Ok(())
    }
}

fn intersects(a: RegionInput, b: RegionInput) -> bool {
    a.x < b.x.saturating_add(b.width)
        && b.x < a.x.saturating_add(a.width)
        && a.y < b.y.saturating_add(b.height)
        && b.y < a.y.saturating_add(a.height)
}

#[cfg(all(windows, feature = "visual-ocr"))]
pub(crate) use observation::FeatureWatch;

#[cfg(any(all(windows, feature = "visual-ocr"), test))]
mod observation {
    use super::*;
    use serde_json::{json, Value};
    use sha2::{Digest, Sha256};
    use std::time::Instant;

    const SAMPLE: usize = 9;
    const EDGES: usize = 2 * SAMPLE * (SAMPLE - 1);
    const MIN_EDGES: usize = 12;

    pub(crate) struct FeatureWatch {
        request: WatchRequest,
        tracks: Vec<Feature>,
        samples: usize,
        dims: Option<(u32, u32)>,
        p95_samples: Vec<u128>,
        enrollment_us: Option<u128>,
    }

    struct Feature {
        id: String,
        signature: [i8; EDGES],
        bounds: RegionInput,
        state: &'static str,
        last_match_100ns: Option<u64>,
        invalidated_100ns: Option<u64>,
        moves: u32,
    }

    fn signature(w: u32, pixels: &[u8], r: RegionInput) -> [i8; EDGES] {
        let mut luma = [[0i16; SAMPLE]; SAMPLE];
        for (y, row) in luma.iter_mut().enumerate() {
            for (x, cell) in row.iter_mut().enumerate() {
                let col = r.x + (2 * x as u32 + 1) * r.width / (2 * SAMPLE as u32);
                let line = r.y + (2 * y as u32 + 1) * r.height / (2 * SAMPLE as u32);
                let i = (line as usize * w as usize + col as usize) * 4;
                *cell = (i16::from(pixels[i])
                    + 2 * i16::from(pixels[i + 1])
                    + i16::from(pixels[i + 2]))
                    / 4;
            }
        }
        let mut result = [0; EDGES];
        let mut k = 0;
        let edge = |a: i16, b: i16| match a - b {
            d if d >= 16 => 1,
            d if d <= -16 => -1,
            _ => 0,
        };
        for (y, row) in luma.iter().enumerate() {
            for (x, &cell) in row.iter().enumerate() {
                if x > 0 {
                    result[k] = edge(cell, row[x - 1]);
                    k += 1;
                }
                if y > 0 {
                    result[k] = edge(cell, luma[y - 1][x]);
                    k += 1;
                }
            }
        }
        result
    }

    fn locate(feature: &Feature, w: u32, h: u32, pixels: &[u8]) -> Option<RegionInput> {
        let bounds = feature.bounds;
        let mut best = None;
        let mut score = usize::MAX;
        let mut runner_up = usize::MAX;
        for (width, height) in [
            (bounds.width, bounds.height),
            (
                (bounds.width * 7).div_ceil(8),
                (bounds.height * 7).div_ceil(8),
            ),
            (bounds.width * 9 / 8, bounds.height * 9 / 8),
        ] {
            if !(12..=128).contains(&width) || !(12..=128).contains(&height) {
                continue;
            }
            let left = bounds.x as i32 + (bounds.width as i32 - width as i32) / 2;
            let top = bounds.y as i32 + (bounds.height as i32 - height as i32) / 2;
            for dy in [-8, -4, 0, 4, 8] {
                for dx in [-8, -4, 0, 4, 8] {
                    let (Ok(x), Ok(y)) = (u32::try_from(left + dx), u32::try_from(top + dy)) else {
                        continue;
                    };
                    let next = RegionInput {
                        x,
                        y,
                        width,
                        height,
                    };
                    if next.validate(w, h).is_err() {
                        continue;
                    }
                    let current = signature(w, pixels, next);
                    let misses = feature
                        .signature
                        .iter()
                        .zip(current)
                        .filter(|(a, b)| **a != *b)
                        .count();
                    if misses < score {
                        runner_up = score;
                        score = misses;
                        best = Some(next);
                    } else {
                        runner_up = runner_up.min(misses);
                    }
                }
            }
        }
        let edges = feature.signature.iter().filter(|&&e| e != 0).count();
        // A close second match is ambiguous within this search neighborhood.
        best.filter(|_| score <= edges / 6 && runner_up >= score + 3)
    }

    impl FeatureWatch {
        pub(crate) fn new(request: WatchRequest) -> Result<Self> {
            request.validate()?;
            Ok(Self {
                request,
                tracks: Vec::new(),
                samples: 0,
                dims: None,
                p95_samples: Vec::new(),
                enrollment_us: None,
            })
        }

        pub(crate) fn push(&mut self, w: u32, h: u32, pixels: &[u8], stamp: u64) -> Result<()> {
            ensure!(
                w > 0
                    && h > 0
                    && u64::from(w) * u64::from(h) <= crate::visual_delta::MAX_PIXELS as u64
                    && pixels.len() == w as usize * h as usize * 4,
                "invalid feature frame"
            );
            if self.dims.is_none() {
                let start = Instant::now();
                let image = crate::visual_model::encode(w, h, pixels)?;
                let digest = format!("{:x}", Sha256::digest(image.png_base64.as_bytes()));
                ensure!(
                    digest == self.request.initial_sha256_base64,
                    "feature enrollment frame changed"
                );
                for seed in &self.request.targets {
                    seed.bounds.validate(w, h)?;
                    let signature = signature(w, pixels, seed.bounds);
                    ensure!(
                        signature.iter().filter(|&&value| value != 0).count() >= MIN_EDGES,
                        "feature has insufficient contrast or structure"
                    );
                    self.tracks.push(Feature {
                        id: seed.id.clone(),
                        signature,
                        bounds: seed.bounds,
                        state: "enrolled",
                        last_match_100ns: Some(stamp),
                        invalidated_100ns: None,
                        moves: 0,
                    });
                }
                self.dims = Some((w, h));
                self.enrollment_us = Some(start.elapsed().as_micros());
            } else {
                ensure!(self.dims == Some((w, h)), "feature watch geometry changed");
                let start = Instant::now();
                for feature in &mut self.tracks {
                    if feature.invalidated_100ns.is_some() {
                        continue;
                    }
                    match locate(feature, w, h, pixels) {
                        Some(bounds) => {
                            feature.moves += u32::from(feature.bounds != bounds);
                            feature.bounds = bounds;
                            feature.state = "local_feature_match";
                            feature.last_match_100ns = Some(stamp);
                        }
                        None => {
                            feature.state = "refresh_required";
                            feature.invalidated_100ns = Some(stamp);
                        }
                    }
                }
                // Two independently seeded tracks may converge after a UI update.
                // Discard both rather than let a single visual location inherit IDs.
                for i in 0..self.tracks.len() {
                    if self.tracks[i].invalidated_100ns.is_some() {
                        continue;
                    }
                    for j in i + 1..self.tracks.len() {
                        if self.tracks[j].invalidated_100ns.is_none()
                            && intersects(self.tracks[i].bounds, self.tracks[j].bounds)
                        {
                            for k in [i, j] {
                                self.tracks[k].state = "refresh_required";
                                self.tracks[k].invalidated_100ns = Some(stamp);
                            }
                        }
                    }
                }
                self.p95_samples.push(start.elapsed().as_micros());
            }
            self.samples += 1;
            Ok(())
        }

        pub(crate) fn finish(mut self, saw_event: bool) -> Value {
            self.p95_samples.sort_unstable();
            let p95 = self.p95_samples.len().checked_sub(1).map(|_| {
                self.p95_samples[self.p95_samples.len().saturating_mul(95).div_ceil(100) - 1]
            });
            let targets:Vec<_>=self.tracks.into_iter().map(|feature|{
                let refresh=saw_event||feature.invalidated_100ns.is_some()||self.samples<2;
                json!({"id":feature.id,"status":if refresh{"refresh_required"}else{feature.state},
                    "review_bounds":(!refresh).then_some(feature.bounds),
                    "local_candidate_bounds":(feature.invalidated_100ns.is_none()&&self.samples>1).then_some(feature.bounds),
                    "last_match_100ns":feature.last_match_100ns,
                    "invalidated_100ns":feature.invalidated_100ns,"relocations":feature.moves})
            }).collect();
            json!({"targets":targets,"samples":self.samples,"feature_cpu_p95_us":p95,"enrollment_cpu_us":self.enrollment_us,
                "initial_sha256_base64":self.request.initial_sha256_base64,"whole_window_identity_verified":false,
                "model_calls":0,"input_dispatched":false,"executable_target":false,
                "task_outcome_verified":false})
        }
    }
}
#[cfg(test)]
mod tests {
    use super::{observation::FeatureWatch, *};
    use sha2::{Digest, Sha256};

    const WIDTH: u32 = 96;
    const HEIGHT: u32 = 56;
    const LEFT: RegionInput = RegionInput {
        x: 12,
        y: 16,
        width: 18,
        height: 18,
    };
    const RIGHT: RegionInput = RegionInput {
        x: 62,
        y: 16,
        width: 18,
        height: 18,
    };
    const MOVED: RegionInput = RegionInput { x: 16, ..LEFT };

    fn pixels(left: Option<RegionInput>, shift: u8) -> Vec<u8> {
        let mut frame = vec![32 + shift; (WIDTH * HEIGHT * 4) as usize];
        for (index, bounds) in left.into_iter().map(|r| (1, r)).chain([(2, RIGHT)]) {
            let mut level = index;
            for y in bounds.y..bounds.y + bounds.height {
                for x in bounds.x..bounds.x + bounds.width {
                    level = (level * 137 + 61) % 8191;
                    let i = ((y * WIDTH + x) * 4) as usize;
                    frame[i..i + 3].fill(24 + (level % 125) as u8 + shift);
                }
            }
        }
        frame
    }

    fn request(initial: &[u8]) -> WatchRequest {
        let frame = crate::visual_model::encode(WIDTH, HEIGHT, initial).unwrap();
        WatchRequest {
            watch: VisualWatchRequest {
                window: crate::semantic::Window {
                    handle: 1,
                    pid: 2,
                    class: "Test".into(),
                    name: "Owned".into(),
                },
                process_created: 1,
                duration_ms: 500,
                state_events: true,
            },
            initial_sha256_base64: format!("{:x}", Sha256::digest(frame.png_base64.as_bytes())),
            wake_region: None,
            targets: vec![
                Seed {
                    id: "first".into(),
                    bounds: LEFT,
                },
                Seed {
                    id: "second".into(),
                    bounds: RIGHT,
                },
            ],
        }
    }

    #[test]
    fn independent_relocation_and_permanent_invalidation() {
        let initial = pixels(Some(LEFT), 0);
        let mut watch = FeatureWatch::new(request(&initial)).unwrap();
        watch.push(WIDTH, HEIGHT, &initial, 1).unwrap();
        watch
            .push(WIDTH, HEIGHT, &pixels(Some(MOVED), 20), 2)
            .unwrap();
        watch.push(WIDTH, HEIGHT, &pixels(None, 20), 3).unwrap();
        watch
            .push(WIDTH, HEIGHT, &pixels(Some(MOVED), 20), 4)
            .unwrap();

        let result = watch.finish(false);
        let first = &result["targets"][0];
        let second = &result["targets"][1];
        assert_eq!(first["relocations"], 1);
        assert_eq!(first["last_match_100ns"], 2);
        assert_eq!(first["invalidated_100ns"], 3);
        assert!(first["review_bounds"].is_null());
        assert_eq!(second["review_bounds"]["x"], RIGHT.x);
        assert_eq!(second["last_match_100ns"], 4);
        assert_eq!(result["executable_target"], false);
        assert_eq!(result["input_dispatched"], false);
    }

    #[test]
    fn changed_enrollment_and_event_hints_fail_closed() {
        let initial = pixels(Some(LEFT), 0);
        let req = request(&initial);
        let mut stale = FeatureWatch::new(req.clone()).unwrap();
        let error = stale.push(WIDTH, HEIGHT, &pixels(None, 0), 1).unwrap_err();
        assert_eq!(error.to_string(), "feature enrollment frame changed");

        let mut watch = FeatureWatch::new(req.clone()).unwrap();
        watch.push(WIDTH, HEIGHT, &initial, 1).unwrap();
        watch.push(WIDTH, HEIGHT, &initial, 2).unwrap();
        let result = watch.finish(true);
        for target in result["targets"].as_array().unwrap() {
            assert_eq!(target["status"], "refresh_required");
            assert!(target["review_bounds"].is_null());
        }

        let mut overlap = req;
        overlap.targets[1].bounds = LEFT;
        assert!(FeatureWatch::new(overlap).is_err());
    }
}
