# TeacherPlay — plan budowy dla Claude Code

> Ten dokument jest instrukcją dla Claude Code (Opus 5.5). Wklej go do pustego repozytorium jako `PLAN.md`, a sekcję „CLAUDE.md” i „Definicje subagentów” zapisz jako osobne pliki (patrz §11). Następnie powiedz Claude Code: *„Realizuj PLAN.md od Fazy 0. Po każdej fazie zatrzymaj się i pokaż mi wynik.”*

---

## 1. Cel produktu

TeacherPlay to lekki program na Windows 10/11 (x64) dla nauczycieli języków obcych do odtwarzania nagrań lekcyjnych. Program:

- analizuje ścieżkę dźwiękową i wykrywa **pauzy** (cisza) oraz **fragmenty z dźwiękiem**,
- pokazuje je na widmie (waveform) na całą szerokość okna, w dwóch kolorach, z możliwością przybliżania,
- pod widmem pokazuje długość każdej pauzy i każdego fragmentu,
- pozwala zmienić długość pauzy (kliknięcie w liczbę → wpisanie nowej wartości) albo ją pominąć (przycisk „×”),
- pozwala w trakcie trwania pauzy kliknąć „Pomiń pauzę”,
- pozwala przenieść **jeden** fragment (pauzę albo część z dźwiękiem) do linii szczegółowej poniżej i dodać w nim znaczniki z opisami,
- potrafi automatycznie podzielić nagranie na części zadania (po krótkich pauzach), a całą automatyczną zmianę można cofnąć jednym krokiem,
- zarządza listą plików i playlistami z własnymi kopiami modyfikacji,
- przywraca po uruchomieniu dokładnie ten stan, który był przy zamknięciu,
- aktualizuje się sam z GitHub, z możliwością powrotu do poprzedniej wersji.

Repozytorium: `github.com/Kolachow/TeacherPlay`, licencja **GPL-3.0-or-later** (wszystkie wybrane zależności są z nią zgodne, patrz §3.4).

---

## 2. Decyzje użytkownika (źródło prawdy)

| # | Temat | Decyzja |
|---|---|---|
| 1 | Formaty | Wyłącznie pliki dźwiękowe: MP3, WAV, OGG, FLAC, M4A/AAC, WMA. **Pliki wideo (MP4 i inne) nie są obsługiwane** (zmiana zakresu 9.12.2026). Próba dodania pliku wideo pokazuje komunikat „Obsługiwane są tylko pliki dźwiękowe” |
| 2 | Próg ciszy | Globalny suwak czułości (dB) + minimalna długość ciszy |
| 3 | Edycja pauzy | Pod widmem długość pauzy. Klik → wpisanie nowej wartości (pauza trwa tyle, ile wpisano: wydłużenie dokłada ciszę, skrócenie ją obcina). Przycisk „×” → pauza pomijana przy odtwarzaniu |
| 4 | Tempo | 0,25×–2,0×, krok 0,25×, bez zmiany wysokości dźwięku |
| 5 | Linia szczegółowa | Tylko jeden fragment naraz (pauza albo część z dźwiękiem), na całą szerokość, ze znacznikami i opisami. **Od wersji 1.1: wiele części z różnych nagrań w dowolnej kolejności – §13** |
| 6 | Cofanie | Undo/Redo (Ctrl+Z / Ctrl+Y) **oraz** przyciski graficzne |
| 7 | Playlisty | Każda playlista ma własną kopię modyfikacji. PPM na pliku → „Wyślij do playlisty…” kopiuje nagranie z modyfikacjami |
| 8 | Dane | `%APPDATA%\TeacherPlay`, import/eksport playlist |
| 9 | Pliki audio | Kopiowane do biblioteki programu |
| 10 | Sterowanie | Klawiatura, mysz, pilot prezentacyjny |
| 11 | Okna | Wszystko w jednym oknie, bez trybu na drugi monitor |
| 12 | Nazwa / licencja | TeacherPlay, konto Kolachow, GPL-3.0 (MIT tylko jeśli zależności wymuszą) |
| 13 | Podpis | Ręcznie, SimplySign na komputerze autora |
| 14 | Platforma | Windows 10 i 11, tylko x64 |
| 15 | Aktualizacje | W pełni automatyczne, baner „Zaktualizowano · Wróć do poprzedniej wersji · ×”, po powrocie mały tekst o nowej wersji przy każdym starcie |
| 16 | Instalator | Wybór: dla bieżącego użytkownika albo dla wszystkich |
| 17 | Deinstalacja | Osobna strona z dwoma pytaniami (oba domyślnie zaznaczone): usunąć skopiowane pliki dźwiękowe? usunąć konfigurację? Przy obu zaznaczonych: czysta deinstalacja bez żadnego śladu (§4.5) |
| — | Języki | PL, EN, ES, IT, FR, DE w programie i instalatorze, zmiana w locie |
| — | Wygląd | Tryb jasny/ciemny + motywy: rubinowy, szafirowy, szmaragdowy, ametystowy, cytrynowy, onyksowy |
| — | Układy | Układ autora + dwa dodatkowe do wyboru (§6) |
| 18 | Grafiki | Wszystkie potrzebne grafiki (logo, ikona, ikony przycisków, grafiki instalatora, baner README) generowane przez **Canva połączoną z Claude Code** (§7.1) |

### Ustalenia doprecyzowane (potwierdzone przez autora 3.12.2026)
- Znacznik = punkt w czasie + krótki opis (np. „Zadanie 2a”), opcjonalnie kolor. Znaczniki widać też jako cienkie kreski na głównym widmie.
- „Pomiń ścieżkę dźwiękową” = przeskok na początek następnego fragmentu z dźwiękiem (pomija bieżący fragment i pauzę po nim).
- Zmienione długości pauz są stosowane w czasie odtwarzania (plik źródłowy nie jest modyfikowany). Eksport zmodyfikowanego audio do pliku nie jest w zakresie v1.
- Pilot prezentacyjny wysyła standardowe klawisze (PageUp/PageDown, B lub `.`, F5/Shift+F5, Esc). Mapowanie jest konfigurowalne w ustawieniach.

---

## 3. Architektura techniczna

### 3.1 Stos (stan na grudzień 2026; Claude Code ma przed startem zweryfikować najnowsze wersje na crates.io)

| Obszar | Wybór | Licencja | Uzasadnienie |
|---|---|---|---|
| GUI | **egui + eframe** (renderer `wgpu` na DirectX 12 z FXC, zapas `glow`/OpenGL; zmiana z 10.12.2026 po próbie z pomiarem, PLAN §13 uwaga 8) | MIT/Apache-2.0 | Najmniejszy binarny i najmniejsze zużycie RAM, natywne rysowanie własnego widma, łatwe motywy w locie, jeden `.exe`. Slint byłby ładniejszy „z pudełka”, ale jego licencja (GPL/royalty-free/komercyjna) komplikuje sprawę, a rysowanie dużych widm jest tam trudniejsze. |
| Dekodowanie | **Symphonia 0.6** (MP3, WAV, OGG/Vorbis, FLAC, AAC/M4A) | MPL-2.0 | Czysty Rust, zgodny z GPL-3.0. |
| Dekodowanie WMA (+ awaryjnie wszystko inne) | **Windows Media Foundation** przez crate `windows` | MIT/Apache-2.0 | Wbudowany w Windows 10/11, zero dodatkowych DLL, brak FFmpeg. |
| Wyjście audio | **cpal** (WASAPI) | Apache-2.0 | Niskie opóźnienie, standard w Rust. |
| Zmiana tempa | **signalsmith-stretch** (binding Rust) | MIT | Wysoka jakość time-stretch bez zmiany wysokości. Plan B: własna implementacja WSOLA w module `dsp::stretch` (wystarczająca dla mowy). |
| Resampling | **rubato** | MIT | Do ujednolicenia częstotliwości próbkowania z urządzeniem. |
| Dane | **rusqlite** (feature `bundled`) | MIT | Jeden plik bazy, transakcje = brak utraty danych. |
| Serializacja | serde + serde_json | MIT/Apache | Import/eksport, snapshoty. |
| i18n | **fluent** (`fluent-bundle`) + pliki `.ftl` | MIT/Apache | Odmiana liczb (ważne w PL), zmiana w locie. |
| HTTP (aktualizacje) | **WinHTTP** (crate `windows`) | MIT/Apache | Decyzja autora 10.12.2026 zamiast ureq+rustls: systemowy TLS i proxy, brak własnej kryptografii, ok. 1,5 MB mniej. |
| Weryfikacja podpisu | `WinVerifyTrust` przez crate `windows` | — | Program instaluje tylko aktualizacje podpisane tym samym certyfikatem. |
| Instalator | **Inno Setup 6** | licencja Inno (wolno używać w projektach GPL) | Wbudowane tłumaczenia wszystkich 6 języków, wybór instalacji per-user / dla wszystkich, skrypty Pascal (limit 3 s na sprawdzenie GitHub). |

### 3.2 Struktura repozytorium (Cargo workspace)

