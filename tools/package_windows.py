"""Create a deterministic, unsigned development package from an explicit Windows build.

No downloads, signing, installation, or host changes. The caller must supply
the trusted release executable and its actual build revision.
"""
import argparse
import hashlib
import json
from pathlib import Path
import re
import struct
import zipfile

ROOT = Path(__file__).resolve().parents[1]
FILES = {
    "operator_app.py": "tools/operator_app.py",
    "live_bar.py": "tools/live_bar.py",
    "operator_console.py": "tools/operator_console.py",
    "operator_voice.py": "tools/operator_voice.py",
    "voice_audio.py": "tools/voice_audio.py",
    "voice_live.py": "tools/voice_live.py",
    "voice_text.py": "tools/voice_text.py",
    "voice_socket.py": "tools/voice_socket.py",
    "live-shortcut.ps1": "tools/windows-installer/live-shortcut.ps1",
    "live_real.py": "tools/live_real.py",
    "live_check.py": "tools/live_check.py",
    "evaluation_runner.py": "tools/evaluation_runner.py",
    "README.md": "README.md",
    "gate-contract.json": "gates/contract-v1.json",
    "voice/live.py": "tools/pipecat-g5/live.py",
    "voice/bridge.py": "tools/pipecat-g5/bridge.py",
    "voice/voice_pipeline.py": "tools/pipecat-g5/voice_pipeline.py",
    "voice/client.html": "tools/pipecat-g5/client.html",
}

def digest(data):
    return hashlib.sha256(data).hexdigest()

def pe_x64(data):
    if len(data) < 64 or data[:2] != b"MZ":
        raise ValueError("Windows PE required")
    off = struct.unpack_from("<I", data, 60)[0]
    if off < 64 or off + 26 > len(data) or data[off:off+4] != b"PE\x00\x00":
        raise ValueError("invalid PE signature")
    if struct.unpack_from("<H", data, off+4)[0] != 0x8664:
        raise ValueError("x64 build required")
    if struct.unpack_from("<H", data, off+24)[0] != 0x20b:
        raise ValueError("PE32+ executable required")

def package(exe, output, revision, *, source=ROOT):
    if not re.fullmatch(r"[0-9a-f]{40}", revision):
        raise ValueError("exact build revision required")
    exe, output, source = Path(exe), Path(output), Path(source)
    if exe.stat().st_size > 256 * 1024 * 1024:
        raise ValueError("build exceeds package budget")
    data = exe.read_bytes()
    pe_x64(data)
    files = {"opendive.exe": data}
    for name, rel in FILES.items():
        files[name] = (source / rel).read_bytes()
    # The guides are not in the package, so its links lead to them online.
    place = f"https://github.com/sampathkumar-co/OpenDive-CUA/blob/{revision if re.fullmatch('[0-9a-f]{40}', revision) else 'main'}/"
    files["README.md"] = re.sub(rb"\]\((?=(?:docs|gates)/)", b"](" + place.encode(), files["README.md"])
    files["START-HERE.txt"] = (
        "Unsigned OpenDive development package. Not production-qualified.\n"
        "Use a trusted 64-bit Python environment with Tk and Playwright installed.\n"
        "Chromium must already be installed for that environment.\n"
        "Run: python operator_app.py opendive.exe\n"
        "Add --live to open only the small Live bar, with the settings you saved. The installer puts this in the Start menu as OpenDive Live.\n"
        "Without the installer, make that shortcut yourself: powershell -ExecutionPolicy Bypass -File live-shortcut.ps1\n"
        "Gemini voice needs nothing else installed.\n"
        "No permission, network access, microphone, or visual action is enabled by installation.\n"
    ).encode()
    manifest = {"build_revision_reported_by_caller": revision,
                "signed": False, "qualification": False, "architecture": "x64",
                "files": {n: {"sha256": digest(d), "size": len(d)} for n, d in sorted(files.items())}}
    files["manifest.json"] = (json.dumps(manifest, sort_keys=True, indent=2) + "\n").encode()
    # Exclusive create; deterministic ZIP metadata, not executable provenance.
    with zipfile.ZipFile(output, "x", compression=zipfile.ZIP_DEFLATED, compresslevel=9) as z:
        for name, content in sorted(files.items()):
            info = zipfile.ZipInfo(name, (2020, 1, 1, 0, 0, 0))
            info.create_system = 0
            info.compress_type = zipfile.ZIP_DEFLATED
            z.writestr(info, content, compresslevel=9)
    return manifest

def verify_package(path, revision):
    """Verify contents without extraction or execution; hashes are not signatures."""
    if not re.fullmatch(r"[0-9a-f]{40}", revision):
        raise ValueError("exact revision required")
    expected = set(FILES) | {"opendive.exe", "START-HERE.txt"}
    with zipfile.ZipFile(path) as z:
        infos = z.infolist()
        if len(infos) != len(expected) + 1 or {i.filename for i in infos} != expected | {"manifest.json"}:
            raise ValueError("unexpected or duplicate package members")
        for info in infos:
            if info.is_dir() or info.flag_bits & 1 or info.file_size > (256 * 1024 * 1024 if info.filename == "opendive.exe" else 1024 * 1024):
                raise ValueError("invalid package member")
        manifest = json.loads(z.read("manifest.json"))
        if (manifest.get("build_revision_reported_by_caller") != revision or manifest.get("architecture") != "x64"
                or manifest.get("signed") is not False or manifest.get("qualification") is not False
                or set(manifest.get("files", {})) != expected):
            raise ValueError("package metadata mismatch")
        for name in sorted(expected):
            data = z.read(name)
            if manifest["files"][name] != {"sha256": digest(data), "size": len(data)}:
                raise ValueError("package member digest mismatch: " + name)
            if name == "opendive.exe":
                pe_x64(data)
    return manifest

def main():
    p = argparse.ArgumentParser()
    p.add_argument("--exe", required=True, type=Path)
    p.add_argument("--output", required=True, type=Path)
    p.add_argument("--revision", required=True)
    args = p.parse_args()
    manifest = package(args.exe, args.output, args.revision)
    if verify_package(args.output, args.revision) != manifest:
        raise ValueError("package verification mismatch")
    print(json.dumps({"archive_sha256": digest(args.output.read_bytes()), **manifest}, sort_keys=True))

if __name__ == "__main__":
    main()
