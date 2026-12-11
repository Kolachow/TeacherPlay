<#
.SYNOPSIS
    Pomiar budżetów wydajności TeacherPlay (PLAN.md §3.5, §8, §12) – osobny przebieg,
    niezależny od `cargo test --workspace`.

.DESCRIPTION
    Każdy budżet kończy się wierszem z liczbą, limitem i oceną (OK / PRZEKROCZONE /
    INFORMACYJNIE / POMINIETE). Wyniki: konsola i `<WorkDir>\perf-results.txt`.

    1. Rozmiary plików (build release): teacherplay-app.exe ≤ 15 MiB, TeacherPlay.exe
       (launcher) ≤ 1 MiB, instalator ≤ 10 MiB (kompilowany ISCC do <WorkDir>, niczego nie
       instaluje), zip aplikacji – informacyjnie.
    2. Profil release w Cargo.toml (lto, codegen-units, opt-level, strip, panic).
    3. Testy pomiarowe Rust (`#[ignore]`, release, po kolei):
       - tp-core: zmiana progu ciszy dla 60 min < 100 ms (§12);
       - tp-audio: przewijanie/przeskok i „Pomiń pauzę” < 50 ms (urządzenie wirtualne),
         CPU silnika przy 0,25–2,0× ≤ 3%, bezczynność ≈ 0%, brak niedoborów, prawdziwa karta
         (cyfrowa cisza): przeskok + bufor urządzenia < 50 ms, CPU przy 0,75× i 1,0×.
    4. Cały program (teacherplay-app.exe release, TEACHERPLAY_DATA_DIR w <WorkDir>, 20 plików
       na liście, tempo 0,75×): czas do pokazania okna (informacyjnie – plan nie podaje
       liczby), RAM w spoczynku ≤ 90 MB (prywatny zestaw roboczy, jak „Pamięć” w Menedżerze
       zadań), CPU w bezczynności ≈ 0%, CPU w trakcie odtwarzania ≤ 3% (Spacja wysyłana do
       okna programu; plik testowy jest bardzo cichy).

    Bezpieczeństwo: wszystko w katalogach tymczasowych na D, `%APPDATA%\TeacherPlay` nie jest
    używany (TEACHERPLAY_DATA_DIR), program uruchamiany bez launchera (aktualizacje wyłączone,
    brak sieci). Okno programu pojawia się na chwilę na pulpicie.

.PARAMETER NoBuild
    Bez `cargo build --release` (mierzy istniejące pliki).

.PARAMETER Installer
    Gotowy instalator do zmierzenia (zamiast kompilacji ISCC).

.PARAMETER SkipApp
    Bez pomiarów całego programu (punkt 4).

.PARAMETER NoPlayback
    Bez sterowania programem klawiszem Spacja (bez pomiaru CPU w trakcie odtwarzania).

.EXAMPLE
    .\scripts\perf-budgets.ps1
