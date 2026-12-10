<#
.SYNOPSIS
    Przygotowanie testu „deinstalacja bez śladu” w Windows Sandbox (uruchamia autor na
    swoim komputerze; niczego nie instaluje ani nie zmienia w systemie).

.DESCRIPTION
    Tworzy D:\DevCache\sandbox\ z podkatalogami:
      scripts\  kopia scripts\sandbox\ (TpSnapshot.psm1, run-in-sandbox.ps1);
      in\       setup.exe (kopia instalatora), tone.wav (plik do biblioteki), scenarios.txt;
      out\      wyniki z piaskownicy (raport-*.txt, logi, DONE.txt).
    oraz D:\DevCache\sandbox\TeacherPlay-uninstall.wsb. Sam Sandbox uruchamia autor
    (dwuklik na .wsb). Windows Sandbox musi być włączony – instrukcja w PROGRESS.md.

.PARAMETER Installer
    Instalator do testu. Domyślnie najnowszy D:\DevCache\release\*\TeacherPlay-*-setup.exe,
    a gdy go nie ma – D:\DevCache\installer\TeacherPlay-*-setup.exe.

.PARAMETER Scenarios
    Wybrane warianty (domyślnie wszystkie): peruser, allusers, peruser-keepaudio,
    peruser-keepconfig, peruser-keepboth, allusers-keepaudio.

.EXAMPLE
    .\scripts\sandbox\prepare-sandbox.ps1
    .\scripts\sandbox\prepare-sandbox.ps1 -Scenarios peruser,peruser-keepaudio
#>
[CmdletBinding()]
param(
    [string]$Installer,
    [string[]]$Scenarios,
    [string]$Root = 'D:\DevCache\sandbox',
    [switch]$Start
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
$repo = Split-Path -Parent (Split-Path -Parent $PSScriptRoot)

if (-not $Root.StartsWith('D:\', [StringComparison]::OrdinalIgnoreCase)) { throw "Katalog musi leżeć na D (PLAN.md §3.6): $Root" }
if (-not $Installer) {
    $Installer = @(Get-ChildItem 'D:\DevCache\release\*\TeacherPlay-*-setup.exe', 'D:\DevCache\installer\TeacherPlay-*-setup.exe' -ErrorAction SilentlyContinue |
            Sort-Object LastWriteTime -Descending | Select-Object -First 1 -ExpandProperty FullName)
    if (-not $Installer) { throw 'Brak instalatora – zbuduj go (scripts\build-release.ps1) albo podaj -Installer.' }
}
if (-not (Test-Path -LiteralPath $Installer)) { throw "Brak pliku: $Installer" }

foreach ($d in 'scripts', 'in', 'out') { New-Item -ItemType Directory -Force (Join-Path $Root $d) | Out-Null }
Get-ChildItem (Join-Path $Root 'scripts'), (Join-Path $Root 'in') -File | Remove-Item -Force
Copy-Item (Join-Path $PSScriptRoot 'TpSnapshot.psm1'), (Join-Path $PSScriptRoot 'run-in-sandbox.ps1') (Join-Path $Root 'scripts')
Copy-Item -LiteralPath $Installer (Join-Path $Root 'in\setup.exe')
Copy-Item (Join-Path $repo 'crates\tp-audio\tests\fixtures\tone.wav') (Join-Path $Root 'in\tone.wav')
if ($Scenarios) { Set-Content (Join-Path $Root 'in\scenarios.txt') ($Scenarios -join "`r`n") -Encoding ASCII }
$wsb = Join-Path $Root 'TeacherPlay-uninstall.wsb'
Copy-Item (Join-Path $PSScriptRoot 'TeacherPlay-uninstall.wsb') $wsb -Force
if ($Root -ne 'D:\DevCache\sandbox') {
    (Get-Content $wsb -Raw).Replace('D:\DevCache\sandbox', $Root) | Set-Content $wsb -Encoding UTF8
}

$ver = "$((Get-Item -LiteralPath $Installer).VersionInfo.ProductVersion)".Trim() # Inno dopełnia spacjami
Write-Host "Instalator: $Installer ($ver)"
Write-Host "Warianty: $(if ($Scenarios) { $Scenarios -join ', ' } else { 'wszystkie' })"
Write-Host "Gotowe: $wsb"
$sandboxExe = Join-Path $env:windir 'System32\WindowsSandbox.exe'
if (-not (Test-Path $sandboxExe)) {
    Write-Warning 'Windows Sandbox nie jest włączony (brak WindowsSandbox.exe) – instrukcja w PROGRESS.md („Test deinstalacji w Windows Sandbox”).'
} elseif ($Start) {
    Start-Process $wsb
} else {
    Write-Host 'Uruchom: dwuklik na pliku .wsb (albo ten skrypt z -Start). Wynik: out\raport-*.txt, koniec = out\DONE.txt.'
}
