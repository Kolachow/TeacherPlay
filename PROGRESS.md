# Postęp
- [x] Przygotowanie środowiska (2026-12-03)
- [ ] Faza 0 – Szkielet
- [ ] Faza 1 – Audio
- [ ] Faza 2 – Dane
- [ ] Faza 3 – Interfejs
- [ ] Faza 4 – Wygląd i języki
- [ ] Faza 5 – Aktualizacje
- [ ] Faza 6 – Instalator
- [ ] Faza 7 – Jakość
- [ ] Faza 8 – Wydanie 1.0

Następny krok: Faza 0 (szkielet), dopiero na wyraźne polecenie autora.

---

## Przygotowanie środowiska (2026-12-03)

### Narzędzia na komputerze autora

| Narzędzie | Wersja | Uwagi |
|---|---|---|
| Rust (rustup) | 1.100.1 stable, rustup 1.29.3 | `x86_64-pc-windows-msvc`, clippy, rustfmt. Zainstalowany przez winget (`Rustlang.Rustup`), 2026-12-03 przeniesiony za zgodą autora z C: do `D:\AI\Rust` (na C: zwolnione 2,27 GB): `RUSTUP_HOME` = `D:\AI\Rust\rustup`, `CARGO_HOME` = `D:\AI\Rust\cargo`, w PATH `D:\AI\Rust\cargo\bin`. Kopia poprzedniego PATH i wpisu deinstalatora: `D:\AI\Rust\_backup\`. |
| VS Build Tools 2026 | MSVC 14.51, Windows SDK 10.0.26100 | Było. Linkowanie sprawdzone (debug i release). `signtool` jest w SDK. |
| Git | 2.56 | Było. |
| GitHub CLI | 2.103 | Było. Zalogowane jako `Kolachow` (zakresy `repo`, `workflow`). |
| cargo-deny | 0.22.3 | `cargo install cargo-deny --locked` (w `D:\AI\Rust\cargo\bin`). |
| Inno Setup 6 | brak | Potrzebny dopiero w Fazie 6: `winget install --id JRSoftware.InnoSetup -e --source winget --location "D:\AI\Inno Setup 6"` (6.7.3). |
| LLVM/libclang | niepotrzebny | Decyzja autora: Signalsmith bez bindgen (niżej). |

- Repozytorium: https://github.com/Kolachow/TeacherPlay (publiczne, GPL-3.0, gałąź `main`).
- Zasada autora (2026-12-03): wszystko, co instalujemy i pobieramy dla projektu, trafia na dysk D: (szczegóły w `CLAUDE.md`, sekcja „Środowisko”).
- Smoke build całego stosu (poza crate'em `signalsmith-stretch`): czysty build debug ok. 60 s; `cargo deny check licenses` przechodzi z polityką niżej.

### Decyzje autora (2026-12-03, wpisane też do PLAN.md §2, §3.1, §3.4)
1. **Zmiana tempa:** kod C++ Signalsmith Stretch (MIT) w repozytorium, kompilowany przez `cc`/MSVC, z własnym wiązaniem FFI. Bez crate'a `signalsmith-stretch` (jego build.rs zawsze uruchamia bindgen, który wymaga libclang). Prototyp: pliki `src/wrapper.cpp` + `signalsmith-stretch/` + `signalsmith-linear/` z crate'a 0.1.3 (wszystko MIT), `cc::Build::new().cpp(true).std("c++14")`, ręczne `unsafe extern "C"` dla `wrapper.h`. Wynik: 1 s sinusa 440 Hz przy tempie 0,5× daje 2 s, wysokość 439 Hz, opóźnienie 2646 próbek (wejście i wyjście).
2. **Fonty:** zostają domyślne fonty egui. `deny.toml` dostaje wyjątek tylko dla `epaint_default_fonts` (OFL-1.1, Ubuntu-font-1.0).

### Zweryfikowany stos (crates.io, 2026-12-03)

| Crate | Wersja | Licencja | Uwagi |
|---|---|---|---|
| eframe | 0.38 | MIT OR Apache-2.0 | W 0.38 domyślny renderer to wgpu, więc `default-features = false` + `glow`, `default_fonts`, `accesskit`, `clipboard`. Sprawdzone: wgpu nie ma w drzewie. MSRV 1.95. |
| egui | 0.38 | MIT OR Apache-2.0 | Ta sama wersja co eframe (albo przez `eframe::egui`). |
| egui_extras | 0.38 | MIT OR Apache-2.0 | Funkcja `svg` (resvg/usvg 0.50, tiny-skia BSD-3-Clause) do ikon SVG. |
| epaint_default_fonts (pośrednio) | 0.38 | (MIT OR Apache-2.0) AND OFL-1.1 AND Ubuntu-font-1.0 | Wyjątek w `deny.toml` (decyzja 2). |
| symphonia | 0.6 (0.6.1) | MPL-2.0 | Domyślne funkcje + `mp3`, `aac`, `isomp4` (te trzy nie są domyślne). Domyślne zostają: id3v2 i adpcm. Bez WMA i wideo (te przez Media Foundation). |
| windows | 0.62 | MIT OR Apache-2.0 | Nie 0.101: 0.62 jest już w cpal i accesskit_windows, więc bez drugiej kopii. Ma MF Source Reader, WinVerifyTrust, MoveFileExW, SHChangeNotify. |
| cpal | 0.18 | Apache-2.0 | WASAPI bez dodatkowych funkcji. Nie włączać asio ani jack. |
| Signalsmith Stretch (C++) | pliki z crate'a 0.1.3 lub upstream | MIT | Kod w repo, `cc` + MSVC, ręczne FFI (decyzja 1). Wersję upstream ustalić w Fazie 1. |
| cc (build) | 1.12 | MIT OR Apache-2.0 | Kompilacja C++ Signalsmith. |
| rubato | 5.1 | MIT OR Apache-2.0 | Nowe API v5: `rubato::Fft::<f32>::new(sr_in, sr_out, chunk, ch, FixedSync::Input)` zamiast `FftFixedIn`. |
| rusqlite | 0.43 | MIT | `bundled` = SQLite 3.54.1 (cc/MSVC). MSRV 1.89. |
| serde, serde_json | 1 | MIT OR Apache-2.0 | `derive`. Opcjonalnie `preserve_order` dla stabilnych `.tpplaylist`. |
| fluent-bundle | 0.16 | Apache-2.0 OR MIT | Parasol `fluent` 0.17 niepotrzebny. |
| unic-langid | 0.9 | MIT OR Apache-2.0 | Identyfikatory języków. |
| ureq | 3.5 | MIT OR Apache-2.0 | rustls + ring (bez aws-lc, bez cmake/nasm). rustls 0.23 pośrednio, nie dodawać bezpośrednio. |
| zip | 9.9 | MIT | `default-features = false`, tylko `deflate` (bez zstd/lzma/bzip2/aes). |
| sha2 | 0.11 | MIT OR Apache-2.0 | API digest 0.11 różni się od 0.10. |
| ico | 0.6 | MIT | Do składania app.ico (narzędzie, nie aplikacja). |
| tempfile | 3.27 | MIT OR Apache-2.0 | Tylko dev-dependency. |

Najwyższe MSRV w drzewie: 1.95 (egui/eframe). Licencje: 272 pakiety dla `x86_64-pc-windows-msvc`, wszystkie zgodne z GPL poza wyjątkiem z decyzji 2.

### `[workspace.dependencies]` dla Fazy 0
```toml
[workspace.package]
edition = "2024"
rust-version = "1.95"
license = "GPL-3.0-or-later"

