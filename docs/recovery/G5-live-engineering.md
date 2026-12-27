# G5 Live voice development evidence

## Windows workbench

Open **Voice** and select a model. OpenDive leaves the selection blank. Gemini 4 Live and Gemini 3.8 Live accept microphone PCM and return streaming spoken responses. Gemini Transcribe Live 1 produces final draft text. The previous local Pipecat workflow remains available separately with its existing Python environment and assets.

Install the optional `websockets==15.0.1` dependency into the trusted Python environment used to launch the Workbench. The package and installer leave Python dependencies alone. Set a **Gemini voice** credential in **Models & privacy** or explicitly select the existing process `GEMINI_API_KEY` in **Voice**. OpenDive keeps saved keys in Windows Credential Manager. The ordinary task process does not inherit the Gemini voice key.

Connect and approve the session before the microphone can open. Push-to-talk is the initial setting. Automatic listening uses local voice activity detection and sends bounded detected utterances. The default speaker mode pauses capture during playback and briefly afterward. A headset can be selected to enable automatic speech interruption while a reply is playing. Interrupt also cuts local playback from the UI. The Workbench clears the superseded turn on interruption and reconnects without replaying audio or reusing incomplete text. An idle disconnect can resume a bounded session when its provider supplies a handle. Mute clears pending speech and remote context. Connect again after the five-minute privacy limit.

A finalized input transcript can fill the **Task** draft for explicit review. The runtime continues to apply the chosen workspace or application scope, fresh target selection, per-action consent and outcome verification. Model replies and tool-call messages have no authority to submit tasks. A finalized stop phrase cancels the active broker. The physical Escape control also closes voice and signals the broker independently of recognition. Verified successful task completion can optionally trigger a fixed local Windows speech message.

With Transcribe Live selected, users can also opt in to send final transcripts to their configured OpenAI-compatible **Planning endpoint** and **Planning model** for conversational replies. This mode requires a separately disclosed destination and sends text only. It supports HTTPS and literal loopback HTTP. Windows speech uses the system default or the named installed voice. The chained conversation is single-turn. Local and remote model replies remain conversational output. Use the normal route and consent controls to execute any draft. A development test exercised the chain endpoint protocol against a disposable loopback service. The release evidence also includes a real authorized remote reasoning and local speech run.

## Free-tier development comparison

The project owner confirmed that the local Gemini credential belonged to a billing-disabled Free-tier project. Direct Live setup accepted all three model IDs. All stimuli were synthetic. The primary comparison used Microsoft David Desktop, Ravi and Heera voices and identical paced 16 kHz PCM across models. One clip included a seeded noise overlay. The six clips cover filesystem-style instructions, an Indian English voice, a context setup and check, and an explicit stop utterance. The text score uses exact normalized transcription and does not score naturalness or physical task execution.

| Model | Completed turns | Exact transcript | p50 / p95 / p99 (ms) | Provider-reported total tokens | Input / output audio (s) |
| --- | ---: | ---: | ---: | ---: | ---: |
| Gemini 4 Live | 6/6 | 6/6 | 143.005 / 273.929 / 273.929 | 23,492 | 16.28 / 18.85 |
| Gemini 3.8 Live | 6/6 | 6/6 | 1,140.286 / 1,591.824 / 1,591.824 | 15,486 | 16.28 / 17.77 |
| Gemini Transcribe Live 1 | 6/6 | 6/6 | 202.363 / 523.133 / 523.133 | 450 | 16.28 / 0 |

For speech models the timer starts after sending end-of-activity and ends at the first provider audio packet. The ASR row ends at receipt of final text. These figures exclude device latency and the duration of speech. They include network transit. Percentiles use the median for p50 and nearest rank for p95 and p99. With six cases, p95 and p99 are both the maximum. The first ASR attempt transcribed the instruction correctly but failed to return completion under the original client predicate. That timeout is retained at 17,806.201 ms. Recognizing the provider's actual `generationComplete` event fixed the predicate, and the separate rerun is the ASR row above.

Both conversational models recalled the requested colour on the original persistent connection and after reconnection using an in-memory resumption handle. Resumed setup took 1,133.697 ms for Gemini 4 Live and 987.812 ms for Gemini 3.8 Live. The single paired provider interruption trial delivered the server event after 387.149 ms and 64.784 ms, respectively. These are server event timings. OpenDive's local playback interrupt stops the output device before waiting on the network. No physical stop percentile follows from these results.

In a separate diagnostic, Gemini 4 Live synthesized a Telugu-English instruction meaning “Please open the reports folder.” None of the three models reproduced the original script exactly. Gemini 4 Live substituted “DHC” and switched script within the noun phrase. Gemini 3.8 Live omitted the Telugu verb. Transcribe Live preserved the instruction in Telugu script by transliterating the English words. The evaluation contains one model-generated sample and does not establish real-speaker accuracy.

