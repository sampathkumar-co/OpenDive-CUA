# Only run on disposable, authorized Windows CI. Restore audit policy even on failure.
$ErrorActionPreference = 'Stop'
$dir = Join-Path $PWD 'windows-g1-evidence'
New-Item -ItemType Directory -Force $dir | Out-Null
$backup = Join-Path $env:RUNNER_TEMP ('opendive-audit-' + [guid]::NewGuid() + '.csv')
function Audit([string[]]$Arguments) {
    & auditpol.exe @Arguments
    if ($LASTEXITCODE -ne 0) { throw "auditpol failed: $Arguments" }
}
Audit @('/backup',"/file:$backup")
try {
    Audit @('/set','/subcategory:Filtering Platform Connection','/failure:enable')
    Audit @('/set','/subcategory:Filtering Platform Packet Drop','/failure:enable')
    $start = Get-Date
    # Fail if tests or the audit itself are unavailable. The Rust result alone
    # is deliberately provisional for timeout-based TCP denial.
    cargo test --lib --locked --offline direct_container_boundaries -- --ignored --nocapture 2>&1 | Tee-Object (Join-Path $dir 'kernel.txt')
    if ($LASTEXITCODE -ne 0) { throw "kernel probe failed" }
    $lines = Get-Content (Join-Path $dir 'kernel.txt')
    $probes = @($lines | ForEach-Object {
        if ($_ -match 'G1_TCP_PROBE (\{.*\})') { $Matches[1] | ConvertFrom-Json }
    })
    $controls = @($lines | ForEach-Object {
        if ($_ -match 'G1_ENDPOINT_CONTROLS (\{.*\})') { $Matches[1] | ConvertFrom-Json }
    })
    if ($probes.Count -ne 2 -or $controls.Count -ne 2) { throw "missing probe or endpoint controls" }
    if (@($probes | Where-Object write -eq $true).Count -ne 1 -or @($probes | Where-Object write -eq $false).Count -ne 1) { throw "missing profile" }
    $deadline = (Get-Date).AddSeconds(12)
    do {
        $events = @(Get-WinEvent -FilterHashtable @{LogName='Security'; Id=5152,5157; StartTime=$start} -ErrorAction SilentlyContinue | ForEach-Object {
            $e = $_
            $x = [xml]$e.ToXml()
            $fields = @{}
            foreach ($f in $x.Event.EventData.Data) { $fields[$f.Name] = [string]$f.'#text' }
            [pscustomobject]@{id=$e.Id; record=$e.RecordId; time=$e.TimeCreated; fields=$fields; xml=$e.ToXml()}
        })
        $rows = @($probes | ForEach-Object {
            $p = $_
            $control = @($controls | Where-Object { $_.write -eq $p.write -and $_.tcp_port -eq $p.port -and $_.before_after -and $_.tcp_connections -eq 0 -and $_.udp_datagrams -eq 0 })
            $matching = @($events | Where-Object {
                $f = $_.fields
                $id = $f['ProcessID']
                $parsed = 0L
                if ($id -match '^0x[0-9a-f]+$') { $parsed = [Convert]::ToInt64($id.Substring(2),16) }
                elseif ($id -match '^\d+$') { $parsed = [long]$id }
                $parsed -eq $p.pid -and $f['Protocol'] -eq '6' -and $f['DestPort'] -eq [string]$p.port -and $f['DestAddress'] -in @('127.0.0.1','::ffff:127.0.0.1')
            })
            # Explicit WSAEACCES with successful before/after controls is
            # sufficient; a timeout additionally needs a matching WFP event.
            [pscustomobject]@{pid=$p.pid; write=$p.write; port=$p.port; explicit_denial=$p.explicit_denial; timed_out=$p.timed_out; positive_controls=($control.Count -eq 1); matching_wfp_events=@($matching | ForEach-Object { $_.record }); verified=($control.Count -eq 1 -and ($p.explicit_denial -or ($p.timed_out -and $matching.Count -gt 0)))}
        })
        if (@($rows | Where-Object { -not $_.verified }).Count -eq 0) { break }
        Start-Sleep -Milliseconds 500
    } while ((Get-Date) -lt $deadline)
    # Keep exact matching XML, not unrelated Security log records.
    $ids = @($rows | ForEach-Object { $_.matching_wfp_events })
    @($events | Where-Object { $_.record -in $ids }) | ConvertTo-Json -Depth 7 | Set-Content (Join-Path $dir 'wfp-events.json')
    $rows | ConvertTo-Json -Depth 6 | Set-Content (Join-Path $dir 'network-result.json')
    Write-Host ('G1_WFP_RESULT ' + (ConvertTo-Json -InputObject $rows -Depth 6 -Compress))
    if (@($rows | Where-Object { -not $_.verified }).Count -ne 0) { throw "network confinement unconfirmed: timeout lacks attributable Windows firewall evidence" }
} finally {
    Audit @('/restore',"/file:$backup")
    Remove-Item $backup -Force
}
