# run.ps1: the whole track cook on the Windows cook box, from port-export's output to a container set.
#   powershell -File run.ps1 -Name Jerez -Glb C:\f1m\in\jerez\track.glb -GameConfig C:\f1m\game-config
#              [-Substitutions <json> -Substitutes <json> -GameAssets <json> -Catalog <json>]
#              [-ScriptObjects <json> -Usmap <file> -Classes A,B] [-Engine <UE 5.1 folder>] [-SkipImport]
#              [-Post "<editor script> [args]"] [-ProjectDir <dir>] [-Out <dir>] [-Logs <dir>] [-Work <dir>]
# 1. gen_project.py writes -ProjectDir, C:\f1m\F1Manager24 by default (again each run: it holds no state but Content).
# 2. substitutes.py picks the game's assets for port-export's stock placements (unless -Substitutes is given), and
#    editor/placeholders.py makes stand-ins for the game assets the level references.
# 3. editor/import_track.py builds /Game/SwoftyTracks/<Name>/ and its level; its report lands in -Out
#    (C:\f1m\out\<Name>), the editor logs in -Logs (C:\f1m\logs), its scratch in -Work\<Name> (C:\f1m\work).
# 4. -Post runs an editor script on the import, such as a LOD pass; it must log "f1m-ue: done" when it succeeds.
# 5. cook.ps1 cooks and checks the set into -Out.
# -SkipImport keeps an earlier import (steps 2 and 3), runs editor/surfaces.py on its level again, then -Post, and
# cooks it.
param(
    [Parameter(Mandatory = $true)][string]$Name,
    [Parameter(Mandatory = $true)][string]$Glb,
    [Parameter(Mandatory = $true)][string]$GameConfig,
    [string]$Substitutions = '',
    [string]$Substitutes = '',
    [string]$GameAssets = '',
    [string]$Catalog = '',
    [string]$ScriptObjects = '',
    [string]$Usmap = '',
    [string]$Classes = '',
    [string]$Engine = 'C:\Program Files\Epic Games\UE_5.1',
    [string]$ProjectDir = 'C:\f1m\F1Manager24',
    [string]$Out = '',
    [string]$Logs = 'C:\f1m\logs',
    [string]$Work = 'C:\f1m\work',
    [string]$Post = '',
    [switch]$SkipImport
)
$ErrorActionPreference = 'Stop'
$Tools = Split-Path -Parent $MyInvocation.MyCommand.Path
$Python = 'C:\Program Files\Python312\python.exe'
$Editor = Join-Path $Engine 'Engine\Binaries\Win64\UnrealEditor-Cmd.exe'
$Project = Join-Path $ProjectDir 'F1Manager24.uproject'
if (-not $Out) { $Out = "C:\f1m\out\$Name" }
New-Item -ItemType Directory -Force -Path $Out, $Logs, $Work | Out-Null
function Step($m) { Write-Output ("[{0:HH:mm:ss}] {1}" -f (Get-Date), $m) }
function Editor-Script($Log, $Script, [switch]$ReportDecides) {
    $Script = $Script.Replace('\', '/')
    & $Editor $Project -run=pythonscript -unattended -nullrhi -nosplash -NoLogTimes -utf8output "-abslog=$Log" "-script=$Script"
    if ($LASTEXITCODE -ne 0 -and -not $ReportDecides) { throw "editor script failed ($LASTEXITCODE), see $Log" }
    if ($LASTEXITCODE -ne 0) { Step "the editor exited with $LASTEXITCODE (errors in $Log); the report decides" }
}
function Editor-Pass($Step, $Script) {
    Step $Step
    $Log = Join-Path $Logs ("{0}-$Name.log" -f ($Step -replace '\W+', '-'))
    Editor-Script $Log $Script -ReportDecides
    if (-not (Select-String -Path $Log -Pattern 'f1m-ue: done' -Quiet)) { throw "$Step failed, see $Log" }
}
function Cook {
    if ($Post) { Editor-Pass 'post' $Post }
    & "$Tools\cook.ps1" -Name $Name -Project $Project -Engine $Engine -Out $Out -Logs $Logs -Stage "$Work\stage-$Name" -Report "$Out\check.json"
}

Step 'project'
$Gen = @("$Tools\gen_project.py", $ProjectDir, '--game-config', $GameConfig)
if ($Classes) { $Gen += @('--classes', $Classes, '--usmap', $Usmap, '--script-objects', $ScriptObjects) }
& $Python -I @Gen
if ($LASTEXITCODE -ne 0) { throw 'gen_project failed' }
if ($Classes) {
    Step 'build the editor target for the stubs'
    & (Join-Path $Engine 'Engine\Build\BatchFiles\Build.bat') F1Manager24Editor Win64 Development "-Project=$Project" -WaitMutex
    if ($LASTEXITCODE -ne 0) { throw 'stub build failed' }
}
if ($SkipImport) {
    Editor-Pass 'surfaces' "$Tools\editor\surfaces.py --name $Name"
    Cook
    return
}
if ($Substitutions -and -not $Substitutes) {
    if (-not $Catalog) { throw '-Substitutions needs -Substitutes or -Catalog' }
    Step 'pick game assets for the stock placements'
    & $Python -I "$Tools\substitutes.py" $Substitutions $Catalog "$Out\substitutes"
    if ($LASTEXITCODE -ne 0) { throw 'substitutes failed' }
    $Substitutes = "$Out\substitutes\substitutes.json"
    if (-not $GameAssets) { $GameAssets = "$Out\substitutes\game-assets.json" }
}
if ($GameAssets) {
    Step 'stand-ins for game assets'
    Editor-Script "$Logs\placeholders-$Name.log" "$Tools\editor\placeholders.py --assets $GameAssets"
}
Step "import $Glb"
$ImportArgs = "$Tools\editor\import_track.py --name $Name --glb $Glb --work $Work\$Name --report $Out\import.json"
if ($Substitutions) { $ImportArgs += " --substitutions $Substitutions --substitutes $Substitutes" }
if ($Catalog) { $ImportArgs += " --catalog $Catalog" }
if (Test-Path "$Out\import.json") { Remove-Item -Force "$Out\import.json" }
Editor-Script "$Logs\import-$Name.log" $ImportArgs -ReportDecides
if (-not (Test-Path "$Out\import.json")) { throw "import wrote no report, see $Logs\import-$Name.log" }
$Report = Get-Content "$Out\import.json" -Raw | ConvertFrom-Json
if ($Report.error) { throw "import failed: $($Report.error)" }
Step "level $($Report.level): $($Report.actors) actors, $($Report.substitutions) substitutions, $($Report.warnings.Count) warnings"
Cook
