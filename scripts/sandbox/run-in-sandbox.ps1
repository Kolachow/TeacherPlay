<#
.SYNOPSIS
    Test „deinstalacja bez śladu” (PLAN.md §4.5, §12) – uruchamiany WYŁĄCZNIE wewnątrz
    Windows Sandbox (TeacherPlay-uninstall.wsb). Nigdy na komputerze autora.

.DESCRIPTION
    Dla każdego wariantu: migawka (system plików + rejestr) → cicha instalacja → uruchomienie
    programu (z TEACHERPLAY_DATA_DIR i bez, z plikiem audio do biblioteki) → cicha
    deinstalacja → migawka → raport różnic.

    Warianty (kolejno, w jednej piaskownicy; pozostałości wariantów z /KEEP* są po ocenie
    usuwane, żeby nie wpływały na następny):
      peruser            per-user, deinstalacja z oboma polami – nic nie może zostać;
      allusers           „dla wszystkich” (+ drugi użytkownik z danymi) – nic nie może zostać;
      peruser-keepaudio  /KEEPAUDIO – zostaje tylko %APPDATA%\TeacherPlay\library\ + README.txt;
      peruser-keepconfig /KEEPCONFIG – zostają baza, snapshots\, logs\ (bez library\, cache\);
      peruser-keepboth   /KEEPAUDIO /KEEPCONFIG – %APPDATA%\TeacherPlay bez zmian;
      allusers-keepaudio /KEEPAUDIO „dla wszystkich” – library\ + README.txt każdego profilu.

    Wejście (C:\tp\in, tylko do odczytu): setup.exe, tone.wav, opcjonalnie scenarios.txt.
    Wyjście (C:\tp\out → D:\DevCache\sandbox\out): raport-<czas>.txt, logi instalatora
    i deinstalatora, migawki różnic, DONE.txt.

    Wymaga administratora (konto WDAGUtilityAccount w Sandbox nim jest). Sieć w Sandbox
    wyłączona (.wsb) – sprawdzenie GitHub w instalatorze i aktualizacja w programie kończą
    się bez połączenia; dodatkowo /TPNOCHECK.