```
TeacherPlay/
├─ CLAUDE.md
├─ PLAN.md
├─ .claude/agents/*.md            # definicje subagentów z effort (§11)
├─ crates/
│  ├─ tp-core/        # model danych, komendy undo/redo, detekcja ciszy, harmonogram odtwarzania (bez GUI, w pełni testowalny)
│  ├─ tp-audio/       # dekodowanie (Symphonia + Media Foundation), cache widma, silnik odtwarzania, time-stretch
│  ├─ tp-store/       # SQLite, biblioteka plików, migracje schematu, snapshoty, import/eksport
│  ├─ tp-i18n/        # Fluent + pliki locales/*.ftl
│  ├─ tp-update/      # sprawdzanie GitHub, pobieranie, weryfikacja, przełączanie wersji, rollback
│  ├─ tp-launcher/    # malutki TeacherPlay.exe (stała ścieżka skrótu)
│  └─ tp-app/         # eframe GUI: układy, motywy, widgety widma, skróty
├─ installer/
│  ├─ TeacherPlay.iss
│  └─ languages/      # dodatkowe komunikaty instalatora w 6 językach
├─ assets/
│  ├─ icons/          # ikony przycisków (SVG z Canva)
│  ├─ brand/          # logo, app.ico, grafiki instalatora, baner README
│  └─ canva-sources.md # link do każdego projektu w Canva + data eksportu
├─ scripts/
│  ├─ build-release.ps1   # cargo build --release + zebranie plików
│  ├─ sign.ps1            # podpis SimplySign (ręcznie u autora)
│  └─ publish.ps1         # gh release create + manifest
└─ .github/workflows/ci.yml   # testy, clippy, fmt, build (bez podpisu)
```

### 3.3 Kluczowe mechanizmy

**Detekcja ciszy (tp-core)**
- Przy imporcie plik jest dekodowany raz do mono f32, liczone są okna RMS co 10 ms i zapisywany cache (`peaks` na kilku poziomach zoomu + RMS) w bibliotece. Kolejne otwarcia nie dekodują pliku ponownie.
- Pauza = ciągłe okna poniżej progu dB, dłuższe niż „minimalna długość ciszy”. Fragment z dźwiękiem = wszystko pomiędzy.
- Zmiana suwaka przelicza tylko segmentację z cache (milisekundy), nie dekoduje pliku.

**Harmonogram odtwarzania (tp-core)**
- Modyfikacje (`PauseOverride { segment_id, length_ms | Skip }`) zamieniają oryginalną oś czasu w listę „odcinków odtwarzania”: fragment źródła, wstawiona cisza, pominięcie.
- Silnik odtwarzania czyta harmonogram, a nie surowy plik. Dzięki temu „Pomiń pauzę”, „Pomiń ścieżkę”, ±5/10/30 s i tempo działają spójnie.
- Przewijanie ±N s liczone jest w czasie harmonogramu (po modyfikacjach). W ustawieniach przełącznik: czas harmonogramu / czas oryginału.

**Undo/Redo (tp-core)**
- Wzorzec Command: każda zmiana (długość pauzy, pominięcie, znacznik, auto-podział, zmiana playlisty, wysłanie do playlisty) to komenda z `apply`/`revert`.
- Auto-podział to jedna komenda złożona, więc jedno Ctrl+Z cofa całość.
- Historia jest per playlista, zapisywana w bazie (przetrwa restart, limit 200 kroków).
- Przyciski ↶ ↷ w pasku narzędzi z podpowiedzią, co zostanie cofnięte.

**Automatyczny podział na części zadania**
- Przycisk „Wykryj części”: szuka krótkich pauz (np. 0,3–1,2 s, regulowane) oraz dłuższych pauz rozdzielających zadania, proponuje znaczniki „Część 1…N”. Podgląd przed zatwierdzeniem, zatwierdzenie = jedna komenda undo.

**Biblioteka i dane (tp-store)**
```
%APPDATA%\TeacherPlay\
├─ teacherplay.db            # SQLite (WAL)
├─ library\<sha256>.<ext>    # skopiowane pliki audio (deduplikacja po hashu)
├─ cache\<sha256>.peaks      # cache widma/RMS (można odtworzyć)
├─ snapshots\<wersja>\       # kopia bazy przed migracją do nowej wersji (rollback)
└─ logs\
```
Tabele: `media` (hash, nazwa oryginalna, długość, format), `playlist`, `playlist_item` (kopia modyfikacji, kolejność), `segment_override`, `marker`, `undo_log`, `settings`, `session_state`.

**Pełne przywracanie stanu**
- `session_state` zapisuje: układ, motyw, tryb, język, rozmiar/pozycję okna, otwartą playlistę, listę plików w lewym panelu, zaznaczony plik, pozycję odtwarzania, zoom i przewinięcie widma, fragment w linii szczegółowej, tempo, próg ciszy.
- Zapis: przy każdej zmianie z opóźnieniem 1 s oraz przy zamknięciu. Po starcie stan jest odtwarzany w całości (odtwarzanie jest wstrzymane w zapamiętanym miejscu).

**Import/eksport playlist**
- Plik `.tpplaylist` (ZIP): `playlist.json` + opcjonalnie pliki audio. Opcja „eksportuj z nagraniami” / „tylko modyfikacje”. Import dopasowuje nagrania po hashu.

### 3.4 Zgodność licencji
Wszystkie zależności to MIT, Apache-2.0 lub MPL-2.0, zgodne z GPL-3.0. Program wydajemy jako **GPL-3.0-or-later**. CI uruchamia `cargo deny check licenses` i blokuje zależność z niezgodną licencją. Nie używamy FFmpeg, więc nie ma kwestii patentowych ani LGPL.

### 3.5 Lekkość (budżety, sprawdzane w Fazie 7)
- `.exe` aplikacji ≤ 15 MB, launcher ≤ 1 MB, instalator ≤ 10 MB.
- RAM w spoczynku ≤ 90 MB z 20 plikami na liście (było 80 MB; podniesione 11.12.2026 decyzją autora – renderer DirectX 12 zajmuje pamięć sterownika karty).
- CPU w trakcie odtwarzania ≤ 3% na typowym laptopie, 0% gdy nic się nie dzieje (egui odświeża tylko przy zmianach i podczas odtwarzania).
- Profil release: `lto = "fat"`, `codegen-units = 1`, `opt-level = 3`, `strip = true`, `panic = "abort"`.

---

### 3.6 Środowisko deweloperskie: wszystko na dysku D
Zasada autora: **wszystko, co jest instalowane lub pobierane na potrzeby budowy projektu, trafia na dysk D**, żeby maksymalnie oszczędzać miejsce na C. Dotyczy to środowiska programisty, a nie gotowego programu (TeacherPlay u nauczycieli nadal trzyma dane w `%APPDATA%`, zgodnie z decyzją 8).

| Co | Gdzie na D |
|---|---|
| Repozytorium | `D:\Dev\TeacherPlay` |
| Toolchain Rust (rustup) | `RUSTUP_HOME = D:\DevTools\rustup` |
| Cargo, rejestr crate'ów, cache, narzędzia `cargo install` (np. `cargo-deny`) | `CARGO_HOME = D:\DevTools\cargo` |
| Wyniki kompilacji | `CARGO_TARGET_DIR = D:\DevCache\cargo-target` |
| Pliki tymczasowe buildów i testów | `TEMP = TMP = D:\DevCache\temp` (tylko dla sesji projektu, patrz niżej) |
| Visual Studio Build Tools (linker MSVC) | `--installPath D:\DevTools\VSBuildTools`, cache instalatora `--path cache=D:\DevCache\VSInstaller`, pliki współdzielone `--path shared=D:\DevTools\VSShared` |
| Inno Setup 6 | `D:\DevTools\InnoSetup6` (instalacja z `/DIR=`) |
| Git, GitHub CLI (`gh`) | `D:\DevTools\Git`, `D:\DevTools\gh` |
| Pobrane instalatory, pliki testowe audio, eksporty z Canva przed dodaniem do repo | `D:\DevCache\downloads` |
| Testowe instalacje TeacherPlay (Faza 6–7) | `D:\DevCache\test-install` (instalator uruchamiany z `/DIR=`) |

**Jak to ustawić (Faza 0, pierwszy krok, zanim cokolwiek zostanie pobrane):**
1. Zmienne użytkownika na stałe (PowerShell, raz):
   ```powershell
   New-Item -ItemType Directory -Force D:\Dev, D:\DevTools, D:\DevCache\temp, D:\DevCache\cargo-target, D:\DevCache\downloads | Out-Null
   [Environment]::SetEnvironmentVariable('RUSTUP_HOME', 'D:\DevTools\rustup', 'User')
   [Environment]::SetEnvironmentVariable('CARGO_HOME', 'D:\DevTools\cargo', 'User')
   [Environment]::SetEnvironmentVariable('CARGO_TARGET_DIR', 'D:\DevCache\cargo-target', 'User')
   # dopisz D:\DevTools\cargo\bin do PATH użytkownika
   ```
   Dopiero potem uruchom `rustup-init.exe` (instalator respektuje `RUSTUP_HOME` i `CARGO_HOME`). Sprawdzenie: `rustup show home` i `cargo --version` wskazują na D.
2. `TEMP`/`TMP` ustawiamy **tylko dla projektu**, nie globalnie (zmiana globalna przeniosłaby pliki tymczasowe wszystkich programów Windows): w `.claude/settings.json` repozytorium:
   ```json
   { "env": { "TEMP": "D:\\DevCache\\temp", "TMP": "D:\\DevCache\\temp",
              "CARGO_HOME": "D:\\DevTools\\cargo", "RUSTUP_HOME": "D:\\DevTools\\rustup",
              "CARGO_TARGET_DIR": "D:\\DevCache\\cargo-target" } }
   ```
   oraz w `scripts/dev-env.ps1` (wywoływany na początku `build-release.ps1`, `sign.ps1`, `publish.ps1`).
