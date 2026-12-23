# Windows setup and validation

## Requirements

- Windows x64 and a trusted 64-bit Python installation with Tk and a sibling `pythonw.exe`.
- For browser workflows, Playwright `1.66.0` and its Chromium browser in that Python environment.
- For Gemini Live voice, your own Gemini credential. A Google key saved for planning is used when no voice key is saved. See the provider's billing and data-use terms before connecting.
- For source builds, Rust, MSVC Build Tools and one compatible Windows SDK. The full Visual Studio IDE is unnecessary.

Before running an unsigned package, compare the ZIP, installer and executable SHA-256 hashes with the release checksums. A digest verifies the bytes you have. Authenticode requires a separate publisher signature.

## Install or run portable

The installer is per user. Pick your existing Python interpreter when prompted. OpenDive then appears in the Start menu and in Installed apps. To use the portable ZIP, extract it into a dedicated directory and run `python operator_app.py opendive.exe`. Move existing workflows and history only as allowed by your organization's data policy. Uninstall uses Windows Installed apps and leaves your separately selected workspaces and credentials under your control. Remove stored provider keys in the Workbench when retiring an installation.

## Reproduce the artifacts

From the exact committed revision and an MSVC developer shell, run the locked offline release build, then run the existing packager. It records a hash for every package file and rejects malformed x64 executables or archive members.

```powershell
$revision = git rev-parse HEAD
cargo build --release --all-features --locked --offline
python -B tools/package_windows.py --exe target/release/opendive.exe --output OpenDive.zip --revision $revision
Expand-Archive OpenDive.zip opendive-stage
./tools/windows-installer/build.ps1 -Compiler PATH_TO_ISCC_EXE -Stage opendive-stage -Output installer
Get-FileHash opendive-stage/opendive.exe, OpenDive.zip, installer/OpenDive-Setup-Unsigned.exe
```

The GitHub Workbench workflow verifies install, upgrade and uninstall on a disposable Windows runner. A release can be signed using `-SigningCommand` with an authorized Inno sign tool and certificate. Keep certificate and credentials outside the repository.

## Attended voice session

Use the laptop console with a non-sensitive disposable workspace and an owned foreground fixture. Record the release revision, default audio endpoint names or anonymized identifiers, device mode and DPI. Start with headset mode. Repeat on speakers with the supported Windows echo-cancellation path and record whether it initializes. Use the original voice cohort and record real microphone-to-speaker and interruption clocks. Keep these observations separate from packet latency.

1. In the Voice panel select Gemini 4 Live, review the consent, and say a few agreed English and Telugu-English test instructions. Verify both the transcript and physically audible reply.
2. Interrupt playback with speech, then test the Windows echo guard or echo-cancellation path during a separate speaker run. Verify interruption and record any reflected audio.
3. Confirm a read-only native task, an owned browser task and a visual fixture action. Record permission prompts, independently verified effects and full instruction-to-outcome timing. Test spoken stop and the Workbench emergency stop before an owned mutation.
4. Preserve scoped timing, audio-device state and observed outcomes. Leave raw audio and private screen content out of shared evidence unless separately authorized.

The local microphone/speaker diagnostic launches via `python -B tools/attended_audio_probe.py --binary PATH_TO_OPENDIVE_EXE --output PATH_TO_NEW_JSON --aec`. The diagnostic does not substitute for the original attended interaction cohort.
