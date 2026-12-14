# setup.ps1: makes the lanes' workspaces on the cook box and installs their keys. Run as Administrator; safe to rerun.
#   powershell -File setup.ps1 [-Keys C:\f1m\lanes\keys] [-Slots 4] [-Fresh port-prod-1,...]
# Each lane gets C:\f1m\lanes\<lane>\ with in, out, logs, work, scripts and F1Manager24, a copy of the template project
# C:\f1m\F1Manager24 without its tracks, caches or logs (-Fresh copies it again). A lane's key (<Keys>\<lane>.pub)
# goes into administrators_authorized_keys with gate.cmd as its forced command and no forwarding or terminal.
param([string]$Keys = 'C:\f1m\lanes\keys', [int]$Slots = 0, [string[]]$Fresh = @())
$ErrorActionPreference = 'Stop'
. "$PSScriptRoot\lanes.ps1"
foreach ($d in 'pending', 'running', 'done', 'pids') { New-Item -ItemType Directory -Force -Path "$Queue\$d" | Out-Null }
New-Item -ItemType Directory -Force -Path "$F1m\leases" | Out-Null
if ($Slots -gt 0) { Set-Content -Path "$Queue\slots.txt" -Value $Slots }
foreach ($lane in $LaneNames) {
    $L = Lane-Paths $lane
    foreach ($d in $L.In, $L.Out, $L.Logs, $L.Work, $L.Scripts) { New-Item -ItemType Directory -Force -Path $d | Out-Null }
    if ($Fresh -contains $lane -and (Test-Path $L.Project)) { Remove-Item -Recurse -Force $L.Project }
    if (-not (Test-Path "$($L.Project)\F1Manager24.uproject")) {
        & robocopy.exe $Template $L.Project /E /NFL /NDL /NJH /NJS /NP /XD Saved Intermediate DerivedDataCache SwoftyTracks | Out-Null
        if ($LASTEXITCODE -ge 8) { throw "copying the project for $lane failed ($LASTEXITCODE)" }
        "project for $lane copied"
    }
}
$auth = 'C:\ProgramData\ssh\administrators_authorized_keys'
$lines = @(Get-Content $auth | Where-Object { $_ -notmatch ' f1m-lane-[a-z0-9-]+$' })
foreach ($lane in $LaneNames) {
    $pub = "$Keys\$lane.pub"
    if (-not (Test-Path $pub)) { continue }
    $k = ((Get-Content $pub -Raw).Trim() -split '\s+')
    if ($k[0] -ne 'ssh-ed25519' -or $k[1] -notmatch '^[A-Za-z0-9+/=]+$') { throw "$pub is no ed25519 public key" }
    $lines += "command=`"cmd /c C:\f1m\tools\lanes\gate.cmd $lane`",no-port-forwarding,no-agent-forwarding,no-X11-forwarding,no-pty ssh-ed25519 $($k[1]) f1m-lane-$lane"
}
Set-Content -Path $auth -Value $lines -Encoding ascii
& icacls.exe $auth /inheritance:r /grant 'Administrators:F' /grant 'SYSTEM:F' | Out-Null
"keys: " + (($lines | ForEach-Object { ($_ -split ' ')[-1] }) -join ', ')
"slots: $(Slots)"
