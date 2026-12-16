#!/usr/bin/env python3
"""Enable AEC3's internal linear-output buffer when its public flag is set.
Only for the Debian 1.3-3 diagnostic build. Refuse an unexpected source layout.
"""
import sys
from pathlib import Path

p = Path(sys.argv[1]) / "webrtc/modules/audio_processing/audio_processing_impl.cc"
text = p.read_text()
needle = "EchoCanceller3Config();\n    submodules_.echo_controller = std::make_unique<EchoCanceller3>("
replacement = ("EchoCanceller3Config();\n"
               "    config.filter.export_linear_aec_output =\n"
               "        config_.echo_canceller.export_linear_aec_output;\n"
               "    submodules_.echo_controller = std::make_unique<EchoCanceller3>(")
if text.count(needle) != 1:
    raise RuntimeError("unexpected WebRTC source; refusing patch")
p.write_text(text.replace(needle, replacement, 1))
