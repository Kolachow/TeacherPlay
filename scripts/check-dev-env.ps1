# Sprawdza, że środowisko budowy jest na dysku D. Kończy się błędem, jeśli nie.
. "$PSScriptRoot\dev-env.ps1"
$bad = @()
foreach ($n in 'RUSTUP_HOME','CARGO_HOME','CARGO_TARGET_DIR','TEMP','TMP') {
    $v = [Environment]::GetEnvironmentVariable($n)
    if (-not $v -or -not $v.StartsWith('D:\', 'OrdinalIgnoreCase')) { $bad += "$n=$v" }
}
$home_ = (& rustup show home) 2>$null
if ($home_ -and -not $home_.StartsWith('D:\', 'OrdinalIgnoreCase')) { $bad += "rustup home=$home_" }
foreach ($t in 'cargo','rustc','cargo-deny') {
    $c = Get-Command $t -ErrorAction SilentlyContinue
    if (-not $c) { $bad += "brak narzędzia: $t" }
    elseif (-not $c.Source.StartsWith('D:\', 'OrdinalIgnoreCase')) { $bad += "$t poza D: $($c.Source)" }
}
if ($bad) { Write-Error ("Środowisko NIE jest na D:`n" + ($bad -join "`n")); exit 1 }
Write-Host 'OK: środowisko deweloperskie na dysku D.'
