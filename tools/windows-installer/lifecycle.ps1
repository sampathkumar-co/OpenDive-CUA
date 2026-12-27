param(
    [Parameter(Mandatory)] [string]$Compiler,
    [Parameter(Mandatory)] [string]$Stage,
    [Parameter(Mandatory)] [string]$Output
)
$ErrorActionPreference = 'Stop'
if ($env:GITHUB_ACTIONS -ne 'true' -or -not $env:RUNNER_TEMP) {
    throw 'Installer lifecycle test requires a disposable GitHub Actions Windows runner'
}
$out = (New-Item -Path $Output -ItemType Directory -Force).FullName
$testRoot = New-Item -Path (Join-Path $env:RUNNER_TEMP "opendive-lifecycle-$([guid]::NewGuid().ToString('N'))") -ItemType Directory
$dest = Join-Path $testRoot.FullName 'installed'
$python = (Get-Command python.exe).Source
$regPath = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\OpenDive.Development_is1'
if (Test-Path -LiteralPath $regPath) { throw 'An OpenDive installation already exists on this runner' }

function Invoke-Setup([string]$Executable,[string[]]$Options) {
    $arguments = @('/VERYSILENT','/SUPPRESSMSGBOXES','/NORESTART') + $Options
    $process = Start-Process -FilePath $Executable -ArgumentList $arguments -WindowStyle Hidden -PassThru -Wait
    if ($process.ExitCode -ne 0) { throw "Setup process exited with code $($process.ExitCode)" }
}

& (Join-Path $PSScriptRoot build.ps1) -Compiler $Compiler -Stage $Stage -Output $out |
    Format-List | Out-String | Set-Content (Join-Path $out 'installer-sha256.txt')
$setup = Join-Path $out 'OpenDive-Setup-Unsigned.exe'
$installLog = Join-Path $out 'install.log'
Invoke-Setup $setup @('/RUNTIME="{0}"' -f $python; '/DIR="{0}"' -f $dest; '/LOG="{0}"' -f $installLog)
$binary = Join-Path $dest 'opendive.exe'
$expectedHash = (Get-FileHash -LiteralPath (Join-Path $Stage 'opendive.exe')).Hash
if ((Get-FileHash -LiteralPath $binary).Hash -ne $expectedHash) { throw 'Installed executable hash mismatch' }
if (-not (Test-Path -LiteralPath (Join-Path $dest 'operator_app.py') -PathType Leaf)) { throw 'Installed workbench missing' }
$installedModules = 'live_bar.py', 'operator_voice.py', 'voice_live.py', 'voice_audio.py', 'voice_socket.py', 'voice_text.py'
foreach ($module in $installedModules) {
    $expectedModule = (Get-FileHash -LiteralPath (Join-Path $Stage $module)).Hash
    if ((Get-FileHash -LiteralPath (Join-Path $dest $module)).Hash -ne $expectedModule) {
        throw "Installed module hash mismatch: $module"
    }
}
Push-Location $dest
try {
    & $python -B -c 'import live_bar, operator_app, operator_voice, voice_audio, voice_live, voice_socket, voice_text'
    if ($LASTEXITCODE -ne 0) { throw 'Installed workbench imports failed' }
} finally {
    Pop-Location
}
$liveLink = Join-Path ([Environment]::GetFolderPath('Programs')) 'OpenDive Development\OpenDive Live.lnk'
if (-not (Test-Path -LiteralPath $liveLink)) { throw 'OpenDive Live is missing from the Start menu' }
if (-not (New-Object -ComObject WScript.Shell).CreateShortcut($liveLink).Arguments.EndsWith(' --live')) { throw 'The OpenDive Live shortcut does not start Live' }
if (Test-Path -LiteralPath (Join-Path ([Environment]::GetFolderPath('Desktop')) 'OpenDive Live.lnk')) { throw 'A desktop shortcut was made without being chosen' }
& $binary vision-providers | Set-Content (Join-Path $out 'installed-runtime.json')
if ($LASTEXITCODE -ne 0) { throw 'Installed runtime command failed' }

$upgradePath = Join-Path $testRoot.FullName 'upgrade'
& (Join-Path $PSScriptRoot build.ps1) -Compiler $Compiler -Stage $Stage -Output $upgradePath -Version 0.1.1 | Out-Null
Invoke-Setup (Join-Path $upgradePath 'OpenDive-Setup-Unsigned.exe') @('/LOG="{0}"' -f (Join-Path $out 'upgrade.log'))
if ((Get-ItemProperty -LiteralPath $regPath).DisplayVersion -ne '0.1.1') { throw 'Upgrade version was not registered' }
if ((Get-FileHash -LiteralPath $binary).Hash -ne $expectedHash) { throw 'Upgraded executable hash mismatch' }

Invoke-Setup (Join-Path $dest 'unins000.exe') @('/LOG="{0}"' -f (Join-Path $out 'uninstall.log'))
if ((Test-Path -LiteralPath $binary) -or (Test-Path -LiteralPath $regPath)) { throw 'Uninstall left registered application files' }
[ordered]@{installed=$true; upgraded=$true; uninstalled=$true; qualification=$false} |
    ConvertTo-Json | Set-Content (Join-Path $out 'installer-lifecycle.json')
