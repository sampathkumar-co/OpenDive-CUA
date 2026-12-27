param(
    [Parameter(Mandatory)] [string]$Compiler,
    [Parameter(Mandatory)] [string]$Stage,
    [Parameter(Mandatory)] [string]$Output,
    [string]$Version = '0.1.0',
    [string]$SigningCommand
)
$ErrorActionPreference = 'Stop'
$stagePath = (Resolve-Path -LiteralPath $Stage).Path
$compilerPath = (Resolve-Path -LiteralPath $Compiler).Path
$outputPath = (New-Item -ItemType Directory -Force -Path $Output).FullName
if ($Version -notmatch '^\d+\.\d+\.\d+(\.\d+)?$') { throw 'Invalid numeric installer version' }
$arguments = @("/DStageDir=$stagePath", "/DPackageVersion=$Version", "/O$outputPath")
if ($SigningCommand) {
    if (-not $SigningCommand.Contains('$f')) { throw 'Signing command requires the Inno $f file placeholder' }
    $arguments += @('/DReleaseSigning', "/sOpenDiveRelease=$SigningCommand")
}
$arguments += (Join-Path $PSScriptRoot 'OpenDive.iss')
& $compilerPath @arguments
if ($LASTEXITCODE -ne 0) { throw "Inno Setup exited with code $LASTEXITCODE" }
$name = if ($SigningCommand) { 'OpenDive-Setup.exe' } else { 'OpenDive-Setup-Unsigned.exe' }
$result = Join-Path $outputPath $name
if ($SigningCommand -and (Get-AuthenticodeSignature -LiteralPath $result).Status -ne 'Valid') {
    throw 'Installer failed Authenticode verification'
}
Get-FileHash -LiteralPath $result -Algorithm SHA256