3. Testy Rust używają `tempfile` z katalogiem z `TEMP`, więc też trafiają na D.
4. Skrypt `scripts/check-dev-env.ps1` sprawdza, że wszystkie powyższe ścieżki są na D, i kończy się błędem, jeśli nie. Uruchamiany na starcie każdej fazy.

**Czego nie da się przenieść z C** (Claude Code ma o tym uprzedzić, a nie obchodzić na siłę): Windows SDK instalowany przez Visual Studio Installer (ok. 1–3 GB w `C:\Program Files (x86)\Windows Kits`, zawiera `signtool`), niewielkie pliki rejestracyjne instalatorów, oraz samo Claude Code i SimplySign Desktop, jeśli zostały już zainstalowane na C (SimplySign przy nowej instalacji można wskazać na D). Systemowa Media Foundation jest częścią Windows i niczego nie pobiera.

CI na GitHub Actions działa na serwerach GitHub i tej zasady nie dotyczy.

## 4. Instalator, aktualizacje, rollback

### 4.1 Układ instalacji (skrót na pulpicie nigdy nie jest ruszany)
```
<katalog instalacji>\                         # per-user: %LOCALAPPDATA%\Programs\TeacherPlay
│                                              # dla wszystkich: %ProgramFiles%\TeacherPlay (launcher)
├─ TeacherPlay.exe        # launcher, cel skrótu, nigdy nie zmienia ścieżki
├─ current.json           # { "active": "1.3.0", "previous": "1.2.1", "pinned": false }
└─ versions\
   ├─ 1.2.1\teacherplay-app.exe
   └─ 1.3.0\teacherplay-app.exe
```
- Dla instalacji „dla wszystkich” katalog `versions\` i `current.json` leżą w `%ProgramData%\TeacherPlay\`, a instalator nadaje grupie Users prawo zapisu tylko do tego katalogu. Dzięki temu aktualizacja nie wymaga UAC.
- Skrót wskazuje zawsze na `TeacherPlay.exe` launchera. Aktualizacja nigdy nie tworzy ani nie usuwa skrótu, więc nie zmienia jego miejsca na pulpicie. Instalator przy ponownym uruchomieniu (reinstalacja) też nie odtwarza istniejącego skrótu (`Flags: uninsneveruninstall` + sprawdzenie, czy skrót już istnieje).
- Przechowywane są najwyżej 2 wersje (aktywna i poprzednia).

### 4.2 Automatyczna aktualizacja (tp-update)
1. Przy starcie (w tle, nie blokuje UI) zapytanie do `api.github.com/repos/Kolachow/TeacherPlay/releases/latest` z timeoutem 5 s.
2. Jeśli jest nowsza wersja: pobranie `teacherplay-app-<ver>.zip` + `SHA256SUMS` do `versions\<ver>.tmp`, weryfikacja SHA-256 i podpisu Authenticode (`WinVerifyTrust`, ten sam wystawca co bieżący plik).
3. Rozpakowanie do `versions\<ver>\`, zapis snapshotu bazy do `snapshots\<stara wersja>\`, atomowa podmiana `current.json` (zapis do pliku tymczasowego + `MoveFileEx` z `REPLACE_EXISTING`).
4. Nowa wersja działa od następnego uruchomienia (bez przerywania lekcji). Opcja w ustawieniach: „Uruchom ponownie teraz”.
5. Po pierwszym starcie nowej wersji: baner u góry: *„TeacherPlay został zaktualizowany do 1.3.0. [Wróć do poprzedniej wersji] [×]”*.

### 4.3 Powrót do poprzedniej wersji
- Klik „Wróć…”: ustawienie `active = previous`, `pinned = true`, przywrócenie snapshotu bazy z momentu sprzed aktualizacji, restart przez launcher.
- Gdy `pinned = true`: brak automatycznej instalacji. Przy każdym starcie mały tekst u góry: *„Dostępna jest nowa wersja 1.3.0. [Zainstaluj] [×]”*. „×” ukrywa go do następnego uruchomienia.
- **Ochrona danych:** migracje schematu bazy są tylko „w przód”, a przed każdą migracją wykonywany jest snapshot. Rollback przywraca snapshot tylko wtedy, gdy nowsza wersja zmieniła schemat bazy (decyzja autora 10.12.2026); przy tym samym schemacie baza zostaje. Zmiany zrobione w nowej wersji przed rollbackiem są zachowywane w `snapshots\rolled-back-<data>\` (nic nie znika bezpowrotnie).
- Launcher: jeśli aktywna wersja nie wystartuje 2 razy z rzędu (brak sygnału „started” w ciągu 15 s), automatycznie wraca do poprzedniej.

### 4.4 Instalator (Inno Setup)
- Języki: Polski, English, Español, Italiano, Français, Deutsch (wbudowane pliki `.isl` + własne komunikaty). Język wybierany na starcie, domyślnie język systemu. Wybrany język jest przekazywany do programu jako ustawienie początkowe.
- `PrivilegesRequiredOverridesAllowed=dialog`: wybór „Tylko dla mnie” / „Dla wszystkich użytkowników”.
- **Sprawdzenie nowszej wersji przed instalacją:** `InitializeSetup` wywołuje WinHTTP (`WinHttp.WinHttpRequest.5.1` przez COM) z `SetTimeouts(1000,1000,1000,1500)` i twardym limitem całkowitym **3 s** (osobny wątek/`MsgWaitForMultipleObjects`). Jeśli GitHub ma nowszą wersję niż wbudowana: pobranie nowego instalatora (`DownloadTemporaryFile` z paskiem postępu), weryfikacja SHA-256 i podpisu, uruchomienie go z tymi samymi parametrami i zakończenie bieżącego. Jeśli brak sieci lub minie 3 s: instalacja wbudowanej wersji bez komunikatu.
- Reinstalacja/aktualizacja instalatorem nigdy nie kasuje `%APPDATA%\TeacherPlay` ani skrótu.
- Deinstalacja: patrz §4.5.

### 4.5 Deinstalacja (osobna strona z pytaniami, czysta deinstalacja)
Inno Setup nie ma stron kreatora w deinstalatorze, więc strona jest budowana jako własny formularz (`CreateCustomForm` w `InitializeUninstall`) w języku wybranym przy instalacji. Zawiera:

```
Odinstalowywanie programu TeacherPlay

[✓] Usuń pliki dźwiękowe skopiowane do programu
    (biblioteka nagrań: X plików, Y MB)
[✓] Usuń moje ustawienia i playlisty z tego komputera

                                   [Wstecz] [Odinstaluj] [Anuluj]
```
- Oba pola domyślnie zaznaczone. Rozmiar biblioteki liczony przed pokazaniem strony.
- Tryb cichy (`/SILENT`, `/VERYSILENT`) zachowuje się jak przy obu zaznaczonych; parametry `/KEEPAUDIO` i `/KEEPCONFIG` pozwalają je wyłączyć.
- Odznaczone tylko „pliki dźwiękowe”: zostaje wyłącznie `%APPDATA%\TeacherPlay\library\` (z plikiem `README.txt` o pochodzeniu plików). Odznaczone tylko „ustawienia”: zostaje baza, ustawienia i snapshoty, biblioteka jest usuwana.

**Lista „bez śladu” (przy obu zaznaczonych)** — deinstalator usuwa i na końcu sprawdza, że nic nie zostało:
1. Katalog instalacji (launcher, `current.json`, `versions\`, pobrane i niedokończone aktualizacje `*.tmp`).
2. `%APPDATA%\TeacherPlay\` w całości (baza, biblioteka, cache, snapshoty, logi).
3. `%LOCALAPPDATA%\TeacherPlay\` (jeśli istnieje) i `%TEMP%\TeacherPlay*`.
4. Dla instalacji „dla wszystkich”: `%ProgramData%\TeacherPlay\` oraz `%APPDATA%\TeacherPlay` **każdego profilu** na komputerze (lista profili z `HKLM\...\ProfileList`; deinstalator działa wtedy z uprawnieniami administratora).
5. Skróty: pulpit (użytkownika i publiczny), menu Start, przypięcia nie są tworzone przez program.
6. Rejestr: `HKCU\Software\TeacherPlay` (i `HKLM\Software\TeacherPlay` dla wszystkich), wpis w „Programy i funkcje”, ewentualne skojarzenia plików i wpisy „Otwórz za pomocą” (`HKCU\Software\Classes\TeacherPlay.*`, `Applications\TeacherPlay.exe`), na końcu `SHChangeNotify`.
7. Pliki deinstalatora (`unins000.exe/.dat`) usuwane po zakończeniu (standard Inno).

Zasady dla programu, które ułatwiają czystą deinstalację: program nie zapisuje nic poza katalogami z listy, nie tworzy zadań harmonogramu, usług ani wpisów autostartu, nie dodaje plików do „Ostatnio używanych” Windows (bez `SHAddToRecentDocs`), a WebView/przeglądarki nie są używane. Test w Fazie 7: zrzut systemu plików i rejestru przed instalacją i po deinstalacji (np. skrypt PowerShell porównujący listy) musi być identyczny w obszarach TeacherPlay.

Przy dwóch instalacjach naraz („tylko dla mnie” i „dla wszystkich”) deinstalacja jednej domyślnie nie usuwa danych drugiej: pola są odznaczone, a w trybie cichym dane zostają (decyzja autora 10.12.2026).

### 4.6 Podpisywanie i publikacja (ręcznie u autora)
`scripts/build-release.ps1` → `scripts/sign.ps1` → `scripts/publish.ps1`.
- `sign.ps1` podpisuje kolejno `teacherplay-app.exe`, `TeacherPlay.exe` (launcher) i na końcu instalator, używając `signtool sign /fd sha256 /tr http://time.certum.pl /td sha256 /sha1 <odcisk certyfikatu>` (certyfikat Certum Open Source widoczny w magazynie Windows po zalogowaniu w SimplySign Desktop). Skrypt najpierw sprawdza, czy certyfikat jest dostępny, i prosi o zalogowanie w SimplySign, jeśli nie jest.
- `publish.ps1` generuje `SHA256SUMS`, tworzy release na GitHub (`gh release create vX.Y.Z`) i wgrywa: instalator, zip aplikacji, `SHA256SUMS`.
- CI na GitHub buduje i testuje, ale nie publikuje i nie podpisuje.

