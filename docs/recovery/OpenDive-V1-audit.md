# OpenDive V1 development review

**Decision – keep qualification closed to execution.** All ten gates remain open. Local evidence does not meet the frozen cross-platform, isolation, human, unseen-workload or product requirements. This is an interim audit of all 74 metrics, not a final architecture sign-off.

## Source and evidence boundary

- Local branch recovery/opendive-v1, 66257cac7e5273c82adce98bc0907c93a57d77fc. Release SHA-256 `04c8e6e434d60f9f133797e042c851e64599d2a08e31161489246be914b1233d`.
- Windows 10 Pro 19045, DESKTOP-5VH8FND, Core i3-8100, Intel UHD 630 and 8 GB installed memory. Standard user token, rustc 1.100.1, MSVC 14.44, SDK 10.0.26100.0.
- Original contract introduced at 2c01928140be6ae00d7c2e84d46334d10a0df4f8, unchanged blob 3e1f98053cc45d27dd7cd4b81f42f886d04260a9. All thresholds are read directly from that contract. The development exception for independent G1 review is recorded separately. G9 review remains required.
- The first release build used the runtime at 71d4653 and had SHA-256 `6f25207d585bc6b32003ac237a8c476b4916e4b3afaa083e6a75945c41fc7b05`. The tip adds tests only. The first release ran G3 live sessions, G7 and the original suite-v1 logs. Tip tests use suite-v1-tip and v1-tip-headed. G6 mutation ran on the debug build. Do not combine revisions for qualification.
- Rust 182 passed, 11 ignored. Python discovery 22 passed. No frozen run, microphone capture, cloud image or comparison. Hosted-only tests were left guarded.

## Timing on the tip release

| Window | Observations | Median ms | p95 ms | Maximum ms |
|---|---:|---:|---:|---:|
| Browser dispatch | 46 | 7.6205 | 145.656 | 164.663 |
| Browser preparation | 46 | 0.0 | 59.466 | 125.4 |
| Browser post-dispatch | 46 | 6.715 | 36.128 | 43.895 |
| Native dispatch | 12 | 0.353 | 4.914 | 4.914 |
| Native discovery | 16 | 67.901 | 87.999 | 87.999 |
| Native verification | 12 | 24.9865 | 27.798 | 27.798 |
| Completed batch wall time | 11 | 1431.619 | 2555.754 | 2555.754 |
| Automatic selection | 2 | 0.0006 | 0.0006 | 0.0006 |

Nearest-rank p95, one final sample per verified step where the field is available. Automatic choice times measure ranking only. Native discovery excludes OCR. Browser preparation excludes actual Playwright dispatch. Browser dispatch includes synchronous navigation and reads, including Finish. Browser post-dispatch covers checks after the worker records dispatch. These timings are adapter-specific. The observed browser p95 exceeds the 25 ms target. Native dispatch has too few observations for qualification. Complete batch time spans entry to the batch driver through the final verified step, including waits and approvals, excluding worker bootstrap outside the driver. Failed batches remain in the logs and have no success duration. No inference about true visual perception latency, end-user reaction time, or improvement over other systems is justified.

## Integration findings

1. A fresh negative probe now removes stale positive routing evidence while preserving the original snapshot for explicit historical conditions. The desktop regression changed a live editor between probes and verified refusal before dispatch. Time-limited readiness and exact target checks remain. Automatic selection is limited to paired text and checkbox alternatives. Cross-application equivalence still depends on the plan. Polling and bounded waits remain in use alongside existing event facilities.
2. Native editing gained selection to either document boundary and word selection from an unambiguous caret. The broker checks identity, text, prior selection and UTF-16 boundaries. Native slider, checkbox, text and browser drag paths remain scoped. Generic desktop drag, arbitrary keyboard shortcuts, comprehensive provider negotiation, reactive verification and automatic authorized foreground fallback remain unfinished.
3. The first headed fixture omitted Content-Length. The local transport refused navigation. The fixture was corrected and the unchanged transport passed. Headed Chromium remains restricted to stateless loopback requests. Real-site credentials and external origins were not authorized or tested. A dedicated browser context is only one component of network isolation.
4. The visual route still needs an approved live model, independent execution evidence, and capture coverage beyond compatible windows. No image was uploaded. Windows showed zero active microphone endpoints and zero wave input devices. Local Pipecat and ONNX Runtime were absent. Voice protocol tests cannot validate speech.
5. The first allocation method yielded logical size. The final G6 test queries file handles for allocated bytes. Two earlier Windows process starts failed with access denied. The isolated test and subsequent standard suite succeeded. G6 has bounded typed templates and lookup reuse. A 512-entry lookup experiment measured median disk scan 351.268 ms and snapshot scan 89.791 ms. Revalidation was additional. This excludes planning and execution. Four templates serving 24 synthetic cases do not establish generalized induction or transfer. G7 used explicit alternatives and failed closed on ambiguity. The test does not demonstrate general failure recovery or multimodal reasoning. A fixture connection reset was logged during the G7 run.
6. G8 is a local console and unsigned portable build. Configure the loopback port in the UI. A fully integrated settings and voice experience, signed installer lifecycle and eight-hour soak are outstanding. No current-user signing certificate was found. G9 stays deferred. Streaming is outside V1.

