#Requires -Version 7
<# Check a normal Windows launch with phone access off. The CDP test harness opens its own port. #>
[CmdletBinding()]
param([string] $Executable = (Join-Path $env:LOCALAPPDATA 'peerspec-target/debug/peer-spec-desktop.exe'))

$ErrorActionPreference = 'Stop'
if ($env:PEER_SPEC_E2E_CDP_PORT) { throw 'Run this test without the E2E debugger.' }
$appFile = Get-Item -LiteralPath $Executable
$state = Join-Path (Split-Path $PSScriptRoot) ".build/e2e/phone-disabled/$([Guid]::NewGuid().ToString('N'))"
$null = New-Item -ItemType Directory -Path $state -Force
$app = Start-Process -FilePath $appFile.FullName -ArgumentList '--data-directory', "`"$state`"" -WorkingDirectory $appFile.DirectoryName -WindowStyle Hidden -PassThru
try {
    $limit = (Get-Date).AddSeconds(30)
    do {
        Start-Sleep -Milliseconds 400
        $app.Refresh()
        if ($app.HasExited) { throw 'The disposable desktop exited during startup.' }
        $ready = (Test-Path -LiteralPath (Join-Path $state 'workbench.sqlite')) -and
            ($app.MainWindowHandle -ne 0 -or
             @(Get-CimInstance Win32_Process -Filter "ParentProcessId=$($app.Id)" |
                Where-Object { $_.CommandLine -match '--type=renderer' }).Count -gt 0)
    } until ($ready -or (Get-Date) -ge $limit)
    if (!$ready) { throw 'The desktop workbench and renderer did not finish opening.' }
    $unexpectedSockets = $false
    foreach ($sample in 1..3) {
        $processes = @(Get-CimInstance Win32_Process -Property ProcessId,ParentProcessId,Name,CommandLine)
        $owned = [Collections.Generic.HashSet[int]]::new()
        $null = $owned.Add($app.Id)
        do {
            $before = $owned.Count
            foreach ($process in $processes) {
                if ($owned.Contains([int]$process.ParentProcessId)) { $null = $owned.Add([int]$process.ProcessId) }
            }
        } until ($before -eq $owned.Count)
        $tcp = @(Get-NetTCPConnection -State Listen | Where-Object { $owned.Contains([int]$_.OwningProcess) })
        $udp = @(Get-NetUDPEndpoint | Where-Object { $owned.Contains([int]$_.OwningProcess) })
        if ($tcp.Count -or $udp.Count) {
            $unexpectedSockets = $true
            foreach ($endpoint in @($tcp) + @($udp)) {
                $owner = $processes | Where-Object ProcessId -eq $endpoint.OwningProcess | Select-Object -First 1
                $role = [regex]::Match($owner.CommandLine, '--utility-sub-type=[\w.]+').Value
                if (!$role) { $role = [regex]::Match($owner.CommandLine, '--type=[\w.]+').Value }
                $transport = if ($endpoint.CimClass.CimClassName -eq 'MSFT_NetTCPConnection') { 'TCP' } else { 'UDP' }
                Write-Output "Sample $sample $($owner.Name) $role $transport $($endpoint.LocalAddress):$($endpoint.LocalPort)"
            }
        } else {
            Write-Output "Sample $sample checked $($owned.Count) desktop processes: zero TCP listeners and zero UDP bindings."
        }
        if ($app.HasExited) { throw 'The desktop exited before the socket check finished.' }
        Start-Sleep -Seconds 1
    }
    if ($unexpectedSockets) { throw 'The desktop process tree owned sockets while Remote control was off.' }
} finally {
    if (!$app.HasExited -and $app.CloseMainWindow()) { $null = $app.WaitForExit(5000) }
    if (!$app.HasExited) { $app.Kill($true); $app.WaitForExit() }
    $app.Dispose()
}
