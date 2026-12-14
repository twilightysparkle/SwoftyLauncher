# lanes.ps1: the shared cook box's lanes, dot-sourced by gate.ps1, queue.ps1, job.ps1 and setup.ps1.
$F1m = 'C:\f1m'
$Tools = "$F1m\tools"
$Queue = "$F1m\queue"
$LaneNames = @('port-ue', 'port-prod-1', 'port-prod-2', 'port-prod-3', 'seasons-cars')
$Engine = 'C:\UE'
$GameConfig = "$F1m\game-config"
$Template = "$F1m\F1Manager24"

function Lane-Paths($Lane) {
    if ($LaneNames -notcontains $Lane) { throw "unknown lane $Lane" }
    $r = "$F1m\lanes\$Lane"
    @{ Root = $r; Project = "$r\F1Manager24"; In = "$r\in"; Out = "$r\out"; Logs = "$r\logs"; Work = "$r\work"
       Scripts = "$r\scripts" }
}

function Slots {
    $n = 0
    if (Test-Path "$Queue\slots.txt") { [int]::TryParse((Get-Content "$Queue\slots.txt" -Raw).Trim(), [ref]$n) | Out-Null }
    if ($n -lt 1) { 4 } else { $n }
}

function Read-Job($Path) { Get-Content $Path -Raw | ConvertFrom-Json }

function Write-Job($Job, $Path) {
    $tmp = "$Path.tmp"
    $Job | ConvertTo-Json -Depth 5 | Set-Content -Path $tmp -Encoding utf8
    Move-Item -Force $tmp $Path
}

function Job-Pid($Id) {
    $f = "$Queue\pids\$Id.txt"
    if (Test-Path $f) { [int](Get-Content $f -Raw).Trim() } else { 0 }
}

function Job-Alive($Id) {
    $p = Job-Pid $Id
    if (-not $p) { return $true }
    $proc = Get-Process -Id $p -ErrorAction SilentlyContinue
    [bool]($proc -and $proc.ProcessName -eq 'powershell')
}

function Finish-Job($Id, $State, $Note) {
    $run = "$Queue\running\$Id.json"
    if (-not (Test-Path $run)) { return }
    $j = Read-Job $run
    $j | Add-Member -Force state $State
    $j | Add-Member -Force ended ((Get-Date).ToUniversalTime().ToString('o'))
    if ($Note) { $j | Add-Member -Force note $Note }
    Write-Job $j "$Queue\done\$Id.json"
    Remove-Item -Force $run, "$Queue\pids\$Id.txt" -ErrorAction SilentlyContinue
}

function Start-Queue {
    $cl = "powershell -NoProfile -NonInteractive -ExecutionPolicy Bypass -File $Tools\lanes\queue.ps1"
    Invoke-CimMethod -ClassName Win32_Process -MethodName Create -Arguments @{ CommandLine = $cl } | Out-Null
}