#>
[CmdletBinding()]
param(
    [string[]]$Scenarios,
    [string]$In = 'C:\tp\in',
    [string]$Out = 'C:\tp\out',
    [switch]$NoSecondUser,
    # Bezpiecznik: skrypt odmawia pracy poza Windows Sandbox.
    [switch]$IKnowThisIsNotASandbox
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

if ($env:USERNAME -ne 'WDAGUtilityAccount' -and -not $IKnowThisIsNotASandbox) {
    throw 'Ten skrypt instaluje i odinstalowuje TeacherPlay – uruchamiaj go tylko w Windows Sandbox (TeacherPlay-uninstall.wsb).'
}

Import-Module (Join-Path $PSScriptRoot 'TpSnapshot.psm1') -Force
New-Item -ItemType Directory -Force $Out | Out-Null
$stamp = Get-Date -Format 'yyyyMMdd-HHmmss'
$reportFile = Join-Path $Out "raport-$stamp.txt"
$work = 'C:\tp-work'          # poza obszarami migawki
$customData = 'C:\tp-data'    # TEACHERPLAY_DATA_DIR – poza obszarami migawki
New-Item -ItemType Directory -Force $work | Out-Null
$guid = '87809283-704B-4EC6-9186-2BB2F7D5C21C'
$setup = Join-Path $In 'setup.exe'
$tone = Join-Path $In 'tone.wav'

function Write-Report([string]$Text) {
    Add-Content -Path $reportFile -Value $Text -Encoding UTF8
    Write-Host $Text
}

$isAdmin = ([Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole(
    [Security.Principal.WindowsBuiltInRole]::Administrator)
Write-Report "TeacherPlay – test deinstalacji bez śladu, $(Get-Date -Format 'yyyy-MM-dd HH:mm:ss')"
Write-Report "Windows $([Environment]::OSVersion.Version), użytkownik $env:USERNAME, administrator: $isAdmin"
# Inno Setup wpisuje wersję w stałe pole zasobu Setup.e32 i dopełnia ją spacjami – stąd Trim().
Write-Report "Instalator: $setup ($("$((Get-Item $setup).VersionInfo.ProductVersion)".Trim()), $((Get-Item $setup).Length) B)"
$runClock = [Diagnostics.Stopwatch]::StartNew()
function Write-Step([string]$Text) {
    # Postęp z godziną i czasem od startu – widoczny w raporcie na hoście w trakcie testu.
    Write-Report ('   [{0:HH:mm:ss} +{1:mm\:ss}] {2}' -f (Get-Date), $runClock.Elapsed, $Text)
}

$all = @('peruser', 'allusers', 'peruser-keepaudio', 'peruser-keepconfig', 'peruser-keepboth', 'allusers-keepaudio')
if (-not $Scenarios) {
    $list = Join-Path $In 'scenarios.txt'
    $Scenarios = if (Test-Path $list) { @(Get-Content $list | Where-Object { $_ -and -not $_.StartsWith('#') } | ForEach-Object { $_.Trim() }) } else { $all }
}
foreach ($s in $Scenarios) { if ($all -notcontains $s) { throw "Nieznany wariant: $s (dostępne: $($all -join ', '))" } }

# --- Obszary migawki (PLAN.md §4.5 „lista bez śladu”) -----------------------------------------
function Get-FsRoots {
    $roots = @($env:ProgramFiles, ${env:ProgramFiles(x86)}, $env:ProgramData, "$env:SystemDrive\Users\Public", "$env:windir\Temp")
    foreach ($u in Get-ChildItem "$env:SystemDrive\Users" -Directory -Force -ErrorAction SilentlyContinue) {
        foreach ($sub in 'AppData', 'Desktop', 'OneDrive') {
            $p = Join-Path $u.FullName $sub
            if (Test-Path -LiteralPath $p) { $roots += $p }
        }
    }
    $roots | Where-Object { $_ } | Select-Object -Unique
}

function Get-RegRoots {
    $keys = @('HKLM\SOFTWARE', 'HKCU')
    # Załadowane gałęzie innych użytkowników (drugi użytkownik w wariancie „dla wszystkich”).
    foreach ($k in Get-ChildItem 'Registry::HKEY_USERS' -ErrorAction SilentlyContinue) {
        if ($k.PSChildName -match '^S-1-5-21-[\d-]+$' -and $k.PSChildName -ne ([Security.Principal.WindowsIdentity]::GetCurrent().User.Value)) {
            $keys += "HKU\$($k.PSChildName)\Software"
        }
    }
    $keys
}

function New-Snapshot([string]$Name) {
    Write-Step ('migawka „{0}” – start' -f $Name)
    $sw = [Diagnostics.Stopwatch]::StartNew()
    $snap = New-TpSnapshot -Roots (Get-FsRoots) -RegKeys (Get-RegRoots) -WorkDir $work
    Write-Report (Format-TpSnapshotTiming $Name $snap $sw.Elapsed.TotalSeconds)
    $snap
}

# --- Instalacja, program, deinstalacja --------------------------------------------------------
function Install-Tp([string]$Scenario, [bool]$AllUsers) {
    $log = Join-Path $Out "$stamp-$Scenario-setup.log"
    $mode = if ($AllUsers) { '/ALLUSERS' } else { '/CURRENTUSER' }
    $argList = @('/VERYSILENT', '/SUPPRESSMSGBOXES', '/NORESTART', '/TPNOCHECK', $mode, '/LANG=pl', '/MERGETASKS=desktopicon', "/LOG=`"$log`"")
    $p = Start-Process -FilePath $setup -ArgumentList $argList -Wait -PassThru
    if ($p.ExitCode -ne 0) { throw "instalator zakończył się kodem $($p.ExitCode) (log: $log)" }
}

function Get-UninstallEntry([bool]$AllUsers) {
    $root = if ($AllUsers) { 'HKLM:' } else { 'HKCU:' }
    foreach ($k in "$root\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\{$guid}_is1", "$root\SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall\{$guid}_is1") {
        if (Test-Path $k) { return Get-ItemProperty $k }
    }
    $null
}

function Stop-TpProcesses {
    Get-Process -Name 'TeacherPlay', 'teacherplay-app' -ErrorAction SilentlyContinue | ForEach-Object {
        try { $_.Kill(); $_.WaitForExit(5000) | Out-Null } catch { }
    }
}

function Invoke-Program([string]$Launcher, [string]$DataDir, [Management.Automation.PSCredential]$Credential, [string]$What) {
    # Start przez launcher (jak ze skrótu) z plikiem audio – program importuje go do biblioteki.
    $env:TEACHERPLAY_DATA_DIR = $DataDir
    try {
        $sp = @{ FilePath = $Launcher; ArgumentList = @("`"$tone`""); PassThru = $true; WorkingDirectory = $work }
        if ($Credential) { $sp.Credential = $Credential; $sp.LoadUserProfile = $true }
        $proc = Start-Process @sp
    } finally { Remove-Item Env:\TEACHERPLAY_DATA_DIR -ErrorAction SilentlyContinue }
    $sw = [Diagnostics.Stopwatch]::StartNew(); $window = $false
    while ($sw.Elapsed.TotalSeconds -lt 40) {
        $app = Get-Process -Name 'teacherplay-app' -ErrorAction SilentlyContinue | Where-Object { $_.MainWindowHandle -ne [IntPtr]::Zero } | Select-Object -First 1
        if ($app) { $window = $true; break }
        if ($proc.HasExited -and -not (Get-Process -Name 'teacherplay-app' -ErrorAction SilentlyContinue)) { break }
        Start-Sleep -Milliseconds 250
    }
    if ($window) {
        Start-Sleep -Seconds 8 # import pliku, widmo, potwierdzenie startu dla launchera
        $null = $app.CloseMainWindow()
        if (-not $app.WaitForExit(20000)) { $app.Kill() }
        $null = $proc.WaitForExit(20000)
    }
    $code = if ($proc.HasExited) { $proc.ExitCode } else { 'działa' }
    Stop-TpProcesses # np. okno błędu launchera, gdy program się nie uruchomił
    Write-Report ("   program ({0}): okno {1}, launcher: {2}" -f $What, $(if ($window) { 'pokazane' } else { 'NIE pokazane (brak OpenGL w Sandbox? – dane zasiane, patrz niżej)' }), $code)
    $window
}

function Initialize-SeedData([string]$DataRoot) {
    # Gdy program nie wystartował (np. brak sterownika OpenGL w Sandbox): dane jak po
    # użyciu programu, żeby deinstalacja miała co usuwać (deinstalator nie czyta bazy).
    if (Test-Path (Join-Path $DataRoot 'library\*')) { return $false }
    foreach ($d in 'library', 'cache', 'logs', 'snapshots\0.1.0') { New-Item -ItemType Directory -Force (Join-Path $DataRoot $d) | Out-Null }
    $hash = (Get-FileHash $tone -Algorithm SHA256).Hash.ToLowerInvariant()
    Copy-Item $tone (Join-Path $DataRoot "library\$hash.wav")
    Set-Content (Join-Path $DataRoot 'teacherplay.db') 'SQLite format 3 (zasiane przez test)'
    Set-Content (Join-Path $DataRoot "cache\$hash.peaks") 'TPPK'
    Set-Content (Join-Path $DataRoot 'logs\teacherplay.log') 'log'
    Set-Content (Join-Path $DataRoot 'snapshots\0.1.0\teacherplay.db') 'kopia'
    $true
}

function Initialize-JumpListSeed([string]$Roaming) {
    # Lista skoków TeacherPlay (P2-D1): okno wyboru pliku dopisuje do niej pliki
    # (SHAddToRecentDocs). Test nie otwiera okien, więc gdy jej nie ma, tworzy pliki o tej
    # nazwie – deinstalator musi je usunąć (TpSnapshot: pozostałość = błąd).
    $n = 0
    foreach ($f in Get-TpJumpListFiles -Roaming $Roaming) {
        if (Test-Path -LiteralPath $f) { continue }
        New-Item -ItemType Directory -Force (Split-Path $f) | Out-Null
        [IO.File]::WriteAllBytes($f, [byte[]](1..64))
        $n++
    }
    $n
}

function Uninstall-Tp([string]$Scenario, [bool]$AllUsers, [string[]]$Flags) {
    $entry = Get-UninstallEntry $AllUsers
    if (-not $entry) { throw 'brak wpisu deinstalacji w rejestrze' }
    $exe = ($entry.UninstallString -replace '^"([^"]+)".*$', '$1')
    $log = Join-Path $Out "$stamp-$Scenario-uninstall.log"
    $argList = @('/VERYSILENT', '/SUPPRESSMSGBOXES', '/NORESTART', "/LOG=`"$log`"") + $Flags
    $p = Start-Process -FilePath $exe -ArgumentList $argList -Wait -PassThru
    # Deinstalator Inno kopiuje się do %TEMP% i działa dalej jako osobny proces – czekamy,
    # aż zniknie (proces `_iu*`/`unins*`) i aż usunie unins000.exe.
    $sw = [Diagnostics.Stopwatch]::StartNew()
    while ($sw.Elapsed.TotalSeconds -lt 300) {
        $busy = Get-Process -ErrorAction SilentlyContinue | Where-Object { $_.ProcessName -match '^(_iu|unins)' }
        if (-not $busy -and -not (Test-Path -LiteralPath $exe)) { break }
        Start-Sleep -Milliseconds 500
    }
    Start-Sleep -Seconds 3
    Write-Report ("   deinstalacja {0}: kod {1}, {2:N0} s, log {3}" -f ($Flags -join ' '), $p.ExitCode, $sw.Elapsed.TotalSeconds, (Split-Path $log -Leaf))
    if (Test-Path $log) {
        Get-Content $log | Where-Object { $_ -match 'TeacherPlay: (POZOSTAŁO|kontrola)' } | ForEach-Object { Write-Report "     log: $($_.Trim())" }
    }
}

# --- Drugi użytkownik (wariant „dla wszystkich”) ---------------------------------------------
$second = $null
function Initialize-SecondUser {
    if ($NoSecondUser -or -not $isAdmin) { return $null }
    try {
        $name = 'tpuczen2'
        $plain = -join ((1..24) | ForEach-Object { [char](Get-Random -Minimum 33 -Maximum 126) }) + 'aA1!'
        $sec = ConvertTo-SecureString $plain -AsPlainText -Force
        if (-not (Get-LocalUser -Name $name -ErrorAction SilentlyContinue)) {
            New-LocalUser -Name $name -Password $sec -PasswordNeverExpires -AccountNeverExpires | Out-Null
            Add-LocalGroupMember -Group (Get-LocalGroup -SID 'S-1-5-32-545') -Member $name
        } else { Set-LocalUser -Name $name -Password $sec }
        $cred = New-Object Management.Automation.PSCredential ("$env:COMPUTERNAME\$name", $sec)
        # Profil powstaje przed migawką „przed instalacją” (sam profil to nie ślad TeacherPlay).
        Start-Process -FilePath "$env:windir\System32\cmd.exe" -ArgumentList '/c exit' -Credential $cred -LoadUserProfile -Wait
        Write-Report "Drugi użytkownik: $name (profil utworzony przed migawką)"
        return $cred
    } catch {
        Write-Report ("Drugi użytkownik: nie udało się utworzyć ({0}) – wariant {1} bez niego" -f $_.Exception.Message, '„dla wszystkich”')
        return $null
    }
}

# --- Oczekiwane pozostałości ------------------------------------------------------------------
$dataRe = '\\Users\\[^\\]+\\AppData\\Roaming\\TeacherPlay'
$expect = @{
    'peruser'            = @{ Expected = @(); MustRemain = @(); Flags = @(); AllUsers = $false }
    'allusers'           = @{ Expected = @(); MustRemain = @(); Flags = @(); AllUsers = $true }
    'peruser-keepaudio'  = @{
        # Odznaczone „pliki dźwiękowe”: zostaje wyłącznie library\ z README.txt (§4.5).
        Expected = @("$dataRe$", "$dataRe\\library$", "$dataRe\\library\\[^\\]+$")
        MustRemain = @("$dataRe\\library\\README\.txt$", "$dataRe\\library\\[0-9a-f]{64}\.[a-z0-9]+$")
        Flags = @('/KEEPAUDIO'); AllUsers = $false
    }
    'peruser-keepconfig' = @{
        # Odznaczone „ustawienia”: zostają baza, ustawienia, snapshoty i logi; library\ i cache\ usunięte.
        Expected = @("$dataRe$", "$dataRe\\(?!library(\\|$)|cache(\\|$))[^\\]+(\\.*)?$")
        MustRemain = @("$dataRe\\teacherplay\.db$")
        Flags = @('/KEEPCONFIG'); AllUsers = $false
    }
    'peruser-keepboth'   = @{
        Expected = @("$dataRe(\\.*)?$")
        MustRemain = @("$dataRe\\teacherplay\.db$", "$dataRe\\library\\[0-9a-f]{64}\.[a-z0-9]+$")
        Flags = @('/KEEPAUDIO', '/KEEPCONFIG'); AllUsers = $false
    }
    'allusers-keepaudio' = @{
        Expected = @("$dataRe$", "$dataRe\\library$", "$dataRe\\library\\[^\\]+$")
        MustRemain = @("$dataRe\\library\\README\.txt$")
        Flags = @('/KEEPAUDIO'); AllUsers = $true
    }
}

# --- Przebieg ---------------------------------------------------------------------------------
$summary = @()
foreach ($sc in $Scenarios) {
    $cfg = $expect[$sc]
    Write-Report ''
    Write-Report "##### Wariant: $sc  (deinstalacja: /VERYSILENT $($cfg.Flags -join ' '))"
    if ($cfg.AllUsers -and -not $isAdmin) {
        Write-Report '   POMINIĘTY: wymaga administratora'
        $summary += "${sc}: POMINIĘTY"
        continue
    }
    try {
        if ($cfg.AllUsers -and -not $second) { $second = Initialize-SecondUser }
        Stop-TpProcesses
        $before = New-Snapshot 'przed instalacją'

        Write-Step 'instalacja – start'
        $swStep = [Diagnostics.Stopwatch]::StartNew()
        Install-Tp $sc $cfg.AllUsers
        Write-Step ('instalacja – koniec, {0:N0} s' -f $swStep.Elapsed.TotalSeconds)
        $installDir = if ($cfg.AllUsers) { Join-Path $env:ProgramFiles 'TeacherPlay' } else { Join-Path $env:LOCALAPPDATA 'Programs\TeacherPlay' }
        $launcherExe = Join-Path $installDir 'TeacherPlay.exe'
        Write-Report "   zainstalowano: $installDir"

        # Program: z własnym katalogiem danych (poza obszarami TeacherPlay) i domyślnie (%APPDATA%).
        if (Test-Path $customData) { Remove-Item -Recurse -Force $customData }
        Write-Step 'uruchomienia programu – start'
        $null = Invoke-Program $launcherExe $customData $null 'TEACHERPLAY_DATA_DIR=C:\tp-data'
        $null = Invoke-Program $launcherExe '' $null 'domyślny katalog danych'
        if (Initialize-SeedData (Join-Path $env:APPDATA 'TeacherPlay')) { Write-Report '   dane zasiane w %APPDATA%\TeacherPlay (program nie utworzył biblioteki)' }
        if ($cfg.AllUsers -and $second) {
            $null = Invoke-Program $launcherExe '' $second 'drugi użytkownik'
            $p2 = Join-Path "$env:SystemDrive\Users" ($second.UserName.Split('\')[-1])
            if (Initialize-SeedData (Join-Path $p2 'AppData\Roaming\TeacherPlay')) { Write-Report '   dane drugiego użytkownika zasiane' }
        }
        $jl = Initialize-JumpListSeed $env:APPDATA
        if ($cfg.AllUsers -and $second) { $jl += Initialize-JumpListSeed (Join-Path $p2 'AppData\Roaming') }
        Write-Report "   lista skoków TeacherPlay: zasiane pliki $jl (Automatic/CustomDestinations)"
        $installed = New-Snapshot 'po instalacji i użyciu'
        $used = @(Compare-TpSnapshot $before $installed | Where-Object { "$($_.Path) $($_.After)" -match ('teacherplay|' + $guid) }).Count
        Write-Report "   śladów TeacherPlay po instalacji i użyciu: $used (kontrola, że migawka je widzi)"

        Write-Step 'deinstalacja – start'
        Uninstall-Tp $sc $cfg.AllUsers $cfg.Flags
        $after = New-Snapshot 'po deinstalacji'
        Write-Step 'porównanie migawek'

        $res = Test-TpResidue -Before $before -After $after -Expected $cfg.Expected -MustRemain $cfg.MustRemain
        $text = Format-TpResult "Wariant $sc" $res
        Write-Report $text
        $text | Set-Content -Path (Join-Path $Out "$stamp-$sc-roznice.txt") -Encoding UTF8
        $summary += "${sc}: $(if ($res.Passed) { 'ZALICZONY' } else { 'NIEZALICZONY' }) (błędy $($res.Fail.Count), brak oczekiwanych $($res.MissingExpected.Count))"
        if ($used -eq 0) { $summary[-1] += ' – UWAGA: po instalacji nie widać śladów, sprawdź migawkę' }

        # Sprzątanie oczekiwanych pozostałości przed następnym wariantem.
        foreach ($d in $res.Expected | Where-Object { $_.Change -eq 'Added' } | Sort-Object { $_.Path.Length } -Descending) {
            if (Test-Path -LiteralPath $d.Path) { Remove-Item -LiteralPath $d.Path -Recurse -Force -ErrorAction SilentlyContinue }
        }
        if (Test-Path $customData) { Remove-Item -Recurse -Force $customData }
        Write-Step "wariant $sc – koniec"
    } catch {
        Write-Report "   BŁĄD wariantu: $($_.Exception.Message)"
        $summary += "${sc}: BŁĄD ($($_.Exception.Message))"
        Stop-TpProcesses
    }
}

Write-Report ''
Write-Report '##### Podsumowanie'
$summary | ForEach-Object { Write-Report "   $_" }
Write-Report ('Czas całego testu: {0:hh\:mm\:ss}' -f $runClock.Elapsed)
Write-Report "Raport: D:\DevCache\sandbox\out\$(Split-Path $reportFile -Leaf)"
Set-Content -Path (Join-Path $Out 'DONE.txt') -Value ($summary -join "`r`n") -Encoding UTF8