---

## 5. Interfejs: układ podstawowy (projekt autora)

```
┌──────────────────────────────────────────────────────────────────────────────┐
│ [baner aktualizacji / informacja o nowej wersji]                         [×] │
├──────────────────────────────────────┬───────────────────────────────────────┤
│ Wczytane pliki          [+ Dodaj]    │ Playlisty           [Zapisz jako…]    │
│  ▶ 01_dialog.mp3          2:41       │  • Kurs podstawowy – tydzień 1        │
│    02_cwiczenie.m4a       4:05       │  • Kurs podstawowy – tydzień 2        │
│    03_test.wav            1:12       │  [Importuj] [Eksportuj]               │
├──────────────────────────────────────┴───────────────────────────────────────┤
│ ⏮ ⏪︎początek ⏯ ⏭ │ ‑30 ‑10 ‑5 │ +5 +10 +30 │ Pomiń pauzę │ Pomiń ścieżkę │       │
│ Tempo [1.00× ▾] │ ↶ ↷ │ Wykryj części │ Próg ciszy [──●──] min [0,5 s]        │
├──────────────────────────────────────────────────────────────────────────────┤
│ ███▒▒▒█████▒▒████████▒▒▒▒███▒▒█████  ← widmo, dźwięk = kolor A, pauza = B   │
│ 4,2s 1,1s 6,0s 0,8s 9,4s  2,3s  ...  ← długości (pauza: klik = edycja, ×)   │
├──────────────────────────────────────────────────────────────────────────────┤
│ Linia szczegółowa: fragment 5 (9,4 s)                         [Zamknij]      │
│ ██████████████▲█████████████▲███████████████  ▲ = znacznik „Zadanie 2a”     │
└──────────────────────────────────────────────────────────────────────────────┘
```
- Zoom widma: Ctrl+kółko lub pinch na touchpadzie, przewijanie poziome: kółko/Shift+kółko lub przeciąganie.
- Klik na widmie = przejście do miejsca. Dwuklik na fragmencie albo przycisk w menu kontekstowym = przeniesienie do linii szczegółowej. **Od wersji 1.1 zmienione – patrz §13** (klik zaznacza część, przewijanie z linijki czasu, dwuklik odtwarza część).
- W linii szczegółowej: klik = dodaj znacznik, przeciągnij = przesuń, PPM = edytuj opis/usuń.
- Ikony przycisków + tooltipy w bieżącym języku; skrót klawiszowy widoczny w tooltipie.

## 6. Dwa dodatkowe układy (wybór w Ustawienia → Wygląd)

**B. „Studio” (pionowy panel boczny)**
```
┌───────────────┬───────────────────────────────────────────────────┐
│ [Pliki|Playl.]│ widmo (wyższe, na całą prawą część)               │
│  lista        │ długości pauz/fragmentów                          │
│  (zakładki)   ├───────────────────────────────────────────────────┤
│               │ linia szczegółowa                                 │
│               ├───────────────────────────────────────────────────┤
│               │ ⏮ ⏯ ⏭  ‑30 ‑10 ‑5  +5 +10 +30  Pomiń… Tempo ↶ ↷ │
└───────────────┴───────────────────────────────────────────────────┘
```
Dla szerokich ekranów 16:9/16:10: więcej miejsca na widmo, pliki i playlisty w jednym panelu z zakładkami, sterowanie na dole jak w odtwarzaczach.

**C. „Lekcja” (tryb prowadzenia zajęć)**
```
┌──────────────────────────────────────────────────────────────────┐
│ [☰ Kurs podstawowy – tydzień 1 ▾]   03_test.wav  1:12 / 4:05     │
├──────────────────────────────────────────────────────────────────┤
│                 duże widmo z dużymi etykietami czasu             │
├──────────────────────────────────────────────────────────────────┤
│   ⏮      ⏪5     ⏯ (duży)     5⏩     ⏭      [POMIŃ PAUZĘ]        │
└──────────────────────────────────────────────────────────────────┘
```
Na lekcję przy laptopie lub ekranie dotykowym: duże przyciski (min. 48 px), listy schowane w szufladzie „☰”, brak narzędzi edycji (dostępne po przełączeniu układu). Najlepiej działa z pilotem.

Układ jest tylko widokiem: wszystkie trzy korzystają z tych samych danych i komponentów (`ui::layouts::{classic, studio, lesson}`).

## 7. Motywy, języki, sterowanie

**Motywy**: tryb Jasny / Ciemny / Systemowy × akcent: Rubin `#B0103A`, Szafir `#1F4FB0`, Szmaragd `#0F8A5F`, Ametyst `#7B3FB5`, Cytryn `#D9A400`, Onyks `#2B2B2E` (w trybie ciemnym jaśniejsze warianty). Każdy motyw definiuje: kolor fragmentu z dźwiękiem, kolor pauzy, pauzy pominiętej (kreskowana), pauzy zmienionej, znacznika, kursora odtwarzania. Kontrast tekstu ≥ 4,5:1 (test automatyczny).

**Języki**: `locales/{pl,en,es,it,fr,de}/main.ftl`. Zmiana w Ustawieniach działa natychmiast, bez restartu. Test w CI: każdy klucz istnieje we wszystkich 6 plikach. Tłumaczenia robi subagent `translator`, a native-check dla ES/IT/FR/DE warto zlecić komuś znającemu język przed v1.0.

### 7.1 Grafiki (Canva)
Grafiki tworzy subagent `designer` przez konektor Canva w Claude Code (narzędzia `mcp__Canva__*`: generowanie obrazu, tworzenie projektu, eksport). Jeśli konektor nie jest połączony w sesji, Claude Code zatrzymuje się i prosi autora o połączenie Canva, zamiast rysować grafiki inną metodą.

| Grafika | Format docelowy | Uwagi |
|---|---|---|
| Logo TeacherPlay | SVG + PNG 1024 px | Wersje: kolor, jasna, ciemna |
| Ikona aplikacji | `app.ico` (16, 24, 32, 48, 64, 128, 256 px) | Eksport PNG 256/1024 z Canva, `.ico` składany skryptem (crate `ico`). Czytelna w 16 px |
| Ikony przycisków (≈25 szt.) | SVG, jednokolorowe | Kolor nadaje motyw w programie, więc ikony muszą być jednobarwne na przezroczystym tle; spójny styl, siatka 24 px |
| Grafiki instalatora | BMP: `WizardImageFile` 164×314 (+ skale 125/150/200%), `WizardSmallImageFile` 55×55 (+ skale) | Konwersja PNG → BMP skryptem |
| Baner README / strona release | PNG 1280×640 | Też jako obraz podglądu repozytorium na GitHub |
| Zrzuty ekranu do README | PNG | Robione z programu, nie z Canva |

Zasady:
- Najpierw 2–3 propozycje logo i stylu ikon do akceptacji autora (punkt kontrolny po Fazie 4), potem reszta w zaakceptowanym stylu.
- Każdy projekt zapisany w Canva autora, link i data eksportu w `assets/canva-sources.md`, żeby dało się go później poprawić.
- **Licencja:** repozytorium jest GPL, więc grafiki muszą być własne. Używamy grafik wygenerowanych przez AI w Canva i własnych kształtów. Nie używamy płatnych elementów z biblioteki Canva (Pro/premium) ani szablonów stockowych, bo licencja Canva nie pozwala ich swobodnie rozpowszechniać w otwartym repozytorium. Grafiki w `assets/` wydajemy na CC BY-SA 4.0 (informacja w `assets/LICENSE`).
- Ikony przycisków mają być czytelne również w 16 px i w obu trybach (jasnym i ciemnym). Jeśli eksport SVG z Canva da zbyt skomplikowane ścieżki, `designer` upraszcza je (np. `usvg`/`svgcleaner`) przed dodaniem do repozytorium.

**Skróty (domyślne, edytowalne)**

