$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot '../tools/wfp-xml.ps1')
$d = Join-Path ([System.IO.Path]::GetTempPath()) ('opendive-xml-' + [guid]::NewGuid())
New-Item -ItemType Directory -Path $d | Out-Null
try {
    $p = Join-Path $d 'fragment.xml'
    [System.IO.File]::WriteAllText($p, '<?xml version="1.0" encoding="utf-8"?><wfpstate><item><filterId>123</filterId></item></wfpstate><firewallState><item><filterId>456</filterId></item></firewallState>')
    $doc = Read-WfpXml $p
    if ($doc.SelectNodes("//*[local-name()='filterId']").Count -ne 2) { throw 'WFP fragment lost elements' }
    [System.IO.File]::WriteAllText($p, '<wfpstate/>')
    if ((Read-WfpXml $p).SelectNodes('//wfpstate').Count -ne 1) { throw 'ordinary XML parsing failed' }
    foreach ($bad in @('<wfpstate><broken></wfpstate>', '<!DOCTYPE a [<!ENTITY x SYSTEM "file:///C:/no-read">]><a>&x;</a>')) {
        [System.IO.File]::WriteAllText($p, $bad)
        $rejected = $false
        try { $null = Read-WfpXml $p } catch { $rejected = $true }
        if (-not $rejected) { throw 'malformed or DTD input accepted' }
    }
    Write-Host 'G1_WFP_XML_REGRESSION passed=4'
} finally { Remove-Item $d -Recurse -Force }
