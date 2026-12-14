# run-car.ps1: a season car's cook on the Windows cook box, from a car.json to a container set (the queue's `car` mode).
#   powershell -File run-car.ps1 -Year 2021 -Team RedBull -Car C:\f1m\lanes\<lane>\in\2021-RedBull\car.json
#              -Script <importer .py> -GameConfig C:\f1m\game-config [-Assets <game-assets.json>]
#              [-Engine <UE 5.1 folder>] [-ProjectDir <dir>] [-Out <dir>] [-Logs <dir>] [-Work <dir>]
# 1. gen_project.py writes -ProjectDir (it holds no state but Content).
# 2. editor/placeholders.py makes stand-ins for the game assets listed in -Assets (stock materials the livery's
#    parent, a Skeleton), when given. The importer may also make its own stubs at the game's paths.
# 3. -Script (the lane's importer, scripts/car_import.py or tools/car_import.py) runs in the editor with the car.json as
#    its last argument and builds /Game/Swofty/Seasons/<Year>/Cars/<Team>/; it must log "f1m-ue: done".
# 4. editor/car_finish.py names the meshes SK_<Team><Year> and SK_<Team><Year>_Body, drops the _imp_ names and checks
#    the folder holds exactly the car.
# 5. cook.ps1 cooks the folder (no level) and always cuts it from the staged containers; the set is checked to hold
#    ONLY /Game/Swofty/Seasons/<Year>/Cars/<Team>/ (the stubs at the game's own paths never ship). A pak entry outside
#    that prefix fails the job. -Out gets SwoftyCar_<Team><Year>.{utoc,ucas,pak} and car-report.json.
param(
    [Parameter(Mandatory = $true)][int]$Year,
    [Parameter(Mandatory = $true)][string]$Team,
    [Parameter(Mandatory = $true)][string]$Car,
    [Parameter(Mandatory = $true)][string]$Script,
    [Parameter(Mandatory = $true)][string]$GameConfig,
    [string]$Assets = '',
    [string]$Engine = 'C:\Program Files\Epic Games\UE_5.1',
    [string]$ProjectDir = 'C:\f1m\F1Manager24',
    [string]$Out = '',
    [string]$Logs = 'C:\f1m\logs',
    [string]$Work = 'C:\f1m\work'
)
$ErrorActionPreference = 'Stop'
$Tools = Split-Path -Parent $MyInvocation.MyCommand.Path
$Python = 'C:\Program Files\Python312\python.exe'
$Editor = Join-Path $Engine 'Engine\Binaries\Win64\UnrealEditor-Cmd.exe'
$Project = Join-Path $ProjectDir 'F1Manager24.uproject'
$Name = "Car$Team$Year"
if (-not $Out) { $Out = "C:\f1m\out\$Name" }
New-Item -ItemType Directory -Force -Path $Out, $Logs, $Work | Out-Null
function Step($m) { Write-Output ("[{0:HH:mm:ss}] {1}" -f (Get-Date), $m) }
function Editor-Pass($Step, $Script) {
    Step $Step
    $Log = Join-Path $Logs ("{0}-$Name.log" -f ($Step -replace '\W+', '-'))
    $Script = $Script.Replace('\', '/')
    & $Editor $Project -run=pythonscript -unattended -nullrhi -nosplash -NoLogTimes -utf8output "-abslog=$Log" "-script=$Script"
    if ($LASTEXITCODE -ne 0) { Step "the editor exited with $LASTEXITCODE (errors in $Log); the log decides" }
    if (-not (Select-String -Path $Log -Pattern 'f1m-ue: done' -Quiet)) { throw "$Step failed, see $Log" }
}

Step 'project'
& $Python -I "$Tools\gen_project.py" $ProjectDir --game-config $GameConfig
if ($LASTEXITCODE -ne 0) { throw 'gen_project failed' }
$Folder = Join-Path $ProjectDir "Content\Swofty\Seasons\$Year\Cars\$Team"
if (Test-Path $Folder) { Remove-Item -Recurse -Force $Folder }
if ($Assets) {
    Step 'stand-ins for game assets'
    & $Editor $Project -run=pythonscript -unattended -nullrhi -nosplash -NoLogTimes -utf8output "-abslog=$Logs\placeholders-$Name.log" `
        ("-script=" + "$Tools\editor\placeholders.py --assets $Assets".Replace('\', '/'))
    if ($LASTEXITCODE -ne 0) { throw "stand-ins failed ($LASTEXITCODE), see $Logs\placeholders-$Name.log" }
}
Editor-Pass 'import' "$Script $Car"
Editor-Pass 'finish' "$Tools\editor\car_finish.py --year $Year --team $Team"
if (Test-Path "$Out\car-report.json") { Remove-Item -Force "$Out\car-report.json" }
& "$Tools\cook.ps1" -Name $Name -Project $Project -Engine $Engine -Out $Out -Logs $Logs -Stage "$Work\stage-$Name" `
    -Content "Swofty/Seasons/$Year/Cars/$Team" -Stem "SwoftyCar_$Team$Year" -SubsetOnly -Report "$Out\car-report.json"
