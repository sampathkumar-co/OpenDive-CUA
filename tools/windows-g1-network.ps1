# Only run on disposable, authorized Windows CI. Restore audit policy even on failure.
$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot 'wfp-xml.ps1')
$dir = Join-Path $PWD 'windows-g1-evidence'
New-Item -ItemType Directory -Force $dir | Out-Null
$captureDir = Join-Path $env:RUNNER_TEMP ('opendive-wfp-' + [guid]::NewGuid())
$captureStarted = $false
New-Item -ItemType Directory -Force $captureDir | Out-Null
$capture = Join-Path $captureDir 'wfpdiag'
$backup = Join-Path $env:RUNNER_TEMP ('opendive-audit-' + [guid]::NewGuid() + '.csv')
function Audit([string[]]$Arguments) {
    & auditpol.exe @Arguments
    if ($LASTEXITCODE -ne 0) { throw "auditpol failed: $Arguments" }
}
Audit @('/backup',"/file:$backup")
try {
    Audit @('/set','/subcategory:Filtering Platform Connection','/failure:enable')
    Audit @('/set','/subcategory:Filtering Platform Packet Drop','/failure:enable')
    # Microsoft recommends live WFP diagnostics for AppContainer loopback:
    # capture both classify-drop records and filter state at reproduction.
    & netsh.exe wfp capture start cab=off traceonly=off "file=$capture"
    if ($LASTEXITCODE -ne 0) { throw "cannot start WFP live capture" }
    $captureStarted = $true
    $start = Get-Date
    # Fail if tests or the audit itself are unavailable. The Rust result alone
    # is deliberately provisional for timeout-based TCP denial.
    cargo test --lib --locked --offline direct_container_boundaries -- --ignored --nocapture 2>&1 | Tee-Object (Join-Path $dir 'kernel.txt')
    $testExit = $LASTEXITCODE
    & netsh.exe wfp capture stop
    if ($LASTEXITCODE -ne 0) { throw "cannot stop WFP live capture" }
    $captureStarted = $false
    if ($testExit -ne 0) { throw "kernel probe failed" }
    # Use uncompressed capture to avoid absolute-path CAB member failures.
    # Recent netevents are an independent second diagnostic source.
    Write-Host ("G1_CAPTURE_FILES " + ((Get-ChildItem $captureDir -File | Select-Object -ExpandProperty Name) -join ","))
    $eventsFile = Join-Path $captureDir 'netevents.xml'
    # The hosted Windows WFP service rejected an explicit timewindow
    # (FWP_E_INVALID_INTERVAL). Query without it; the XML matching code
    # already enforces the recorded reproduction start timestamp.
    & netsh.exe wfp show netevents "file=$eventsFile" protocol=6 remoteaddr=127.0.0.1
    $recentEventsExit = $LASTEXITCODE
    if ($recentEventsExit -ne 0) {
        Write-Warning "Supplementary recent WFP event export failed: exit=$recentEventsExit; live capture remains required"
        if (Test-Path $eventsFile) { Remove-Item $eventsFile -Force }
    }
    if (@(Get-ChildItem $captureDir -Filter 'wfpdiag.xml' -File).Count -ne 1) { throw "missing native live WFP capture XML" }
    $stateFile = Join-Path $captureDir 'wfpstate.xml'
    & netsh.exe wfp show state "file=$stateFile"
    if ($LASTEXITCODE -ne 0) { throw "cannot query WFP filter state" }
    $nativeEvents = @()
    $nativeFilters = @{}
    foreach ($file in @(Get-ChildItem $captureDir -Filter '*.xml' -Recurse)) {
        $doc = Read-WfpXml $file.FullName
        foreach ($node in $doc.SelectNodes("//*[local-name()='item'][*[local-name()='header'] and *[local-name()='type']='FWPM_NET_EVENT_TYPE_CLASSIFY_DROP']")) {
            $h = $node.SelectSingleNode("*[local-name()='header']")
            $drop = $node.SelectSingleNode("*[local-name()='classifyDrop']")
            if ($null -eq $drop) { continue }
            $nativeEvents += [pscustomobject]@{source=$file.Name; package=[string]$h.packageSid; remote=[string]$h.remoteAddrV4; local=[string]$h.localAddrV4; port=[string]$h.remotePort; localport=[string]$h.localPort; protocol=[string]$h.ipProtocol; timestamp=[string]$h.timeStamp; filter=[string]$drop.filterId; direction=[string]$drop.msFwpDirection; loopback=[string]$drop.isLoopback; xml=$node.OuterXml}
        }
        foreach ($node in $doc.SelectNodes("//*[local-name()='item'][*[local-name()='filterId'] and *[local-name()='displayData'] and *[local-name()='action']]")) {
            $filterId = [string]$node.filterId
            if ($filterId -and [string]$node.action.type -eq 'FWP_ACTION_BLOCK') {
                $nativeFilters[$filterId] = [pscustomobject]@{source=$file.Name; name=[string]$node.displayData.name; layer=[string]$node.layerKey; xml=$node.OuterXml}
            }
        }
    }
    Write-Host ("G1_NATIVE_WFP_CAPTURE events=" + $nativeEvents.Count + " block_filters=" + $nativeFilters.Count + " recent_export_exit=" + $recentEventsExit)
    $lines = Get-Content (Join-Path $dir 'kernel.txt')
    $probes = @($lines | ForEach-Object {
        if ($_ -match 'G1_TCP_PROBE (\{.*\})') { $Matches[1] | ConvertFrom-Json }
    })
    $differential = @($lines | ForEach-Object {
        if ($_ -match 'G1_DIFFERENTIAL_RESULT (\{.*\})') { $Matches[1] | ConvertFrom-Json }
    })
    $controls = @($lines | ForEach-Object {
        if ($_ -match 'G1_ENDPOINT_CONTROLS (\{.*\})') { $Matches[1] | ConvertFrom-Json }
    })
    if ($probes.Count -ne 2 -or $controls.Count -ne 2 -or $differential.Count -ne 2) { throw "missing probe, endpoint controls or differential evidence" }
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
            # Low-level WFP diagnostics often identify the package SID rather
            # than process ID. Require the exact disposable SID, unique TCP
            # destination port, loopback address, time window and real drop.
            $native = @($nativeEvents | Where-Object {
                $stamp = [datetimeoffset]::MinValue
                $validTime = [datetimeoffset]::TryParse($_.timestamp,[ref]$stamp)
                $validTime -and $stamp -ge [datetimeoffset]$start -and $_.package -eq $p.package_sid -and $_.protocol -eq '6' -and $_.remote -eq '127.0.0.1' -and $_.port -eq [string]$p.port -and $_.filter -and $_.filter -ne '0'
            })
            $causal = @($differential | Where-Object { $_.package_sid -eq $p.package_sid -and $_.write -eq $p.write -and $_.tcp_port -eq $p.port -and $_.negative_before -and $_.positive_tcp_payload -and $_.positive_udp_payload -and $_.negative_after -and $_.production_rejected_exemption -and $_.exemption_cleanup })
            # A timeout is never sufficient by itself. The exact same
            # profile/endpoint deny-allow-deny experiment independently
            # attributes the block to AppContainer loopback policy, without
            # relying on a particular Windows audit event implementation.
            # Explicit WSAEACCES with successful before/after controls is
            # sufficient; a timeout additionally needs a matching WFP event.
            [pscustomobject]@{pid=$p.pid; write=$p.write; port=$p.port; explicit_denial=$p.explicit_denial; timed_out=$p.timed_out; positive_controls=($control.Count -eq 1); matching_wfp_events=@($matching | ForEach-Object { $_.record }); package_sid=$p.package_sid; native_drop_filters=@($native | ForEach-Object { $_.filter } | Select-Object -Unique); differential_verified=($causal.Count -eq 1); recent_wfp_export_exit=$recentEventsExit; verified=($control.Count -eq 1 -and $causal.Count -eq 1 -and ($p.explicit_denial -or $p.timed_out))}
        })
        if (@($rows | Where-Object { -not $_.verified }).Count -eq 0) { break }
        Start-Sleep -Milliseconds 500
    } while ((Get-Date) -lt $deadline)
    # Keep exact matching XML, not unrelated Security log records.
    $ids = @($rows | ForEach-Object { $_.matching_wfp_events })
    @($events | Where-Object { $_.record -in $ids }) | ConvertTo-Json -Depth 7 | Set-Content (Join-Path $dir 'wfp-events.json')
    $relevantNative = @($nativeEvents | Where-Object {
        $n = $_
        @($rows | Where-Object { $_.package_sid -eq $n.package -and [string]$_.port -eq $n.port -and $n.filter -in $_.native_drop_filters }).Count -gt 0
    })
    ConvertTo-Json -InputObject $relevantNative -Depth 6 | Set-Content (Join-Path $dir 'wfp-native-drops.json')
    $filterIds = @($rows | ForEach-Object { $_.native_drop_filters } | Select-Object -Unique)
    $relevantFilters = @($filterIds | ForEach-Object { if ($nativeFilters.ContainsKey([string]$_)) { $nativeFilters[[string]$_] } })
    ConvertTo-Json -InputObject $relevantFilters -Depth 6 | Set-Content (Join-Path $dir 'wfp-native-filters.json')
    $rows | ConvertTo-Json -Depth 6 | Set-Content (Join-Path $dir 'network-result.json')
    Write-Host ('G1_WFP_RESULT ' + (ConvertTo-Json -InputObject $rows -Depth 6 -Compress))
    if (@($rows | Where-Object { -not $_.verified }).Count -ne 0) { throw "network confinement unconfirmed: missing direct controls or same-profile differential evidence" }
 } finally {
    try {
        if ($captureStarted) { & netsh.exe wfp capture stop; if ($LASTEXITCODE -ne 0) { throw "WFP capture cleanup failed" } }
    } finally {
        Audit @('/restore',"/file:$backup")
        Remove-Item $backup -Force
        if (Test-Path $captureDir) { Remove-Item $captureDir -Recurse -Force }
    }
}
