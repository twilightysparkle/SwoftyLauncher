# job.ps1: runs one queued cook (run.ps1 in its lane's workspace) and files the result in C:\f1m\queue\done.
param([Parameter(Mandatory = $true)][string]$Job)
$ErrorActionPreference = 'Stop'
. "$PSScriptRoot\lanes.ps1"
$j = Read-Job $Job
$L = Lane-Paths $j.lane
$log = "$($L.Logs)\run-$($j.id).log"
New-Item -ItemType Directory -Force -Path $L.Logs | Out-Null
if ($j.kind -eq 'car') {
    $c = @{ Year = $j.year; Team = $j.team; Car = $j.car; Script = $j.script; GameConfig = $GameConfig; Engine = $Engine
            ProjectDir = $L.Project; Out = "$($L.Out)\$($j.name)"; Logs = $L.Logs; Work = $L.Work }
    if ($j.assets) { $c.Assets = $j.assets }
    Set-Location $L.Root
    $state, $note = 'ok', $null
    try { & "$Tools\run-car.ps1" @c *>> $log } catch {
        $state, $note = 'failed', "$($_.Exception.Message)"
        "FAILED: $note" | Out-File -Append -Encoding utf8 $log
    }
    Finish-Job $j.id $state $note
    return
}
$p = @{ Name = $j.name; Glb = $j.glb; GameConfig = $GameConfig; Engine = $Engine; ProjectDir = $L.Project
        Out = "$($L.Out)\$($j.name)"; Logs = $L.Logs; Work = $L.Work }
if ($j.skip_import) { $p.SkipImport = $true }
if ($j.substitutions) { $p.Substitutions = $j.substitutions }
if ($j.catalog) { $p.Catalog = $j.catalog }
if ($j.post) { $p.Post = $j.post }
$state, $note = 'ok', $null
try {
    & "$Tools\run.ps1" @p *>> $log
} catch {
    $state, $note = 'failed', "$($_.Exception.Message)"
    "FAILED: $note" | Out-File -Append -Encoding utf8 $log
}
Finish-Job $j.id $state $note
