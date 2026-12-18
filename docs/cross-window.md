# Foreground cross-window drops

OpenDive exposes one sensitive operation in the trusted desktop session with --goals --visual-input. Send a cross_window_drag frame with a drag object containing source, destination and expected_destination_title. Each endpoint contains the approved top-level window, process_created FILETIME, hit window under the point, physical GetWindowRect bounds, GetDpiForWindow value and physical screen point. The complete example request is built in tools/test_cross_window.py. The exact operation requires fresh approval even if session grants are active.

Place the cursor at the source before confirming. The operating system receives a real SendInput sequence on the interactive desktop, with no fabricated WM_DROPFILES, clipboard staging, activation takeover or simulated target mouse messages. The applications negotiate their own effect and data formats. Only authorize a known payload and trusted recipient. There is no way to constrain the operating system to copying instead of moving arbitrary data through this interface. A move, deletion or other effect may result. Never authorize a destructive operation by implication.

The engine pins both processes, checks both top-level identities, exact client hits and physical DPI-aware geometry, and requires a foreground source. It crosses the system drag threshold on the approved source, checks capture ownership and jumps to the approved destination. The path is bounded. A changed cursor, geometry, focus or user modifier stops the sequence. Global input has an irreducible race with concurrent UI changes. If interrupted after button down, emergency button release can itself finish the pending drop. No uncertain operation is automatically replayed.

Verification requires a unique expected destination title distinct from its original title, observed twice on the same recipient after release. This is suitable only where the title transition is a real application postcondition. It cannot attest to arbitrary payload contents or identify internal controls drawn on an unchanging surface. The development fixture independently checks the received Unicode token, number of mouse downs, and source OLE result.

## Development test

Run only on an isolated interactive desktop. The probe repositions the cursor and opens ephemeral windows. It has no clipboard or file payload.

~~~powershell
& "$env:WINDIR\Microsoft.NET\Framework64\v4.0.30319\csc.exe" /nologo /target:exe /reference:System.Windows.Forms.dll /reference:System.Drawing.dll /out:target\OleProbe.exe tools\OleProbe.cs
$env:OPENDIVE_PHYSICAL_VALIDATION='1'
.routing-venv/Scripts/python.exe -B tools/test_cross_window.py target/release/opendive.exe target/OleProbe.exe
~~~
