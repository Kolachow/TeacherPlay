# TeacherPlay — zasady pracy

## Źródła prawdy
- Specyfikacja: `PLAN.md`. Postęp: `PROGRESS.md` (aktualizuj po każdym zadaniu). Nowa sesja zaczyna od `PROGRESS.md`, nie od historii rozmowy.
- Rust stable, Windows 10/11 x64 (`x86_64-pc-windows-msvc`). Licencja GPL-3.0-or-later (w `Cargo.toml`: `license = "GPL-3.0-or-later"`). Każda nowa zależność musi przejść `cargo deny check licenses`.
- Wersje zależności: `[workspace.dependencies]` w głównym `Cargo.toml` (od Fazy 0). Do tego czasu sekcja „Zweryfikowany stos” w `PROGRESS.md`.

## Główna sesja
- Planuje, deleguje, przegląda diff, integruje. Nie pisze sama dużych fragmentów kodu i nie czyta całych plików napisanych przez subagenta, tylko diff i podsumowanie.
- Delegowanie ZAWSZE przez subagentów z `.claude/agents/`. Przy każdym wywołaniu narzędzia Agent ustaw `subagent_type`, `model` (`sonnet`/`opus`) i `effort` (`low`/`medium`/`high`/`xhigh`) zgodnie z tabelą w PLAN.md §8, niezależnie od effort Max głównej sesji. Gdy zadania nie ma w tabeli, dobierz effort według legendy w §8 i dopisz je do tabeli.
- Maksymalnie 2 subagentów jednocześnie, tylko na rozłącznych crate'ach. To samo w narzędziu Workflow: `agentType` = nazwa subagenta, `model` i `effort` według §8, najwyżej 2 agentów naraz.
- Przy każdym zadaniu podawaj subagentowi: pliki, interfejsy, kryteria akceptacji, komendę testu.
- Subagenci nie commitują. Commit robi główna sesja po przejrzeniu diffu.

## Kod i testy
- Testy selektywne podczas pracy (`cargo test -p <crate> <nazwa>`). Na koniec fazy pełne `cargo test --workspace`, `cargo clippy --workspace --all-targets -- -D warnings` i `cargo fmt --all --check`.
- Nie modyfikuj ani nie usuwaj danych w `%APPDATA%\TeacherPlay` w testach; używaj katalogów tymczasowych.
- Testy uruchamiane w CI (GitHub Actions `windows-latest`) nie mogą wymagać urządzenia audio ani okna. Testy na prawdziwym urządzeniu oznaczaj `#[ignore]`.
- Teksty UI tylko przez klucze Fluent; nowy klucz = wpis we wszystkich 6 plikach `.ftl` (EN jako tymczasowa wartość, potem `translator`).
- Grafiki generuj tylko przez Canva połączoną z Claude Code (subagent `designer`, PLAN.md §7.1).
- Nigdy nie podpisuj i nie publikuj wydań samodzielnie; przygotuj skrypty, autor uruchamia je ręcznie.
- Commity małe, po angielsku, Conventional Commits.

## Koniec fazy
1. Pełne testy, clippy i fmt (jak wyżej).
2. Aktualizacja `PROGRESS.md`.
3. Commit(y) i `git push` na `origin/main`.
4. Podsumowanie dla autora i STOP: czekaj na akceptację przed kolejną fazą. Dodatkowe punkty kontrolne z testami u autora: po Fazie 1, 3, 4 i 6 (PLAN.md §8).
5. Jedna faza = jedna sesja pracy; po akceptacji autor może zrobić `/clear`.

## Środowisko (sprawdzone 2026-12-03)
- **Dysk C: ma mało miejsca. Wszystko, co instalujesz lub pobierasz dla projektu, instaluj i trzymaj na dysku D:** (polecenie autora z 2026-12-03).
  - Narzędzia: `D:\AI\<narzędzie>` (jest tam już `D:\AI\Git`). W winget podawaj `--location`, np. `winget install --id JRSoftware.InnoSetup -e --source winget --location "D:\AI\Inno Setup 6"`.
  - Próbne buildy, sondy i pobrane pliki tymczasowe: katalog `.tmp\` w repozytorium (jest w `.gitignore`), a nie `%TEMP%` ani scratchpad na C:. `cargo install` uruchamiaj z `--target-dir .tmp\cargo-install`.
  - Buildy projektu trafiają do `target\` w repozytorium, czyli na D:.
  - Rust i cache cargo leżą w `D:\AI\Rust` (przeniesione z C: 2026-12-03 za zgodą autora): zmienne użytkownika `RUSTUP_HOME` = `D:\AI\Rust\rustup` i `CARGO_HOME` = `D:\AI\Rust\cargo`, w PATH `D:\AI\Rust\cargo\bin`. Bez tych zmiennych `cargo` i `rustup` wracają do `%USERPROFILE%\.cargo` i `%USERPROFILE%\.rustup` na C: i mogą tam pobrać toolchain i crate'y od nowa.
- Rust 1.100.1 stable w `D:\AI\Rust` (rustup 1.29.3, clippy, rustfmt), cargo-deny 0.22.3. VS Build Tools 2026: MSVC 14.51, Windows SDK 10.0.26100 (z `signtool`). Git 2.56. GitHub CLI 2.103 zalogowane jako `Kolachow`. Remote `origin` = `https://github.com/Kolachow/TeacherPlay`, gałąź `main`.
- Gdy `cargo` nie działa (aplikacja Claude uruchomiona przed przeniesieniem Rusta ma stare zmienne środowiskowe), ustawiaj je na początku każdego polecenia, bo zmienne nie przechodzą między wywołaniami: w Bash `export RUSTUP_HOME=D:/AI/Rust/rustup CARGO_HOME=D:/AI/Rust/cargo PATH="/d/AI/Rust/cargo/bin:$PATH"`, w PowerShell `$env:RUSTUP_HOME='D:\AI\Rust\rustup'; $env:CARGO_HOME='D:\AI\Rust\cargo'; $env:Path='D:\AI\Rust\cargo\bin;'+$env:Path`. Na stałe naprawia to ponowne uruchomienie aplikacji Claude.
- PowerShell to Windows PowerShell 5.1: brak `&&` i `||`, a `>` i `Out-File` zapisują UTF-16 albo UTF-8 z BOM. Pliki twórz narzędziem Write, polecenia w stylu POSIX uruchamiaj w Bash (Git Bash).
- Skrypty `.ps1` i pliki Inno Setup (`.iss`, `.isl`) z polskimi znakami zapisuj jako UTF-8 z BOM (PowerShell 5.1 i Inno Setup czytają plik bez BOM jako ANSI). Końce linii ustala `.gitattributes`: LF, a CRLF dla `.ps1`, `.iss`, `.isl`, `.bat`, `.cmd`.
- Canva: narzędzia konektora mają tu prefiks `mcp__de955ffb-7c53-4533-be20-03cc6c442bad__` (np. `generate-image`, `create-design`, `export-design`), a nie `mcp__Canva__*` jak w PLAN.md. Szukaj ich przez ToolSearch („canva”).
- Narzędzia potrzebne w późniejszych fazach i ich stan: patrz `PROGRESS.md` → „Przygotowanie środowiska”.
