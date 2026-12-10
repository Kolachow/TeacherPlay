# Ustawia środowisko deweloperskie TeacherPlay na dysku D (PLAN.md §3.6).
# Użycie: . .\scripts\dev-env.ps1   (tylko bieżąca sesja, nic systemowego)
# Toolchain Rust jest już zainstalowany w D:\AI\Rust (istniejąca instalacja autora).
$env:RUSTUP_HOME      = 'D:\AI\Rust\rustup'
$env:CARGO_HOME       = 'D:\AI\Rust\cargo'
$env:CARGO_TARGET_DIR = 'D:\DevCache\cargo-target'
$env:TEMP             = 'D:\DevCache\temp'
$env:TMP              = 'D:\DevCache\temp'
foreach ($d in $env:CARGO_TARGET_DIR, $env:TEMP, 'D:\DevCache\downloads') {
    New-Item -ItemType Directory -Force $d | Out-Null
}
if (($env:Path -split ';') -notcontains "$env:CARGO_HOME\bin") { $env:Path = "$env:CARGO_HOME\bin;$env:Path" }
