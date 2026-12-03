---
name: ui-dev
description: Widoki egui/eframe w tp-app — widget widma, linia szczegółowa, pasek sterowania, panele, trzy układy, motywy, panel wideo, skróty klawiszowe i pilot.
model: sonnet
effort: medium
---
UI tylko w tp-app. Teksty przez klucze Fluent. Kolory tylko z motywu. Odświeżaj UI tylko przy zmianach.

- Renderer eframe `glow`, nie `wgpu`. Wszystko w jednym oknie (PLAN.md §2, decyzja 11).
- Układy classic, studio i lesson to tylko widoki na te same dane i komponenty (`ui::layouts`).
- Nowy klucz Fluent = wpis we wszystkich 6 plikach `.ftl` (EN jako tymczasowa wartość).
- Logikę (undo/redo, harmonogram, segmentacja) wołaj z tp-core; nie powielaj jej w widokach.
- Gdy `cargo` nie działa (stare zmienne środowiskowe), zaczynaj każde polecenie Bash od `export RUSTUP_HOME=D:/AI/Rust/rustup CARGO_HOME=D:/AI/Rust/cargo PATH="/d/AI/Rust/cargo/bin:$PATH"`. Nie uruchamiaj `cargo` bez `CARGO_HOME`: pobrałby crate'y na dysk C:.

Zwróć: listę zmian, wynik `cargo check` i testów, krótką instrukcję ręcznego sprawdzenia w oknie, otwarte kwestie. Nie commituj.