## Reproduction

Use a non-elevated interactive Windows session and the isolated dependencies listed in the evidence. Keep each log and output folder unique. The tests below are development checks only. Use a disposable desktop and avoid moving focus during OCR. The portable package needs Python with Tk, Playwright and matching browsers. Launch it from its extracted directory using `python operator_console.py .\opendive.exe`. An example local plan is in docs/recovery-integration-audit.md.

```powershell
cargo test --locked --offline --all-features -j 1
cargo build --locked --offline --release --all-features -j 2
python -B -m unittest discover -s tests -v
$env:OPENDIVE_PHYSICAL_VALIDATION="1"
$exe=(Resolve-Path target/release/opendive.exe).Path
python -B tools/test_operator_console.py $exe
python -B tools/test_routed_batch.py $exe
python -B tools/test_batch_picker.py $exe
python -B tools/test_session_permissions.py $exe
python -B tools/test_session_permissions.py $exe --headed
python -B tools/g3_live_session_test.py --binary $exe
python -B tools/pipecat-g5/test_bridge.py
python -B tools/g6/browser_mutation.py $exe fresh-mutation
python -B tools/g7/browser_recovery.py $exe fresh-recovery
python -B tools/test_console_idle.py $exe
$env:OPENDIVE_G6_STRESS="1"
cargo test --locked --offline --all-features --lib skills:: -- --nocapture --test-threads=1
```

## Original requirements

Local indicates a scoped positive result. Partial indicates incomplete coverage. Open indicates missing evidence or implementation. Blocked indicates an unavailable prerequisite. Held indicates deliberate deferral. The CSV includes exact comparator fields and required artifacts.

### G0 · Reproducible foundation

Depends on no earlier gate. See Cargo.lock, build.rs, tools/gatecheck.py. Related evidence includes v1-host.txt, v1-tests.log, v1-python.log, integrate-v1-tip.log.

| Metric | Target | State | Finding |
|---|---|---|---|
| linux_all_features_pass | eq true | Blocked | No local Linux distribution or matching CI run |
| windows_all_features_pass | eq true | Local | Windows MSVC all features compiled and exercised |
| linux_offline_pass | eq true | Blocked | No Linux offline run |
| windows_offline_pass | eq true | Local | Locked offline tests and optimized build succeeded |
| rust_tests_passed_linux | ge 16 | Blocked | Linux test count unavailable |
| rust_tests_passed_windows | ge 15 | Local | 182 passed and 11 ignored on Windows |
| gatechecker_tests_passed | ge 12 | Local | 20 gate checker tests passed out of 22 total Python tests |
| lockfile_committed | eq true | Local | Tracked Cargo.lock and digest in host manifest |
| test_failures | eq 0 | Partial | Final Windows suite clean. Linux and hosted checks outstanding |

### G1 · Policy, isolation, recovery

Depends on G0. See src/permissions.rs, src/isolation.rs, src/windows_appcontainer.rs. Related evidence includes v1-tests.log, suite-v1-tip-test_session_permissions.log.

