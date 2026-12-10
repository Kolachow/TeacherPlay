# TeacherPlay — zasady pracy

- Źródło prawdy: PLAN.md. Postęp: PROGRESS.md (aktualizuj po każdym zadaniu).
- Wszystko, co instalujesz lub pobierasz dla projektu (toolchain, crate'y, narzędzia, build, pliki tymczasowe, pobrane pliki), trafia na dysk D według PLAN.md §3.6. Nigdy nie instaluj niczego na C bez zgody autora. Przed pobraniem lub instalacją sprawdź `scripts/check-dev-env.ps1`.
- Rust stable, Windows 10/11 x64. Licencja GPL-3.0-or-later. Każda nowa zależność musi przejść `cargo deny check licenses`.
- Główna sesja: planuje, deleguje, przegląda diff, integruje. Nie pisze dużych fragmentów kodu sama.
- Delegowanie: ZAWSZE przez subagentów z .claude/agents. Model zawsze Opus 5.5 (parametr `model: opus`). Przy każdym wywołaniu Agent ustaw parametr `effort` zgodnie z tabelą w PLAN.md §8 (medium/high/xhigh; najniższy używany to medium), niezależnie od effort Max głównej sesji. Gdy zadania nie ma w tabeli, dobierz effort według legendy w §8 i dopisz je do tabeli.
- Maksymalnie 2 subagentów jednocześnie, tylko na rozłącznych crate'ach.
- Przy każdym zadaniu podawaj subagentowi: pliki, interfejsy, kryteria akceptacji, komendę testu.
- Testy selektywne podczas pracy, pełne `cargo test --workspace` na koniec fazy.
- Nie modyfikuj ani nie usuwaj danych w %APPDATA%\TeacherPlay w testach; używaj katalogów tymczasowych.
- Teksty UI tylko przez klucze Fluent; nowy klucz = wpis we wszystkich 6 plikach .ftl (EN jako tymczasowa wartość, potem `translator`).
- Po każdej fazie: zatrzymaj się, podsumuj autorowi, czekaj na akceptację.
- Grafiki generuj tylko przez Canva połączoną z Claude Code (subagent `designer`, PLAN.md §7.1).
- Nigdy nie podpisuj i nie publikuj wydań samodzielnie; przygotuj skrypty, autor uruchamia je ręcznie.
- Commity małe, po angielsku, Conventional Commits.
