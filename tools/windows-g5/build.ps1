$ErrorActionPreference='Stop'
Add-Type -AssemblyName System.Speech
$csc = Join-Path $env:WINDIR 'Microsoft.NET\Framework64\v4.0.30319\csc.exe'
$speech = [System.Speech.Recognition.SpeechRecognitionEngine].Assembly.Location
$root = Split-Path (Split-Path $PSScriptRoot -Parent) -Parent
$out = Join-Path $root 'target\g5'
New-Item -ItemType Directory -Force $out | Out-Null
& $csc /nologo /target:exe "/out:$out\voice.exe" "/reference:$speech" "$PSScriptRoot\Voice.cs" "$PSScriptRoot\PacedVoice.cs"
if($LASTEXITCODE -ne 0){throw 'Voice build failed'}
Write-Output "$out\voice.exe"
