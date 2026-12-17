# Recovery R1/R2 branch reconciliation — 2026-12-17

Inventory compared at recovery revision 8702045d7ca83c134e5914bdfbc76606077ebaf9. An ancestor relationship proves commit inclusion, not absence of later regressions or full qualification.

| Source | Source head | Unique commits relative to recovery | Disposition |
| --- | --- | ---: | --- |
| G2 application discovery | 25ec81ffae815498274481fd92687f42ac19bc8c | 0 | Already in ancestry; test behavior |
| G2 semantic | 6a776b53835a32d496b45c0f4e095611b5706ba2 | 0 | Already in ancestry |
| G2 UEP v2 | b428a0ed93d833780ebd032af48c484abe39beb2 | 0 | Already in ancestry |
| G3 browser/API | 9a434044249b381da8d0ef94843af74211a4b4b2 | 0 | Already in ancestry |
| G3 model interface | 883683c3e36940f68f523d335a8b18a130715547 | 0 | Already in ancestry |
| G2-on-G1 | c2f0aef443c43f20add7354fd760ec976d11c40d | 0 | Already in ancestry |
| G3-on-G1 | fafcb64ee70986e4102cbcb9194691efe2360759 | 0 | Already in ancestry |
| G2 generalized local | af1f9f63936a99660bd7c000ebff51ee44a1e71c | 0 | Already in ancestry |
| G2 generalized control | 782df392aabd8a94af4d3338d22ee3987b4747e5 | 1 | Workflow-only; compare triggers and protocol |
| G2 provider transfer | 122ded8fd863ab324c5541640ef37b679797f414 | 1 | Oracle change only; inspect independence before adoption |
| G2 live model pilot | 5478e68e008c8aed95edc64fe330b77530b12e7a | 2 | Preserve pilot tooling; no automatic paid inference |
| G2 generalization holdout | df91210886f3e9ed2227be73a8bc2f3bb98c1348 | 1 | Preserve original frozen protocol; do not overwrite newer manifest |
| Unified remediation | 21ed30674b9238178af15f49baa9606265dbc4f5 | 4 | Review five changed files; see below |
| G4 visual fallback | 0e102eb9e5e4ffb4d4321bcfc9ebcbacec6eb41f | 1 | Six public Kaggle preparation files; separate G4 recovery |
| main | 97aee551110601ebef74ced0b347edf17b5ce33c | 2 | README only; reconcile documentation later |
| G6 | 6248f54fb170ecf41f9264c064dcca0b6110480b | 56 | Later scoped integration |
| G7 | 0d6fd0928bf86a04821fe8efc05573c5235ee623 | 73 | Later scoped integration |

## Divergent unified G2 changes
- 9387759: bounded COM timeouts and cached proposal metadata.
- 5d138a1: ordinary path-pinned button appearance verification; whole-window scope required.
- 085ebbb: independent native fixture and duplicate-invoke test.
- 21ed306: bounded cross-process WM_GETTEXT fixture oracle.

Affected files: src/desktop_goal.rs, src/semantic.rs, src/windows_uia.cpp, tools/g2_uep_procedural.py, tools/windows-g2/uep_fixture.cpp. Source must be adapted to the newer native ABI, not overwritten. Prior Windows G2 CI failed on 21ed306; do not mark this recovered or adjust oracle to force a pass.

## Foundation audit increment
0f08ddd adds caller-side worker preflight, removes the configured OpenDive model key from ordinary action workers, and uses terminal-safe exact JSON for model request consent. These are defense-in-depth controls, not general process-environment isolation. Dedicated inference workers retain explicit credential access. Existing isolated worker env_clear remains.
G0 evidence verifier now refuses Python optimized mode and checks full cargo command arguments, required tool versions and distinct log paths. Added synthetic negative tests; only real build evidence counts toward G0 runtime qualification.

Still open: full independent source/security review, raw artifact preservation, cache trust and ownership, system worker and network policy audit, remaining unclassified branches, integration regression and full physical G2 qualification. No gate certified by this record. No laptop required for these source changes.
