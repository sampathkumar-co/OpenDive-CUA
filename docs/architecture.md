# Architecture and advancement gates

Intent -> deterministic parser / verified cache / optional model -> typed plan -> policy -> executor -> independent postcondition -> event -> bounded learning.

Core principle: use the cheapest available execution route that can independently establish the intended outcome. A visual model is a fallback, not the primary execution mechanism. Model text is untrusted; no shell execution action exists.

Next gates (not implemented):
1. Compile and test on both platforms. Add Windows desktop smoke tests in a real interactive session.
2. Persistent Windows UI Automation COM worker in Rust and window-scoped selectors. Require postcondition predicates, stale selector detection, deadlines and cancellation.
3. Browser DevTools worker limited to a dedicated profile, explicit origins and verified actions.
4. Event-driven screen capture with changed-region detection and a local perceptual model; no retained frames by default.
5. Parameterized skill compiler, explicit data provenance and replay verification; mutation workflows must be reauthorized.
6. Voice duplex streaming with push-to-talk, interruptible execution and visible controls.
7. Desktop UI, signed installer, sandbox isolation and capability-scoped consent.

Do not claim model-level self-learning: current learning is safe exact-intent plan reuse. Cache budget covers payload bytes only, not filesystem allocation; single writer only. Future database implementation must account for journal, indexes and compaction.
