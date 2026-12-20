# Same-screen landmark feedback (development only)

Base: `cd80102d3016acde64453e01b836e8a27d95f429`. This is a separate
experiment, not a change to frozen G4 qualification, historical results,
action permissions, or production routing.

## Why

At Open Skydive revision [0793688](https://github.com/rikinshah787/open-skydive/tree/079368875624da78feb16c1e210181566b34ca36),
`src/agent/live.rs` implements an aim-check state machine: hold the
unconfirmed click, ask the model about two known landmarks on the same
screen in separate completed turns, return their true positions and errors,
then retry the requested click. This is contextual feedback, not an affine
transform applied to the click. Its self-reported white-side chess benchmark
in `docs/benchmarks.md` goes from 32/64 to 58/64 (64 clicks per arm,
eight sessions); on a reversed board the same approach yields 9/23.
Named-control correction is a separate accessibility technique. Neither
result establishes professional Windows screenshot performance or Skydive parity.

Our existing G4 wire experiment compared dimensions, high media resolution,
coordinate units, crops, and fresh/persistent session isolation. It did not
provide this landmark feedback on two separate model turns in the inspected
path. The existing native/structured and review-only policies remain unchanged.

## Offline replay

A deliberately simple fixed offset is fit using the six valid native
proposals from the eight-case matched-wire development subset. The two
median normalized signed errors were -12.94965 and +5.66435 (0–1000 units).
Applying the inverse offset to the independent eight-screen archival set
scores 1/8 rather than 0/8 (autocad_windows_27); four cases originally lack
a valid point. This exploratory diagnostic uses development labels and
cannot prove that feedback works, nor is it a proposed production correction.

Reproduce (requires Pillow):

    python research/g4-aim-feedback/probe.py --replay evidence/g4-architectural-recovery-dev

## Live study

The three arms are: cold, two same-screen landmark requests with no
coordinate feedback, and the same requests with validated true landmark
centers and signed errors. All use identical JPEG bytes, high media
resolution, a fresh socket per case/arm, separate completed tool turns,
strict turn echo, no desktop actions, and independently scored targets.
Arm order rotates by case. The default eight seeded synthetic layouts
are only a smoke study, not a professional benchmark. A real manifest
can supply independently annotated screenshots and two distinct landmarks
whose rectangles do not overlap the target. Only landmark truth (never
target truth) is provided before the final proposal.

On an authorized billing-disabled project with the existing environment
variable GEMINI_API_KEY and repository Python dependencies, run:

    python research/g4-aim-feedback/probe.py --live --confirmed-free-project --output aim-synthetic.jsonl

Optional `--manifest manifest.json` supports the case format in the
source docstring. Compare accuracy across all attempted cases, invalid
turns, per-arm latency and token usage; do not select the best of multiple
runs. Extend to disjoint real screenshots before considering promotion.
The cold arm uses one model turn, the other two use three. The sham arm
controls for added context/turns, though feedback can alter token usage.

No live model calls were made in this work: laptop offline and no key
in the cloud execution environment. Local self-tests and the archived
fixed-offset replay passed. The new live transport path is unvalidated
against the provider. No qualification claim or production change.

