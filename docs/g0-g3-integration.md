# Combined G0–G3 candidate

Parents: G2 c2f0aef443c43f20add7354fd760ec976d11c40d, G3 fafcb64ee70986e4102cbcb9194691efe2360759. Both separate CI suites passed. Combined revision requires fresh evidence.

Known unresolved G1 regression: run 49569866317, Windows job 152632174646, worker cancellation p95 294.502 ms (maximum permitted 250 ms); do not discard this failed run. Independent review remains pending. Existing G1 security and all gate contracts unchanged. G2 needs production UIA mutation and 30 distinct Windows tasks; G3 needs broader real application coverage and origin-bound production network isolation. No formal qualification of G1–G3 or deployment to main.

New Windows read-only worker reuse and private Linux network namespace browser campaign are development improvements, not yet measured.
