# G5 integrated duplex candidate — NOT qualified

A new experimental local helper connects PortAudio input/output, timestamp-based bounded render history, the existing DTLN 128 model, and Vosk local streaming ASR to the existing Rust TEXT/STOP transport. The half-duplex executable and fixed grammar helper remain unchanged. No failed onset detector is installed as a cancellation authority. Speech STOP requires an exact final transcript; no partial transcript, no resume, no speech approval. The audible response is a local acknowledgement, not a task-result response. This candidate has not met the original latency/intent metrics.

## Windows setup (explicit trusted local interpreter)
Install Python 3.12 with tkinter, create a dedicated venv and install numpy==2.3.5 ai-edge-litert==2.1.0 vosk==0.3.45 sounddevice==0.5.3. Copy the pinned DTLN 128 model pair from breizhn/DTLN-aec commit 9d24e128b4f409db18227b8babb343016625921f, the Vosk small en-us 0.15 model directory and a local 16 kHz mono PCM16 acknowledgement WAV named ack.wav (<=5 seconds) into one dedicated assets directory. No download is performed by live helper. Set OPENDIVE_VOICE_ASSETS to the absolute assets directory. Build Rust with cargo build --locked.

Use a disposable workspace and explicit absolute paths:

    opendive.exe WORKSPACE --voice-helper ABSOLUTE_VENV_PYTHON_EXE --voice-script ABSOLUTE_PATH_TO_G5_LIVE_PY

To execute, add --execute --isolated where supported, and approve the exact console action. Click Start local microphone in the window; the helper has a 120-second limit. Stop button, terminal voice stop and Ctrl+C are available. Closing the window cancels. The broker still permits only narrow read-only local workspace commands. No cloud, cache or desktop in voice mode. Both interpreter and script must be trusted. No raw audio or transcript files are written by the helper; independent privacy audit remains required.

The callback has a bounded eight-packet queue, zeroes output on faults and rejects missing render history; reference clock assumes compatible input/output timestamps from one PortAudio stream at 16 kHz. Devices with unsupported format or discontinuity fail closed. Already queued hardware output cannot be recalled by this code; actual audible quiescence is unmeasured. Python callback scheduling and clock drift require interactive testing. Vosk endpointing and DTLN have known poor stop results on earlier development replays; this is a candidate to measure, not a qualified replacement. No automatic execution or action replay.

## Evidence
Internal CPU tests of the device-independent session (test doubles only): 6/6 passed in 0.013 s. SHA256 g5_session.py d9d1cbcbe0de005044fa9a47949d6cae5b5ea74cf4cdb6c076f2f47449a54802; test_g5_session.py 040575796cac82745dd1b5af1c076fd25567b11292b5b92597ecce8fd3c44f4d. Local network DNS and missing LiteRT/Vosk/sounddevice prevent real inference. CI runs actual model preflight, incremental/batch parity, actual decoder silence test and regression replay; no physical endpoints.

## Qualification stop conditions
G5 still needs G1 qualified at the same revision; at least 100 independently labeled human voice trials, >=95% intent accuracy, p95 audible response <=800 ms and interruption <=250 ms (spoken stop to action quiescence, include timeouts), zero actions after confirmed stop and zero unconsented transmissions. Use real consenting participants, actual microphone/speaker clocks, varied accents/noise and active isolated tasks. An independent action and network oracle must capture the full process tree. Include all failures. No synthetic or offline substitution, no manual passing record. No access to the user's physical computer was used.
