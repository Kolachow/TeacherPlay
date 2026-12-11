# Sprawdza, czy testy nie zostawiają plików ani katalogów tymczasowych.
# Uruchamia `cargo test --workspace` z osobnym, pustym TEMP/TMP
# (D:\DevCache\temp\leakcheck-<losowe>) i kończy się błędem, gdy po testach
# coś w nim zostanie albo gdy testy nie przejdą.
# Użycie (z korzenia repozytorium):
#   powershell -ExecutionPolicy Bypass -File .\scripts\check-temp-leaks.ps1
#   powershell -ExecutionPolicy Bypass -File .\scripts\check-temp-leaks.ps1 -p tp-store
# Dodatkowe argumenty trafiają do `cargo test` (domyślnie `--workspace`).
# Przy czystym wyniku katalog kontrolny jest usuwany; przy wycieku zostaje do analizy.
$ErrorActionPreference = 'Stop'
$repo = Split-Path -Parent $PSScriptRoot
. (Join-Path $PSScriptRoot 'dev-env.ps1')

[string[]]$cargoArgs = if ($args.Count -gt 0) { @($args) } else { @('--workspace') }
$baseTemp = $env:TEMP
$check = Join-Path $baseTemp ('leakcheck-' + [IO.Path]::GetRandomFileName().Replace('.', ''))
New-Item -ItemType Directory -Path $check | Out-Null
Write-Host "Kontrolny TEMP: $check"

$oldTemp, $oldTmp = $env:TEMP, $env:TMP
$env:TEMP = $check
$env:TMP = $check
Push-Location $repo
try {
    & cargo test @cargoArgs
    $testExit = $LASTEXITCODE
} finally {
    Pop-Location
    $env:TEMP, $env:TMP = $oldTemp, $oldTmp
}

$left = @(Get-ChildItem -LiteralPath $check -Force)
if ($left.Count -gt 0) {
    Write-Host "BŁĄD: testy zostawiły $($left.Count) wpis(ów) w $check :" -ForegroundColor Red
    foreach ($e in $left) {
        $inside = @(Get-ChildItem -LiteralPath $e.FullName -Force -Recurse -ErrorAction SilentlyContinue |
            Select-Object -First 8 | ForEach-Object Name) -join ', '
        Write-Host ("  {0}  [{1}]" -f $e.Name, $inside)
    }
    exit 1
}
Remove-Item -LiteralPath $check -Force
if ($testExit -ne 0) {
    Write-Host "BŁĄD: cargo test zakończył się kodem $testExit." -ForegroundColor Red
    exit $testExit
}
Write-Host 'OK: testy nie zostawiły nic w katalogu tymczasowym.' -ForegroundColor Green
