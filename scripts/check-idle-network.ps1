#Requires -Version 7
<#
.SYNOPSIS
    Checks that an idle Peer Spec desktop app and its web-engine child processes make no network
    connections (SPEC-008 REQ-058.5, SCN-233, T5.5).

.DESCRIPTION
    Starts the given executable with a disposable data directory, leaves it alone for the idle
    period, and samples the TCP connections and UDP endpoints of the whole process tree (the app
    and its CEF child processes, found through their parent process ids) every few seconds. Then it
    stops the tree and fails when it saw

      - a TCP connection to a non-loopback remote address,
      - a TCP listener bound to a non-loopback address, or
      - a UDP endpoint bound to a non-loopback address (Windows reports no remote address for UDP,
        so an endpoint that can reach beyond the machine is the traffic signal).

    Loopback connections and endpoints are listed and allowed. It also fails when the app exits
    before the idle period ends, which is also what a second launch of the single-instance app
    does, so close a running Peer Spec first (the script refuses to start while one runs).

    Limits: sampling misses a connection that opens and closes between two samples (lower the
    interval to narrow the gap), and closed connections in TIME_WAIT are owned by no process, so
    they are not attributed. A clean result is evidence for the sampled period, not proof.

    Needs no administrator rights. Linux and macOS (`ss -tunp`, `lsof -i`) are not implemented.

.PARAMETER Executable
    The app executable, for example %LOCALAPPDATA%\peerspec-target\debug\peer-spec-desktop.exe.

.PARAMETER DataDirectory
    Absolute data directory for the app. Default: a new directory under
    %LOCALAPPDATA%\peerspec-idle-check, removed afterwards. A directory you pass is kept. The core
    refuses data directories under OneDrive.

.PARAMETER IdleSeconds
    How long the app is left alone after launch. Default 120. Startup is part of the period.

.PARAMETER SampleIntervalSeconds
    Seconds between samples. Default 2.

.PARAMETER ArgumentList
    Replaces the default arguments (`--data-directory <DataDirectory>`). For testing the sampling
    logic against another program.

.EXAMPLE
    pwsh scripts/check-idle-network.ps1 -Executable "$env:LOCALAPPDATA\peerspec-target\debug\peer-spec-desktop.exe"

.EXAMPLE
    pwsh scripts/check-idle-network.ps1 -Executable $exe -IdleSeconds 600   # SCN-233: ten minutes
#>
[CmdletBinding()]
param(
    [Parameter(Mandatory)] [string] $Executable,
    [string] $DataDirectory,
    [ValidateRange(5, 7200)] [int] $IdleSeconds = 120,
    [ValidateRange(1, 60)] [int] $SampleIntervalSeconds = 2,
    [string[]] $ArgumentList
)

$ErrorActionPreference = 'Stop'

function Fail([string] $Message) { throw "check-idle-network: $Message" }

# True for 127.0.0.0/8, ::1 and IPv4-mapped loopback.
function Test-LoopbackAddress([string] $Address) {
    $ip = $null
    if (-not [System.Net.IPAddress]::TryParse(($Address -replace '%.*$', ''), [ref] $ip)) { return $false }
    if ($ip.IsIPv4MappedToIPv6) { $ip = $ip.MapToIPv4() }
    return [System.Net.IPAddress]::IsLoopback($ip)
}

# Process ids of $RootId and every descendant, by parent process id. A child older than its
# recorded parent belongs to a reused id and is skipped.
function Get-ProcessTreeIds([int] $RootId) {
    $all = Get-CimInstance Win32_Process -Property ProcessId, ParentProcessId, CreationDate, Name
    $byParent = $all | Group-Object ParentProcessId -AsHashTable -AsString
    $created = @{}
    foreach ($process in $all) { $created[[int] $process.ProcessId] = $process.CreationDate }
    $ids = [System.Collections.Generic.List[int]]::new()
    $ids.Add($RootId)
    for ($index = 0; $index -lt $ids.Count; $index++) {
        $children = $byParent["$($ids[$index])"]
        foreach ($child in $children) {
            $childId = [int] $child.ProcessId
            if ($childId -ne $ids[$index] -and $child.CreationDate -ge $created[$ids[$index]] -and -not $ids.Contains($childId)) {
                $ids.Add($childId)
            }
        }
    }
    return , $ids.ToArray()
}

# Connections and endpoints owned by $ProcessIds right now, as flat records.
function Get-TreeEndpoints([int[]] $ProcessIds) {
    $names = @{}
    foreach ($id in $ProcessIds) {
        $names[$id] = (Get-Process -Id $id -ErrorAction SilentlyContinue)?.ProcessName ?? "pid$id"
    }
    foreach ($tcp in Get-NetTCPConnection -ErrorAction SilentlyContinue | Where-Object { $ProcessIds -contains $_.OwningProcess }) {
        # A socket that is bound but not yet connected has no peer (state Bound, remote 0.0.0.0:0).
        if ($tcp.State -eq 'Bound') { continue }
        $listening = $tcp.State -eq 'Listen'
        $address = $listening ? $tcp.LocalAddress : $tcp.RemoteAddress
        [pscustomobject] @{
            Protocol = 'TCP'; Process = $names[[int] $tcp.OwningProcess]; ProcessId = [int] $tcp.OwningProcess
            Local = "$($tcp.LocalAddress):$($tcp.LocalPort)"
            Remote = $listening ? '-' : "$($tcp.RemoteAddress):$($tcp.RemotePort)"
            State = [string] $tcp.State
            Kind = $listening ? 'listener' : 'connection'
            Loopback = Test-LoopbackAddress $address
        }
    }
    foreach ($udp in Get-NetUDPEndpoint -ErrorAction SilentlyContinue | Where-Object { $ProcessIds -contains $_.OwningProcess }) {
        [pscustomobject] @{
            Protocol = 'UDP'; Process = $names[[int] $udp.OwningProcess]; ProcessId = [int] $udp.OwningProcess
            Local = "$($udp.LocalAddress):$($udp.LocalPort)"; Remote = '-'; State = '-'
            Kind = 'endpoint'; Loopback = Test-LoopbackAddress $udp.LocalAddress
        }
    }
}

