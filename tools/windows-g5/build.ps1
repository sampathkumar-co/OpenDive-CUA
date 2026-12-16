$ErrorActionPreference='Stop'
# Use desktop CLR with the .NET Framework compiler, even when called from pwsh.
if ($PSVersionTable.PSEdition -eq 'Core') {
    & "$env:WINDIR\System32\WindowsPowerShell\v1.0\powershell.exe" -NoProfile -File $PSCommandPath
    if ($LASTEXITCODE -ne 0) { throw 'Desktop Framework voice build failed' }
    return
}
Add-Type -AssemblyName System.Speech
$csc = Join-Path $env:WINDIR 'Microsoft.NET\Framework64\v4.0.30319\csc.exe'
$speech = [System.Speech.Recognition.SpeechRecognitionEngine].Assembly.Location
$root = Split-Path (Split-Path $PSScriptRoot -Parent) -Parent
$out = Join-Path $root 'target\g5'
New-Item -ItemType Directory -Force $out | Out-Null
& $csc /nologo /target:exe "/out:$out\voice.exe" "/reference:$speech" "$PSScriptRoot\Voice.cs" "$PSScriptRoot\PacedVoice.cs"
if($LASTEXITCODE -ne 0){throw 'Voice build failed'}
Write-Output "$out\voice.exe"

& $csc /nologo /target:exe "/out:$out\voice-ptt.exe" "/reference:$speech" /reference:System.Windows.Forms.dll /reference:System.Drawing.dll "$PSScriptRoot\PushToTalk.cs"
if($LASTEXITCODE -ne 0){throw 'Push-to-talk build failed'}
Write-Output "$out\voice-ptt.exe"
