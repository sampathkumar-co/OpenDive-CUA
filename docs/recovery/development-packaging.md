# Development packaging (G8, not qualification)

Build a Windows x64 release with the required features. Record the actual Git revision before building; do not use a mismatched binary.

```powershell
cargo build --locked --release --all-features
python tools/package_windows.py --exe target/release/opendive.exe --output OpenDive-development.zip --revision (git rev-parse HEAD)
Expand-Archive OpenDive-development.zip -DestinationPath OpenDive-stage
```

The ZIP includes exact per-file hashes and stable archive metadata. The supplied revision is a caller assertion, not cryptographic proof of build provenance. Use a trusted Python runtime with Tk, Playwright and Chromium already installed. The portable package has no automatic startup or network installation.

To build the **unsigned development-only** installer with an already-installed Inno Setup 6 compiler, pass `/DStageDir=<absolute path to OpenDive-stage>` to ISCC and the script `tools/windows-installer/OpenDive.iss`. The installer is per-user, prompts for the Python runtime, and installs a Start menu shortcut without launching OpenDive. Voice models and dependencies remain separate.

No certificate is bundled or fabricated. Production signing, install/upgrade/uninstall on physical Windows, complete process-tree resource measurements and eight-hour soak remain outstanding. No gate thresholds changed.
