# G4 offline visual proposals

Start `opendive desktop-session --execute --trusted-desktop-session --goals --local-visual-model` with the visual-ocr feature and an absolute trusted interpreter in `OPENDIVE_LOCAL_PYTHON`. Use the `visual_model` request frame with a query and approved capture scope. The broker rejects a mutation witness for every offline model before capture. All available weights are experimental and their results require independent review.

`OPENDIVE_LOCAL_MODEL` selects UGround-V1-2B by default. Other pinned options include ShowUI-2B, the two Qwen3-VL checkpoints and the OmniParser V2 icon detector. The ready event reports cached dependencies and capability. Use a trusted interpreter and existing pinned model files. The worker loads offline, disables remote model code and remains supervised for the session. Capability discovery does not load weights. Revocation closes the worker and clears its last proposal.

A fresh approved capture precedes each lookup. Exact request, process lifetime, geometry and image binding prevent reuse on a changed frame. OmniParser supplies object boxes without query identity. UGround and ShowUI point coordinates stay uncalibrated. The Qwen confidence threshold filters review proposals only. The independent cloud mode has separate permission handling.

For offline evidence, pipe notebook measurement rows containing a query into `cargo run --locked --example g4_review`. The reviewer validates recorded model, revision, digest, coordinate range and crop offset. It checks the projection without loading model weights or executing any desktop action.

## OCR-assisted glyph action

The `icon_goal` broker frame accepts an optional `right_label`. The unified invoke fallback accepts the same field inside its icon hint. A full-window scan enumerates glyph candidates before a full-window OCR scan checks the label. The approved frame digest and geometry must agree across both observations. The engine requires one exact OCR label and one glyph on the same row within 96 physical pixels to its left. It refuses competing near matches and multiple eligible glyphs. The outcome witness must differ from the label. The existing click approval and digest recheck precede dispatch, and the visible witness remains independently verified. This route applies to interfaces with a known glyph and a nearby visible label.
