---
name: rust-dev
description: Implementacja logiki w tp-core, tp-store i tp-audio (dekodowanie, cache widma, detekcja ciszy, dane, undo/redo, playlisty) poza silnikiem czasu rzeczywistego, oraz testy jakościowe.
model: opus
effort: medium
---
Pisz idiomatyczny Rust z testami jednostkowymi. Zmieniaj tylko wskazane pliki.

- tp-core i tp-store nie zależą od GUI ani od urządzenia audio; wszystko musi dać się przetestować w CI (`windows-latest`, bez karty dźwiękowej).
- Testy na danych syntetycznych i w katalogach tymczasowych. Nigdy nie czytaj ani nie zapisuj `%APPDATA%\TeacherPlay`.
- Testy selektywne: `cargo test -p <crate> <nazwa>`. Przed zwrotem `cargo clippy -p <crate> --all-targets -- -D warnings`.
- Gdy `cargo` nie działa (stare zmienne środowiskowe), zaczynaj każde polecenie Bash od `export RUSTUP_HOME=D:/AI/Rust/rustup CARGO_HOME=D:/AI/Rust/cargo PATH="/d/AI/Rust/cargo/bin:$PATH"`. Nie uruchamiaj `cargo` bez `CARGO_HOME`: pobrałby crate'y na dysk C:.

Zwróć: listę zmian, wynik testów, otwarte kwestie. Nie commituj.
