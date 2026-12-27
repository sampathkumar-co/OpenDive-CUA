# R2 native provider recovery and failure diagnosis

Date: 2026-12-17. All edits on recovery/opendive-v1. No frozen gate metric or denominator changed.

## Recovered source
- a4bfebd4d6c94139e6dda92dcd70b114f2bd7f76: ported the UIAutomation8 connection (1000 ms) and transaction (1500 ms) timeout setup from 9387759. Existing supervisor deadline stays in force. These are per-provider-call timeouts, not proof of total task latency.
- c4d71aa97d57499f8ed87ccead39fce4e94f7539: ported path-pinned appearance verifier and native click count fixture from 5d138a1, 085ebbb, 21ed306. Preserved current native ABI, hosted fallback, fresh target identity, visible-witness absence and uniqueness checks, bounded traversal, whole-window goal scope and separate approval. New ordinary-window route is not yet qualified.
- This commit: replace fixed startup sleep in native pattern/appearance fixtures with bounded independent visible-window and WM_NULL responsiveness handshake. Do not retry a failed production action or drop failed trials. Setup durations logged separately. This addresses a plausible startup race; raw logs establish an initial window-count mismatch, not its definitive cause.

## Exact revision evidence
All seven observed hosted workflows succeeded on deed54e96a42deb3e687c2e0eec21bc554a320b5 (Rust 49985999235, Linux G1 49985999267, Windows G1 49985999266, Linux G2 49985999263, Windows G2 49985999257, G3 49985999256, gate checker 49985999273). Later revisions require new tests.

## Failure ledger (raw job logs inspected)
| ID | Source revision/run/job | Actual failing boundary | Disposition |
| --- | --- | --- | --- |
| A011 | 8702045 / 49985291176 / 154075808643 | pattern_tests, tools/g2_uep_procedural.py:169: initial desktop_inspect returned a PID-filtered window count other than one; assertion before native mutation | preserve failure; bounded independent setup handshake; rerun |
| A012 | 21ed306 / 49739780028 / 153225455068 | Production COM UIA actions: 4/150 attempted and verified; missing or ambiguous UIA target (104, 50004) | do not transplant full failed integration tree; provider timeout candidate tested separately; root cause still open |
| A004 | 0d6fd092 / 49978361015 / 154053192018 | Linux native_multi_control_fixture, src/linux_atspi.rs:479:70: AT-SPI remote method failed after first two successful multi-control trials | recover with Linux-specific diagnosis, not Windows changes |
| A003 | 6fa6a0a / 49979890219 / 154058217841 | G5 test_approved_read after approval: access denied (os error 5); 4 other broker tests passed; loaded fixture STOP p95 15.830 ms is not physical speech latency | investigate ACL/token/worker path and later G5 revisions, no permission widening |

Original failed runs remain recorded. Later passes do not erase them. Full raw artifact archives not independently backed up yet.

## Pending reconciliation
The cached proposal metadata optimization in 9387759 is deliberately not ported yet. Current code checks live identity and labels; stale cached labels or privacy transitions must not widen observations or create false uniqueness. Require independent A/B equivalence and adversarial stale/secret/foreign-node tests before adoption. The provider-transfer oracle-only commit 122ded8 is preserved in the original branch; retain the old protocol/results and evaluate the changed verifier as a separately labeled revision, not as a retroactive holdout win. G4/G5/G6/G7 branch recovery and physical testing remain pending.
