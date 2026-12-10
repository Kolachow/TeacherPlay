<#
.SYNOPSIS
    Buduje wydanie TeacherPlay lokalnie na dysku D (bez podpisu i bez publikacji).

.DESCRIPTION
    Pierwszy krok wydania (PLAN.md §4.6): build-release.ps1 -> sign.ps1 -> publish.ps1.

    Kolejno:
      1. dev-env.ps1 i check-dev-env.ps1 (środowisko na D, PLAN.md §3.6);
      2. kontrola wersji (X.Y.Z = [workspace.package] version w Cargo.toml);
      3. cargo fmt --check, cargo clippy -D warnings, cargo test --workspace, cargo deny check;
      4. cargo build --release (TeacherPlay.exe, teacherplay-app.exe) i testy exe_hardening (release);
      5. ProductVersion i budżety rozmiaru z §3.5 (aplikacja 15 MiB, launcher 1 MiB, instalator 10 MiB);
      6. płaskie archiwum teacherplay-app-X.Y.Z.zip i instalator przez ISCC (oba z licencjami:
         LICENSE, THIRD-PARTY-NOTICES.txt, LICENSE-graphics.txt).

    Przed buildem: third-party-notices.ps1 -Check (nieaktualny THIRD-PARTY-NOTICES.txt przerywa
    wydanie) i zgodność skrótu listy skoków w TeacherPlay.iss z AppUserModelID.

    Wynik (katalog wydania, domyślnie D:\DevCache\release\X.Y.Z\):
      bin\TeacherPlay.exe, bin\teacherplay-app.exe   - pliki do podpisu
      licenses\                                       - licencje do archiwum i instalatora
      teacherplay-app-X.Y.Z.zip                       - archiwum aktualizacji
      TeacherPlay-X.Y.Z-setup.exe                     - instalator
      build-info.json                                 - wersja, commit, skróty SHA-256

    Wszystko powstaje w katalogu tymczasowym obok i dopiero na końcu jest przenoszone na miejsce,
    więc przerwany build nie zostawia połowicznego wydania.

.PARAMETER Version
    Wersja wydania X.Y.Z (bez "v"). Musi być równa version w [workspace.package] w Cargo.toml.

.PARAMETER OutRoot
    Katalog wydań na dysku D. Domyślnie D:\DevCache\release.

.PARAMETER Iscc
    Ścieżka do ISCC.exe. Domyślnie D:\DevTools\InnoSetup6\ISCC.exe.

.PARAMETER Force
    Zastępuje istniejący katalog wydania tej wersji (np. po poprawce przed podpisem).

.EXAMPLE
    .\scripts\build-release.ps1 -Version 1.0.0

.EXAMPLE
    .\scripts\build-release.ps1 -Version 1.0.0 -Force
#>
[CmdletBinding()]
param(
    [Parameter(Mandatory)] [string]$Version,
    [string]$OutRoot = 'D:\DevCache\release',
    [string]$Iscc,
    [switch]$Force
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot 'release-common.ps1')