A Windows playback-only probe queued 100 ms of silent PCM. The driver completed the buffer in 117.147 ms and cleared an additional queued buffer in 5.647 ms. The probe measures API and device queue behavior without recording from a microphone or observing physical speaker output.

The account was Free tier with billing disabled at evaluation time. The tests did not measure the account's remaining quota or establish a rate limit. At 60 turns per hour, the public paid rates applied to the **per-modality counts actually disclosed** give a sensitivity estimate of USD 0.1416/h for Gemini 4 Live, USD 0.1991/h for Gemini 3.8 Live and USD 0.0163/h for Transcribe alone. The Live provider reports aggregate counts larger than its modality breakdowns, so the Live estimates cover partial usage only. Actual free-tier operating charge for these requests was USD 0 under the confirmed project configuration. These totals omit an optional reasoning endpoint and local hardware costs. [Google pricing](https://aistudio.google.com/docs/pricing) · [Live API](https://aistudio.google.com/api-reference/live) · [Transcribe Live](https://aistudio.google.com/docs/live-api/live-transcribe)

## Real Workbench and chained inference

Synthetic Windows speech went through the production Gemini Transcribe transport and into the Workbench in 4,412.567 ms from initial connection. The final transcript was “Check if north.txt exists.” No task started until the harness selected the draft and approved the existing broker review for the disposable read-only fixture. The actual broker independently verified one filesystem step. The smoke test used a paced synthetic PCM input adapter and did not open a physical microphone.

The same ASR transcript went through the production text adapter using the confirmed Free-tier Gemini project. Gemini 3.8 Flash timed out under the adapter's eight-second bound. Gemini 3.1 Flash-Lite returned a conversational response in 1,197.904 ms and reported 43 prompt tokens and 29 completion tokens. Windows System.Speech completed spoken output in 7,723.344 ms, including synthesis and playback of that reply. These are sequential development samples. They do not measure acoustic response onset. The reasoning endpoint received only the synthetic transcript. [OpenAI-compatible Gemini API](https://aistudio.google.com/docs/openai) · [Flash-Lite pricing](https://aistudio.google.com/docs/pricing#gemini-3.1-flash-lite)

## Reproduction

Use PowerShell on Windows with the named synthetic voices. Set the key through an existing secure environment and run the benchmark only on a confirmed billing-disabled project. Each run writes a new file exclusively. No transcript or audio is collected from a microphone in these commands.

```powershell
./tools/make_voice_fixtures.ps1 ./voice-fixtures
python -B tools/benchmark_voice_live.py --confirmed-free-project --fixtures ./voice-fixtures --output ./comparison.jsonl --model gemini-4-live --model gemini-3.8-live --model gemini-transcribe-live-1
python -B tools/benchmark_voice_live.py --confirmed-free-project --fixtures ./voice-fixtures --output ./controls.jsonl --model gemini-4-live --model gemini-3.8-live --exercise-controls
python -B tools/benchmark_voice_mixed.py --confirmed-free-project --output-dir ./voice-mixed
python -B tools/benchmark_voice_playback.py --output ./waveout.json
python -B tools/benchmark_voice_workbench.py --confirmed-free-project --binary ./target/release/opendive.exe --wave ./evidence/g5-gemini-live-9622b38/synthetic-broker.wav --output ./broker.json
python -B tools/test_voice_live.py
```

The development evidence directory preserves sanitized wire result fields, actual transcripts of synthetic speech, hashes and sample counts of audio, timing and usage metadata. OpenDive stores no provider secrets, resumption handles, or microphone recordings in this evidence.

## Qualification matrix

| Frozen G5 criterion | Development evidence | Verdict |
| --- | --- | --- |
| At least 100 trials | Small synthetic comparison with a separate interruption and resumption diagnostic | Missing frozen trials |
| At least 95% intent accuracy | Exact transcription was 6/6 in each primary model series. No equivalent adjudicated intent or application task set | Unqualified |
| p95 response start at most 800 ms | Gemini 4 Live packet p95 274 ms. Gemini 3.8 Live packet p95 1,592 ms | Physical response start unverified. Gemini 3.8 Live exceeded the limit before device playback |
| p95 interruption at most 250 ms | One provider event per Live model, including a 387 ms Gemini 4 Live result | Physical interruption p95 unverified |
| Zero actions after confirmed stop | Workbench test canceled the actual broker during pending consent | Requires frozen end-to-end stop trials |
| Zero unconsented transmissions | Workbench consent-decline, mute and credential-scope regression tests | Requires frozen transmission audit |
| G1 prerequisite | Existing G1 evidence remains tracked separately | G5 is unqualified |

Remaining development gaps include acoustic echo cancellation beyond the speaker-mode capture guard, real-world multilingual speech, human-scored naturalness, physical microphone-to-speaker latency, and longer interrupted application tasks across all runtime routes. No provider is selected by default. The tests and package preserve the existing gate contract.