| Akcja | Klawisz | Pilot |
|---|---|---|
| Play/Pause | Spacja | B / `.` / F5 |
| Poprzednie / następne nagranie | Ctrl+← / Ctrl+→ | — |
| Do początku nagrania | Home | — |
| −5/−10/−30 s | ← / Shift+← / Alt+← | — |
| +5/+10/+30 s | → / Shift+→ / Alt+→ | — |
| Pomiń pauzę | Enter | PageDown |
| Pomiń ścieżkę | Ctrl+Enter | — |
| Cofnij fragment (powtórz poprzedni fragment z dźwiękiem) | Backspace | PageUp |
| Tempo −/+ 0,25× | [ / ] | — |
| Undo / Redo | Ctrl+Z / Ctrl+Y | — |
| Zoom | Ctrl+kółko, Ctrl+= / Ctrl+− | — |

---

## 8. Fazy pracy i dobór effort subagentów

Zasada: **główna sesja (Opus 5.5, effort Max) tylko planuje, dzieli zadania, przegląda wyniki i integruje.** Kod piszą subagenci z effort dobranym do zadania. Główna sesja nie czyta całych plików, które napisał subagent, tylko diff i podsumowanie.

Legenda effort: **low** mechaniczne (szkielety, konfiguracja, tłumaczenia według wzorca) · **medium** typowe funkcje z jasną specyfikacją · **high** logika z wieloma przypadkami brzegowymi · **xhigh** trudne algorytmy/czas rzeczywisty/bezpieczeństwo aktualizacji · **max** tylko decyzje architektoniczne w głównej sesji. Od 10.12.2026 (decyzja autora) najniższy używany effort to **medium**: zadania opisane w legendzie jako „low” wykonuje się z effort medium.

| Faza | Zadanie | Subagent | Model | Effort |
|---|---|---|---|---|
| **0. Szkielet** (~1 dzień) | Środowisko na dysku D (§3.6): zmienne, `.claude/settings.json`, `dev-env.ps1`, `check-dev-env.ps1`, instalacja narzędzi na D | `scaffolder` | Opus 5.5 | medium |
| | Workspace, crate'y, CI (fmt, clippy, test, `cargo deny`), LICENSE, README | `scaffolder` | Opus 5.5 | medium |
| | Okno eframe z pustym układem klasycznym, motyw bazowy | `scaffolder` | Opus 5.5 | medium |
| **1. Audio** | Dekodowanie Symphonia + Media Foundation (WMA), test na 6 formatach | `rust-dev` | Opus 5.5 | medium |
| | Cache widma/RMS (wielopoziomowe peaks) | `rust-dev` | Opus 5.5 | medium |
| | Detekcja ciszy + testy na nagraniach syntetycznych | `rust-dev` | Opus 5.5 | high |
| | Silnik odtwarzania cpal + harmonogram + time-stretch 0,25–2,0× | `audio-expert` | Opus 5.5 | xhigh |
| **2. Dane** | Schemat SQLite, migracje, biblioteka z hashami | `rust-dev` | Opus 5.5 | medium |
| | Command/undo-redo, komendy złożone, zapis historii | `rust-dev` | Opus 5.5 | high |
| | session_state: pełne przywracanie stanu | `rust-dev` | Opus 5.5 | medium |
| | Playlisty, „Wyślij do playlisty”, import/eksport `.tpplaylist` | `rust-dev` | Opus 5.5 | medium |
| | Podniesienie rust-version do 1.89, aktualizacja rusqlite (RUSTSEC) | `rust-dev` | Opus 5.5 | medium |
| **3. Interfejs** | Widget widma: rysowanie, zoom, kolory, etykiety długości, edycja pauzy, „×” | `ui-dev` | Opus 5.5 | high |
| | Linia szczegółowa + znaczniki | `ui-dev` | Opus 5.5 | medium |
| | Pasek sterowania, ikony SVG, tooltipy, skróty, pilot | `ui-dev` | Opus 5.5 | medium |
| | Panele plików i playlist, menu kontekstowe | `ui-dev` | Opus 5.5 | medium |
| | Auto-podział na części (podgląd + jedna komenda) | `rust-dev` | Opus 5.5 | high |
| **4. Wygląd** | 3 układy, przełączanie w locie | `ui-dev` | Opus 5.5 | medium |
| | 2 tryby × 6 motywów + test kontrastu | `ui-dev` | Opus 5.5 | medium |
| | i18n: klucze PL/EN | `ui-dev` | Opus 5.5 | medium |
| | Tłumaczenia ES/IT/FR/DE (program + instalator) | `translator` | Opus 5.5 | medium |
| | Grafiki w Canva: propozycje logo i stylu ikon, potem komplet (§7.1) | `designer` | Opus 5.5 | medium |
| | Konwersja: `.ico`, BMP instalatora, uproszczenie SVG | `scaffolder` | Opus 5.5 | medium |
| **5. Aktualizacje** | Launcher, `current.json`, crash-fallback | `release-eng` | Opus 5.5 | high |
| | tp-update: GitHub, SHA-256, WinVerifyTrust, atomowa podmiana | `release-eng` | Opus 5.5 | xhigh |
| | Baner, rollback ze snapshotem, tryb „pinned” | `rust-dev` | Opus 5.5 | high |
| **6. Instalator** | Inno Setup: 6 języków, per-user/wszyscy, ACL ProgramData, skrót bez odtwarzania | `release-eng` | Opus 5.5 | medium |
| | Strona deinstalacji (własny formularz, 6 języków, tryb cichy) i czyste usuwanie, w tym profile wszystkich użytkowników | `release-eng` | Opus 5.5 | high |
| | Sprawdzenie GitHub w limicie 3 s + przełączenie na nowszy instalator | `release-eng` | Opus 5.5 | high |
| | Skrypty build/sign/publish (PowerShell) | `release-eng` | Opus 5.5 | medium |
| | Zabezpieczenie DLL (statyczny CRT, `/DEPENDENTLOADFLAG`, `harden_dll_search`), VERSIONINFO i ikona w `.exe` (decyzja autora 10.12.2026) | `release-eng` | Opus 5.5 | high |
| **7. Jakość** | Przegląd kodu całości (poprawność, bezpieczeństwo aktualizacji) | `reviewer` | Opus 5.5 | high |
| | Testy budżetów wydajności, test „aktualizacja nie rusza danych i skrótu”, test „deinstalacja bez śladu” | `rust-dev` | Opus 5.5 | medium |
| | Dokumentacja użytkownika (README w 6 językach, krótkie) | `translator` | Opus 5.5 | medium |
| | Poprawki z przeglądu: launcher, aktualizacje, instalator, skrypty (K1, K2, W1, W2, D2, D3, D4, D7 z `docs/review-faza7.md`) | `release-eng` | Opus 5.5 | high |
| | Poprawki z przeglądu: tp-store, CI, niestabilny test audio (W3, W4, D1, D5, D6) | `rust-dev` | Opus 5.5 | high |
| | Przegląd uzupełniający (obszary nieprzejrzane w 1. przebiegu) i weryfikacja poprawek | `reviewer` | Opus 5.5 | high |
| | Poprawki z przeglądu P2: deinstalator, ACL, próg wersji (P2-W1, P2-W2, P2-W3, W1, P2-D3, próg per użytkownik) | `release-eng` | Opus 5.5 | high |
| | Czcionki systemowe zamiast wbudowanych (D8), plik licencji stron trzecich, poprawki P2-D1, P2-D2 | `rust-dev` | Opus 5.5 | medium |
| | Przegląd 3: dekodery `tp-audio`, `rt.rs`, `output.rs`, widoki `tp-app`, zgodność UI z §2 | `reviewer` | Opus 5.5 | high |
| | Licencje stron trzecich w instalatorze i archiwum, lista skoków w deinstalatorze | `release-eng` | Opus 5.5 | medium |
| | Własne okno plików bez śladu w „Ostatnich” (P2-D1), czcionki zapasowe CJK | `ui-dev` | Opus 5.5 | medium |
| | Poprawki z przeglądu 3: audio (P3-W1, P3-W2, P3-W3, P3-D1, P3-D2) | `audio-expert` | Opus 5.5 | xhigh |
| | Poprawki z przeglądu 3: UI (P3-W4, P3-W5, P3-D3), konfiguracja klawiszy pilota (§2), przełącznik czasu ±N s (§3.3) | `ui-dev` | Opus 5.5 | medium |
| | Tłumaczenia nowych komunikatów Fazy 7 (ES/IT/FR/DE) | `translator` | Opus 5.5 | medium |
| | Układ przy skalowaniu 100–200% i długich tekstach DE/FR (nakładanie w panelu playlist) | `ui-dev` | Opus 5.5 | medium |
| | Próg wersji z jedną dozwoloną poprzednią wersją (decyzja autora 10.12.2026) | `release-eng` | Opus 5.5 | high |
| **8. Wydanie 1.0** | Build, podpis (Mariusz), publikacja, test aktualizacji 1.0 → 1.0.1 → rollback | autor + `release-eng` | Opus 5.5 | medium |
| **9. Wersja 1.1** (§13) | Makiety 3 stylów okna w Canva, wybór autora | `designer` | Opus 5.5 | medium |
| | Ustawienia: „O programie” (autor, licencja, wersja, GitHub) i „Sprawdź aktualizacje teraz” | `ui-dev` | Opus 5.5 | medium |
| | Program bez okna konsoli: `teacherplay-app.exe` jako aplikacja okienkowa (GUI), launcher bez konsoli, kontrola podsystemu PE w `build-release.ps1` (błąd znaleziony 10.12.2026) | `release-eng` | Opus 5.5 | medium |
| | Odtwarzanie zakresu (do końca części) i sekwencji zakresów z różnych nagrań w silniku | `audio-expert` | Opus 5.5 | xhigh |
| | Model danych linii szczegółowej (sekwencja części z różnych nagrań, migracja, komendy cofania) | `rust-dev` | Opus 5.5 | high |
| | Interakcje: klik = zaznaczenie części, linijka czasu = przewijanie, dwuklik = odtworzenie części; linia szczegółowa z przeciąganiem, kolejnością i PLAY od początku lub znacznika | `ui-dev` | Opus 5.5 | high |
| | Nowy wygląd według wybranej makiety, ikony i widmo ostre przy 100–200% | `ui-dev` (+ `designer` do grafik) | Opus 5.5 | high |
| | Tłumaczenia nowych kluczy (ES/IT/FR/DE) | `translator` | Opus 5.5 | medium |
| | Przegląd zmian 1.1 (odtwarzanie, dane, cofanie) | `reviewer` | Opus 5.5 | high |
| | Poprawki z przeglądu 1.1 w danych (D1 import linii i list, D2 granice zakresów) | `rust-dev` | Opus 5.5 | medium |
| | Poprawki z przeglądu 1.1 w UI (W1 usuwanie nagrania użytego w linii i listach, W2 sonda treści przy imporcie, D3, D4) | `rust-dev` | Opus 5.5 | high |
| | Uwagi autora po teście 1.1: widmo i wydajność (§13 uwagi 7–11) | `ui-dev` | Opus 5.5 | high |
| | Ikony przycisków 1.1 (zapis, otwórz, koło zębate i inne) | `designer` | Opus 5.5 | medium |
| | Opisy części na widmie – dane (migracja, cofanie, eksport) | `rust-dev` | Opus 5.5 | medium |
| | Uwagi autora po teście 1.1: panele, Ustawienia, przerwy, opisy w UI (§13 uwagi 1–6) | `ui-dev` | Opus 5.5 | medium |
| | Tłumaczenia tekstów z uwag po teście 1.1 | `translator` | Opus 5.5 | medium |
| | Renderer wgpu (DirectX 12) zamiast glow – próba z pomiarem płynności, rozmiaru i zgodności (uwaga 8) | `ui-dev` | Opus 5.5 | high |
| | Uwagi po drugim teście 1.1: dymek zamiast komunikatu w widmie, zmiana szerokości paneli (§13 uwagi 13–14) | `ui-dev` | Opus 5.5 | medium |
| | Uwagi po drugim teście 1.1: pozostałe komunikaty jako dymek, przycisk czyszczenia linii (§13 uwagi 15–16) | `ui-dev` | Opus 5.5 | medium |
| | Położenie i krycie dymka (§13 uwaga 17) | `ui-dev` | Opus 5.5 | medium |
| | Przegląd zmian po teście 1.1 (wgpu i DLL, migracja 4, import `.tpplaylist` v3, „Zapisz jako…”, dymki) | `reviewer` | Opus 5.5 | high |
| | Poprawki przeglądu po teście w UI (W1 wybór renderera bez WARP, D1, D4, D5 rozmiar exe) | `ui-dev` | Opus 5.5 | high |
| | Poprawka przeglądu po teście w silniku (D3 znacznik czasu i pozycja kursora) | `audio-expert` | Opus 5.5 | medium |
| | Poprawka przeglądu po teście w danych (D2 „Zapisz jako…” jedną transakcją) | `rust-dev` | Opus 5.5 | medium |
| | Wydanie 1.1.0: build, podpis, publikacja, test aktualizacji 1.0.x → 1.1.0 | `release-eng` + autor | Opus 5.5 | medium |
| | Testy sprzątające katalogi tymczasowe (brak `.tmp*` po `cargo test --workspace`) | `rust-dev` | Opus 5.5 | medium |

