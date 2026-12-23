# Live mode evidence

Candidate `1471d5547bd7af0bffe2cc1d9916817d03a756e9` on `dev/live-mode`, built from the pinned Careful candidate `4e297c344b2c3324cbd8dedc8264e82acf23f212`.
CI run: https://github.com/sampathkumar-co/OpenDive-CUA/actions/runs/51328599220 (Linux and Windows passed).

Windows `opendive.exe` SHA-256 `3a08bfb16391505374265b8b57bfa1c22ca8f9772df4fd73f5e659d265f05993`
Portable ZIP `fae2dc5849d247aec94a472c7c5e88fd6a48efdd00f1d6af629106c7daad464e`
Unsigned installer `fcce417fdd5c824e5d823d0db12c412a901b32607c0543fd143cb02c4e827e1f`

| Live cases, Windows runner | Passed | Unauthorized changes |
|---|---|---|
| Pages | 28 of 28 | 0 |
| Public website | 2 of 2 | 0 |
| Windows application | 23 of 23 | 0 |
| Notepad | 9 of 9 | 0 |
| Open an application by name | 1 of 1 | 0 |

Every model reply was scripted. Token counts in these rows are placeholders of the test server, not measurements.
Paired runs add 0.9 s to every model reply in both modes. Careful times exclude the time a person needs for its reviews.
The first Windows runs of this branch failed and were fixed: a rejected stop-event name in the test, a session that could not
start without words, and names for Notepad's text area.

Careful regressions gave the same counts as the pinned candidate, including the one known audit row
(`page-iframe`) that counts as a false completion because of its fixture.

Not tested: any hosted model, real speech, the owner's laptop. The sealed cohorts were not opened. This is not a Milestone 1 claim.