[workspace.dependencies]
# GUI: renderer glow; wgpu wyłączone przez default-features = false
eframe = { version = "0.38", default-features = false, features = ["glow", "default_fonts", "accesskit", "clipboard"] }
egui = "0.38"
egui_extras = { version = "0.38", features = ["svg"] }

# Audio
symphonia = { version = "0.6", features = ["mp3", "aac", "isomp4"] }
cpal = "0.18"
rubato = "5.1"
cc = "1.12" # build-dependency tp-audio: C++ Signalsmith Stretch, bez bindgen/LLVM

# Windows API: 0.62 = ta sama wersja co w cpal i accesskit_windows
windows = { version = "0.62", features = [
    "Win32_Foundation",
    "Win32_Media_MediaFoundation",
    "Win32_System_Com",
    "Win32_System_Com_StructuredStorage",
    "Win32_System_Variant",
    "Win32_Security_WinTrust",
    "Win32_Security_Cryptography",
    "Win32_Storage_FileSystem",
    "Win32_UI_Shell",
] }

# Dane
rusqlite = { version = "0.43", features = ["bundled"] }
serde = { version = "1", features = ["derive"] }
serde_json = "1"
zip = { version = "9.9", default-features = false, features = ["deflate"] }
sha2 = "0.11"

# i18n
fluent-bundle = "0.16"
unic-langid = "0.9"

# Aktualizacje: rustls + ring, bez aws-lc
ureq = { version = "3.5", default-features = false, features = ["rustls", "gzip"] }

# Narzędzia i testy
ico = "0.6"
tempfile = "3.27"
```

### Polityka licencji do `deny.toml` (sprawdzona: `cargo deny check licenses` → licenses ok)
```toml
[graph]
targets = ["x86_64-pc-windows-msvc"]

[licenses]
allow = [
    "MIT", "Apache-2.0", "MPL-2.0",
    "BSD-2-Clause", "BSD-3-Clause", "ISC", "Zlib", "Unicode-3.0",
    "BSL-1.0", "CC0-1.0", "0BSD", "Unlicense", "CDLA-Permissive-2.0",
    "GPL-3.0-or-later",
]
confidence-threshold = 0.93
exceptions = [
    # dane fontów egui (decyzja autora 2026-12-03)
    { allow = ["OFL-1.1", "Ubuntu-font-1.0"], crate = "epaint_default_fonts" },
]
```

### Uwagi dla Fazy 0 i 1
- CI: `EmbarkStudios/cargo-deny-action` to akcja Dockerowa i nie działa na runnerze Windows. Uruchom ją w osobnym jobie `ubuntu-latest` (graf dla Windows zapewnia `[graph] targets`) albo zainstaluj cargo-deny na `windows-latest` (np. `taiki-e/install-action`).
- Runner `windows-latest` (wg runner-images): Rust 1.100.0, LLVM 20.1.8, CMake, Inno Setup 6.7.1. Nie ma cargo-deny, urządzenia audio ani OpenGL 2+. Obecność Media Foundation niepotwierdzona. Testy w CI nie otwierają okna eframe ani strumienia cpal, a testy WMA i wideo przez Media Foundation mają `#[ignore]` albo warunek na zmienną środowiskową.
- `windows` 0.62: do seeka i odczytu długości w Source Readerze (`SetCurrentPosition` z `PROPVARIANT`, `GetPresentationAttribute`) potrzebne są `Win32_System_Com_StructuredStorage` i `Win32_System_Variant` (już w bloku wyżej).
- Pliki C++ Signalsmith dołączaj razem z ich plikami LICENSE (MIT).
