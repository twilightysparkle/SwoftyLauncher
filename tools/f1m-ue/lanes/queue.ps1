# queue.ps1: starts queued cooks while slots are free, at most one per lane (a lane's jobs share its project), and
# exits when nothing is queued or running. gate.ps1 starts it after each `cook`; a second copy exits at once.
$ErrorActionPreference = 'Stop'
. "$PSScriptRoot\lanes.ps1"
$mutex = New-Object System.Threading.Mutex($false, 'Global\f1m-queue')
if (-not $mutex.WaitOne(0)) { exit 0 }
try {
    while ($true) {
        foreach ($f in @(Get-ChildItem "$Queue\running" -Filter *.json)) {
            if (-not (Job-Alive $f.BaseName)) { Finish-Job $f.BaseName 'failed' 'the job process died' }
        }
        $running = @(Get-ChildItem "$Queue\running" -Filter *.json | ForEach-Object { Read-Job $_.FullName })
        $pending = @(Get-ChildItem "$Queue\pending" -Filter *.json | Sort-Object Name)
        if ($running.Count -eq 0 -and $pending.Count -eq 0) { break }
        $busy = @($running | ForEach-Object { $_.lane })
        $free = (Slots) - $running.Count
        foreach ($f in $pending) {
            if ($free -le 0) { break }
            $j = Read-Job $f.FullName
            if ($busy -contains $j.lane) { continue }
            $j | Add-Member -Force state 'running'
            $j | Add-Member -Force started ((Get-Date).ToUniversalTime().ToString('o'))
            $run = "$Queue\running\$($f.BaseName).json"
            Write-Job $j $run
            Remove-Item -Force $f.FullName
            $cl = "powershell -NoProfile -NonInteractive -ExecutionPolicy Bypass -File $Tools\lanes\job.ps1 -Job $run"
            $r = Invoke-CimMethod -ClassName Win32_Process -MethodName Create -Arguments @{ CommandLine = $cl }
            Set-Content -Path "$Queue\pids\$($f.BaseName).txt" -Value $r.ProcessId
            $busy += $j.lane
            $free--
        }
        Start-Sleep -Seconds 10
    }
} finally {
    $mutex.ReleaseMutex()
}
