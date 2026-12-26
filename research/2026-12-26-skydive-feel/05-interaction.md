# 05 Interaction, consent and control

2026-12-26, source revision 97aee55. Nothing was run; repository statements come from reading the source.
**[F]** = page fetched. **[S]** = search excerpt only, because this session's network blocks the site; check before quoting.

**Answer:** the feel comes from acknowledging instantly, showing intent, yielding to the user at once, and prompting only where it matters. OpenDive can have all four without voice. It does need the owner to decide on the every-action consent rule.

## Sourced facts

### Response time
- 0.1 s feels like direct manipulation; under 1 s keeps the user's flow; about 10 s is the attention limit. These are guidelines rooted in 1960s work, not hard limits. [S] https://www.nngroup.com/articles/website-response-times/
- Showing work can make a wait more acceptable than an instant, identical result (five experiments, travel and dating sites). [S] https://pubsonline.informs.org/doi/fpi/10.1287/mnsc.1110.1376
- Counter-evidence: in chat tasks, answers after 2 s were rated *less* thoughtful than after 9 s or 20 s. This is not GUI control. [S] https://arxiv.org/abs/2604.06183
- I found no controlled study isolating a visible agent cursor or intent preview.

### How products handle control
- **Skydive:** typed or spoken steering during any action; Stop, or Esc twice within 1 s; moving the mouse or typing takes over, and it can resume when you pause. [S] https://learn.chatgpt.com/docs/features/skydive
- Its help page admits "some actions may continue" after user input. [S] https://help.openai.com/en/articles/20001745-using-skydive-on-mac-and-windows
- It pauses a few seconds for review before actions such as sending a message or permanently deleting files. [S] https://openai.com/index/meet-skydive/
- Praise: one reviewer said it uses their Mac better than they do. [S] https://www.cultofmac.com/reviews/hands-on-chatgpt-skydive-on-mac
- Complaints: a permission pop-up was dismissed before WIRED's reviewer saw what was clicked [S, secondary] https://superpowerdaily.com/posts/wired-gets-skydive-to-edit-video-and-haggle-through-a-mirrored-iphone ; user and agent fight over input [S] https://community.openai.com/t/skydive-faster-screen-perception-and-simultaneous-user-input/1443901
- **Claude computer use:** approval per app per session; browsers and trading apps view-only, terminals click-only; Esc stops; its terminal is excluded from screenshots so prompts cannot feed back to the model. [F] https://code.claude.com/docs/en/computer-use
- **Claude in Chrome:** even with a site always allowed, it still asks before downloads, sensitive input and authorizations. [F] https://support.claude.com/en/articles/12902446-claude-in-chrome-permissions-guide

### Approval fatigue
- Claude Code users approve 97% of single prompts, but reject 39% of plans. In a 1,053-person test, reviewers caught 13.6% of dangerous commands; catch rates fell from about 17% to 5% after 50+ prompts. Vendor data, published to support its automatic mode. [F] https://claude.com/blog/auto-mode-default-in-claude-code
- That automatic checker still missed 17% of real overeager actions in earlier testing (n=52). [F] https://anthropic.com/engineering/claude-code-auto-mode
- 48-person computer-use study: problem actions reached execution in 58% of sessions with plan-based oversight versus 85% without. Whether users stopped them better was inconclusive, and authors saw upfront approval inhibit later scrutiny. [S] https://arxiv.org/abs/2604.04918
- Another 48-person study: 81% preferred intermediate confirmation to confirming at the end; tasks finished 13.54% faster. [S] https://arxiv.org/abs/2510.05307

### Injection when approvals are relaxed
- One calendar invite hijacked Perplexity Comet to read local files (disclosed March 2026, reported patched). In August the same researchers showed chains against five agentic browsers, Claude in Chrome included. [S] https://www.businesswire.com/news/home/20260805803998/en/Zenity-Labs-Exposes-the-Full-Scope-of-PleaseFix-a-Vulnerability-Class-Enabling-Zero-Click-Attacks-Across-Leading-Agentic-Browsers ; first case: [S] https://www.helpnetsecurity.com/2026/03/04/agentic-browser-vulnerability-perplexedbrowser/
- Cursor CVE-2025-54135: injected text wrote a config file that ran without approval. [S] https://www.catonetworks.com/blog/curxecute-rce/
- Prompts are attackable too: padding pushes the dangerous part out of view. [S] https://checkmarx.com/zero-post/bypassing-ai-agent-defenses-with-lies-in-the-loop/
- Vendor best case for browser use was a 1.4% attack success rate, called "meaningful risk". [F] https://www.anthropic.com/research/prompt-injection-defenses
- A plan fixed before reading untrusted data blocks added actions, but arguments can still be manipulated. [S] https://arxiv.org/pdf/2506.08837

