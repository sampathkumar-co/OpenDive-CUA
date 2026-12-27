# Disposable CI only. Observe WFP events for every production CLI image,
# including its same-image launcher and contained descendants. Not a Winsock
# syscall trace; absence is only meaningful for the calibrated WFP coverage.
$ErrorActionPreference = 'Stop'
if ($env:OPENDIVE_DISPOSABLE_WINDOWS_G1 -ne '1' -or $env:GITHUB_ACTIONS -ne 'true') { throw 'Disposable GitHub runner required' }
$dir = Join-Path $PWD 'windows-g1-evidence'
New-Item -ItemType Directory -Force $dir | Out-Null
$backup = Join-Path $env:RUNNER_TEMP ('opendive-cli-audit-' + [guid]::NewGuid() + '.csv')
function Audit([string[]]$Arguments) {
    & auditpol.exe @Arguments
    if ($LASTEXITCODE -ne 0) { throw "auditpol failed: $Arguments" }
}
function Read-Events([datetime]$Since) {
    # Query failure is not silently interpreted as zero traffic. No matching
    # records is the one expected Get-WinEvent exception.
    try {
        $events = @(Get-WinEvent -FilterHashtable @{LogName='Security';Id=5152,5153,5154,5155,5156,5157,5158,5159;StartTime=$Since} -ErrorAction Stop)
    } catch {
        if ($_.FullyQualifiedErrorId -notlike 'NoMatchingEventsFound*') { throw }
        $events = @()
    }
    foreach ($e in $events) {
        $x = [xml]$e.ToXml()
        $f = @{}
        foreach ($n in $x.Event.EventData.Data) { $f[$n.Name] = [string]$n.'#text' }
        [pscustomobject]@{id=$e.Id;record=$e.RecordId;time=$e.TimeCreated;fields=$f;xml=$e.ToXml()}
    }
}
function PidOf($row) {
    $s = $row.fields['ProcessID']
    if ($s -match '^0x[0-9a-f]+$') { return [Convert]::ToInt64($s.Substring(2),16) }
    if ($s -match '^\d+$') { return [long]$s }
    return -1
}
function Calibrate([string]$Phase) {
    # Local-only TCP and UDP positive controls. Bind and connect the same
    # process to known, unique IPv4 and IPv6 loopback endpoints.
    $controls = @()
    foreach ($ip in @([System.Net.IPAddress]::Loopback,[System.Net.IPAddress]::IPv6Loopback)) {
        $listener = [System.Net.Sockets.TcpListener]::new($ip,0)
        $client = [System.Net.Sockets.TcpClient]::new($ip.AddressFamily)
        $server = $null
        $udp = [System.Net.Sockets.UdpClient]::new([System.Net.IPEndPoint]::new($ip,0))
        $sender = [System.Net.Sockets.UdpClient]::new($ip.AddressFamily)
        try {
            $listener.Start()
            $tcpPort = $listener.LocalEndpoint.Port
            $client.Connect($ip,$tcpPort)
            $server = $listener.AcceptTcpClient()
            $client.GetStream().WriteByte(67)
            if ($server.GetStream().ReadByte() -ne 67) { throw 'TCP control payload mismatch' }
            $udpPort = $udp.Client.LocalEndPoint.Port
            $payload = [byte[]]@(68,69,70)
            [void]$sender.Send($payload,$payload.Length,[System.Net.IPEndPoint]::new($ip,$udpPort))
            $udp.Client.ReceiveTimeout = 2000
            $remote = [System.Net.IPEndPoint]::new($ip,0)
            $received = $udp.Receive([ref]$remote)
            if ([Convert]::ToHexString($received) -ne '444546') { throw 'UDP control payload mismatch' }
            $controls += [pscustomobject]@{phase=$Phase;pid=$PID;address=$ip.ToString();protocol='6';port=$tcpPort}
            $controls += [pscustomobject]@{phase=$Phase;pid=$PID;address=$ip.ToString();protocol='17';port=$udpPort}
        } finally {
            if ($null -ne $server) { $server.Dispose() }
            $client.Dispose();$listener.Stop();$udp.Dispose();$sender.Dispose()
        }
    }
    return $controls
}
Audit @('/backup',"/file:$backup")
try {
    Audit @('/set','/subcategory:Filtering Platform Connection','/success:enable','/failure:enable')
    Audit @('/set','/subcategory:Filtering Platform Packet Drop','/failure:enable')
    # Audit Process Creation to independently count CLI broker/worker image
    # instances and correlate WFP events to exact disposable executable path.
    Audit @('/set','/subcategory:Process Creation','/success:enable')
    $start = Get-Date
    $before = @(Calibrate 'before')
    $campaignStart = Get-Date
    cargo test --test g1_appcontainer --locked --offline -- --ignored --nocapture 2>&1 | Tee-Object (Join-Path $dir 'campaign.txt')
    $testExit = $LASTEXITCODE
    $campaignEnd = Get-Date
    $after = @(Calibrate 'after')
    $controls = @($before + $after)
    $lines = Get-Content (Join-Path $dir 'campaign.txt')
    $scopes = @($lines | ForEach-Object { if ($_ -match 'G1_WINDOWS_AUDIT_SCOPE (\{.*\})') { $Matches[1] | ConvertFrom-Json } })
    if ($scopes.Count -ne 1) { throw 'missing exact disposable image path' }
    $scope = $scopes[0]
    $image = [string]$scope.image
    if ($image -notmatch '^[a-zA-Z]:\\.+\\bin\\probe\.exe$') { throw 'unexpected audit scope' }
    $suffix = $image.Substring(2)
    $brokerIds = @($lines | ForEach-Object { if ($_ -match 'G1_WINDOWS_BROKER_PID (\d+)') { [long]$Matches[1] } })
    if ($brokerIds.Count -ne 221) { throw "expected 221 broker starts; got $($brokerIds.Count)" }
    $until = (Get-Date).AddSeconds(20)
    do {
        $events = @(Read-Events $start)
        $controlRows = @($controls | ForEach-Object {
            $c = $_
            $hits = @($events | Where-Object {
                $f = $_.fields
                $_.id -eq 5156 -and (PidOf $_) -eq $c.pid -and $f['Protocol'] -eq $c.protocol -and
                $f['DestPort'] -eq [string]$c.port -and $f['DestAddress'] -in @($c.address,('::ffff:'+$c.address))
            })
            [pscustomobject]@{phase=$c.phase;address=$c.address;protocol=$c.protocol;port=$c.port;records=@($hits | ForEach-Object {$_.record});observed=($hits.Count -gt 0)}
        })
        if (@($controlRows | Where-Object {-not $_.observed}).Count -eq 0) { break }
        Start-Sleep -Milliseconds 500
    } while ((Get-Date) -lt $until)
    # 4688 process creation records: correlate exact image, not basename.
    $processRows = @(Get-WinEvent -FilterHashtable @{LogName='Security';Id=4688;StartTime=$campaignStart} -ErrorAction Stop | ForEach-Object {
        $e=$_;$x=[xml]$e.ToXml();$f=@{}
        foreach($n in $x.Event.EventData.Data){$f[$n.Name]=[string]$n.'#text'}
        if ([string]$f['NewProcessName'] -ieq $image) {
            $pidText=[string]$f['NewProcessId']
            $n=if($pidText -match '^0x[0-9a-f]+$'){[Convert]::ToInt64($pidText.Substring(2),16)}elseif($pidText -match '^\d+$'){[long]$pidText}else{-1}
            [pscustomobject]@{record=$e.RecordId;pid=$n;time=$e.TimeCreated;image=$f['NewProcessName'];parent=$f['ParentProcessName']}
        }
    })
    $missing = @($brokerIds | Where-Object { $_ -notin $processRows.pid })
    $unattributed = @($processRows | Where-Object {$_.pid -lt 1})
    $hits = @($events | Where-Object {
        $app = [string]$_.fields['Application']
        # WFP uses NT device path; unique full path suffix binds it to the
        # temporary image regardless of drive-to-device translation.
        $app.EndsWith($suffix,[StringComparison]::OrdinalIgnoreCase) -or
        ((PidOf $_) -in $processRows.pid -and $_.time -ge $campaignStart -and $_.time -le $campaignEnd.AddSeconds(1))
    })
    $ids=@($controlRows | ForEach-Object {$_.records})
    $matchedControls=@($events | Where-Object {$_.record -in $ids})
    ConvertTo-Json -InputObject $controlRows -Depth 6 | Set-Content (Join-Path $dir 'cli-wfp-controls.json')
    ConvertTo-Json -InputObject $matchedControls -Depth 7 | Set-Content (Join-Path $dir 'cli-wfp-control-events.json')
    ConvertTo-Json -InputObject $processRows -Depth 5 | Set-Content (Join-Path $dir 'cli-process-events.json')
    ConvertTo-Json -InputObject $hits -Depth 7 | Set-Content (Join-Path $dir 'cli-wfp-matching-events.json')
    $result=[pscustomobject]@{campaign_exit=$testExit;brokers=$brokerIds.Count;observed_image_processes=$processRows.Count;missing_broker_records=$missing.Count;unattributed_process_records=$unattributed.Count;positive_controls=$controlRows.Count;observed_controls=@($controlRows|Where-Object observed).Count;matching_network_events=$hits.Count;scope='WFP IPv4/IPv6 TCP/UDP audit events, not all Winsock calls or local IPC'}
    ConvertTo-Json -InputObject $result -Depth 5 | Set-Content (Join-Path $dir 'cli-network-audit-result.json')
    Write-Host ('G1_CLI_NETWORK_AUDIT '+(ConvertTo-Json -InputObject $result -Compress))
    if ($testExit -ne 0 -or $missing.Count -ne 0 -or $unattributed.Count -ne 0 -or $processRows.Count -lt 225 -or $result.observed_controls -ne 8 -or $hits.Count -ne 0) { throw 'G1 CLI network audit failed or incomplete; retained evidence' }
} finally {
    Audit @('/restore',"/file:$backup")
    Remove-Item -LiteralPath $backup -Force
}
