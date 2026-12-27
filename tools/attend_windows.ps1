param(
    [Parameter(Mandatory)] [ValidateSet('Audio','Presentation','Workbench')] [string]$Mode,
    [Parameter(Mandatory)] [string]$Binary,
    [Parameter(Mandatory)] [string]$Python,
    [string]$EvidenceRoot = (Join-Path (Get-Location) 'attended-evidence'),
    [string]$DxgiProbe
)
$ErrorActionPreference = 'Stop'
$repo = Split-Path -Parent $PSScriptRoot
$exe = (Resolve-Path -LiteralPath $Binary).Path
$runtime = (Resolve-Path -LiteralPath $Python).Path
$out = (New-Item -ItemType Directory -Path $EvidenceRoot -Force).FullName
$id = (Get-Date).ToUniversalTime().ToString('yyyyMMddTHHmmssZ') + '-' + [guid]::NewGuid().ToString('N').Substring(0,8)
$hash = (Get-FileHash -LiteralPath $exe -Algorithm SHA256).Hash
Write-Host "OpenDive SHA-256 $hash"
switch ($Mode) {
    'Audio' {
        & $runtime -B (Join-Path $PSScriptRoot 'attended_audio_probe.py') --binary $exe --output (Join-Path $out "audio-$id.json") --aec
        exit $LASTEXITCODE
    }
    'Presentation' {
        if (-not $DxgiProbe) { throw 'Supply the paired DXGI observer with -DxgiProbe' }
        $observer = (Resolve-Path -LiteralPath $DxgiProbe).Path
        $observerHash = (Get-FileHash -LiteralPath $observer -Algorithm SHA256).Hash
        $consent = Read-Host 'Keep the displayed owned fixture in the foreground. Type ATTEND to allow scoped WGC and selected-output observation'
        if ($consent -cne 'ATTEND') { exit 2 }
        $env:OPENDIVE_PHYSICAL_VALIDATION = '1'
        $pair = Join-Path $repo 'research/g4-transient-observation/run_pair.py'
        $timing = Join-Path $out "dxgi-$id.log"
        $wgc = Join-Path $out "wgc-$id.log"
        $provenance = Join-Path $out "presentation-$id.json"
        [ordered]@{release_sha256=$hash;observer_sha256=$observerHash;qualification=$false} |
            ConvertTo-Json | Set-Content -LiteralPath $provenance -Encoding utf8
        & $runtime -u -B $pair $exe $observer $timing --pulse-pixels | Tee-Object -FilePath $wgc
        $status = $LASTEXITCODE
        if (Test-Path -LiteralPath $timing) {
            & $runtime -B (Join-Path $repo 'research/g4-transient-observation/correlate.py') $wgc $timing
        }
        exit $status
    }
    'Workbench' {
        Write-Host 'Use a disposable workspace and loopback fixture. Open Voice only after giving microphone consent.'
        Write-Host 'Enable local execution history to preserve verification timing. Use Escape to mark the operator stop request.'
        & $runtime -B (Join-Path $PSScriptRoot 'operator_app.py') $exe
        exit $LASTEXITCODE
    }
}