Od 9.12.2026 (decyzja autora) wszystkie zadania wykonuje Opus 5.5; effort według legendy.

**Punkty kontrolne dla autora** (Claude Code zatrzymuje się i czeka): po Fazie 1 (odsłuch tempa i wykrywania pauz na własnych nagraniach), po Fazie 3 (obsługa widma i pauz), po Fazie 4 (wybór układu, kolorów, logo i stylu ikon), po Fazie 6 (test instalatora na czystym Windows 10 i 11).

Testy na Windows: CI GitHub Actions `windows-latest` uruchamia testy przy każdym pushu. Ręczne testy dźwięku i instalatora robi autor na swoim komputerze.

---

## 9. Szacunek zużycia limitu (plan Max 20x)

Anthropic nie publikuje limitów w tokenach, więc poniższe liczby to szacunek, który trzeba skalibrować po Fazie 0–1 (sprawdź `/usage` w Claude Code).

- Wielkość programu: ok. 15–22 tys. linii Rust + ~1,5 tys. linii instalatora i skryptów + ~6 × 400 linii tłumaczeń.
- **Wariant oszczędny (zalecany, opisany w §10):** łącznie ok. **60–90% jednego tygodniowego limitu Max 20x** (w tym ok. 2–3 punkty na deinstalator), rozłożone na **3–4 tygodnie po ok. 20–27% tygodnia**. Kalendarzowo 3–4 tygodnie pracy z przeglądami autora.
- Wariant „wszystko Opus Max w głównej sesji, bez delegowania”: szacunkowo 2–3× więcej, czyli ponad 1,5–2,5 tygodniowego limitu.
- Najdroższe fazy: 1 (silnik audio) i 5 (aktualizacje). Razem ok. 40% całości.

Od 9.12.2026 wszystkie zadania wykonuje Opus 5.5, więc powyższy szacunek wzrośnie; skalibruj go przez `/usage` po Fazie 3. Jeśli zużycie przekroczy 25% tygodnia, obniż effort o jeden poziom w zadaniach `high`/`xhigh`, nie niżej niż medium (model zostaje Opus 5.5).

## 10. Strategia oszczędzania limitu

1. Główna sesja deleguje i przegląda, nie pisze kodu. Effort Max zostaje tam tylko na decyzje.
2. Subagenci dostają wąskie zadanie: pliki do zmiany, interfejs, kryteria akceptacji, polecenie testu. Nie czytają całego repo.
3. Zadania mechaniczne (szkielet, motywy, tłumaczenia, skrypty) idą na Opus 5.5 z effort medium (najniższy używany poziom).
4. `/clear` między fazami. Postęp zapisywany w `PROGRESS.md` (checklista faz), więc nowa sesja startuje od tego pliku, a nie od historii rozmowy.
5. Testy uruchamiane selektywnie (`cargo test -p <crate> <nazwa>`), pełne testy tylko na koniec fazy.
6. Bez równoległych „rojów” agentów. Maksymalnie 2 subagentów naraz i tylko na niezależnych crate'ach.
7. Jedna faza na jedną sesję pracy. Przerwy na przegląd autora to naturalne „resety” kontekstu.

---

## 11. Pliki do utworzenia w repozytorium

### CLAUDE.md
```markdown
# TeacherPlay — zasady pracy

- Źródło prawdy: PLAN.md. Postęp: PROGRESS.md (aktualizuj po każdym zadaniu).
- Wszystko, co instalujesz lub pobierasz dla projektu (toolchain, crate'y, narzędzia, build, pliki tymczasowe, pobrane pliki), trafia na dysk D według PLAN.md §3.6. Nigdy nie instaluj niczego na C bez zgody autora. Przed pobraniem lub instalacją sprawdź `scripts/check-dev-env.ps1`.
- Rust stable, Windows 10/11 x64. Licencja GPL-3.0-or-later. Każda nowa zależność musi przejść `cargo deny check licenses`.
- Główna sesja: planuje, deleguje, przegląda diff, integruje. Nie pisze dużych fragmentów kodu sama.
- Delegowanie: ZAWSZE przez subagentów z .claude/agents. Przy każdym wywołaniu Agent ustaw parametr `effort` zgodnie z tabelą w PLAN.md §8 (medium/high/xhigh; najniższy używany to medium), niezależnie od effort Max głównej sesji. Gdy zadania nie ma w tabeli, dobierz effort według legendy w §8 i dopisz je do tabeli.
- Maksymalnie 2 subagentów jednocześnie, tylko na rozłącznych crate'ach.
- Przy każdym zadaniu podawaj subagentowi: pliki, interfejsy, kryteria akceptacji, komendę testu.
- Testy selektywne podczas pracy, pełne `cargo test --workspace` na koniec fazy.
- Nie modyfikuj ani nie usuwaj danych w %APPDATA%\TeacherPlay w testach; używaj katalogów tymczasowych.
- Teksty UI tylko przez klucze Fluent; nowy klucz = wpis we wszystkich 6 plikach .ftl (EN jako tymczasowa wartość, potem `translator`).
- Po każdej fazie: zatrzymaj się, podsumuj autorowi, czekaj na akceptację.
- Grafiki generuj tylko przez Canva połączoną z Claude Code (subagent `designer`, PLAN.md §7.1).
- Nigdy nie podpisuj i nie publikuj wydań samodzielnie; przygotuj skrypty, autor uruchamia je ręcznie.
- Commity małe, po angielsku, Conventional Commits.
```

### .claude/agents/ (frontmatter ustawia domyślny model i effort; główna sesja może je nadpisać w wywołaniu)

