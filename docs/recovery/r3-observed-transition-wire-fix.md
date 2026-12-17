# Observed-transition test wire-format correction

9104ea0 combined job 154236887033: earlier disappearance 4/4, visual goal 11/11, but all 8 new observed state cases ended the session before dispatch. Inspection identifies the fixture client using change.kind instead of serde-tagged change.pattern. Correct both new test clients, assert wire format from actual compiled Action in Rust unit test. No production changes or altered test expectations. Preserve failed run. New hosted results required; physical replay not ready until tests are evaluated.
