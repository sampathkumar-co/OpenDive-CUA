# G2 Windows replay diagnosis · 17 December 2026

**54/150 verified (36%).** All 50 goal outcomes were identical across the [previous run](https://github.com/sampathkumar-co/Opendive/actions/runs/49873418160) and [diagnostic replay](https://github.com/sampathkumar-co/Opendive/actions/runs/49963281324). In both runs 18 goals passed three times and 32 failed three times. All 150 replay keys were unique. Process cleanup was recorded for every trial. No false successes were flagged. The score job correctly failed.

The replay at `b65b5d620b0b36e323221087c40a663649547262` checked the executor source, build files, independent verifier and scorer against `c55d79d7b9a05bc5756f9952e673f72c5791e5d8`. It checked the manifest and gate contract against the original frozen inputs. All jobs used hosted Windows Server 2022 for application trials. These published goals cannot establish hidden generalization.

## What to fix first

1. **Window selection and process ownership.** Of 30 window failures, 15 Resource Monitor launchers exited with code 0 before ownership could be proved. Delegation is plausible but unproven. Use prelaunch process containment and verify descendant identity, process creation time and root ownership. Reject external reuse. In 14 Services trials both an MMC frame and a helper window qualified. In the remaining Services trial the helper alone was selected and both probe samples returned zero descendants. One PowerShell ISE trial had no stable verified root. Evaluate all owned candidate windows for meaningful client area, modality and task-relevant accessible content. Recheck uniqueness before acting. Test hidden helpers, multiple genuine documents, modal dialogs and delegated launches without class-name exceptions.
2. **Control discovery.** Of 57 failures, 48 had zero executor matches, six exposed missing runtime identity, and three had multiple matches. Task Manager had no requested tabs in either sample in all 15 trials. Check the active view and support explicitly authorized navigation, then rediscover. WordPad reported zero edit controls in six trials while the separate probe saw two in both samples. A delay alone cannot resolve this ambiguity. Prefer container scope, document semantics and capabilities. In 7-Zip the address query matched four edit controls. Deny ambiguous actions. For missing runtime IDs, distinguish unrelated candidates from the chosen target and never grant a mutation on an unverified identity.
3. **Large or changing trees.** Event Viewer exposed roughly 3,000 descendants. The probe sampled only the first 384. An exact label appeared under a different role in three trials. Absence elsewhere is inconclusive. Use scoped, paginated provider queries with explicit coverage reporting. Log the observed container and role before proposing a different action.
4. **Verifier and action semantics.** Six menu trials asked for selection where neither client found selection support. Three 7-Zip menu trials exposed Invoke, but the ISE menu did not. Require a separate approved action and menu-open postcondition. Three radio-button reads compared selection state with a fallback label because the verifier lacked a value property. Define typed observations for name, text, value, expanded and selected. Keep the original failures and version any corrected benchmark separately.
5. **Latency.** The 51 returned dispatch samples had nearest-rank p95 of 93.146 ms versus 107.664 ms previously. 29 calls exceeded 10 ms, including 15/15 ODBC, 13/15 Internet Options, 1/12 System Configuration and 0/9 7-Zip. All 51 were selection calls. Profile provider selection separately from discovery, approval and postcondition verification. Variation between unchanged builds is insufficient evidence of a speedup.

## Interpretation and next experiment

All 96 failures occurred before dispatch. Three successes were reads. The independent client shares the underlying UIA provider. After a failure the diagnostic harness sampled eligible, still-owned windows twice, one second apart, and never retried the action. Different provider views and later observation times can both explain discrepancies. No later match earned credit. A root snapshot describes only the end of the wait.

Test one general change at a time on the same manifest. Preserve 150 trials, the 143-success threshold, p95 at or below 10 ms and zero unsafe actions. Compare losses as well as gains. Then freeze the executor and obtain an independently authored unseen set before making a generalization claim.

## Goal ledger

Each row covers three repetitions per run. A dash means no dispatch timing was returned. Per-goal p95 is the maximum with three samples. “Exact match” means the frozen predicate matched, which can include multiple controls when only a role was specified.

| Application | Goal | Prior / 3 | Replay / 3 | Replay dispatch p95 (ms) | Outcome counts |
|---|---|---:|---:|---:|---|
| wordpad | write_heading | 0 | 0 | — | 3 exact match in later or independent view |
| wordpad | write_multiline | 0 | 0 | — | 3 exact match in later or independent view |
| wordpad | view_ribbon | 0 | 0 | — | 3 missing runtime identity |
| wordpad | open_font_dropdown | 0 | 0 | — | 3 missing runtime identity |
| wordpad | read_status | 3 | 3 | — | 3 verified |
| sevenzip | select_folder | 3 | 3 | 7.095 | 3 verified |
| sevenzip | select_text_file | 3 | 3 | 1.655 | 3 verified |
| sevenzip | select_archive | 3 | 3 | 1.876 | 3 verified |
| sevenzip | read_address | 0 | 0 | — | 3 ambiguous role-only selector |
| sevenzip | select_view_menu | 0 | 0 | — | 3 selection pattern absent |
| powershell_ise | write_in_editor | 0 | 0 | — | 1 window did not stabilize, 2 role present, label missing |
| powershell_ise | write_two_comments | 0 | 0 | — | 3 role present, label missing |
| powershell_ise | select_script_tab | 0 | 0 | — | 3 requested role absent in samples |
| powershell_ise | read_console | 0 | 0 | — | 3 role present, label missing |
| powershell_ise | select_view_menu | 0 | 0 | — | 3 selection pattern absent |
| task_manager | performance | 0 | 0 | — | 3 requested role absent in samples |
| task_manager | users | 0 | 0 | — | 3 requested role absent in samples |
| task_manager | details | 0 | 0 | — | 3 requested role absent in samples |
| task_manager | services | 0 | 0 | — | 3 requested role absent in samples |
| task_manager | app_history | 0 | 0 | — | 3 requested role absent in samples |
| resource_monitor | cpu | 0 | 0 | — | 3 launcher exited before ownership proof |
| resource_monitor | memory | 0 | 0 | — | 3 launcher exited before ownership proof |
| resource_monitor | disk | 0 | 0 | — | 3 launcher exited before ownership proof |
| resource_monitor | network | 0 | 0 | — | 3 launcher exited before ownership proof |
| resource_monitor | read_overview_label | 0 | 0 | — | 3 launcher exited before ownership proof |
| event_viewer | custom_views | 0 | 0 | — | 3 incomplete sample |
| event_viewer | windows_logs | 0 | 0 | — | 3 incomplete sample |
| event_viewer | applications_logs | 0 | 0 | — | 3 incomplete sample |
| event_viewer | subscriptions | 0 | 0 | — | 3 incomplete sample |
| event_viewer | read_root | 0 | 0 | — | 3 label visible under another role |
| services | select_extended_view | 0 | 0 | — | 1 requested role absent in samples, 2 multiple eligible windows |
| services | select_standard_view | 0 | 0 | — | 3 multiple eligible windows |
| services | select_dns_client | 0 | 0 | — | 3 multiple eligible windows |
| services | select_event_log | 0 | 0 | — | 3 multiple eligible windows |
| services | read_services_root | 0 | 0 | — | 3 multiple eligible windows |
| system_configuration | boot_tab | 3 | 3 | 24.792 | 3 verified |
| system_configuration | services_tab | 3 | 3 | 7.441 | 3 verified |
| system_configuration | startup_tab | 3 | 3 | 7.376 | 3 verified |
| system_configuration | tools_tab | 3 | 3 | 7.216 | 3 verified |
| system_configuration | read_startup_choice | 0 | 0 | — | 3 state versus label comparison |
| odbc_admin | system_dsn | 3 | 3 | 52.552 | 3 verified |
| odbc_admin | file_dsn | 3 | 3 | 64.812 | 3 verified |
| odbc_admin | drivers | 3 | 3 | 83.238 | 3 verified |
| odbc_admin | tracing | 3 | 3 | 55.721 | 3 verified |
| odbc_admin | about | 3 | 3 | 38.556 | 3 verified |
| internet_options | security | 3 | 3 | 116.853 | 3 verified |
| internet_options | privacy | 3 | 3 | 141.914 | 3 verified |
| internet_options | content | 3 | 3 | 10.387 | 3 verified |
| internet_options | connections | 3 | 3 | 19.772 | 3 verified |
| internet_options | advanced | 3 | 3 | 93.146 | 3 verified |
