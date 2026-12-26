# Open low-latency computer-use systems (2026-12-26)

**Answer:** One open system, FlashCUA, reports faster clicks than Skydive, but on a server GPU and with lower task accuracy. Several of its speed techniques sit in the runtime around the model, and OpenDive can copy those.

**Evidence quality.** GitHub pages were read directly, through a summarising fetch tool. `[S]` means seen only in a search summary, so the linked page is a likely source, not a checked one. arxiv.org and openskydive.ai are blocked here, so no paper nor "How live computer use works" was read. Numbers are the project's own unless stated; I found no independent replication.

## Comparison

| System | Measured speed (setup) | Accuracy | OS | Licence | Runs on a laptop? |
|---|---|---|---|---|---|
| [FlashCUA](https://github.com/Pranjal2041/flashcua) (CMU) | 219 ms/target; ~100 ms capture to action on short turns (Qwen4-35B-A3B, 1× B300) | OSWorld-50: 75.8% [[S]](https://i6eal.de/en/newsroom/flashcua-open-source-alternative-openai-skydive/) | Client: Linux, macOS. Windows not mentioned | Apache-2.0 code; weights separate | No: server GPU |
| Skydive (closed), as measured by FlashCUA's authors | [504 ms/target](https://github.com/Pranjal2041/flashcua) | OSWorld-50: 87.6%, default mode [[S]](https://i6eal.de/en/newsroom/flashcua-open-source-alternative-openai-skydive/) | macOS app [[S]](https://latent.space/p/ainews-template-substack-style-6ccd999f58f86e89/) | Closed | Cloud |
| [Dexter-1 0.8B](https://github.com/Steelman-Labs/dexter) (mouse model, needs a planner) | [147 ms/step, RTX 3090, Windows port](https://github.com/Pirog17000/dexter-windows); [25–41 ms, RTX 4090, measured by DeskDive](https://github.com/lymvista/DeskDive/blob/main/docs/benchmarks.md) | No standalone score found; port author saw some wrong and missed clicks | Windows, Linux, macOS | Apache-2.0 code; confirm weights | Possibly, with an NVIDIA GPU (~2.6 GB VRAM). Apple path: 700 ms+ |
| [OpenSkydive-9B v0.2](https://github.com/approximatelabs/OpenSkydive) | 112 ms/step; 130 ms with reasoning (RTX PRO 6000) | OSWorld Holdout-60: 40% | Linux, macOS harness | Apache-2.0 code; weights terms unread | No: ~18 GB VRAM |
| [MiniSkydive](https://github.com/MiG-NJU/MiniSkydive) | 865 ms response latency on OmniInteract; its baseline agent 1,786 ms | OSWorld-Verified: 47.5% vs baseline 47.2% | macOS; Windows and Linux previews | Apache-2.0 | App yes, model remote |
| [Freefall](https://github.com/walidboulanouar/freefall) | Own overhead 45–46 ms p50; 1.2–1.7 s with model time (M1 Pro, simulated app) | OSWorld-Verified: 19.4%, [measured by MiniSkydive](https://github.com/MiG-NJU/MiniSkydive) | macOS; Windows preview | MIT | App yes, model any |
| [TerpPilot](https://github.com/OnlyTerp/TerpPilot) | 0.5 s simple press, 2.7 s form fill, after speech ends (model on a second PC, RTX 4090) | 46/48 own practice jobs, local 27B | Windows 11 | Apache-2.0 | App yes; local model wants 24 GB |

Several unrelated repositories share the name "OpenSkydive".

## Reading the FlashCUA result

- The aim trainer (30 targets) measures reaction time, not task success.
- The clock [includes browser drawing and client capture](https://github.com/Pranjal2041/flashcua). The README does not state Skydive's mode or either system's network distance, so 2.3× is not a pure model comparison.
- **Speed/accuracy trade-off:** the fast Qwen4 setup trails Skydive by about 12 points. The authors report DeepSeek-V4.1-Flash equal to Skydive at 87.6%, with a 7.83 s vs 13.4 s median task time, but on four B300s [[S]](https://emergent.fm/news/846).
- DeepSeek's aim-trainer time conflicts: 352 ms in the README, 225 ms in [secondary coverage](https://i10x.ai/news/openai-skydive-open-source-rivals-flashcua-terppilot-latency-benchmarks) [S].

## Where the speed comes from

| Technique | Evidence | Fits OpenDive? |
|---|---|---|
| Parse output as it streams; run each complete action at once | [FlashCUA](https://github.com/Pranjal2041/flashcua), [Freefall](https://github.com/walidboulanouar/freefall) | Yes, any streaming API |
| Skip the model for simple commands | Freefall: [23 ms p50](https://github.com/walidboulanouar/freefall) | Yes, extends the offline planner |
| Read control names first, pixels only when needed | [TerpPilot](https://github.com/OnlyTerp/TerpPilot) | Yes, best Windows fit |
| Send only changed tiles or frames | FlashCUA, Freefall | Yes |
| Wait for a frame taken after the input (≥100 ms), not a fixed sleep | [FlashCUA Live](https://github.com/Pranjal2041/FlashCUA/blob/main/live/README.md) | Yes |
| Stable prompt prefix; shrink old screenshots in batches | Same page | Partly: depends on provider caching |
| Process the frame before the request arrives; multi-token prediction | FlashCUA, patched vLLM | Only if self-hosting |
| Small motor model emits short action chunks; planner runs separately | OpenSkydive-9B: [six 33 ms slices](https://github.com/approximatelabs/OpenSkydive) | Later, optional |
| Speculative actions | Eidolon: up to 1.44× per step, using a desktop fork [[S]](https://arxiv.org/abs/2612.21689v1). HybridSpec-CUA: 1.27×, withholding irreversible calls [[S]](https://arxiv.org/pdf/2612.00870) | Not yet: modest gain, high risk |

Freefall and MiniSkydive used the same model in MiniSkydive's test yet scored 19.4% and 47.5%. So the harness around the model matters greatly, and streaming alone is not enough.

## Reusable parts

- **[Cua Driver](https://github.com/trycua/cua/tree/main/libs/cua-driver):** Rust core with [`platform-windows` and `cua-driver-uia` crates](https://github.com/trycua/cua/tree/main/libs/cua-driver/rust/crates), MIT. TerpPilot uses it for clicks. No latency published. Avoid the optional `cua-perception` extension: it contains AGPL-3.0 code.
- **[DeskDive](https://github.com/lymvista/DeskDive):** Rust, MIT or Apache-2.0, Windows backend. In a Windows VM, a UI Automation query took [69 ms and releasing held input on Escape took 2.6 ms](https://github.com/lymvista/DeskDive/blob/main/docs/benchmarks.md). Its "<6 ms capture" is Linux X11; Windows capture speed is unmeasured.
- **Small grounding model:** Holo-3.1-0.8B scored 50.8% on ScreenSpot-Pro in [one developer's run](https://github.com/Solfanbtc/holo-optimise) (676 ms median on a rented GPU, ~132 ms on an A100). Laptop speed unknown.

## What OpenDive should reuse

1. **Streamed, line-by-line actions.** Check policy and run each complete action while the model is still writing.
2. **Names first, pixels second, on Windows.** Evaluate Cua Driver's Rust crates before writing capture and input code; use DeskDive as the second reference.
3. **A continuous observe-act loop.** Send changed frames only, require a post-action frame, verify, and stop at once on Escape or user input.
4. **A model-free fast path** for scrolls, key presses and named buttons.
5. **An optional local motor model (Dexter-1) behind an interface.** Try it only after 1–4 work and are measured. Leave FlashCUA serving and speculation for later.
