# Wspólne funkcje skryptów wydania TeacherPlay (build-release.ps1, sign.ps1, publish.ps1).
# Dołączany przez dot-sourcing: . "$PSScriptRoot\release-common.ps1"
# Działa w Windows PowerShell 5.1 (bez operatorów ?:, ??, &&).

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

$script:RepoRoot   = Split-Path -Parent $PSScriptRoot
$script:AppExe     = 'teacherplay-app.exe'
$script:LauncherExe = 'TeacherPlay.exe'
$script:RepoSlug   = 'Kolachow/TeacherPlay'
$script:DefaultOutRoot = 'D:\DevCache\release'
$script:DefaultIscc    = 'D:\DevTools\InnoSetup6\ISCC.exe'
$script:TimestampUrl   = 'http://time.certum.pl'
$script:SigningConfig  = Join-Path $PSScriptRoot 'release-signing.json'
$script:MiB = 1048576
# Budżety rozmiaru z PLAN.md §3.5 (MB liczone jako MiB, tak jak w notatkach PROGRESS.md).
$script:Budget = @{ App = 15 * 1048576; Launcher = 1 * 1048576; Installer = 10 * 1048576 }

Add-Type -AssemblyName System.IO.Compression
Add-Type -AssemblyName System.IO.Compression.FileSystem

if (-not ('TeacherPlay.Release.NativeFs' -as [type])) {
    Add-Type -Namespace TeacherPlay.Release -Name NativeFs -MemberDefinition @'
[System.Runtime.InteropServices.DllImport("kernel32.dll", SetLastError = true, CharSet = System.Runtime.InteropServices.CharSet.Unicode)]
public static extern bool MoveFileExW(string existing, string target, int flags);
'@
}

function Write-Step([string]$Text) { Write-Host ''; Write-Host "==> $Text" -ForegroundColor Cyan }
function Write-Ok([string]$Text)   { Write-Host "    OK: $Text" -ForegroundColor Green }
function Write-Warn2([string]$Text) { Write-Host "    UWAGA: $Text" -ForegroundColor Yellow }
function Stop-Release([string]$Text) { throw "BŁĄD: $Text" }

# Uruchamia program zewnętrzny i przerywa skrypt przy kodzie wyjścia różnym od 0.
# -Capture zwraca wyjście (stdout + stderr) jako tablicę napisów zamiast wypisywać je na ekran.
function Invoke-Native {
    param(
        [Parameter(Mandatory)] [string]$FilePath,
        [string[]]$Arguments = @(),
        [switch]$Capture,
        [switch]$AllowFail,
        [string]$What
    )
    if (-not $What) { $What = "$(Split-Path $FilePath -Leaf) $($Arguments -join ' ')" }
    $old = $ErrorActionPreference
    $ErrorActionPreference = 'Continue'   # stderr programów (np. postęp cargo) to nie błąd
    try {
        if ($Capture) {
            $out = & $FilePath @Arguments 2>&1 | ForEach-Object { "$_" }
        } else {
            & $FilePath @Arguments
            $out = @()
        }
        $code = $LASTEXITCODE
    } finally {
        $ErrorActionPreference = $old
    }
    if ($code -ne 0 -and -not $AllowFail) {
        if ($Capture -and $out) { $out | ForEach-Object { Write-Host "    $_" } }
        Stop-Release "polecenie zakończyło się kodem $code`: $What"
    }
    if ($Capture) { return ,@($out) }
}

function Initialize-ReleaseEnv {
    . (Join-Path $PSScriptRoot 'dev-env.ps1')
    if ($env:RUSTFLAGS) {
        Stop-Release "ustawiona zmienna RUSTFLAGS='$env:RUSTFLAGS' zastępuje flagi z .cargo\config.toml (statyczny CRT). Usuń ją: Remove-Item Env:RUSTFLAGS"
    }
}

