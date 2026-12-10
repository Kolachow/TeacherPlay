<#
.SYNOPSIS
    Podnosi wersję produktu TeacherPlay (Cargo.toml i Cargo.lock). Bez commitu i bez publikacji.

.DESCRIPTION
    Krok przed build-release.ps1, np. wydanie 1.0.1 do testu aktualizacji (PLAN.md §12).

    Kolejno:
      1. sprawdza postać X.Y.Z i to, że nowa wersja jest wyższa niż obecna;
      2. odmawia, gdy w repozytorium są niezatwierdzone zmiany (bez -AllowDirty);
      3. zmienia version w [workspace.package] w Cargo.toml (zapis do pliku tymczasowego
         i atomowa podmiana MoveFileEx);
      4. cargo metadata --offline aktualizuje wersje pakietów workspace w Cargo.lock
         (bez zmian w zależnościach; skrypt sprawdza, że w Cargo.lock zmieniły się tylko
         linie version pakietów tp-*);
      5. wypisuje git diff --stat i dalsze kroki.

    Instalator (.iss) i VERSIONINFO obu exe biorą wersję z Cargo.toml, więc nic więcej nie
    trzeba zmieniać. Skrypt niczego nie zatwierdza (commit robi autor).

.PARAMETER Version
    Nowa wersja X.Y.Z (bez "v").

.PARAMETER AllowDirty
    Pozwala uruchomić skrypt przy niezatwierdzonych zmianach.

.EXAMPLE
    .\scripts\bump-version.ps1 -Version 1.0.1
#>
[CmdletBinding()]
param(
    [Parameter(Mandatory)] [string]$Version,
    [switch]$AllowDirty
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot 'release-common.ps1')

$restore = $null   # oryginalny Cargo.toml, przywracany przy błędzie po zapisie
try {
    Write-Step 'Środowisko'
    Initialize-ReleaseEnv
    $cargo = (Get-Command cargo).Source
    $git = (Get-Command git).Source

    Write-Step 'Wersja'
    if ($Version -notmatch '^(0|[1-9]\d*)\.(0|[1-9]\d*)\.(0|[1-9]\d*)$') {
        Stop-Release "wersja '$Version' nie ma postaci X.Y.Z (bez 'v', bez -pre i +build)"
    }
    $old = Get-CargoVersion
    $cmp = Compare-ReleaseVersion $Version $old
    if ($null -eq $cmp -or $cmp -le 0) { Stop-Release "nowa wersja $Version musi być wyższa niż obecna $old" }
    Write-Ok "$old -> $Version"
    if ((Test-GitDirty) -and -not $AllowDirty) {
        Stop-Release 'w repozytorium są niezatwierdzone zmiany - najpierw commit (albo -AllowDirty)'
    }

    Write-Step 'Cargo.toml'
    $toml = Join-Path $script:RepoRoot 'Cargo.toml'
    $text = [IO.File]::ReadAllText($toml)
    # Tylko pierwsza linia version w sekcji [workspace.package].
    $re = '(?ms)(^\[workspace\.package\][^\[]*?^version\s*=\s*")' + [regex]::Escape($old) + '(")'
    $rx = New-Object Text.RegularExpressions.Regex($re)
    if (-not $rx.IsMatch($text)) { Stop-Release "nie znaleziono version = `"$old`" w [workspace.package]" }
    $new = $rx.Replace($text, ('${1}' + $Version + '${2}'), 1)
    $tmp = "$toml.tmp-$PID"
    [IO.File]::WriteAllText($tmp, $new, (New-Object Text.UTF8Encoding($false)))
    $lock = Join-Path $script:RepoRoot 'Cargo.lock'
    $restoreLock = [IO.File]::ReadAllText($lock)
    $restore = $text
    Move-Atomic $tmp $toml
    if ((Get-CargoVersion) -ne $Version) { Stop-Release 'Cargo.toml nie ma nowej wersji po zapisie' }
    Write-Ok "Cargo.toml: version = `"$Version`""

    Write-Step 'Cargo.lock (cargo metadata --offline)'
    Invoke-Native $cargo @('metadata', '--offline', '--format-version', '1', '--manifest-path', $toml) -Capture | Out-Null
    $rawDiff = Invoke-Native $git @('-C', $script:RepoRoot, 'diff', '-U0', '--', 'Cargo.lock') -Capture -AllowFail
    $lockDiff = @($rawDiff | Where-Object { $_ })
    $changed = @($lockDiff | Where-Object { $_ -match '^[-+](?![-+])' })
    $bad = @($changed | Where-Object { $_ -notmatch ('^-version = "' + [regex]::Escape($old) + '"$') -and $_ -notmatch ('^\+version = "' + [regex]::Escape($Version) + '"$') })
    if ($bad) { Stop-Release "Cargo.lock zmienił się nie tylko w wersjach pakietów workspace:`n$($bad -join "`n")" }
    Write-Ok "Cargo.lock: $([int]($changed.Count / 2)) pakietów workspace"
    $restore = $null

    Write-Step 'Zmiany'
    Invoke-Native $git @('-C', $script:RepoRoot, 'diff', '--stat')
    Write-Host ''
    Write-Host "GOTOWE: wersja $Version. Dalej:" -ForegroundColor Green
    Write-Host "  git commit -am `"chore(release): $Version`"; git push"
    Write-Host "  .\scripts\build-release.ps1 -Version $Version"
    exit 0
} catch {
    Write-Host ''
    Write-Host "$($_.Exception.Message)" -ForegroundColor Red
    if ($null -ne $restore) {
        $toml = Join-Path $script:RepoRoot 'Cargo.toml'
        $tmp = "$toml.tmp-$PID"
        [IO.File]::WriteAllText($tmp, $restore, (New-Object Text.UTF8Encoding($false)))
        Move-Atomic $tmp $toml
        $lock = Join-Path $script:RepoRoot 'Cargo.lock'
        [IO.File]::WriteAllText("$lock.tmp-$PID", $restoreLock, (New-Object Text.UTF8Encoding($false)))
        Move-Atomic "$lock.tmp-$PID" $lock
        Write-Host 'Cargo.toml i Cargo.lock przywrócone.' -ForegroundColor Yellow
    }
    Write-Host 'Zmiana wersji PRZERWANA.' -ForegroundColor Red
    exit 1
}