`scaffolder.md`
```markdown
---
name: scaffolder
description: Szkielety crate'ów, konfiguracja, CI, pliki boilerplate.
model: opus
effort: medium
---
Twórz minimalne, kompilujące się szkielety. Bez logiki biznesowej. Zakończ `cargo check --workspace`.
```

`rust-dev.md`
```markdown
---
name: rust-dev
description: Implementacja logiki w tp-core, tp-store, tp-audio (poza silnikiem czasu rzeczywistego).
model: opus
effort: medium
---
Pisz idiomatyczny Rust z testami jednostkowymi. Zmieniaj tylko wskazane pliki. Zwróć: listę zmian, wynik testów, otwarte kwestie.
```

`audio-expert.md`
```markdown
---
name: audio-expert
description: Silnik odtwarzania czasu rzeczywistego, cpal, time-stretch, harmonogram odtwarzania.
model: opus
effort: xhigh
---
Wątek audio bez alokacji i blokad (ring buffer, komunikaty przez kanał lock-free). Mierz opóźnienie seek i przeskoku pauzy (cel < 50 ms).
```

`ui-dev.md`
```markdown
---
name: ui-dev
description: Widoki egui, widgety, układy, motywy, skróty.
model: opus
effort: medium
---
UI tylko w tp-app. Teksty przez klucze Fluent. Kolory tylko z motywu. Odświeżaj UI tylko przy zmianach.
```

`release-eng.md`
```markdown
---
name: release-eng
description: Launcher, aktualizacje, instalator Inno Setup, skrypty wydania.
model: opus
effort: high
---
Priorytet: dane użytkownika i skrót na pulpicie nigdy nie mogą zostać usunięte ani odtworzone. Każda podmiana plików atomowa. Weryfikuj SHA-256 i podpis przed instalacją.
```

`translator.md`
```markdown
---
name: translator
description: Tłumaczenia plików .ftl i komunikatów instalatora na ES, IT, FR, DE (i EN z PL).
model: opus
effort: medium
---
Zachowaj klucze, zmienne i formy liczby mnogiej Fluent. Ton prosty, dla nauczycieli. Krótkie etykiety przycisków.
```

`designer.md`
```markdown
---
name: designer
description: Grafiki programu (logo, ikona, ikony przycisków, grafiki instalatora, baner) przez konektor Canva.
model: opus
effort: medium
---
Używaj wyłącznie narzędzi Canva (mcp__Canva__*). Gdy ich brak, zatrzymaj się i zgłoś to. Bez płatnych elementów i szablonów stockowych Canva. Ikony jednobarwne SVG, siatka 24 px, czytelne w 16 px. Zapisz link do każdego projektu w assets/canva-sources.md.
```

`reviewer.md`
```markdown
---
name: reviewer
description: Przegląd kodu pod kątem błędów, utraty danych i bezpieczeństwa aktualizacji.
model: opus
effort: high
---
Raportuj tylko konkretne błędy ze scenariuszem awarii. Nie przepisuj kodu.
```

### PROGRESS.md (start)
```markdown
# Postęp
- [ ] Faza 0 – Szkielet
- [ ] Faza 1 – Audio
- [ ] Faza 2 – Dane
- [ ] Faza 3 – Interfejs
- [ ] Faza 4 – Wygląd i języki
- [ ] Faza 5 – Aktualizacje
- [ ] Faza 6 – Instalator
- [ ] Faza 7 – Jakość
- [ ] Faza 8 – Wydanie 1.0
```

---

## 12. Kryteria akceptacji v1.0 (skrót)

- Wszystkie 6 formatów dźwiękowych się otwierają, WMA również. Plik wideo jest odrzucany z czytelnym komunikatem.
- Pauzy wykryte zgodnie z suwakiem; zmiana progu przelicza segmentację < 100 ms dla 60-minutowego pliku.
- Edycja długości pauzy, „×”, „Pomiń pauzę” i „Pomiń ścieżkę” działają w trakcie odtwarzania przy każdym tempie 0,25–2,0×.
- Auto-podział cofany jednym Ctrl+Z albo przyciskiem ↶.
- Zamknięcie i ponowne otwarcie programu przywraca identyczny widok.
- Aktualizacja 1.0.0 → 1.0.1: dane, playlisty, stan widoku i skrót (ta sama pozycja na pulpicie) bez zmian. Rollback przywraca 1.0.0 z jej ustawieniami, potem przy każdym starcie widać mały tekst o nowej wersji.
- Instalator: 6 języków, oba tryby instalacji, sprawdzenie GitHub nigdy nie trwa dłużej niż 3 s (test z zablokowaną siecią i z wolnym łączem).
- Deinstalacja z obiema opcjami zaznaczonymi nie zostawia żadnego pliku, katalogu ani klucza rejestru TeacherPlay (także w profilach innych użytkowników przy instalacji dla wszystkich).
- Wszystkie pliki `.exe` podpisane certyfikatem autora.

---

## 13. Wersja 1.1 (Faza 9) – wymagania autora z 10.12.2026

Uwagi autora po teście wersji 1.0. Zmieniają §1 (punkt 5), §5 (obsługa widma) i §7.1 (grafiki); w razie sprzeczności ważniejsza jest ta sekcja.

**Ustawienia**
- Sekcja „O programie”: autor **Mariusz Kolasiński**, licencja GPL-3.0-or-later (z linkiem do pełnego tekstu i do `THIRD-PARTY-NOTICES.txt`), numer wersji, link do repozytorium GitHub.
- Przycisk **„Sprawdź aktualizacje teraz”** w Ustawienia → Aktualizacje: natychmiastowe sprawdzenie GitHub z wynikiem w oknie (brak nowszej wersji / nowsza wersja i dalej jak baner / brak połączenia). Przy wstrzymanych aktualizacjach (`pinned`) tylko informuje, nie instaluje.

**Widmo i części nagrania**
- **Pojedynczy klik** na części z dźwiękiem zaznacza całą część (wyróżnienie, bez przewijania).
- **Zaznaczanie wielu elementów** (decyzja autora 10.12.2026): zaznaczać można **części i pauzy**. **Ctrl+klik** dodaje lub usuwa z zaznaczenia pojedynczą część albo pauzę (tak odznacza się zbędne części i pauzy); **Shift+klik** zaznacza zakres od ostatnio klikniętego elementu do klikniętego (włącznie, części i pauzy pomiędzy). Zwykły klik bez klawiszy zostawia zaznaczony tylko kliknięty element (klik na liczbie długości pauzy nadal ją edytuje).
- **Dwie właściwości zaznaczenia** (obie obowiązują):
  1. **Dodanie do linii szczegółowej:** zaznaczone części można razem dodać do linii szczegółowej (przeciągnięcie lub menu kontekstowe), w kolejności z nagrania, jako jeden krok Ctrl+Z. Przerwa po części = długość zaznaczonej pauzy za nią, a 0, gdy ta pauza jest odznaczona (propozycja koordynatora).
  2. **Odtwarzanie tylko zaznaczenia:** gdy na widmie jest zaznaczenie, PLAY odtwarza **tylko zaznaczone części i pauzy** w kolejności z nagrania; odznaczona pauza między częściami jest pomijana (następna część zaczyna się od razu, bez trzasku); zatrzymanie dokładnie na końcu ostatniego zaznaczonego elementu. Zaznaczenie usuwa Esc albo klik na linijce czasu (przewinięcie) – wtedy PLAY znów gra całe nagranie. Zaznaczenie jest częścią stanu widoku (wraca po restarcie).
- **Przewijanie** w dowolne miejsce: klik na **linijce czasu** nad widmem.
- **Dwuklik** na części odtwarza tylko tę część i zatrzymuje się na pauzie po niej (dokładnie na końcu części, przy każdym tempie 0,25–2,0×). Linię szczegółową otwiera się teraz przeciągnięciem części albo z menu kontekstowego („Dodaj do linii szczegółowej”).

**Linia szczegółowa (zastępuje „tylko jeden fragment naraz”)**
- Przyjmuje **wiele części**, także **z różnych nagrań** (np. dialog z lekcji 1 i 3), w dowolnej kolejności: dodawanie przeciągnięciem z widma lub z menu, zmiana kolejności przeciąganiem, usuwanie.
- Gdy linia szczegółowa jest aktywna (fokus), **PLAY** odtwarza jej części po kolei od początku linii albo od znacznika ustawionego myszką na linii.
- Układ linii zapisuje się z playlistą, wraca po restarcie i każda zmiana cofa się Ctrl+Z.

**Zapisane fragmenty (decyzja autora 10.12.2026)**
- W górnym rzędzie trzecia lista **„Zapisane fragmenty”** między „Wczytane pliki” a „Playlisty”.
- Osobny przycisk zapisuje bieżącą zawartość linii szczegółowej jako **nazwaną listę fragmentów** (kopia: późniejsze zmiany w linii jej nie zmieniają). Nazwę można zmienić; w menu kontekstowym także „Zastąp bieżącymi fragmentami”, usuwanie i zmiana kolejności.
- **Dwuklik na nazwie** wczytuje zapisane fragmenty do linii szczegółowej na dole (zastępuje jej zawartość; cofa Ctrl+Z).
- Zapisane listy **należą do playlisty**: wczytanie playlisty z panelu po prawej wczytuje jej zapisane listy do panelu „Zapisane fragmenty”. Są w eksporcie i imporcie `.tpplaylist`.
- Każda zmiana (zapis, nazwa, usunięcie, zastąpienie, kolejność, wczytanie) to jeden krok Ctrl+Z.

