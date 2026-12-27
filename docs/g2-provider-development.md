# G2 development evidence

This probe runs new development cases, separate from the frozen qualification suite. The controls are in a disposable nonactivating Windows Forms process. The test selects the second item in a list or tab control and independently verifies its index with LB_GETCURSEL or TCM_GETCURSEL. It reads only the owned controls. The edit checks use EM_GETSEL and WM_GETTEXTLENGTH. The negative case disables the owner and checks for refusal with the selection unchanged.

## Provider diagnosis

The previous runtime-property change emitted a diagnostic that the Rust provider negotiator did not recognize. A typed missing-ID status now crosses the FFI boundary. Only a valid missing-ID result for a list item or tab can trigger legacy observation. Unsupported, stale, malformed and oversized identities are distinguished. Transport or malformed data never constitute a missing-ID signal. Legacy selection still requires independent native inventory, fresh parent identity, exact item role, name, child ID and state, and separate approval for the write. A failed write never triggers another adapter.

Two Windows Forms virtual children had an empty direct UIA ID, and the independent comtypes client confirmed the UIA reserved NotSupported value via CheckNotSupported on the runtime property. Both root HWNDs exposed a genuine property array agreeing with the direct ID. The C++ property probe calls the same property reader used by OpenDive and the Python client independently compares all returned integer components. This verifies the property reader, but no provider with a missing direct ID and a valid property was encountered. No historical compatibility count has been changed.

## Supported logical edit chords

Pass a desktop_edit_selection action with a pinned target, exact expected text, live UTF-16 selection pair and a selection such as `{"kind":"shortcut","key":"right","modifiers":["ctrl","shift"]}`. Left and Right move one logical character or, with Ctrl, a word. Home and End use hard-line boundaries or, with Ctrl, document boundaries. Shift extends from a known caret. Ctrl+A selects all. These operations use verified Win32 Edit semantics. Global keyboard injection, clipboard operations, Alt/Win, arbitrary accelerators, visual wrapped-line movement and cross-window drag are outside this change.

## Reproduction

Run from the repository root using a Visual Studio x64 developer PowerShell with the Windows SDK, Python, pywin32 and comtypes. The helper paths below use a new temporary directory. The probe requires a local interactive desktop.

```powershell
$d = New-Item -ItemType Directory -Path (Join-Path $env:TEMP ([guid]::NewGuid().ToString()))
& "$env:WINDIR\Microsoft.NET\Framework64\v4.0.30319\csc.exe" /nologo /target:winexe "/out:$d\G2Probe.exe" /reference:System.Windows.Forms.dll /reference:System.Drawing.dll research\g2-holdout-v1\ProviderProbe.cs
cl.exe /nologo /EHsc /std:c++17 "/Fe:$d\G2Property.exe" "/Fo:$d\G2Property.obj" tools\g2_runtime_property.cpp ole32.lib oleaut32.lib oleacc.lib uuid.lib user32.lib gdi32.lib
python -B tools\g2_provider_development.py target\release\opendive.exe "$d\G2Probe.exe" --property-probe "$d\G2Property.exe"
```

## Baseline

Old packaged executable b04dc26, with the new standalone property reader alongside it. The first diagnostic client treated the reserved unsupported value as an array and logged a Python type error. That diagnostic was corrected by explicitly checking the UIA reserved value. Both logs follow.

```text
4d87c821f936065ddffd55e0ab714e2e4bd1001ec2a3200f8011f148e759d93d
{"role": 50019, "oracle": {"direct": [], "property_error": "'POINTER(IUnknown)' object is not iterable"}}
{"strict_refusal": "{'error': 'UIA observation failed or incomplete: empty UIA runtime ID', 'ok': False, 'step': 1}"}
{"route": "desktop_legacy_select", "role": 50019, "index": 1, "dispatch_us": 2177}
{"role": 50007, "oracle": {"direct": [], "property_error": "'POINTER(IUnknown)' object is not iterable"}}
{"strict_refusal": "{'error': 'UIA observation failed or incomplete: empty UIA runtime ID', 'ok': False, 'step': 1}"}
{"route": "desktop_legacy_select", "role": 50007, "index": 1, "dispatch_us": 843}
4d87c821f936065ddffd55e0ab714e2e4bd1001ec2a3200f8011f148e759d93d
{"direct_available": true, "runtime_property": [42, 14551250]}
{"role": 50019, "oracle": {"direct": [], "property_unsupported": true}}
{"strict_refusal": "{'error': 'UIA observation failed or incomplete: empty UIA runtime ID', 'ok': False, 'step': 1}"}
{"route": "desktop_legacy_select", "role": 50019, "index": 1, "dispatch_us": 1111}
{"direct_available": true, "runtime_property": [42, 11602098]}
{"role": 50007, "oracle": {"direct": [], "property_unsupported": true}}
{"strict_refusal": "{'error': 'UIA observation failed or incomplete: empty UIA runtime ID', 'ok': False, 'step': 1}"}
{"route": "desktop_legacy_select", "role": 50007, "index": 1, "dispatch_us": 844}
```

## Local Windows release

Five independent state checks passed, plus one disabled-owner refusal. Maximum dispatch was 3.150 ms across these five operations. This is a development sample and does not establish sustained or qualified latency. The first line is the exact tested executable SHA-256. Further builds may have different hashes.

```text
63b1a10fb489f2ac5aea44e9b9ce29cc4f5639e7234c578f76e65a468526dfe4
{"direct_available": true, "runtime_property": [42, 9898138]}
{"role": 50019, "oracle": {"direct": [], "property_unsupported": true}}
{"strict_refusal": "{'error': 'UIA observation failed or incomplete: empty or unavailable UIA runtime ID', 'ok': False, 'step': 1}"}
{"route": "desktop_legacy_select", "role": 50019, "index": 1, "dispatch_us": 3150}
{"direct_available": true, "runtime_property": [42, 12781736]}
{"role": 50007, "oracle": {"direct": [], "property_unsupported": true}}
{"strict_refusal": "{'error': 'UIA observation failed or incomplete: empty or unavailable UIA runtime ID', 'ok': False, 'step': 1}"}
{"route": "desktop_legacy_select", "role": 50007, "index": 1, "dispatch_us": 906}
{"direct_available": true, "runtime_property": [42, 12847272]}
{"key": "a", "mods": ["ctrl"], "selection": [0, 7], "dispatch_us": 193}
{"key": "home", "mods": ["ctrl"], "selection": [0, 0], "dispatch_us": 156}
{"key": "right", "mods": ["ctrl", "shift"], "selection": [0, 7], "dispatch_us": 140}
{"disabled_owner_refused": true}
```