function Stop-ProcessTree([System.Diagnostics.Process] $Root) {
    if (-not $Root.HasExited) {
        [void] $Root.CloseMainWindow()
        [void] $Root.WaitForExit(5000)
    }
    if (-not $Root.HasExited) {
        & taskkill.exe /PID $Root.Id /T /F | Out-Null
        [void] $Root.WaitForExit(10000)
    }
}

# --- Prerequisites ---------------------------------------------------------------------------

if (-not $IsWindows) { Fail 'only Windows is implemented; on Linux use `ss -tunp` and on macOS `lsof -i` over the app process tree.' }
if (-not (Test-Path -LiteralPath $Executable -PathType Leaf)) { Fail "executable not found: $Executable" }
$Executable = (Resolve-Path -LiteralPath $Executable).Path
$running = Get-Process -ErrorAction SilentlyContinue | Where-Object { $_.Path -eq $Executable }
if ($running) { Fail "$Executable is already running (the app is single-instance); close it and run again." }

$ownsDataDirectory = -not $DataDirectory
if ($ownsDataDirectory) {
    $DataDirectory = Join-Path $env:LOCALAPPDATA "peerspec-idle-check\$(Get-Date -Format 'yyyyMMdd-HHmmss')"
} elseif (-not [System.IO.Path]::IsPathRooted($DataDirectory)) {
    Fail '-DataDirectory must be an absolute path.'
}
$arguments = $PSBoundParameters.ContainsKey('ArgumentList') ? $ArgumentList : @('--data-directory', "`"$DataDirectory`"")

# --- Run -------------------------------------------------------------------------------------

$observations = [System.Collections.Generic.Dictionary[string, object]]::new()
$samples = 0
$exitedEarly = $null
$root = $null
try {
    Write-Host "==> Starting $Executable with data directory $DataDirectory" -ForegroundColor Cyan
    $root = Start-Process -FilePath $Executable -ArgumentList $arguments -PassThru
    $deadline = (Get-Date).AddSeconds($IdleSeconds)
    Write-Host "==> Idle for $IdleSeconds s, sampling every $SampleIntervalSeconds s (do not use the app)" -ForegroundColor Cyan
    while ((Get-Date) -lt $deadline) {
        if ($root.HasExited) { $exitedEarly = $root.ExitCode; break }
        $ids = Get-ProcessTreeIds $root.Id
        foreach ($endpoint in Get-TreeEndpoints $ids) {
            $key = "$($endpoint.Protocol)|$($endpoint.Process)|$($endpoint.Local)|$($endpoint.Remote)|$($endpoint.Kind)"
            if (-not $observations.ContainsKey($key)) { $observations[$key] = $endpoint }
        }
        $samples++
        Start-Sleep -Seconds $SampleIntervalSeconds
    }
}
finally {
    if ($root) { Stop-ProcessTree $root }
    if ($ownsDataDirectory -and (Test-Path -LiteralPath $DataDirectory)) {
        try { Remove-Item -LiteralPath $DataDirectory -Recurse -Force -ErrorAction Stop }
        catch { Write-Warning "could not remove the disposable data directory $DataDirectory ($($_.Exception.Message))" }
    }
}

# --- Report ----------------------------------------------------------------------------------

$columns = 'Protocol', 'Process', 'ProcessId', 'Kind', 'State', 'Local', 'Remote'
$loopback = @($observations.Values | Where-Object Loopback)
$offHost = @($observations.Values | Where-Object { -not $_.Loopback })
Write-Host "Samples: $samples over $IdleSeconds s; loopback observations: $($loopback.Count); off-machine observations: $($offHost.Count)"
if ($loopback.Count -gt 0) {
    Write-Host 'Loopback (allowed):'
    $loopback | Format-Table $columns -AutoSize | Out-String | Write-Host
}
if ($null -ne $exitedEarly) {
    Write-Host "FAIL: the app exited with code $exitedEarly after $samples samples, before the idle period ended." -ForegroundColor Red
}
if ($offHost.Count -gt 0) {
    Write-Host 'FAIL: off-machine network activity:' -ForegroundColor Red
    $offHost | Format-Table $columns -AutoSize | Out-String | Write-Host
}
if ($null -ne $exitedEarly -or $offHost.Count -gt 0) { exit 1 }
Write-Host 'PASS: no off-machine connections, listeners or UDP endpoints seen while idle.' -ForegroundColor Green