**Wygląd**
- Nowoczesny, atrakcyjny wygląd, który sprawia wrażenie grafiki w wysokiej rozdzielczości: ikony rysowane z SVG w rozdzielczości ekranu (ostre przy 100–200%), wygładzone widmo, spójne zaokrąglenia, odstępy i typografia.
- Najpierw `designer` przygotowuje w Canva **3 makiety całego okna** w różnych stylach; autor wybiera jedną, dopiero potem `ui-dev` wdraża. Motywy kolorów, tryb jasny/ciemny i 3 układy zostają.
- **Wybrana makieta: A „Fluent Jasny”** (`design\proposals\v1.1\mockup-A.png`, specyfikacja w `README.md` tamże; decyzja autora 10.12.2026), z trzecią listą „Zapisane fragmenty” w górnym rzędzie.

**Kryteria akceptacji 1.1**
- Dwuklik zatrzymuje odtwarzanie na końcu części (bez słyszalnego fragmentu następnej) przy tempie 0,25×, 1,0× i 2,0×.
- Linia szczegółowa z częściami z 2 różnych nagrań gra je po kolei bez przerwy dłuższej niż ustawiona pauza; PLAY od znacznika zaczyna od znacznika.
- Zmiany w linii szczegółowej cofa Ctrl+Z i przywraca restart programu.
- Ctrl+klik i Shift+klik zaznaczają wiele części; dodanie zaznaczenia do linii szczegółowej wstawia wszystkie części w kolejności z nagrania, a jedno Ctrl+Z je usuwa.
- Przy zaznaczeniu części i pauz (Shift+klik, potem Ctrl+klik odznacza wybrane) PLAY gra tylko zaznaczone elementy: odznaczona pauza między częściami nie jest słyszalna, nie ma próbek z niezaznaczonych części ani trzasków na przeskokach, a odtwarzanie kończy się na końcu ostatniego zaznaczonego elementu; Esc przywraca odtwarzanie całego nagrania.
- Zapisana lista fragmentów wraca po restarcie, dwuklik wczytuje ją do linii szczegółowej, a wczytanie innej playlisty pokazuje jej własne zapisane listy; eksport i import `.tpplaylist` je zachowują.
- Ikony i widmo bez rozmycia przy skalowaniu 100%, 150% i 200%.
- Aktualizacja 1.0.x → 1.1.0 zachowuje dane (migracja bazy z kopią przed migracją, rollback do 1.0.x przywraca kopię bazy zgodnie z §4.3).

**Uwagi autora po teście 1.1 w oknie (10.12.2026)**
1. Playlisty → „Zapisz jako…”: pole nazwy ma stałą ramkę, także po kliknięciu w nie, i jasną podpowiedź „Podaj nazwę playlisty…”, która znika po wpisaniu pierwszego znaku i nie da się jej zaznaczyć. Przycisk zapisuje **bieżącą** playlistę z plikami (wczytane pliki, zmiany pauz, linia szczegółowa, zapisane listy fragmentów) pod nową nazwą, a nie nową pustą playlistę.
2. Przycisk zapisu fragmentów jest przy linii szczegółowej. Panel „Zapisane fragmenty” ma tylko przycisk „Otwórz”. Przyciski tekstowe w panelach i w linii szczegółowej zastępują przyciski graficzne (ikony w stylu 2) z podpowiedzią tekstową po najechaniu myszą.
3. Przycisk menu (hamburger), gdy przy małym oknie panele się zwijają, jest zawsze dobrze widoczny: kolor akcentu jak inne przyciski główne.
4. Długość przerwy po każdej części linii szczegółowej jest edytowalna wprost w linii, z cofaniem Ctrl+Z. Propozycja koordynatora: klik na wartość, wpisanie, Enter; kółko myszy lub strzałki zmieniają o 0,1 s.
5. Opisy części na widmie: każdą część można opisać. Propozycja koordynatora: zaznaczona część → F2 albo menu „Opisz część…”; opis widać nad częścią na widmie i na bloku tej części w linii szczegółowej; opisy należą do playlisty i nagrania, są zakotwiczone w miejscu nagrania jak zmiany pauz, cofane Ctrl+Z, wracają po restarcie i są w eksporcie `.tpplaylist`.
6. Ustawienia przerobione w stylu makiety A (karty, odstępy, przyciski jak w oknie głównym). Po otwarciu wszystkie ustawienia są widoczne naraz, bez przewijania i zwijania, przy oknie od 1280×720 i skalowaniu 100–200%. Przycisk „Ustawienia” w nagłówku wygląda jak inne przyciski (ikona koła zębatego i tekst).
7. Kursor odtwarzania (czerwona linia) porusza się płynnie, co najmniej z częstotliwością odświeżania ekranu; licznik czasu odtwarzania także odświeża się co najmniej z częstotliwością ekranu (uzupełnienie autora) i pokazuje to samo położenie co kursor: odświeżanie co klatkę w trakcie odtwarzania i położenie interpolowane między odczytami z silnika.
8. Maksymalizacja okna i każda zmiana jego rozmiaru nie przywieszają programu.
9. Po „Wykryj części” każda wykryta część jest osobno zaznaczona i gotowa do przeciągnięcia. Przeciągnięcie jednej z nich przenosi do linii szczegółowej tylko ją, ale w całości: gdy wykryta część składa się z kilku mniejszych części, przechodzi cała grupa (decyzja autora). Propozycje koordynatora: wszystkie naraz przez Ctrl+przeciągnięcie albo menu „Dodaj zaznaczone do linii szczegółowej”; w linii szczegółowej grupa jest jednym blokiem od początku pierwszej do końca ostatniej części grupy, z pauzami wewnątrz w oryginalnej długości.
10. Klik na jedynej zaznaczonej części ją odznacza. Przy wielu zaznaczonych obowiązują zasady Ctrl+klik i Shift+klik.
11. Widmo można przybliżać (rozciągać); wtedy pod widmem pojawia się poziomy suwak do przewijania. Propozycja koordynatora: w trakcie odtwarzania widok podąża za kursorem, dopóki użytkownik sam nie przewinie.

**Kryteria akceptacji uwag po teście**
- Maksymalizacja, przywrócenie i przeciąganie krawędzi okna w trakcie odtwarzania 60-minutowego nagrania: żadna klatka dłuższa niż 100 ms, program odpowiada od razu.
- Kursor odtwarzania przesuwa się w każdej klatce, bez skoków większych niż czas jednej klatki, przy 60 i 144 Hz; licznik czasu zmienia się w każdej klatce i zgadza się z kursorem.
- „Zapisz jako…” tworzy playlistę z tymi samymi plikami, pauzami, linią szczegółową i zapisanymi listami co bieżąca.
- Opis części przetrwa restart, zmianę progu ciszy (zostaje przy najbliższej części w tym samym miejscu nagrania) oraz eksport i import `.tpplaylist`.

**Decyzje autora do uwag po teście (10.12.2026)**
- Uwaga 8: przyczyną przywieszania są blokady sterownika OpenGL (Intel Arc) w rendererze glow biblioteki eframe; obejście (dodatkowe klatki po zmianie rozmiaru) jest wdrożone. Autor zlecił **próbę renderera wgpu (DirectX 12)** z pomiarem płynności, rozmiaru `.exe` i zgodności. Jeśli wypadnie lepiej, §3.1 zmieni się z glow na wgpu; jeśli gorzej, zostaje glow z obejściem.
- Przerwa po bloku dodanym do linii szczegółowej, gdy pauza tuż za nim nie jest zaznaczona: domyślne **0,6 s** (jak w kodzie). Gdy pauza za blokiem jest zaznaczona, przerwa = jej długość.

**Uwagi autora po drugim teście 1.1 (10.12.2026)**
13. „Usuń z biblioteki”: informacja, że plik jest użyty na innych playlistach, nie pojawia się w oknie widma. Wyskakuje na chwilę jako tekst na półprzezroczystym tle (dymek) i znika po 5 s, nie blokując innych działań.
14. Szerokość panelu „Playlisty” można zmieniać przeciągnięciem granicy z panelem „Zapisane fragmenty”, tak samo jak granicę między „Zapisanymi fragmentami” a „Wczytanymi plikami”.
15. Pozostałe krótkie komunikaty informacyjne (np. dodanie do kolejki, aktualność podziału na części, „nic do odtworzenia”, „brak zaznaczonych części”, raporty eksportu i importu playlisty, pominięte pliki, brakujący plik, informacja o historii przy usuwaniu nagrania) też pokazują się jako dymek z uwagi 13 zamiast w oknie widma (decyzja autora). Okna wymagające decyzji zostają oknami.
16. W linii szczegółowej jest przycisk z ikoną (gumka `clear`), który czyści linię z wrzuconych fragmentów, z podpowiedzią po najechaniu i cofaniem Ctrl+Z.
17. Dymek (uwagi 13 i 15) pojawia się na wysokości listy „Wczytane pliki”, a nie w oknie widma, i ma mniej przezroczyste tło (uwaga autora po trzecim teście, 10.12.2026). Pozostałe zmiany z drugiego testu autor przyjął.
