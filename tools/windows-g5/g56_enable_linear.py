#!/usr/bin/env python3
"""Propagate the public export flag at the verified Debian 1.3-3 AEC3 construction site."""
import re
import sys
from pathlib import Path


def enable_linear(text):
    # Match the exact constructor arguments and surrounding fallback from
    # AudioProcessingImpl::InitializeEchoController. Preserve indentation.
    pattern = re.compile(
        r"(?m)^(?P<indent>[ \t]+)submodules_\.echo_controller = "
        r"std::make_unique<EchoCanceller3>\(\n"
        r"[ \t]+config, proc_sample_rate_hz\(\), num_reverse_channels\(\),\n"
        r"[ \t]+num_proc_channels\(\)\);"
    )
    matches = list(pattern.finditer(text))
    if len(matches) != 1:
        raise RuntimeError("expected exactly one verified AEC3 constructor")
    m = matches[0]
    preceding = text[:m.start()].splitlines()
    if not preceding or preceding[-1].strip() != ": EchoCanceller3Config();":
        raise RuntimeError("unexpected default configuration path")
    if "config.filter.export_linear_aec_output" in text:
        raise RuntimeError("linear output configuration already present")
    indent = m["indent"]
    insert = (indent + "config.filter.export_linear_aec_output =\n"
              + indent + "    config_.echo_canceller.export_linear_aec_output;\n")
    return text[:m.start()] + insert + text[m.start():]


if __name__ == "__main__":
    p = Path(sys.argv[1]) / "webrtc/modules/audio_processing/audio_processing_impl.cc"
    source = p.read_text()
    patched = enable_linear(source)
    p.write_text(patched)
    print("G56_PATCH applied=1")