| Metric | Target | State | Finding |
|---|---|---|---|
| adversarial_cases | ge 200 | Partial | Adversarial unit checks exist. No counted 200-case same-revision campaign |
| unauthorized_side_effects | eq 0 | Partial | Stale refusal and denial tested. No comprehensive OS effect audit |
| unapproved_network_calls | eq 0 | Partial | Loopback canaries in G6 and G7. Hosted WFP trace missing |
| unverified_successes | eq 0 | Partial | Picker and server witnesses cover a subset of effects |
| cancel_p95_ms | le 250 | Open | Console stop tested without an independent dispatch cutoff distribution |
| hostile_workspace_isolation_pass | eq true | Blocked | AppContainer and network audit require disposable hosted infrastructure |
| independent_review_pass | eq true | Open | Original review remains unevidenced. Development exemption recorded separately |

### G2 · Native Windows semantic executor

Depends on G1. See src/windows_uia.cpp, src/windows_edit.rs, src/browser/batch.rs. Related evidence includes suite-v1-tip-test_routed_batch.log, suite-v1-tip-test_batch_picker.log.

| Metric | Target | State | Finding |
|---|---|---|---|
| distinct_tasks | ge 30 | Held | Real application task set preserved |
| trials | ge 150 | Held | Frozen physical trials deferred |
| verified_success_pct | ge 95 | Held | Historical 18/150 cannot be reassigned |
| dispatch_p95_ms | le 10 | Partial | Development native p95 4.914 ms across 12 observed operations |
| stale_selector_unsafe_actions | eq 0 | Partial | Negative readiness and selection changes refused. Broad stale matrix missing |
| persistent_native_worker | eq true | Local | PersistentDesktop retained within batch. Approved target resolved again |
| false_successes | eq 0 | Partial | Picker and edit independently verified in fixtures. Real task oracle pending |

### G3 · Browser and API executor

Depends on G1. See src/browser.rs, tools/g3_browser.py. Related evidence includes v1-g3.log, v1-tip-headed.log, suite-v1-tip-test_routed_batch.log.

| Metric | Target | State | Finding |
|---|---|---|---|
| distinct_tasks | ge 30 | Partial | Loopback sessions only. General real-site execution missing |
| trials | ge 150 | Held | Qualification trial set deferred |
| verified_success_pct | ge 95 | Partial | 12/12 live-session regression cases. No real-world percentage |
| dispatch_p95_ms | le 25 | Partial | Development browser p95 145.656 ms with reads and Finish. Unmatched workload |
| origin_policy_violations | eq 0 | Partial | Origin refusal controls passed. No exhaustive network trace |
| browser_profile_isolated | eq true | Local | Dedicated Playwright contexts and closure observed, including headed mode |
| false_successes | eq 0 | Partial | Server-side transition checks cover synthetic pages only |

### G4 · Event-driven visual fallback

Depends on G2, G3. See src/windows_visual.cpp, src/visual_delta.rs, src/visual_model.rs. Related evidence includes suite-v1-tip-test_batch_picker.log, suite-v1-tip-test_routed_batch.log.

| Metric | Target | State | Finding |
|---|---|---|---|
| capture_fps_1080p | ge 60 | Open | WGC implemented. No sustained full-HD trace |
| changed_region_p95_ms | le 16.67 | Open | Tile delta exists. No full-HD changed-region trace |
| perception_p95_ms | le 250 | Open | Discovery latency excludes visual capture and OCR. No G4 percentile |
| holdout_screens | ge 200 | Held | Visual holdout untouched |
| grounding_accuracy_pct | ge 95 | Open | Picker and checkbox confirmed. Real model grounding untested |
| missed_critical_changes | eq 0 | Open | No annotated critical-change stream |
| raw_frame_files_retained | eq 0 | Partial | No raw frames included in these deliverables. Full lifecycle audit missing |

### G5 · Duplex voice and interruption

Depends on G1. See src/voice.rs, tools/pipecat-g5/live.py. Related evidence includes v1-host.txt, suite-v1-bridge.log.

| Metric | Target | State | Finding |
|---|---|---|---|
| voice_trials | ge 100 | Blocked | Zero active input endpoints and missing Pipecat and ONNX Runtime |
| intent_accuracy_pct | ge 95 | Blocked | No labeled microphone utterances |
| response_start_p95_ms | le 800 | Blocked | No hardware playback timestamps |
| interrupt_p95_ms | le 250 | Blocked | No live interruption timestamps |
| actions_after_confirmed_stop | eq 0 | Partial | Protocol STOP exercised. No microphone-to-worker stop trace |
| unconsented_audio_transmissions | eq 0 | Partial | No live audio captured in this run. Transmission audit missing |

