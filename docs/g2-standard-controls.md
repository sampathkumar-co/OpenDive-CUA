# Native provider extension · 18 December 2026

The development baseline at 9ec2b1f returned a real UIA runtime ID and readable SelectionItem state for a standard Windows auto-radio. Selection failed because the provider returned no SelectionContainer. This is distinct from virtual WinForms list items and tabs whose runtime IDs are missing. The strict UIA path still refuses those identities.

## Provider checks

For an approved checkbox or radio button, OpenDive resolves the UIA runtime ID, role, process creation time, root and native child HWND. Only exact Button classes with matching auto-radio or auto-checkbox style and readable binary check state qualify for the Win32 route. The control must remain mapped to the same UIA element. The worker checks the parent, control ID, style, enabled state and native check state before dispatch. One bounded BM_CLICK allows Windows to apply group semantics and notify the application. A fresh provider read and native BM_GETCHECK must both agree. Timeouts and uncertain outcomes are terminal. Manual, owner-drawn and three-state buttons do not acquire this route.

A generic transition keeps its existing approval and observed tree path. The resolver can propose a standard auto-radio through a physical state check even if its selection container is unavailable. Mapped combo transitions use the existing native dropdown path with its OS control validation and post-dispatch readback. No alternate action is attempted after a write. Per-control state checks do not establish effects beyond the observed control.

## Reproduction

Use an interactive Windows session with Python and pywin32. The test window and all target controls belong to the test process. The test checks both members of a radio group, click notifications to the window, checkbox state and native combo dropdown state. Negative trials re-create a control under the same label and request a toggle with a stale precondition. The test never supplies replacement runtime IDs.

~~~powershell
$env:OPENDIVE_PHYSICAL_VALIDATION='1'
python -B tools/g2_standard_controls.py target/release/opendive.exe
~~~