#>
[CmdletBinding()]
param(
    [switch]$NoBuild,
    [string]$Installer,
    [switch]$SkipApp,
    [switch]$NoPlayback,
    [string]$WorkDir = 'D:\DevCache\temp\tp-perf',
    [int]$IdleSeconds = 10,
    [int]$PlaySeconds = 10
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
$repo = Split-Path -Parent $PSScriptRoot
. (Join-Path $PSScriptRoot 'dev-env.ps1')
Set-Location $repo

if (-not $WorkDir.StartsWith('D:\', [StringComparison]::OrdinalIgnoreCase)) {
    throw "WorkDir musi leżeć na dysku D (PLAN.md §3.6): $WorkDir"
}
New-Item -ItemType Directory -Force $WorkDir | Out-Null
$results = New-Object System.Collections.Generic.List[object]
$cores = [Environment]::ProcessorCount
$MiB = 1MB

function Add-Result([string]$Name, [double]$Value, [string]$Unit, $Limit, [string]$Status) {
    if (-not $Status) {
        $Status = if ($null -eq $Limit) { 'INFORMACYJNIE' } elseif ($Value -le $Limit) { 'OK' } else { 'PRZEKROCZONE' }
    }
    $results.Add([pscustomobject]@{
            Budzet = $Name; Wartosc = [math]::Round($Value, 3); Jednostka = $Unit
            Limit = $(if ($null -eq $Limit) { '-' } else { $Limit }); Wynik = $Status
        })
}

function Invoke-Native([string]$Exe, [string[]]$Arguments) {
    # Windows PowerShell 5.1: stderr natywnego programu jako zwykły tekst, bez przerywania.
    $old = $ErrorActionPreference
    $ErrorActionPreference = 'Continue'
    try {
        $out = & $Exe @Arguments 2>&1 | ForEach-Object { "$_" }
        return [pscustomobject]@{ Code = $LASTEXITCODE; Lines = @($out) }
    } finally { $ErrorActionPreference = $old }
}

function Import-PerfLines([string[]]$Lines) {
    foreach ($l in $Lines) {
        if ($l -match '(?:^|\s)PERF\|([^|]+)\|([^|]+)\|([^|]+)\|([^|]+)\|([^|\s]+)\s*$') {
            $limit = if ($Matches[4] -eq '-') { $null } else { [double]::Parse($Matches[4], [Globalization.CultureInfo]::InvariantCulture) }
            Add-Result $Matches[1] ([double]::Parse($Matches[2], [Globalization.CultureInfo]::InvariantCulture)) $Matches[3] $limit $Matches[5]
        }
    }
}

# --- 1. Build i rozmiary --------------------------------------------------------------------
$release = Join-Path $env:CARGO_TARGET_DIR 'release'
if (-not $NoBuild) {
    Write-Host '== cargo build --release (tp-launcher, tp-app)'
    $r = Invoke-Native 'cargo' @('build', '--release', '-p', 'tp-launcher', '-p', 'tp-app', '--bins')
    if ($r.Code -ne 0) { $r.Lines | Select-Object -Last 30 | Write-Host; throw 'build release nieudany' }
}
$appExe = Join-Path $release 'teacherplay-app.exe'
$launcherExe = Join-Path $release 'TeacherPlay.exe'
foreach ($f in @(@($appExe, 'rozmiar teacherplay-app.exe', 15), @($launcherExe, 'rozmiar launchera TeacherPlay.exe', 1))) {
    if (Test-Path $f[0]) { Add-Result $f[1] ((Get-Item $f[0]).Length / $MiB) 'MiB' $f[2] }
    else { Add-Result $f[1] 0 'MiB' $f[2] 'POMINIETE' }
}

if (-not $Installer) {
    $iscc = 'D:\DevTools\InnoSetup6\ISCC.exe'
    if (Test-Path $iscc) {
        Write-Host '== ISCC (kompilacja instalatora do katalogu roboczego, bez instalacji)'
        $out = Join-Path $WorkDir 'installer'
        if (Test-Path $out) { Remove-Item -Recurse -Force $out }
        New-Item -ItemType Directory -Force $out | Out-Null
        $r = Invoke-Native $iscc @('/Q', "/DOutDir=$out", "/DBinDir=$release", 'installer\TeacherPlay.iss')
        if ($r.Code -eq 0) { $Installer = Get-ChildItem $out -Filter 'TeacherPlay-*-setup.exe' | Select-Object -First 1 -ExpandProperty FullName }
        else { $r.Lines | Select-Object -Last 15 | Write-Host }
    }
}
if ($Installer -and (Test-Path $Installer)) {
    Add-Result 'rozmiar instalatora' ((Get-Item $Installer).Length / $MiB) 'MiB' 10
} else { Add-Result 'rozmiar instalatora' 0 'MiB' 10 'POMINIETE' }

if (Test-Path $appExe) {
    # Zip aplikacji jak w build-release.ps1 (exe + LICENSE) – informacyjnie.
    $zipDir = Join-Path $WorkDir 'zip'
    if (Test-Path $zipDir) { Remove-Item -Recurse -Force $zipDir }
    New-Item -ItemType Directory -Force $zipDir | Out-Null
    $zip = Join-Path $zipDir 'teacherplay-app.zip'
    Compress-Archive -Path $appExe, (Join-Path $repo 'LICENSE') -DestinationPath $zip -CompressionLevel Optimal
    Add-Result 'rozmiar zip aplikacji (aktualizacja)' ((Get-Item $zip).Length / $MiB) 'MiB' $null
}

# --- 2. Profil release ----------------------------------------------------------------------
$toml = Get-Content (Join-Path $repo 'Cargo.toml') -Raw
$block = [regex]::Match($toml, '(?ms)^\[profile\.release\]\s*$(.*?)(?=^\[|\z)').Groups[1].Value
# Dozwolone wartości (znaczeniowo równe §3.5); `$null` = brak klucza też jest zgodny,
# bo taka jest wartość domyślna Cargo dla profilu release (opt-level = 3).
$expected = [ordered]@{
    'lto' = @('"fat"', 'true'); 'codegen-units' = @('1'); 'opt-level' = @('3', $null)
    'strip' = @('true', '"symbols"'); 'panic' = @('"abort"')
}
$bad = @()
foreach ($k in $expected.Keys) {
    $m = [regex]::Match($block, "(?m)^\s*$([regex]::Escape($k))\s*=\s*([^#\r\n]+?)\s*(#.*)?$")
    $value = if ($m.Success) { $m.Groups[1].Value } else { $null }
    if ($expected[$k] -notcontains $value) { $bad += "$k=$value" }
}
Add-Result "profil release (§3.5), niezgodne: $(if ($bad) { $bad -join ', ' } else { 'brak' })" $bad.Count 'pozycji' 0

# --- 3. Testy pomiarowe Rust ----------------------------------------------------------------
foreach ($t in @(@('tp-core', 'perf_budgets'), @('tp-audio', 'perf_budgets'))) {
    Write-Host "== cargo test -p $($t[0]) --release --test $($t[1]) -- --ignored"
    $r = Invoke-Native 'cargo' @('test', '-p', $t[0], '--release', '--test', $t[1], '--', '--ignored', '--nocapture', '--test-threads=1')
    $r.Lines | Where-Object { $_ -match '(PERF\||^test |mediana|CPU|^tempo|najgorszy|wyjście)' } | ForEach-Object { Write-Host "   $_" }
    Import-PerfLines $r.Lines
    if ($r.Code -ne 0 -and -not ($r.Lines -match '^PERF\|')) { Add-Result "testy $($t[0]) $($t[1])" $r.Code 'kod' 0 'BLAD' }
}

# --- 4. Cały program ------------------------------------------------------------------------
function Get-PrivateWs([int]$ProcessId) {
    $p = Get-CimInstance Win32_PerfFormattedData_PerfProc_Process -Filter "IDProcess = $ProcessId"
    if ($p) { return [double]$p.WorkingSetPrivate } else { return [double]::NaN }
}

function Measure-Cpu([Diagnostics.Process]$P, [double]$Seconds) {
    $P.Refresh(); $c0 = $P.TotalProcessorTime; $sw = [Diagnostics.Stopwatch]::StartNew()
    Start-Sleep -Milliseconds ([int]($Seconds * 1000))
    $P.Refresh(); $c1 = $P.TotalProcessorTime
    return ($c1 - $c0).TotalSeconds / $sw.Elapsed.TotalSeconds * 100.0 / $cores
}

function Start-App([string]$DataDir) {
    $psi = New-Object Diagnostics.ProcessStartInfo $appExe
    $psi.UseShellExecute = $false
    $psi.WorkingDirectory = $WorkDir
    $psi.EnvironmentVariables['TEACHERPLAY_DATA_DIR'] = $DataDir
    foreach ($v in 'TEACHERPLAY_STATE_DIR', 'TEACHERPLAY_VERSION', 'TEACHERPLAY_LAUNCH_ID', 'TEACHERPLAY_LAUNCHER') {
        $psi.EnvironmentVariables.Remove($v)
    }
    $sw = [Diagnostics.Stopwatch]::StartNew()
    $p = [Diagnostics.Process]::Start($psi)
    while ($p.MainWindowHandle -eq [IntPtr]::Zero) {
        if ($p.HasExited) { throw "program zakończył się kodem $($p.ExitCode) przed pokazaniem okna" }
        if ($sw.Elapsed.TotalSeconds -gt 60) { throw 'brak okna po 60 s' }
        Start-Sleep -Milliseconds 10
        $p.Refresh()
    }
    return [pscustomobject]@{ Process = $p; WindowMs = $sw.Elapsed.TotalMilliseconds; Clock = $sw }
}

function Wait-Idle([Diagnostics.Process]$P, [double]$MaxSeconds) {
    # Czeka, aż program przestanie liczyć (wczytanie pliku, widmo): 3 kolejne sekundy < 0,2%.
    $sw = [Diagnostics.Stopwatch]::StartNew(); $calm = 0
    while ($sw.Elapsed.TotalSeconds -lt $MaxSeconds -and $calm -lt 3) {
        if ((Measure-Cpu $P 1.0) -lt 0.2) { $calm++ } else { $calm = 0 }
    }
    return $sw.Elapsed.TotalSeconds
}

function Stop-App([Diagnostics.Process]$P) {
    if ($P.HasExited) { return }
    $null = $P.CloseMainWindow()
    if (-not $P.WaitForExit(15000)) { $P.Kill(); $P.WaitForExit() }
}

if (-not $SkipApp -and (Test-Path $appExe)) {
    $data = Join-Path $WorkDir 'data'
    Write-Host '== dane pomiaru: 20 plików na liście (tp-app perf_budgets, katalog tymczasowy)'
    $env:TP_PERF_DATA_DIR = $data
    try {
        $r = Invoke-Native 'cargo' @('test', '-p', 'tp-app', '--release', '--test', 'perf_budgets', '--', '--ignored', '--nocapture', '--exact', 'przygotuj_dane_pomiaru_ram_i_cpu')
        if ($r.Code -ne 0) { $r.Lines | Select-Object -Last 20 | Write-Host; throw 'przygotowanie danych nieudane' }

        # Przebieg 1 – rozgrzewka (cache widma zaznaczonego pliku, pliki systemu w pamięci).
        Write-Host '== program: przebieg rozgrzewkowy'
        $a = Start-App $data
        try { $null = Wait-Idle $a.Process 60 } finally { Stop-App $a.Process }

        # Przebieg 2 – pomiar.
        Write-Host '== program: pomiar'
        $a = Start-App $data
        $p = $a.Process
        try {
            Add-Result 'start programu do pokazania okna (MainWindowHandle, bez limitu w planie)' $a.WindowMs 'ms' $null
            $settle = Wait-Idle $p 60
            # Bezczynność = 3 kolejne sekundy spokoju, więc gotowość ≈ czas do niej − 3 s
            # (rozdzielczość pomiaru 1 s).
            Add-Result 'start do gotowości: okno + plik 10 min wczytany (≈, ±1 s, bez limitu w planie)' ($a.Clock.Elapsed.TotalMilliseconds - 3000) 'ms' $null
            $idle = Measure-Cpu $p $IdleSeconds
            Add-Result 'CPU programu w bezczynności (§3.5: 0%)' $idle '% CPU' 0.1
            $p.Refresh()
            Add-Result 'RAM w spoczynku, 20 plików, prywatny zestaw roboczy (§3.5)' ((Get-PrivateWs $p.Id) / 1MB) 'MB' 90
            Add-Result 'RAM w spoczynku, pełny zestaw roboczy' ($p.WorkingSet64 / 1MB) 'MB' $null
            Add-Result 'RAM w spoczynku, pamięć prywatna (commit)' ($p.PrivateMemorySize64 / 1MB) 'MB' $null
            Write-Host ("   ustalenie bezczynności po {0:N1} s" -f $settle)

            if (-not $NoPlayback) {
                $ws = New-Object -ComObject WScript.Shell
                $null = $ws.AppActivate($p.Id)
                Start-Sleep -Milliseconds 400
                $ws.SendKeys(' ')
                Start-Sleep -Seconds 2
                $play = Measure-Cpu $p $PlaySeconds
                $p.Refresh()
                $playWs = (Get-PrivateWs $p.Id) / 1MB
                $null = $ws.AppActivate($p.Id)
                Start-Sleep -Milliseconds 300
                $ws.SendKeys(' ')
                Start-Sleep -Seconds 5 # wstrzymanie strumienia audio po 2 s, wygaszenie odświeżania
                $after = Measure-Cpu $p $IdleSeconds
                Add-Result 'CPU programu w trakcie odtwarzania 0,75× (§3.5)' $play '% CPU' 3
                Add-Result 'RAM w trakcie odtwarzania (prywatny zestaw roboczy)' $playWs 'MB' $null
                Add-Result 'CPU programu po pauzie (§3.5: 0%)' $after '% CPU' 0.1
            }
        } finally { Stop-App $p }

        if (-not $NoPlayback) {
            $r = Invoke-Native 'cargo' @('test', '-p', 'tp-app', '--release', '--test', 'perf_budgets', '--', '--ignored', '--nocapture', '--exact', 'odczytaj_pozycje_po_pomiarze')
            $pos = $r.Lines | Where-Object { $_ -match '^PERF_POS\|' } | Select-Object -First 1
            if ($pos -match '^PERF_POS\|(\d+)\|([^|]+)\|') {
                $ms = [double]$Matches[1]
                $st = if ($ms -gt 0) { 'INFORMACYJNIE' } else { 'BLAD' }
                Add-Result "odtwarzanie podczas pomiaru: pozycja po zamknięciu (tempo $($Matches[2]))" $ms 'ms' $null $st
            }
        }
    } finally {
        Remove-Item Env:\TP_PERF_DATA_DIR -ErrorAction SilentlyContinue
    }
}

# --- Podsumowanie ---------------------------------------------------------------------------
$report = $results | Format-Table -AutoSize -Wrap | Out-String -Width 220
$header = "Budżety wydajności TeacherPlay – $(Get-Date -Format 'yyyy-MM-dd HH:mm'), $env:COMPUTERNAME, $cores wątków`r`n" +
"CPU w % całego procesora (jak w Menedżerze zadań); MiB = 1 048 576 B, MB pamięci = 1 048 576 B.`r`n"
$file = Join-Path $WorkDir 'perf-results.txt'
Set-Content -Path $file -Value ($header + $report) -Encoding UTF8
Write-Host $header
Write-Host $report
Write-Host "Wyniki: $file"
$failed = @($results | Where-Object { $_.Wynik -in 'PRZEKROCZONE', 'BLAD' })
if ($failed.Count -gt 0) { Write-Host "Przekroczone budżety / błędy: $($failed.Count)"; exit 1 }
exit 0