function Assert-DPath([string]$Path, [string]$What) {
    $full = [IO.Path]::GetFullPath($Path)
    if (-not $full.StartsWith('D:\', [StringComparison]::OrdinalIgnoreCase)) {
        Stop-Release "$What musi leżeć na dysku D (PLAN.md §3.6), a jest: $full"
    }
    return $full
}

# Wersja z [workspace.package] w Cargo.toml.
function Get-CargoVersion {
    $toml = Get-Content -LiteralPath (Join-Path $script:RepoRoot 'Cargo.toml') -Encoding UTF8
    $inSection = $false
    foreach ($line in $toml) {
        $t = $line.Trim()
        if ($t -match '^\[(.+)\]$') { $inSection = ($Matches[1].Trim() -eq 'workspace.package'); continue }
        if ($inSection -and $t -match '^version\s*=\s*"([^"]+)"') { return $Matches[1] }
    }
    Stop-Release 'nie znaleziono version w [workspace.package] w Cargo.toml'
}

# Wersja wydania: ścisłe X.Y.Z (bez "v", bez pre-release i +build), zgodna z Cargo.toml.
function Assert-ReleaseVersion([string]$Version) {
    if ($Version -notmatch '^(0|[1-9]\d*)\.(0|[1-9]\d*)\.(0|[1-9]\d*)$') {
        Stop-Release "wersja '$Version' nie ma postaci X.Y.Z (bez 'v', bez -pre i +build); znacznik będzie v$Version"
    }
    $cargo = Get-CargoVersion
    if ($cargo -ne $Version) {
        Stop-Release "wersja $Version różni się od Cargo.toml ([workspace.package] version = `"$cargo`"). Popraw Cargo.toml albo parametr -Version."
    }
    Write-Ok "wersja $Version zgodna z Cargo.toml"
}

# Porównanie wersji X.Y.Z (znacznik z "v" albo bez): -1, 0, 1; $null, gdy któraś nie ma
# postaci X.Y.Z (np. znacznik pre-release).
function Compare-ReleaseVersion([string]$A, [string]$B) {
    $re = '^v?(0|[1-9]\d*)\.(0|[1-9]\d*)\.(0|[1-9]\d*)$'
    if ($A -notmatch $re) { return $null }
    $na = @([int64]$Matches[1], [int64]$Matches[2], [int64]$Matches[3])
    if ($B -notmatch $re) { return $null }
    $nb = @([int64]$Matches[1], [int64]$Matches[2], [int64]$Matches[3])
    for ($i = 0; $i -lt 3; $i++) {
        if ($na[$i] -lt $nb[$i]) { return -1 }
        if ($na[$i] -gt $nb[$i]) { return 1 }
    }
    return 0
}

# Flaga "latest" dla gh release edit (D3 w docs\review-faza7.md). tp-update i instalator
# czytają wyłącznie releases/latest, więc wydanie niższe niż obecne "latest" (poprawka
# starszej linii) nie może go zastąpić - inaczej instalacje dostałyby starszą linię
# zamiast nowszej. $LatestTag pusty = brak wydań (pierwsze wydanie).
# Wynik: @{ Flag = '--latest' | '--latest=false' | $null; Problem = <tekst> | $null }.
function Resolve-LatestFlag([string]$Version, [string]$LatestTag, [bool]$NotLatest) {
    if (-not $LatestTag) {
        if ($NotLatest) { return @{ Flag = $null; Problem = 'brak wydań na GitHub - pierwsze wydanie musi być "latest" (usuń -NotLatest)' } }
        return @{ Flag = '--latest'; Problem = $null }
    }
    $cmp = Compare-ReleaseVersion $Version $LatestTag
    if ($null -eq $cmp) { return @{ Flag = $null; Problem = "nie można porównać $Version z obecnym latest '$LatestTag'" } }
    if ($cmp -gt 0) {
        if ($NotLatest) { return @{ Flag = $null; Problem = "$Version jest wyższa niż obecne latest $LatestTag - -NotLatest ukryłby ją przed aktualizacjami (usuń -NotLatest)" } }
        return @{ Flag = '--latest'; Problem = $null }
    }
    if ($NotLatest) { return @{ Flag = '--latest=false'; Problem = $null } }
    return @{ Flag = $null; Problem = "$Version nie jest wyższa niż obecne latest $LatestTag - wydanie przejęłoby releases/latest i instalacje dostałyby starszą linię. Poprawkę starszej linii publikuj z -NotLatest." }
}

# Znacznik obecnego wydania "latest" na GitHub ('' = brak wydań, 404). Tylko odczyt.
function Get-LatestReleaseTag([string]$Gh, [string]$Repo) {
    $r = Invoke-Native $Gh @('api', "repos/$Repo/releases/latest", '--jq', '.tag_name') -Capture -AllowFail
    if ($LASTEXITCODE -eq 0) { return (@($r) -join '').Trim() }
    if ($r -match 'HTTP 404|Not Found') { return '' }
    Stop-Release "nie udało się odczytać releases/latest: $($r -join ' ')"
}

function Get-ReleaseDir([string]$OutRoot, [string]$Version) {
    $root = Assert-DPath $OutRoot 'Katalog wydań'
    return (Join-Path $root $Version)
}

function Get-ZipName([string]$Version)       { "teacherplay-app-$Version.zip" }
function Get-InstallerName([string]$Version) { "TeacherPlay-$Version-setup.exe" }

function Get-Sha256([string]$Path) { (Get-FileHash -LiteralPath $Path -Algorithm SHA256).Hash.ToLowerInvariant() }

# Atomowa podmiana pliku: MoveFileEx(REPLACE_EXISTING | WRITE_THROUGH) na tym samym dysku.
function Move-Atomic([string]$Source, [string]$Destination) {
    $flags = 0x1 -bor 0x8
    for ($i = 1; $i -le 10; $i++) {
        if ([TeacherPlay.Release.NativeFs]::MoveFileExW($Source, $Destination, $flags)) { return }
        $err = [Runtime.InteropServices.Marshal]::GetLastWin32Error()
        Start-Sleep -Milliseconds (200 * $i)   # np. antywirus trzyma plik
    }
    Stop-Release "nie udało się podmienić $Destination (błąd Windows $err)"
}

# Przeniesienie gotowego katalogu $Stage na miejsce $RelDir (P2-D3). Istniejący
# $RelDir dostaje najpierw nazwę .old-<PID>. Gdy druga zmiana nazwy się nie uda
# (np. antywirus trzyma uchwyt w $Stage), poprzednie wydanie wraca na miejsce,
# a komunikat błędu mówi, gdzie co jest. Nieudane usunięcie starego katalogu to
# tylko ostrzeżenie: nowe wydanie jest już na miejscu.
function Publish-ReleaseDir([string]$Stage, [string]$RelDir) {
    $leaf = Split-Path $RelDir -Leaf
    if (-not (Test-Path -LiteralPath $RelDir)) {
        Rename-Item -LiteralPath $Stage -NewName $leaf -ErrorAction Stop
        return
    }
    $old = "$RelDir.old-$PID"
    # Błąd tutaj: nic się nie zmieniło.
    Rename-Item -LiteralPath $RelDir -NewName (Split-Path $old -Leaf) -ErrorAction Stop
    try {
        Rename-Item -LiteralPath $Stage -NewName $leaf -ErrorAction Stop
    } catch {
        $why = $_.Exception.Message
        try {
            Rename-Item -LiteralPath $old -NewName $leaf -ErrorAction Stop
        } catch {
            Stop-Release "nowe wydanie nie trafiło na miejsce ($why), a poprzedniego nie udało się przywrócić ($($_.Exception.Message)). Poprzednie wydanie jest w $old – zmień ręcznie nazwę na $leaf."
        }
        Stop-Release "nowe wydanie nie trafiło na miejsce ($why). Poprzednie wydanie przywrócone w $RelDir, katalog wydania bez zmian."
    }
    try {
        Remove-Item -LiteralPath $old -Recurse -Force -ErrorAction Stop
    } catch {
        Write-Warn2 "nowe wydanie jest w $RelDir, ale nie udało się usunąć poprzedniego z $old ($($_.Exception.Message)). Usuń ten katalog ręcznie."
    }
}

# Kopia z zapisem na dysk, potem atomowa podmiana.
function Copy-Atomic([string]$Source, [string]$Destination) {
    $tmp = "$Destination.tmp-$PID"
    Copy-Item -LiteralPath $Source -Destination $tmp -Force
    $fs = [IO.File]::Open($tmp, 'Open', 'ReadWrite', 'None')
    try { $fs.Flush($true) } finally { $fs.Dispose() }
    Move-Atomic $tmp $Destination
}

# Pliki licencji wydania: nazwa (w archiwum, w {app} i w katalogu wydania licenses\) → plik
# w repozytorium. Decyzja autora 10.12.2026 (D8). build-release.ps1 kopiuje je do
# <wydanie>\licenses\, a archiwum i instalator (także przebudowywane w sign.ps1) biorą je
# stamtąd – podpisane wydanie ma te same teksty co zbudowane. Nazwy muszą przejść regułę
# tp_launcher::package::is_allowed_file_name (tp-update rozpakowuje tylko takie).
$script:LicenseFiles = [ordered]@{
    'LICENSE'                 = 'LICENSE'
    'THIRD-PARTY-NOTICES.txt' = 'THIRD-PARTY-NOTICES.txt'
    'LICENSE-graphics.txt'    = 'assets\LICENSE'
}
$script:AppZipNames = @($script:AppExe) + @($script:LicenseFiles.Keys)

# <wydanie>\licenses obok <wydanie>\bin.
function Get-LicenseDir([string]$BinDir) { Join-Path (Split-Path -Parent $BinDir) 'licenses' }

# Kopiuje pliki licencji z repozytorium do <wydanie>\licenses (atomowo, plik po pliku).
function Copy-ReleaseLicenses([string]$LicenseDir) {
    New-Item -ItemType Directory -Force $LicenseDir | Out-Null
    foreach ($name in $script:LicenseFiles.Keys) {
        $src = Join-Path $script:RepoRoot $script:LicenseFiles[$name]
        if (-not (Test-Path -LiteralPath $src -PathType Leaf)) { Stop-Release "brak pliku licencji: $src" }
        Copy-Atomic $src (Join-Path $LicenseDir $name)
    }
}

function Get-AppZipFiles([string]$BinDir) {
    $lic = Get-LicenseDir $BinDir
    @([pscustomobject]@{ Name = $script:AppExe; Path = (Join-Path $BinDir $script:AppExe) }) +
        @($script:LicenseFiles.Keys | ForEach-Object { [pscustomobject]@{ Name = $_; Path = (Join-Path $lic $_) } })
}

# THIRD-PARTY-NOTICES.txt musi odpowiadać Cargo.lock (scripts\third-party-notices.ps1 -Check).
function Assert-ThirdPartyNotices {
    $notices = Join-Path $PSScriptRoot 'third-party-notices.ps1'
    $code = 1
    try {
        & $notices -Check
        $code = $LASTEXITCODE
    } catch {
        Stop-Release "third-party-notices.ps1 -Check: $($_.Exception.Message)"
    }
    if ($code -ne 0) {
        Stop-Release ("THIRD-PARTY-NOTICES.txt jest nieaktualny względem Cargo.lock (kod $code). " +
            'Uruchom .\scripts\third-party-notices.ps1, przejrzyj zmiany w pliku i zbuduj wydanie ponownie.')
    }
    Write-Ok 'THIRD-PARTY-NOTICES.txt aktualny'
}

# Nazwa pliku listy skoków Windows dla AppUserModelID: CRC-64 (odwrócony wielomian
# 0x92C64265D32139A4, start 0xFFFFFFFFFFFFFFFF, bez końcowego XOR) z AppID wielkimi literami
# w UTF-16LE, 16 cyfr szesnastkowych małymi literami (P2-D1).
if (-not ('TeacherPlay.Release.AppIdHash' -as [type])) {
    Add-Type -Namespace TeacherPlay.Release -Name AppIdHash -MemberDefinition @'
public static string Compute(string appId) {
    const ulong Poly = 0x92C64265D32139A4UL;
    ulong crc = ulong.MaxValue;
    foreach (byte b in System.Text.Encoding.Unicode.GetBytes(appId.ToUpperInvariant())) {
        crc ^= b;
        for (int k = 0; k < 8; k++) crc = (crc & 1UL) != 0 ? (crc >> 1) ^ Poly : crc >> 1;
    }
    return crc.ToString("x16");
}
'@
}

# Sprawdza #define JumpListAppIdHash w installer\TeacherPlay.iss względem AppUserModelID.
function Assert-JumpListHash {
    # Kontrola algorytmu na znanym pliku listy skoków Eksploratora Windows.
    if ([TeacherPlay.Release.AppIdHash]::Compute('Microsoft.Windows.Explorer') -ne 'f01b4d95cf55d32a') {
        Stop-Release 'algorytm skrótu AppID (lista skoków) daje zły wynik dla Microsoft.Windows.Explorer'
    }
    $iss = [IO.File]::ReadAllText((Join-Path $script:RepoRoot 'installer\TeacherPlay.iss'), [Text.Encoding]::UTF8)
    $id = [regex]::Match($iss, '(?m)^#define AppUserModelID "([^"]+)"')
    $hash = [regex]::Match($iss, '(?m)^#define JumpListAppIdHash "([0-9a-f]{16})"')
    if (-not $id.Success -or -not $hash.Success) { Stop-Release 'installer\TeacherPlay.iss: brak #define AppUserModelID albo JumpListAppIdHash' }
    $want = [TeacherPlay.Release.AppIdHash]::Compute($id.Groups[1].Value)
    if ($hash.Groups[1].Value -cne $want) {
        Stop-Release "installer\TeacherPlay.iss: JumpListAppIdHash = $($hash.Groups[1].Value), dla AppUserModelID $($id.Groups[1].Value) powinno być $want"
    }
    Write-Ok "lista skoków: $($id.Groups[1].Value) -> $want"
}

# Płaskie archiwum aplikacji (wymagania z Fazy 5): pliki z Get-AppZipFiles, Deflate.
# $Files: obiekty { Name; Path } (albo ścieżki – nazwa wpisu = nazwa pliku).
function New-AppZip([string]$Destination, [object[]]$Files) {
    $tmp = "$Destination.tmp-$PID"
    if (Test-Path -LiteralPath $tmp) { Remove-Item -LiteralPath $tmp -Force }
    $fs = New-Object IO.FileStream($tmp, [IO.FileMode]::CreateNew, [IO.FileAccess]::ReadWrite, [IO.FileShare]::None)
    try {
        $zip = New-Object IO.Compression.ZipArchive($fs, [IO.Compression.ZipArchiveMode]::Create, $true)
        try {
            foreach ($f in $Files) {
                if ($f -is [string]) { $src = $f; $name = Split-Path $f -Leaf } else { $src = $f.Path; $name = $f.Name }
                if (-not (Test-Path -LiteralPath $src -PathType Leaf)) { Stop-Release "brak pliku do archiwum: $src" }
                [void][IO.Compression.ZipFileExtensions]::CreateEntryFromFile($zip, $src, $name, [IO.Compression.CompressionLevel]::Optimal)
            }
        } finally { $zip.Dispose() }
        $fs.Flush($true)
    } finally { $fs.Dispose() }
    Test-AppZip $tmp | Out-Null
    Move-Atomic $tmp $Destination
}

# Sprawdza archiwum według limitów tp-update. Zwraca listę wpisów; przy naruszeniu przerywa.
function Test-AppZip([string]$Path) {
    $bytes = [IO.File]::ReadAllBytes($Path)
    if ($bytes.Length -gt 64 * $script:MiB) { Stop-Release "zip ma $($bytes.Length) B (limit 64 MiB)" }
    $eocd = -1
    $min = [Math]::Max(0, $bytes.Length - 65557)
    for ($i = $bytes.Length - 22; $i -ge $min; $i--) {
        if ([BitConverter]::ToUInt32($bytes, $i) -eq 0x06054b50) { $eocd = $i; break }
    }
    if ($eocd -lt 0) { Stop-Release "$Path nie jest poprawnym zip" }
    $count = [BitConverter]::ToUInt16($bytes, $eocd + 10)
    $off = [int][BitConverter]::ToUInt32($bytes, $eocd + 16)
    if ($count -gt 16) { Stop-Release "zip ma $count plików (limit 16)" }
    $entries = @(); $total = [int64]0
    for ($n = 0; $n -lt $count; $n++) {
        if ([BitConverter]::ToUInt32($bytes, $off) -ne 0x02014b50) { Stop-Release 'uszkodzony katalog centralny zip' }
        $method = [BitConverter]::ToUInt16($bytes, $off + 10)
        $usize  = [BitConverter]::ToUInt32($bytes, $off + 24)
        $nlen   = [BitConverter]::ToUInt16($bytes, $off + 28)
        $xlen   = [BitConverter]::ToUInt16($bytes, $off + 30)
        $clen   = [BitConverter]::ToUInt16($bytes, $off + 32)
        $name = [Text.Encoding]::UTF8.GetString($bytes, $off + 46, $nlen)
        if ($method -ne 0 -and $method -ne 8) { Stop-Release "wpis ${name}: metoda kompresji $method (dozwolone Stored/Deflate)" }
        if ($name.Length -gt 64) { Stop-Release "wpis ${name}: nazwa dłuższa niż 64 znaki" }
        if ($name -match '[\\/:]' -or $name -eq '..' -or $name -eq '.') { Stop-Release "wpis ${name}: archiwum musi być płaskie" }
        if ($script:AppZipNames -cnotcontains $name) {
            Stop-Release "wpis ${name}: dozwolone tylko $($script:AppZipNames -join ', ')"
        }
        if ($entries -contains $name) { Stop-Release "wpis ${name}: powtórzony" }
        $total += $usize
        $entries += $name
        $off += 46 + $nlen + $xlen + $clen
    }
    foreach ($need in $script:AppZipNames) {
        if ($entries -cnotcontains $need) { Stop-Release "w zip brak $need" }
    }
    if ($total -gt 128 * $script:MiB) { Stop-Release "zip po rozpakowaniu ma $total B (limit 128 MiB)" }
    return ,$entries
}

function Assert-SizeBudget([string]$Path, [int64]$Limit, [string]$What) {
    $len = (Get-Item -LiteralPath $Path).Length
    $mib = '{0:N2}' -f ($len / $script:MiB)
    $lim = '{0:N0}' -f ($Limit / $script:MiB)
    if ($len -gt $Limit) { Stop-Release "$What ma $len B ($mib MiB), budżet §3.5 to $lim MiB" }
    Write-Ok "$What`: $len B ($mib MiB, budżet $lim MiB)"
}

# ProductVersion w zasobie VERSIONINFO musi być X.Y.Z albo X.Y.Z.0.
function Assert-ProductVersion([string]$Path, [string]$Version) {
    $pv = (Get-Item -LiteralPath $Path).VersionInfo.ProductVersion
    if ($pv) { $pv = $pv.Trim() }
    if ($pv -ne $Version -and $pv -ne "$Version.0") {
        Stop-Release "$(Split-Path $Path -Leaf): ProductVersion = '$pv', oczekiwano $Version"
    }
    Write-Ok "$(Split-Path $Path -Leaf): ProductVersion $pv"
}

# Oba exe muszą być aplikacjami okienkowymi (Subsystem w nagłówku PE = 2, GUI). Program
# konsolowy (3) uruchomiony ze skrótu albo przez launcher otwiera osobne okno konsoli
# (Faza 9: brak windows_subsystem = "windows").
function Assert-GuiSubsystem([string]$Path) {
    $b = [System.IO.File]::ReadAllBytes($Path)
    $leaf = Split-Path $Path -Leaf
    if ($b.Length -lt 0x40 -or $b[0] -ne 0x4D -or $b[1] -ne 0x5A) { Stop-Release "${leaf}: to nie jest plik PE" }
    $pe = [BitConverter]::ToInt32($b, 0x3C)
    if ($pe -lt 0 -or $pe + 24 + 70 -gt $b.Length -or [BitConverter]::ToUInt32($b, $pe) -ne 0x4550) {
        Stop-Release "${leaf}: uszkodzony nagłówek PE"
    }
    # Subsystem: przesunięcie 68 w nagłówku opcjonalnym (PE32 i PE32+), ten po 4 + 20 bajtach.
    $sub = [BitConverter]::ToUInt16($b, $pe + 24 + 68)
    if ($sub -ne 2) { Stop-Release "${leaf}: podsystem PE = $sub, oczekiwano 2 (GUI) - program otwierałby okno konsoli" }
    Write-Ok "${leaf}: podsystem PE 2 (GUI)"
}

function Find-Iscc([string]$Iscc) {
    if (-not $Iscc) { $Iscc = $script:DefaultIscc }
    if (-not (Test-Path -LiteralPath $Iscc)) { Stop-Release "brak kompilatora Inno Setup: $Iscc (parametr -Iscc)" }
    return $Iscc
}

# Kompiluje instalator z exe w $BinDir do $OutDir. $Extra – dodatkowe parametry
# ISCC (sign.ps1: Get-IsccSignArgs, podpis Setup i unins000.exe).
function Invoke-Iscc([string]$Iscc, [string]$Version, [string]$BinDir, [string]$OutDir, [string[]]$Extra = @()) {
    $iss = Join-Path $script:RepoRoot 'installer\TeacherPlay.iss'
    # Licencje z katalogu wydania (Copy-ReleaseLicenses), nie z bieżącego repozytorium.
    $lic = Get-LicenseDir $BinDir
    foreach ($name in $script:LicenseFiles.Keys) {
        if (-not (Test-Path -LiteralPath (Join-Path $lic $name) -PathType Leaf)) { Stop-Release "brak $(Join-Path $lic $name)" }
    }
    Invoke-Native $Iscc (@('/Q', "/DAppVersion=$Version", "/DBinDir=$BinDir", "/DLicenseDir=$lic", "/DOutDir=$OutDir") + $Extra + @($iss)) -What 'ISCC installer\TeacherPlay.iss'
    $setup = Join-Path $OutDir (Get-InstallerName $Version)
    if (-not (Test-Path -LiteralPath $setup)) { Stop-Release "ISCC nie utworzył $setup" }
    return $setup
}

# Parametry ISCC włączające podpis w trakcie kompilacji (SignTool=tpsign
# i SignedUninstaller=yes w TeacherPlay.iss). $q = cudzysłów, $f = plik (Inno).
function Get-IsccSignArgs([string]$SignToolPath, [string]$Thumb) {
    @('/DSign', "/Stpsign=`$q$SignToolPath`$q sign /fd sha256 /tr $($script:TimestampUrl) /td sha256 /sha1 $Thumb `$f")
}

function Find-SignTool([string]$SignTool) {
    if ($SignTool) {
        if (-not (Test-Path -LiteralPath $SignTool)) { Stop-Release "brak signtool: $SignTool" }
        return $SignTool
    }
    $c = Get-Command signtool.exe -ErrorAction SilentlyContinue
    if ($c) { return $c.Source }
    $kits = Join-Path ${env:ProgramFiles(x86)} 'Windows Kits\10\bin'
    $found = Get-ChildItem -LiteralPath $kits -Directory -ErrorAction SilentlyContinue |
        Where-Object { $_.Name -match '^\d+\.\d+\.\d+\.\d+$' } |
        Sort-Object { [version]$_.Name } -Descending |
        ForEach-Object { Join-Path $_.FullName 'x64\signtool.exe' } |
        Where-Object { Test-Path -LiteralPath $_ } | Select-Object -First 1
    if (-not $found) { Stop-Release 'nie znaleziono signtool.exe (Windows SDK); podaj -SignTool <ścieżka>' }
    return $found
}

# Podpis Authenticode: ważny, SHA-256, ze znacznikiem czasu. Zwraca obiekt z danymi podpisu
# albo $null (gdy -Quiet i plik nie jest poprawnie podpisany).
function Get-SignatureState([string]$Path, [string]$SignTool) {
    $s = Get-AuthenticodeSignature -LiteralPath $Path
    $r = [pscustomobject]@{
        Path = $Path; Status = "$($s.Status)"; Message = $s.StatusMessage
        Subject = $null; Thumbprint = $null; Timestamped = $false; Sha256 = $false; Problems = @()
    }
    if ($s.SignerCertificate) {
        $r.Subject = $s.SignerCertificate.Subject
        $r.Thumbprint = $s.SignerCertificate.Thumbprint
    }
    $r.Timestamped = [bool]$s.TimeStamperCertificate
    if ($s.Status -eq 'NotSigned') { $r.Problems += 'brak podpisu' }
    elseif ($s.Status -ne 'Valid') { $r.Problems += "podpis: $($s.Status) ($($s.StatusMessage))" }
    if ($s.SignerCertificate -and -not $r.Timestamped) { $r.Problems += 'brak znacznika czasu' }
    if ($s.Status -eq 'Valid' -and $SignTool) {
        $out = Invoke-Native $SignTool @('verify', '/pa', '/v', $Path) -Capture -AllowFail
        if ($LASTEXITCODE -ne 0) { $r.Problems += 'signtool verify /pa zgłosił błąd' }
        $hashLine = $out | Where-Object { $_ -match 'Hash of file \(([^)]+)\)' } | Select-Object -First 1
        if ($hashLine -and $hashLine -match '\(sha256\)') { $r.Sha256 = $true } else { $r.Problems += 'skrót podpisu nie jest SHA-256' }
    }
    return $r
}

function Read-SigningConfig {
    if (Test-Path -LiteralPath $script:SigningConfig) {
        $c = Get-Content -LiteralPath $script:SigningConfig -Raw -Encoding UTF8 | ConvertFrom-Json
        return [pscustomobject]@{ thumbprint = "$($c.thumbprint)"; subject = "$($c.subject)" }
    }
    return [pscustomobject]@{ thumbprint = ''; subject = '' }
}

function Save-SigningConfig([string]$Thumbprint, [string]$Subject) {
    $json = [ordered]@{
        '_opis' = 'Certyfikat podpisu wydań. subject = Subject DN z poprzedniego wydania; przy odnowieniu certyfikatu musi zostać taki sam, inaczej starsze instalacje odrzucą aktualizację.'
        thumbprint = $Thumbprint
        subject = $Subject
    } | ConvertTo-Json
    $tmp = "$script:SigningConfig.tmp-$PID"
    [IO.File]::WriteAllText($tmp, $json + "`n", (New-Object Text.UTF8Encoding($false)))
    Move-Atomic $tmp $script:SigningConfig
}

function Get-GitCommit {
    $git = Get-Command git -ErrorAction SilentlyContinue
    if (-not $git) { return $null }
    $out = Invoke-Native $git.Source @('-C', $script:RepoRoot, 'rev-parse', '--verify', '-q', 'HEAD') -Capture -AllowFail
    if ($LASTEXITCODE -ne 0 -or -not $out) { return $null }
    return ($out | Select-Object -First 1).Trim()
}

function Test-GitDirty {
    $git = Get-Command git -ErrorAction SilentlyContinue
    if (-not $git) { return $true }
    $out = Invoke-Native $git.Source @('-C', $script:RepoRoot, 'status', '--porcelain') -Capture -AllowFail
    return [bool]($out | Where-Object { $_ })
}