### Voice
- Externally measured medians were 2.4–3.1 s for Pipecat, LiveKit and GPT-Live (Spanish phone calls). [S] https://arxiv.org/pdf/2611.19118 A small case study (36 turns, one operator) reported a 758 ms median from final voice detection to server audio. [S] https://arxiv.org/pdf/2609.20995 G5's 800 ms **p95** is therefore demanding.
- On-device from Rust: sherpa-onnx has Rust bindings, Windows x64, streaming recognition, voice detection and TTS (Apache-2.0). [F] https://github.com/k2-fsa/sherpa-onnx Silero voice detection takes under 1 ms per 30+ ms chunk (its own figure). [F] https://github.com/snakers4/silero-vad I found no Rust latency figures.
- Skydive itself can be used by typing, without microphone access (Skydive docs above).

### Interrupting in-flight work
- Model call: closing the connection cancels a synchronous OpenAI Responses call (OpenDive uses Chat Completions; not confirmed there). [S] https://developers.openai.com/api/docs/guides/background
- UI Automation: transactions time out after 20 s by default. [S] https://learn.microsoft.com/windows/win32/api/uiautomationclient/nn-uiautomationclient-iuiautomation2 `CoCancelCall` can request cancellation, but only after it is enabled on that thread. [S] https://learn.microsoft.com/windows/win32/api/combaseapi/nf-combaseapi-cocancelcall
- Takeover: Windows marks injected mouse events, so real input is distinguishable. Slow hooks are silently removed; Microsoft suggests raw input. [S] https://learn.microsoft.com/en-us/windows/win32/winmsg/lowlevelmouseproc

## OpenDive today (source reading)
- `planner::cloud` blocks for up to 30 s; Ctrl-C only sets a flag, checked after it returns. `desktop.rs` runs PowerShell with no timeout.
- The model sees only the user's instruction, so today's plans are fixed before any untrusted content is read. An observe-act loop ends that protection.

## Proposal: consent model (mine, not sourced)

A **session grant** is made by the user, held in memory, and names: folder, apps, sites, action types, whether content may go to a named model, a step limit and an expiry. Plans, screen text and cached skills can never create or widen it.

| Action | Inside grant | Always prompt |
|---|---|---|
| List, Exists | Auto | Outside folder: refuse |
| Read | Auto, shown locally | Likely secrets; sending content to a model not in the grant |
| Mkdir, Create | Auto if the exact path and content were in the approved plan | Anything not in that plan |
| DesktopInspect | Auto, local | Sending window titles to a model not in the grant |
| Launch | Still disabled; later, auto for named apps | Any other app; terminals |
| Click | Auto if the control is identified by name and role in a granted app | Pixel-only or unclear target; consequential control |
| Type | Auto in ordinary fields of granted apps | Passwords, payment, terminals |
| Navigate | Auto within granted sites | New site (URLs can leak data) |
| Submit, send, buy, delete, upload, authorize | Never | Every time, with exact target and content |

Rules:
- Silence means no. Do not copy Skydive's timed pause as consent.
- The agent must be unable to click or see OpenDive's prompts, or answer system permission dialogs.
- Long content is summarized with its size and full view, so nothing scrolls away unseen.
- "Undo" is only offered where real. Create never overwrites, but OpenDive has no delete action and isolated mode grants no delete right, so undo needs new code.

### Conflict with G1: owner's decision
`docs/g1-security.md` says every action, **including reads**, is approved interactively; README repeats it, and tests such as `consent_denies_read` and `multi_step_approvals_do_not_reuse_input` cover it. This proposal breaks that rule. The frozen contract JSON has no per-action metric, and the G1 gate text says "capability scoped policy, consent", so I read it as a control change, not a threshold change.

- **A.** Keep every-action consent: strictest per action, but no Skydive feel.
- **B.** One approval for the exact, complete plan. Smallest change; safe while plans precede untrusted content.
- **C.** Session grants as above; needed for a live loop.

I recommend B now as opt-in, C only with G2/G3 injection tests, and A as the default until both are reviewed.

## Recommended changes (ranked by effect on feel)
1. **Replace per-action prompts with one exact-plan approval, then session grants** (owner decision).
2. **Make Stop and takeover immediate:** global stop key, real mouse/keyboard input pauses, resume only when told. Abort model calls, discard late results, split typing into chunks, re-check state afterwards. Keep G1's 250 ms p95.
3. **Acknowledge within 100 ms and show intent:** highlight the target and name the action before it happens; plain status instead of JSON.
4. **Accept steering while running:** a new instruction cancels pending steps and replans inside the same grant.
5. **Defer voice:** typed steering first, then push-to-talk with on-device recognition; full duplex last.
