# gate.ps1 -Lane <lane>: what a lane's key may do on the cook box, from SSH_ORIGINAL_COMMAND. Every path is inside
# the lane's own folder C:\f1m\lanes\<lane> (in, out, logs, work, scripts); cooks go through the queue.
param([Parameter(Mandatory = $true)][string]$Lane, [switch]$Plan)
$ErrorActionPreference = 'Stop'
. "$PSScriptRoot\lanes.ps1"
$L = Lane-Paths $Lane
$words = @("$env:SSH_ORIGINAL_COMMAND".Trim() -split '\s+' | Where-Object { $_ })
$verb = if ($words.Count) { $words[0] } else { 'help' }
$rest = @($words | Select-Object -Skip 1)
$Help = @'
uelane <lane> <command>:
  up                          start the box if it is stopped (uebox up)
  push <local> <in/dir>       copy a local file or folder into your in/dir (also scripts/...)
  pull <out/path> <local dir> copy a file or folder back (out/, logs/, in/, scripts/)
  ship <out/path> <dir>       copy a file or folder box to box onto the f1m box, into /srv/re/<lane>/<dir>
  cook <Name> <in/x.glb> [--skip-import] [--substitutions in/..] [--catalog in/..]
       [--post tools/<script>.py|scripts/<script>.py [args...]]
                              queue run.ps1 in your workspace; prints the job id
  car <Year> <Team> <in/dir/car.json> [--script tools/<x>.py|scripts/<x>.py] [--assets in/..json]
                              queue run-car.ps1: a season car's import, naming, cook and the only-/Game/Swofty/Seasons/
                              check, out/Car<Team><Year>/SwoftyCar_<Team><Year>.{utoc,ucas,pak} + car-report.json
  jobs                        your jobs, and the queue
  tail <path> [lines]         the end of a log or file (logs/run-<job>.log is a job's own)
  cancel <job>                drop a queued job or stop a running one of yours
  rm-stub /Game/<path>        delete an asset (its .uasset/.uexp/.ubulk/.uptnl) from YOUR lane's project copy: a stub an importer made at
                              a game path, which placeholders.py then refuses; never under /Game/Swofty/ or /Game/SwoftyTracks/
  ls [path]   rm <path>       list, or delete, under in/ out/ logs/ work/ scripts/
  lease [minutes]             keep the box up while you work (up to 240; idle stops it after 30 minutes)
  status                      slots, queue, memory, disk
'@

function Fail($m) {
    if ($Plan) { Write-Output "fail|$m"; exit 0 }
    [Console]::Error.WriteLine("uelane: $m"); exit 2
}

function Rel($p, [string[]]$Tops) {
    if ($p -notmatch '^[A-Za-z0-9_.\-]+(/[A-Za-z0-9_.\-]+)*/?$') { Fail "bad path $p" }
    $segs = @($p.TrimEnd('/') -split '/')
    if ($segs | Where-Object { $_ -eq '..' -or $_ -eq '.' }) { Fail "bad path $p" }
    if ($Tops -notcontains $segs[0]) { Fail "$p is not under $($Tops -join '/, ')/" }
    Join-Path $L.Root ($segs -join '\')
}

function Show-Job($j) {
    $t = if ($j.ended) { $j.ended } elseif ($j.started) { $j.started } else { $j.queued }
    "{0}  {1,-9} {2}{3}" -f $j.id, $j.state, $t, $(if ($j.note) { "  $($j.note)" } else { '' })
}

if ($Plan) {
    if ($verb -eq 'push') {
        if ($rest.Count -ne 1) { Fail 'push takes one folder, such as in/jerez' }
        $d = Rel $rest[0] @('in', 'scripts')
        New-Item -ItemType Directory -Force -Path $d | Out-Null
        Write-Output "push|$d"
    } elseif ($verb -eq 'pull') {
        if ($rest.Count -ne 1) { Fail 'pull takes one path, such as out/Jerez' }
        $p = Rel $rest[0] @('in', 'out', 'logs', 'scripts', 'work')
        if (-not (Test-Path $p)) { Fail "no $($rest[0])" }
        Write-Output ("pull|{0}|{1}" -f (Split-Path -Parent $p), (Split-Path -Leaf $p))
    }
    exit 0
}

switch ($verb) {
    'help' { $Help }
    'cook' {
        if ($rest.Count -lt 2) { Fail 'cook <Name> <in/x.glb> [options]' }
        $name = $rest[0]
        if ($name -cnotmatch '^[A-Z][A-Za-z0-9]{1,39}$') { Fail "the name is one CamelCase word, such as Jerez" }
        $glb = Rel $rest[1] @('in')
        if (-not (Test-Path $glb)) { Fail "no $($rest[1]); push it first" }
        $job = [ordered]@{ id = ('{0:yyyyMMdd-HHmmss}-{1}-{2}' -f (Get-Date).ToUniversalTime(), $Lane, $name)
                           lane = $Lane; name = $name; glb = $glb; skip_import = $false; substitutions = ''
                           catalog = ''; post = ''; state = 'queued'
                           queued = (Get-Date).ToUniversalTime().ToString('o') }
        $i = 2
        while ($i -lt $rest.Count) {
            switch ($rest[$i]) {
                '--skip-import' { $job.skip_import = $true; $i++ }
                '--substitutions' { $job.substitutions = Rel $rest[$i + 1] @('in'); $i += 2 }
                '--catalog' { $job.catalog = Rel $rest[$i + 1] @('in'); $i += 2 }
                '--post' {
                    $s = $rest[$i + 1]
                    if ($s -match '^tools/([A-Za-z0-9_]+\.py)$') { $script = "$Tools\editor\$($Matches[1])" }
                    elseif ($s -match '^scripts/[A-Za-z0-9_./\-]+\.py$') { $script = Rel $s @('scripts') }
                    else { Fail '--post takes tools/<script>.py or scripts/<script>.py' }
                    if (-not (Test-Path $script)) { Fail "no $s" }
                    $parts = @($script)
                    foreach ($a in @($rest | Select-Object -Skip ($i + 2))) {
                        if ($a -match '^(in|out|work|scripts)/') { $parts += Rel $a @('in', 'out', 'work', 'scripts') }
                        elseif ($a -match '^[A-Za-z0-9_.,:=+\-]+$') { $parts += $a }
                        else { Fail "bad --post argument $a" }
                    }
                    $job.post = $parts -join ' '
                    $i = $rest.Count
                }
                default { Fail "unknown cook option $($rest[$i])" }
            }
        }
        foreach ($d in 'pending', 'running', 'done', 'pids') { New-Item -ItemType Directory -Force -Path "$Queue\$d" | Out-Null }
        Write-Job ([pscustomobject]$job) "$Queue\pending\$($job.id).json"
        Start-Queue
        $ahead = @(Get-ChildItem "$Queue\pending" -Filter *.json | Where-Object { $_.BaseName -lt $job.id }).Count
        "queued $($job.id) ($ahead ahead of it, $(Slots) slots); its log: logs/run-$($job.id).log"
    }
    'car' {
        if ($rest.Count -lt 3) { Fail 'car <Year> <Team> <in/dir/car.json> [--script ..] [--assets ..]' }
        if ($rest[0] -notmatch '^(19[5-9]\d|20\d\d)$') { Fail 'the year is four digits, such as 2021' }
        if ($rest[1] -cnotmatch '^[A-Z][A-Za-z0-9]{1,39}$') { Fail 'the team is one CamelCase word, such as RedBull' }
        $year = [int]$rest[0]; $team = $rest[1]
        $car = Rel $rest[2] @('in')
        if (-not (Test-Path $car -PathType Leaf)) { Fail "no $($rest[2]); push it first" }
        $script = if (Test-Path "$Tools\editor\car_import.py") { "$Tools\editor\car_import.py" } else { '' }
        $assets = ''
        $i = 3
        while ($i -lt $rest.Count) {
            switch ($rest[$i]) {
                '--script' {
                    $s = $rest[$i + 1]
                    if ($s -match '^tools/([A-Za-z0-9_]+\.py)$') { $script = "$Tools\editor\$($Matches[1])" }
                    elseif ($s -match '^scripts/[A-Za-z0-9_./\-]+\.py$') { $script = Rel $s @('scripts') }
                    else { Fail '--script takes tools/<script>.py or scripts/<script>.py' }
                    $i += 2
                }
                '--assets' { $assets = Rel $rest[$i + 1] @('in'); $i += 2 }
                default { Fail "unknown car option $($rest[$i])" }
            }
        }
        if (-not $script -or -not (Test-Path $script)) { Fail 'no importer: pass --script scripts/car_import.py (push it first)' }
        $name = "Car$team$year"
        $job = [ordered]@{ id = ('{0:yyyyMMdd-HHmmss}-{1}-{2}' -f (Get-Date).ToUniversalTime(), $Lane, $name)
                           lane = $Lane; kind = 'car'; name = $name; year = $year; team = $team; car = $car; script = $script
                           assets = $assets; state = 'queued'; queued = (Get-Date).ToUniversalTime().ToString('o') }
        foreach ($d in 'pending', 'running', 'done', 'pids') { New-Item -ItemType Directory -Force -Path "$Queue\$d" | Out-Null }
        Write-Job ([pscustomobject]$job) "$Queue\pending\$($job.id).json"
        Start-Queue
        $ahead = @(Get-ChildItem "$Queue\pending" -Filter *.json | Where-Object { $_.BaseName -lt $job.id }).Count
        "queued $($job.id) ($ahead ahead of it, $(Slots) slots); its log: logs/run-$($job.id).log; the set lands in out/$name"
    }
    'jobs' {
        foreach ($d in 'running', 'pending') {
            Get-ChildItem "$Queue\$d" -Filter *.json -ErrorAction SilentlyContinue | Sort-Object Name | ForEach-Object {
                $j = Read-Job $_.FullName
                if ($j.lane -eq $Lane) { Show-Job $j } else { "{0}  {1} (another lane)" -f $j.id, $j.state }
            }
        }
        Get-ChildItem "$Queue\done" -Filter "*-$Lane-*.json" -ErrorAction SilentlyContinue | Sort-Object Name |
            Select-Object -Last 10 | ForEach-Object { Show-Job (Read-Job $_.FullName) }
    }
    'tail' {
        if ($rest.Count -lt 1) { Fail 'tail <path> [lines]' }
        $p = Rel $rest[0] @('in', 'out', 'logs', 'work', 'scripts')
        $n = 40
        if ($rest.Count -gt 1 -and -not [int]::TryParse($rest[1], [ref]$n)) { Fail 'lines is a number' }
        if (-not (Test-Path $p -PathType Leaf)) { Fail "no file $($rest[0])" }
        Get-Content $p -Tail $n
    }
    'cancel' {
        if ($rest.Count -ne 1 -or $rest[0] -notmatch "^\d{8}-\d{6}-$([regex]::Escape($Lane))-[A-Za-z0-9]+$") { Fail 'cancel <one of your job ids>' }
        $id = $rest[0]
        if (Test-Path "$Queue\pending\$id.json") {
            $j = Read-Job "$Queue\pending\$id.json"
            $j | Add-Member -Force state 'cancelled'
            Write-Job $j "$Queue\done\$id.json"
            Remove-Item -Force "$Queue\pending\$id.json"
            "cancelled $id (it had not started)"
        } elseif (Test-Path "$Queue\running\$id.json") {
            $p = Job-Pid $id
            if ($p) { & taskkill.exe /T /F /PID $p | Out-Null }
            Finish-Job $id 'cancelled' 'stopped by its lane'
            "stopped $id"
        } else { Fail "$id is not queued or running" }
    }
    'ls' {
        $p = if ($rest.Count) { Rel $rest[0] @('in', 'out', 'logs', 'work', 'scripts') } else { $L.Root }
        if (-not (Test-Path $p)) { Fail "no $($rest[0])" }
        Get-ChildItem $p | ForEach-Object {
            "{0,-50} {1,14} {2:yyyy-MM-dd HH:mm}" -f ($_.Name + $(if ($_.PSIsContainer) { '/' } else { '' })),
                $(if ($_.PSIsContainer) { '' } else { '{0:N0}' -f $_.Length }), $_.LastWriteTimeUtc
        }
    }
    'rm' {
        if ($rest.Count -ne 1) { Fail 'rm <path>' }
        $p = Rel $rest[0] @('in', 'out', 'logs', 'work', 'scripts')
        if (@($rest[0].TrimEnd('/') -split '/').Count -lt 2) { Fail 'rm takes a path below in/, out/, logs/, work/ or scripts/' }
        if (-not (Test-Path $p)) { Fail "no $($rest[0])" }
        Remove-Item -Recurse -Force $p
        "removed $($rest[0])"
    }
    'rm-stub' {
        if ($rest.Count -ne 1) { Fail 'rm-stub /Game/<folder>/<asset>, such as /Game/MasterMaterials/Cars/m_car_bodywork' }
        $g = $rest[0]
        if ($g -notmatch '^/Game/[A-Za-z0-9_]+(/[A-Za-z0-9_]+)+$') { Fail "bad game path $g" }
        if ($g -match '^/Game/(Swofty|SwoftyTracks)/') { Fail 'what we ship is removed with rm under work/, not here' }
        $base = Join-Path $L.Project ('Content\' + $g.Substring(6).Replace('/', '\'))
        $gone = @()
        foreach ($ext in '.uasset', '.uexp', '.ubulk', '.uptnl') {
            if (Test-Path "$base$ext") { Remove-Item -Force "$base$ext"; $gone += "$g$ext" }
        }
        if (-not $gone.Count) { Fail "no $g in the project" }
        "removed " + ($gone -join ', ')
    }
    'lease' {
        $m = 60
        if ($rest.Count -and -not [int]::TryParse($rest[0], [ref]$m)) { Fail 'lease [minutes]' }
        $m = [Math]::Min([Math]::Max($m, 0), 240)
        New-Item -ItemType Directory -Force -Path "$F1m\leases" | Out-Null
        $until = (Get-Date).ToUniversalTime().AddMinutes($m).ToString('o')
        Set-Content -Path "$F1m\leases\$Lane.txt" -Value $until
        "lease until $until"
    }
    'status' {
        $os = Get-CimInstance Win32_OperatingSystem
        $cpu = (Get-CimInstance Win32_Processor | Measure-Object LoadPercentage -Average).Average
        $c = Get-PSDrive C
        "slots {0}; running {1}, queued {2}" -f (Slots), @(Get-ChildItem "$Queue\running" -Filter *.json -ErrorAction SilentlyContinue).Count,
            @(Get-ChildItem "$Queue\pending" -Filter *.json -ErrorAction SilentlyContinue).Count
        "cpu {0}% of {1} cores; memory {2:N0} GB free of {3:N0}; C: {4:N0} GB free" -f $cpu, $env:NUMBER_OF_PROCESSORS,
            ($os.FreePhysicalMemory / 1MB), ($os.TotalVisibleMemorySize / 1MB), ($c.Free / 1GB)
    }
    'push' { Fail 'push goes through uelane <lane> push <local> <in/dir>' }
    'pull' { Fail 'pull goes through uelane <lane> pull <path> <local dir>' }
    'ship' {
        if ($rest.Count -ne 2) { Fail 'ship takes a path and a folder on the f1m box, such as out/Jerez jerez' }
        $p = Rel $rest[0] @('in', 'out', 'logs', 'work')
        if (-not (Test-Path $p)) { Fail "no $($rest[0])" }
        $d = $rest[1].TrimEnd('/')
        if ($d -notmatch '^[A-Za-z0-9_.\-]+(/[A-Za-z0-9_.\-]+)*$' -or
            (@($d -split '/') | Where-Object { $_ -eq '..' -or $_ -eq '.' })) { Fail "bad folder $d" }
        $ship = 'C:\f1m\ship'
        if (-not (Test-Path "$ship\target")) { Fail 'shipping to the f1m box is not set up on this box' }
        $target = (Get-Content "$ship\target" -TotalCount 1).Trim()
        Get-ChildItem $L.Work -Filter 'ship-*' -ErrorAction SilentlyContinue |
            Where-Object { $_.LastWriteTime -lt (Get-Date).AddHours(-6) } | Remove-Item -Force -ErrorAction SilentlyContinue
        $stem = Join-Path $L.Work ('ship-' + [guid]::NewGuid().ToString('N').Substring(0, 8))
        $err = $null
        try {
            & tar -cf "$stem.tar" -C (Split-Path -Parent $p) (Split-Path -Leaf $p)
            if ($LASTEXITCODE) { $err = "tar failed ($LASTEXITCODE)" }
            else {
                $ssh = "C:\Windows\System32\OpenSSH\ssh.exe -i $ship\key -o BatchMode=yes -o IdentitiesOnly=yes " +
                    "-o StrictHostKeyChecking=yes -o UserKnownHostsFile=$ship\known_hosts -o ConnectTimeout=20 " +
                    "-o ServerAliveInterval=15 $target `"receive $Lane $d`""
                $line = "cmd /v:on /c `"$ssh < `"$stem.tar`" > `"$stem.log`" 2>&1 & echo exit !ERRORLEVEL! >> `"$stem.log`"`""
                $r = Invoke-CimMethod -ClassName Win32_Process -MethodName Create -Arguments @{ CommandLine = $line }
                if ($r.ReturnValue) { $err = "could not start ssh ($($r.ReturnValue))" }
                else {
                    while (Get-Process -Id $r.ProcessId -ErrorAction SilentlyContinue) { Start-Sleep -Milliseconds 500 }
                    $log = @(Get-Content "$stem.log" -ErrorAction SilentlyContinue)
                    $log | Where-Object { $_ -notmatch '^exit ' }
                    if (-not ($log -match '^exit 0\s*$')) { $err = 'the f1m box did not take it' }
                }
            }
        } finally { Remove-Item "$stem.tar", "$stem.log" -Force -ErrorAction SilentlyContinue }
        if ($err) { Fail $err }
    }
    default { Fail "unknown command $verb (uelane <lane> help)" }
}