$stage = $null
$moving = $false
try {
    Write-Step 'Środowisko (dev-env.ps1, check-dev-env.ps1)'
    Initialize-ReleaseEnv
    & (Join-Path $PSScriptRoot 'check-dev-env.ps1')
    if ($LASTEXITCODE -and $LASTEXITCODE -ne 0) { Stop-Release 'check-dev-env.ps1: środowisko nie jest na D' }
    $Iscc = Find-Iscc $Iscc
    $cargo = (Get-Command cargo).Source

    Write-Step 'Licencje stron trzecich (third-party-notices.ps1 -Check)'
    Assert-ThirdPartyNotices
    Write-Step 'Lista skoków (skrót AppUserModelID w TeacherPlay.iss)'
    Assert-JumpListHash

    Write-Step 'Wersja'
    Assert-ReleaseVersion $Version
    $relDir = Get-ReleaseDir $OutRoot $Version
    if ((Test-Path -LiteralPath $relDir) -and -not $Force) {
        Stop-Release "katalog $relDir już istnieje. Użyj -Force, żeby zbudować wydanie od nowa."
    }
    $commit = Get-GitCommit
    if (-not $commit) { Write-Warn2 'repozytorium nie ma jeszcze commitów - wydanie nie będzie powiązane z commitem' }
    elseif (Test-GitDirty) { Write-Warn2 'w repozytorium są niezatwierdzone zmiany - przed wydaniem zrób commit' }
    else { Write-Ok "commit $commit" }

    Push-Location $script:RepoRoot
    try {
        Write-Step 'cargo fmt --check'
        Invoke-Native $cargo @('fmt', '--all', '--', '--check')
        Write-Step 'cargo clippy (-D warnings)'
        Invoke-Native $cargo @('clippy', '--workspace', '--all-targets', '--', '-D', 'warnings')
        Write-Step 'cargo test --workspace'
        Invoke-Native $cargo @('test', '--workspace')
        Write-Step 'cargo deny check'
        Invoke-Native $cargo @('deny', 'check')

        # Testy exe_hardening w profilu release sprawdzają pliki z ...\release (import tylko
        # z System32, /DEPENDENTLOADFLAG, ProductVersion). Build release po nich gwarantuje,
        # że do wydania trafia zwykły plik z profilu release.
        Write-Step 'Testy exe_hardening (release)'
        Invoke-Native $cargo @('test', '--release', '-p', 'tp-launcher', '--test', 'exe_hardening')
        Invoke-Native $cargo @('test', '--release', '-p', 'tp-app', '--test', 'exe_hardening')
        Write-Step 'cargo build --release'
        Invoke-Native $cargo @('build', '--release', '-p', 'tp-launcher', '-p', 'tp-app', '--bins')
    } finally { Pop-Location }

    $target = Join-Path $env:CARGO_TARGET_DIR 'release'
    $srcApp = Join-Path $target $script:AppExe
    $srcLauncher = Join-Path $target $script:LauncherExe

    Write-Step "Składanie wydania w katalogu tymczasowym"
    $stage = "$relDir.tmp-$PID"
    if (Test-Path -LiteralPath $stage) { Remove-Item -LiteralPath $stage -Recurse -Force }
    $bin = Join-Path $stage 'bin'
    New-Item -ItemType Directory -Force $bin | Out-Null
    Copy-Atomic $srcApp (Join-Path $bin $script:AppExe)
    Copy-Atomic $srcLauncher (Join-Path $bin $script:LauncherExe)
    $app = Join-Path $bin $script:AppExe
    $launcher = Join-Path $bin $script:LauncherExe

    Write-Step 'Wersje i budżety rozmiaru (§3.5)'
    Assert-ProductVersion $app $Version
    Assert-ProductVersion $launcher $Version
    Assert-GuiSubsystem $app
    Assert-GuiSubsystem $launcher
    Assert-SizeBudget $app $script:Budget.App 'teacherplay-app.exe'
    Assert-SizeBudget $launcher $script:Budget.Launcher 'TeacherPlay.exe'

    Write-Step 'Licencje'
    Copy-ReleaseLicenses (Get-LicenseDir $bin)
    Write-Ok "licenses\: $($script:LicenseFiles.Keys -join ', ')"

    Write-Step 'Archiwum aplikacji'
    $zip = Join-Path $stage (Get-ZipName $Version)
    New-AppZip $zip (Get-AppZipFiles $bin)
    Write-Ok "$(Split-Path $zip -Leaf): $((Test-AppZip $zip) -join ', ')"

    Write-Step 'Instalator (ISCC)'
    $setup = Invoke-Iscc $Iscc $Version $bin $stage
    Assert-SizeBudget $setup $script:Budget.Installer (Split-Path $setup -Leaf)

    $info = [ordered]@{
        version = $Version
        commit = $commit
        dirty = [bool](Test-GitDirty)
        builtAt = (Get-Date).ToUniversalTime().ToString('yyyy-MM-ddTHH:mm:ssZ')
        signed = $false
        files = [ordered]@{}
    }
    $licFiles = @($script:LicenseFiles.Keys | ForEach-Object { Join-Path (Get-LicenseDir $bin) $_ })
    foreach ($f in (@($app, $launcher) + $licFiles + @($zip, $setup))) {
        $rel = $f.Substring($stage.Length + 1)
        $info.files[$rel] = [ordered]@{ sha256 = (Get-Sha256 $f); size = (Get-Item -LiteralPath $f).Length }
    }
    [IO.File]::WriteAllText((Join-Path $stage 'build-info.json'), ($info | ConvertTo-Json -Depth 5) + "`n", (New-Object Text.UTF8Encoding($false)))

    Write-Step "Przeniesienie do $relDir"
    $moving = $true
    Publish-ReleaseDir $stage $relDir

    Write-Host ''
    Write-Host "GOTOWE: wydanie $Version (niepodpisane) w $relDir" -ForegroundColor Green
    Write-Host "Dalej: .\scripts\sign.ps1 -Version $Version   (po zalogowaniu w SimplySign Desktop)"
    exit 0
} catch {
    Write-Host ''
    Write-Host "$($_.Exception.Message)" -ForegroundColor Red
    if ($stage -and (Test-Path -LiteralPath $stage)) { Remove-Item -LiteralPath $stage -Recurse -Force -ErrorAction SilentlyContinue }
    if ($moving) {
        # Publish-ReleaseDir opisał w komunikacie stan katalogu wydania (P2-D3).
        Write-Host 'Build wydania PRZERWANY przy przenoszeniu na miejsce.' -ForegroundColor Red
    } else {
        Write-Host 'Build wydania PRZERWANY. Katalog wydania nie został zmieniony.' -ForegroundColor Red
    }
    exit 1
}
