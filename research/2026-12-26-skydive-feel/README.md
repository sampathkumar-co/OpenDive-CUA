# What OpenDive needs for the "Skydive feel" (2026-12-26)

**Answer:** latency is the main problem, but not in the Rust code. OpenDive waits several seconds for a whole plan, asks for approval at every step, and cannot yet see or operate apps. Skydive reacts in roughly 0.2-0.5 s because it runs a continuous see-and-act loop. A realistic first target for OpenDive is **0.5-1 s from screen change to action**.

Source revision: 97aee55. Research and measurement only; no runtime code changed.

## Where the time goes

| Part | Time | Basis |
| --- | --- | --- |
| Local engine, 32 approved reads, whole CLI | 3 ms | Measured here, Linux |
| Model wait before the first action | ~5 s | Third-party figure for GPT-6 Luna at default effort. OpenDive's model is set by the user, so theirs may differ |
| Human approval | one typed answer per action | Source code; time not measured |
| PowerShell start per desktop inspection | ~0.27 s plus loading UI Automation | Measured by another project, Windows 11 |
| Skydive, change to click | 0.18-0.5 s | Vendor clip and a competitor's test |

## Build order

| # | Change | Why now | Files | Done when |
| --- | --- | --- | --- | --- |
| 1 | Per-stage timing for every step | No model or Windows figure is ours yet | `engine.rs`, `main.rs` | Each step logs observe, model, approve, act and settle time |
| 2 | Configurable reasoning effort | Smallest change; published figures show 4.85 s falling to 1.09 s | `planner.rs` | Speed and plan accuracy compared at each level |
| 3 | Stop works during a model call | Needed before any loop; the call can block for 30 s | `planner.rs`, `main.rs`, `desktop.rs` | p95 at or below G1's 250 ms while a call is in flight |
| 4 | Optional approval of one exact plan | Removes a prompt per step (**owner decision**) | `approval.rs`, `policy.rs`, `main.rs` | Any change to the plan asks again |
| 5 | Persistent Windows worker, then verified press and set-value actions | Nothing can be operated without it | `desktop.rs`, `engine.rs` | G2 tasks on a real Windows PC |
| 6 | Continuous loop: observe, choose, check, act, confirm | This creates the feel | new loop module, `planner.rs`, `engine.rs` | p50 at or below 1 s from change to action |
| 7 | Browser worker over DevTools | Fast, and avoids a costly Chrome accessibility side effect | new module | G3 tasks |
| 8 | Screen capture and vision fallback | Only for apps that expose no control names | new module | G4 tasks |

Later: voice, local mouse model, speculative actions. Skydive can be used by typing alone.

Before writing step 5 from scratch, evaluate Cua Driver (Rust, MIT, Windows crate). Its latency is unpublished; avoid its AGPL `cua-perception` extension.

## Where the reports disagreed

- **Streaming the plan:** one track estimated 0.5-0.8 s saved; another found a project that measured only 74 ms. Both can hold: streaming helps long plans, but a loop with one short action per turn has little left to stream. So it is part of step 6, not a separate early step.
- **Hybrid at 0.25-0.4 s per step:** treat as a best case. It assumes 10-50 ms to read the screen, while the native track estimates 10-100 ms for a small window and found 314 ms for Chrome. The fast model's accuracy at picking controls is also untested.
- **Reading control names first:** right for native apps, wrong for Chrome pages. Use DevTools there.
- **Approval evidence:** "97% of prompts approved, 39% of plans rejected" is vendor data. It does not prove plan approval is safer, and one study saw upfront approval reduce later scrutiny.

## Owner decisions

1. **Approval rule.** `docs/g1-security.md` requires approval of every action, reads included. Recommendation: keep that as the default and add whole-plan approval as an opt-in. Consider broader session grants only after prompt-injection tests; a live loop needs them, because it reads untrusted screen content.
2. **Screen text leaving the PC.** Step 6 with a cloud model sends control names and text to a provider. It needs its own consent.
3. **Contract gap.** No G2-G4 threshold measures action-to-settled time, which is what a person feels. Suggest adding one; the frozen contract was not edited.
4. **Name.** Other public projects are already called OpenDive, including one that builds a similar live loop.

## Limits of this research

- OpenAI, Google, arXiv and several other sites are blocked in this environment. Claims about them rest on search extracts, and each file marks its weaker sources. Recheck before quoting publicly.
- Nothing was measured on Windows or with a live model.
- Skydive publishes no stage-by-stage timing. No public Skydive API was found.

## Files

1. [Skydive teardown](01-skydive-teardown.md)
2. [Open alternatives](02-open-alternatives.md)
3. [Model latency](03-model-latency.md)
4. [Native execution](04-native-execution.md)
5. [Interaction and consent](05-interaction.md)
6. [Local measurements](06-local-measurements.md)
