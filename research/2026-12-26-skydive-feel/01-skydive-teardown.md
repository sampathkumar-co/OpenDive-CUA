# 01. Skydive teardown (2026-12-26)

**Evidence limit:** direct page reads failed (openai.com, pastagi.com and arxiv.org are outside this session's network allowlist; I then stopped trying). Everything below comes from search-engine extracts, not full pages. **OFFICIAL** means an extract of an OpenAI page. Recheck before quoting.

## Headline
Skydive's reaction time is about 0.2-0.5 s, against about 4.7 s before. Whole tasks gain only about 5x, because apps still have to load. OpenAI has published no stage-by-stage latency.

## What each multiplier measures

| Claim | Measures | Label |
| --- | --- | --- |
| 17x Default, 26x Fastest | Seeing new information to clicking it, versus the same model (GPT-6.1 Terra, Fast tier) in older ChatGPT computer use [[1]](https://openai.com/index/meet-skydive/) | OFFICIAL |
| Over 5x | OSWorld 2.1 task time, ~11 to ~2 min, "similar" accuracy; reviewers found no published score [[1]](https://openai.com/index/meet-skydive/)[[2]](https://dev.to/its-tahir/openai-hasnt-published-a-paper-on-skydive-so-i-pieced-together-how-it-works-from-the-livestream-19j2) | OFFICIAL |
| Over 10x | "Prior computer use"; metric not shown in extract [[3]](https://deploymentsafety.openai.com/gpt-6-1-terra/skydive) | OFFICIAL, vague |

These do not conflict; they measure different things.

## Latency per action

| Test | Default | Fastest | Label |
| --- | --- | --- | --- |
| OpenAI target-click clip, 60 s; third parties read its counters | 276 ms (old: 4,656 ms) | 178 ms | INFERRED from official clip [[4]](https://orfloat.com/notes/openai-skydive/)[[5]](https://github.com/nagiflow/thunder-computer-use/pull/6) |
| Aim Trainer, 30 targets, by CMU | 504 ms, tier not found | | INDEPENDENTLY MEASURED, by a competitor [[6]](https://cmu-l3.github.io/blog/2026/flashcua/) |
| Grey dot turns green, to click | 502 ms, tier not found | | Reported; original method not found [[7]](https://eu.36kr.com/en/p/4114212328785665) |

4,656/276 = 16.9 and 4,656/178 = 26.2, so the clip readings match the official multipliers. The 276 vs 504 ms gap is unexplained; test, tier, network and region may all differ.

**Stages:** none published for Skydive. The only one reported is ~31 ms from command to execution, from one developer's telemetry [[8]](https://agihunt.info/en/p/1a28a8ca161f920267980d5249a); another project notes OpenAI's text does not support it [[9]](https://github.com/senoldogann/airtap/pull/95). PastAGI's stage ranges are placeholders [[10]](https://pastagi.com/engineering/openai-skydive-latency-teardown/).

**Closest measured proxy, not Skydive:** CMU FlashCUA, 1080p, one B300 GPU: capture and upload 25, vision encoder 16, prefill 20, decode 19, return and execute 20 = ~100 ms [[6]](https://cmu-l3.github.io/blog/2026/flashcua/).

**Whole tasks (OSWorld-50; baselines credited to cuaspeedrun.com)** [[6]](https://cmu-l3.github.io/blog/2026/flashcua/):
- Default: 13.4 s median, 20.7 s mean, 87.6%.
- Fastest: 7.98 s median, 13.0 s mean, 88.3%.
- One secondary report puts slower frontier setups at 91-96% in 48-88 s [[11]](https://mlq.ai/news/cmus-flashcua-runs-an-open-qwen4-agent-at-about-100-ms-per-turn/), so speed may cost some accuracy.

## Architecture
- **Screen:** live video of the whole desktop, seen even while actions run. Voice enters the model directly as audio tokens. OFFICIAL [[1]](https://openai.com/index/meet-skydive/)
- **Model:** GPT-6.1 Terra, with a rebuilt model-to-computer layer and optimized inference. OFFICIAL [[1]](https://openai.com/index/meet-skydive/)[[3]](https://deploymentsafety.openai.com/gpt-6-1-terra/skydive)
- **Transport:** WebRTC, attributed to OpenAI's Justin Uberti [[12]](https://latent.space/p/ainews-template-substack-style-6ccd999f58f86e89/). Client teardowns report ScreenCaptureKit/VideoToolbox H.264, Opus audio, and JSON commands on an ordered data channel [[13]](https://github.com/aezizhu/skydive-reverse-engineering)[[14]](https://github.com/colonelpanic8/freefall). Third-party observation; not in the official extracts.
- **Loop:** a service reportedly queues frames and gives the model the newest; it mostly outputs nothing and occasionally emits a short command [[8]](https://agihunt.info/en/p/1a28a8ca161f920267980d5249a). Third-party observation.
- **Context reuse:** persistent KV cache, token pruning and speculative decoding are INFERRED; the teardown says so itself [[15]](https://github.com/ramitbuilds/OpenSkydive/blob/main/docs/REVERSE_ENGINEERING.md).
- **Frame rate:** unknown. "30 FPS" and "3-5 FPS effective" are unverified.
- **Safety:** fast probes check responses and actions synchronously; flagged items go to a lower-latency reasoning monitor. OFFICIAL [[3]](https://deploymentsafety.openai.com/gpt-6-1-terra/skydive)

## What feels fast, what fails
- **Fast:** starts acting while you are still speaking [[2]](https://dev.to/its-tahir/openai-hasnt-published-a-paper-on-skydive-so-i-pieced-together-how-it-works-from-the-livestream-19j2). Reviewers often call it faster than themselves [[16]](https://damex.digital/blog/openai-skydive-review/).
- **Slow:** app and page loads, dense Figma boards, brief hangs on window resizing [[16]](https://damex.digital/blog/openai-skydive-review/).
- **Fails:** clicked the wrong button before the user finished speaking [[17]](https://community.openai.com/t/skydive-feels-magical-but-it-still-has-problems/1442215); published an article without review; moved 3 of 5 files [[16]](https://damex.digital/blog/openai-skydive-review/).
- **Security:** 6 of 24 retested red-team findings still fully reproduced, 2 partly (system card, via reviews) [[18]](https://neuraltrust.ai/blog/chatgpt-skydive). Audio from a call reportedly triggered an action [[19]](https://mlq.ai/news/zoom-researcher-says-an-audio-clip-on-a-call-made-openais-skydive-act/).

These are anecdotes, not failure rates.

## Platforms, price, control (OFFICIAL)
- Mac 14 Dec, Windows 18 Dec [[1]](https://openai.com/index/meet-skydive/). Mac needs macOS 26 or later [[20]](https://help.openai.com/en/articles/20001745-using-skydive-on-mac-and-windows).
- Default: Pro 100/200/500 (not EEA, UK, Switzerland) and Business Premium. Fastest: Pro 500 only [[21]](https://developers.openai.com/codex/features/skydive).
- Weekly: 5, 10, 25 h Default; 2.7 h Fastest; Business Premium 5 h [[1]](https://openai.com/index/meet-skydive/). 50 vs 500 credits/min [[22]](https://help.openai.com/en/articles/12642688-chatgpt-rate-card-for-plus-pro-and-business). Silent listening counts [[21]](https://developers.openai.com/codex/features/skydive).
- **Stop:** button, or (Mac) Esc twice within 1 s [[20]](https://help.openai.com/en/articles/20001745-using-skydive-on-mac-and-windows)[[21]](https://developers.openai.com/codex/features/skydive). User input always takes priority [[1]](https://openai.com/index/meet-skydive/).
- **Approval:** no prompt per action. It pauses a few seconds for review before certain actions, such as sending messages or permanent deletion [[1]](https://openai.com/index/meet-skydive/).

## API access
- **Skydive:** no public API found; a 20 Dec forum post requests one [[23]](https://community.openai.com/t/feature-request-skydive-api-sdk-for-autonomous-ai-agents/1442783). Freefall uses an undocumented endpoint with a user's Codex login [[14]](https://github.com/colonelpanic8/freefall); unsuitable as a foundation.
- **GPT-6.1 Terra:** in the API with computer use, but no video input. OFFICIAL [[24]](https://developers.openai.com/api/docs/models/gpt-6.1-terra)
- **GPT-Live-1.2:** in the API over WebRTC with H.264 video and function calling, $0.07/min with video; it may miss brief movement or small text. No computer-use support found. OFFICIAL [[25]](https://developers.openai.com/api/docs/guides/voice-webrtc)[[26]](https://developers.openai.com/api/docs/pricing)
- **Rebuilt loop, public API, same model:** typed-command latency reportedly fell from 2.9-3.5 s to 0.56-0.62 s [[27]](https://wpnews.pro/news/how-live-computer-use-works-openskydive). One developer's figure. That loop gathers changes every 250 ms and sends when the previous answer ends [[28]](https://github.com/Alezander9/OpenDive).
- **Counter-evidence:** another project measured only 74 ms p50 gain from executing steps as they stream; its key cost was per-thread warm-up [[9]](https://github.com/senoldogann/airtap/pull/95).

## What this means for OpenDive
- **Build the continuous loop first.** One blocking call plus a fixed plan cannot react to the screen.
- **Target 0.5-0.6 s from change to action** on a public API. Sub-300 ms probably needs a hosted or local fast model (INFERRED).
- **Keep a warm session and allow "do nothing" answers.** Measure before investing in streamed-step execution.
- **Replace approval on every action** with synchronous checks, a review pause for irreversible actions, instant stop, and user input priority. Do not act on half-finished speech.
- **Benchmark three things separately:** reaction time, task time, success rate. Log every stage; Skydive's are unpublished.

## Sources
1. https://openai.com/index/meet-skydive/
2. https://dev.to/its-tahir/openai-hasnt-published-a-paper-on-skydive-so-i-pieced-together-how-it-works-from-the-livestream-19j2
3. https://deploymentsafety.openai.com/gpt-6-1-terra/skydive
4. https://orfloat.com/notes/openai-skydive/
5. https://github.com/nagiflow/thunder-computer-use/pull/6
6. https://cmu-l3.github.io/blog/2026/flashcua/
7. https://eu.36kr.com/en/p/4114212328785665
8. https://agihunt.info/en/p/1a28a8ca161f920267980d5249a
9. https://github.com/senoldogann/airtap/pull/95
10. https://pastagi.com/engineering/openai-skydive-latency-teardown/
11. https://mlq.ai/news/cmus-flashcua-runs-an-open-qwen4-agent-at-about-100-ms-per-turn/
12. https://latent.space/p/ainews-template-substack-style-6ccd999f58f86e89/
13. https://github.com/aezizhu/skydive-reverse-engineering
14. https://github.com/colonelpanic8/freefall
15. https://github.com/ramitbuilds/OpenSkydive/blob/main/docs/REVERSE_ENGINEERING.md
16. Review roundup extract; individual page not isolated. Candidates: https://damex.digital/blog/openai-skydive-review/ , https://karozieminski.substack.com/p/openai-skydive-for-mac-review
17. https://community.openai.com/t/skydive-feels-magical-but-it-still-has-problems/1442215
18. https://neuraltrust.ai/blog/chatgpt-skydive
19. https://mlq.ai/news/zoom-researcher-says-an-audio-clip-on-a-call-made-openais-skydive-act/
20. https://help.openai.com/en/articles/20001745-using-skydive-on-mac-and-windows
21. https://developers.openai.com/codex/features/skydive
22. https://help.openai.com/en/articles/12642688-chatgpt-rate-card-for-plus-pro-and-business
23. https://community.openai.com/t/feature-request-skydive-api-sdk-for-autonomous-ai-agents/1442783
24. https://developers.openai.com/api/docs/models/gpt-6.1-terra
25. https://developers.openai.com/api/docs/guides/voice-webrtc
26. https://developers.openai.com/api/docs/pricing
27. https://wpnews.pro/news/how-live-computer-use-works-openskydive
28. https://github.com/Alezander9/OpenDive
