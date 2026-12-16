# G5.6 first attempt — native crash

[CI 49719480946](https://github.com/sampathkumar-co/Opendive/actions/runs/49719480946), commit 87a323ccda0edead9a452722c0007ef4bf736d45. Native compilation and the two existing WebRTC checks passed. The new tap test crashed with exit 139 before any paired replay. No new accuracy or latency measurements.

Source inspection of Debian 1.3-3 shows that AudioProcessingImpl allocates the linear output buffer on the public export flag but does not propagate that flag to EchoCanceller3Config.filter.export_linear_aec_output. EchoCanceller3 requires that flag to initialize its internal linear framer and related buffers. This is the likely cause, not a confirmed backtrace. The next run builds a private diagnostic copy from the exact Debian source version, propagating the flag only, with no changes to detector thresholds or default non-export behavior. Existing controls must still reproduce, including final output equality. A scale sanity test remains required.

Sources:
- https://sources.debian.org/src/webrtc-audio-processing/1.3-3/webrtc/modules/audio_processing/audio_processing_impl.cc/
- https://sources.debian.org/src/webrtc-audio-processing/1.3-3/webrtc/modules/audio_processing/aec3/echo_canceller3.cc/

No physical device use or holdout consumption. Reject any run that fails the unchanged checks.