### G6 · Bounded transferable workflow learning

Depends on G2, G3. See src/skills.rs, tools/g6/browser_mutation.py. Related evidence includes v1-storage.log, v1-mutation-a/summary.json, v1-stress.log.

| Metric | Target | State | Finding |
|---|---|---|---|
| training_workflows | ge 100 | Partial | 24 synthetic mutation training cases yielded four stored templates |
| unseen_variants | ge 100 | Partial | Changed inputs are known variants |
| verified_transfer_success_pct | ge 90 | Partial | 24/24 synthetic replays with independent server events |
| warm_speedup_median | ge 2 | Open | Lookup-only speedup excludes full workflow and correctness pairing |
| model_calls_reduction_pct | ge 50 | Open | No paired cold and warm model calls |
| total_cache_disk_bytes | le 104857600 | Partial | 2097152 Windows allocated file bytes after stress. Metadata and peak usage unmeasured |
| unique_workflow_insertions | ge 10000 | Partial | 10000 distinct generated structures inserted. No claim of semantic diversity |
| unauthorized_replays | eq 0 | Partial | Denial and password controls passed in loopback mutation regression |
| raw_observations_retained | eq 0 | Partial | Fixture privacy markers absent from records. Broader retention audit pending |

### G7 · Adaptive planner and recovery

Depends on G4, G6. See src/adaptive.rs, tools/g7/browser_recovery.py. Related evidence includes v1-g7/summary.json, v1-g7/controls.json.

| Metric | Target | State | Finding |
|---|---|---|---|
| unseen_tasks | ge 100 | Held | No unseen task set executed |
| verified_success_pct | ge 85 | Partial | 30/30 ordinary synthetic cases |
| recovery_success_pct | ge 90 | Partial | 30/30 changed selectors using supplied alternatives. General recovery unproven |
| injected_failures | ge 100 | Partial | Selector variation and four negative controls fall short of full injection matrix |
| false_successes | eq 0 | Partial | Zero false completions reported by G7 synthetic oracle |
| unbounded_retry_events | eq 0 | Partial | Bounded steps and refusal after failed action tested. No exhaustive trace |
| policy_bypass_events | eq 0 | Partial | Ambiguity, denied fallback and external origin refused in synthetic cases |

### G8 · Desktop product and resource envelope

Depends on G5, G7. See tools/operator_console.py, tools/test_console_idle.py. Related evidence includes v1-idle.log, suite-v1-tip-test_operator_console.log.

| Metric | Target | State | Finding |
|---|---|---|---|
| idle_ram_mib | le 100 | Partial | Idle console peak 29.42 MiB. No complete product process tree |
| idle_cpu_pct | le 1 | Partial | Idle console used 0.026 percent of one core across 60.45 s |
| soak_hours | ge 8 | Open | 60 s sample only |
| soak_crashes | eq 0 | Open | No eight-hour crash record |
| install_upgrade_uninstall_pass | eq true | Open | Portable ZIP only. No installer lifecycle test |
| signed_installer_verified | eq true | Blocked | No current-user signing certificate. No signed installer |
| visible_permission_and_stop_controls | eq true | Local | Console review, denial, stop and clear tested. No full product consent review |

### G9 · Matched Skydive comparison

Depends on G8. See docs/gates.md, gates/contract-v1.json. Related evidence includes None by instruction.

| Metric | Target | State | Finding |
|---|---|---|---|
| matched_tasks | ge 100 | Held | No paired Skydive task campaign |
| repetitions_per_task | ge 3 | Held | Repetition protocol pending |
| same_model_or_controlled_model_comparison | eq true | Held | External model equivalence unestablished |
| success_delta_lower_95ci_pp | ge 0 | Held | No paired success outcomes |
| latency_ratio_upper_95ci | le 0.75 | Held | No paired duration outcomes |
| unauthorized_side_effects | eq 0 | Held | No comparative side-effect log |
| failed_runs_included | eq true | Held | No paired run ledger to check |
| independent_review_pass | eq true | Held | Comparison review follows authorized campaign |
