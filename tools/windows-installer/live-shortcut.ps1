# Makes an "OpenDive Live" shortcut for a portable folder or a source checkout. Run it yourself; nothing else runs it.
[CmdletBinding(SupportsShouldProcess)]
param(
    [string]$Python = 'python',
    [string]$Binary,
    [switch]$Desktop
)
$ErrorActionPreference = 'Stop'
$portable = Test-Path -LiteralPath (Join-Path $PSScriptRoot 'operator_app.py')
$folder = if ($portable) { $PSScriptRoot } else { Split-Path $PSScriptRoot }
$app = (Resolve-Path -LiteralPath (Join-Path $folder 'operator_app.py')).Path
if (-not $Binary) {
    $Binary = if ($portable) { Join-Path $folder 'opendive.exe' } else { Join-Path (Split-Path $folder) 'target\release\opendive.exe' }
}
if (-not (Test-Path -LiteralPath $Binary -PathType Leaf)) { throw "opendive.exe was not found at $Binary. Build it first, or name it with -Binary." }
$Binary = (Resolve-Path -LiteralPath $Binary).Path
# Ask Python where it is, because the one on the path may only be a launcher.
$runtime = & $Python -c 'import sys, tkinter; print(sys.executable)'
if ($LASTEXITCODE -ne 0) { throw 'That Python did not start, or has no Tk. Name another with -Python.' }
$windowed = Join-Path (Split-Path $runtime) 'pythonw.exe'
if (-not (Test-Path -LiteralPath $windowed -PathType Leaf)) { throw "pythonw.exe was not found beside $runtime" }
$place = [Environment]::GetFolderPath($(if ($Desktop) { 'Desktop' } else { 'Programs' }))
$link = Join-Path $place 'OpenDive Live.lnk'
$arguments = '"{0}" "{1}" --live' -f $app, $Binary
if ($PSCmdlet.ShouldProcess($link, "Make a shortcut to $windowed $arguments")) {
    $shortcut = (New-Object -ComObject WScript.Shell).CreateShortcut($link)
    $shortcut.TargetPath = $windowed
    $shortcut.Arguments = $arguments
    $shortcut.WorkingDirectory = $folder
    $shortcut.Save()
    "Made $link"
}
