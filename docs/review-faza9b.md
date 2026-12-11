# Przegląd kodu – Faza 9b (wersja 1.1: zmiany po teście autora, przed wydaniem 1.1.0)

Data: 11.12.2026. Rola: `reviewer` (Opus 5.5, effort high). Kod nie był zmieniany.

Zakres: `git diff c7eceb0..HEAD` (od poprawek poprzedniego przeglądu do `7c8a462`), plus logika
z commitu `4694502` (wygląd makiety A: suwaki paska, licznik `bar_time`, czcionka zmienna
`fonts.rs`), bez samych kolorów. Kolejność według zlecenia: renderer wgpu i zapas glow, migracja 4
i powrót do 1.0.x, import `.tpplaylist` v3, „Zapisz jako…”, odtwarzanie i interfejs, rozmiar exe.

Uruchomione (`CARGO_TARGET_DIR` = `D:\DevCache\cargo-target`, pliki tymczasowe w
`D:\DevCache\temp\review9b\`, usunięte po pracy):
- `cargo test --workspace`: **700 testów ok, 0 błędów, 14 pominiętych** (`#[ignore]`: pomiary,
  karta dźwiękowa, DX12, internet, próbki wideo).
- `cargo test -p tp-app --test dll_hardening -- --ignored --nocapture` (profil debug, nie
  release – bez przebudowy całego drzewa z LTO): **2 ok** – `wgpu_dx12_tylko_z_system32`
  (Intel Arc, urządzenie DX12 + potok z shaderem przez FXC, wszystkie moduły z System32, brak
  `dxcompiler.dll`/`dxil.dll`) i `dzwiek_i_media_foundation_po_ograniczeniu_dll` (WMA przez
  Media Foundation, WASAPI gra 3 s cyfrowej ciszy, nic nie słychać).
- `cargo deny --offline check licenses`: ok.
- Rozmiar: odczyt istniejącego `D:\DevCache\cargo-target\release\teacherplay-app.exe` (zbudowany
  11.12.2026 00:07, po ostatnim commicie kodu `5f9a776`); release nie był budowany.

Wagi (jak w `review-faza9.md`):
- **krytyczne** – realny atak albo utrata danych w normalnym użyciu;
- **ważne** – błąd z konkretnym scenariuszem, który trzeba naprawić przed wydaniem;
- **drobne** – niskie ryzyko albo jakość.

## Podsumowanie

| Waga | Liczba | ID |
|---|---|---|
| krytyczne | 0 | – |
| ważne | 1 | W1 |
| drobne | 5 | D1–D5 |

---

## Ważne

### W1. Na komputerze bez DirectX 12 w karcie wgpu wybiera programowy WARP zamiast zapasu glow – zapas z `main.rs` w praktyce się nie włącza

- **Pliki:**
  - `crates/tp-app/src/main.rs:41-58` (zapas glow tylko, gdy `run_native` z wgpu zwróci błąd);
  - `crates/tp-app/src/renderer.rs:26-46` (`wgpu_options`: bez `native_adapter_selector`, bez
    odrzucenia karty programowej);
  - zależności: `wgpu-hal-30.0.2/src/dx12/adapter.rs:196-199` (WARP, „Microsoft Basic Render
    Driver”, ma `DeviceType::Cpu`), `wgpu-core-30.0.2/src/instance.rs:581-601` (`request_adapter`
    tylko sortuje – `Cpu` na końcu, ale go nie odrzuca, gdy nic lepszego nie ma),
    `egui-wgpu-0.38.0/src/lib.rs:225-250` (pierwsza pasująca karta wygrywa).
- **Opis:** komentarz w `main.rs` i PLAN §3.1 zakładają, że „gdy DirectX 12 nie działa (stara
  karta, maszyna wirtualna, pulpit zdalny)”, program przejdzie na glow. W Windows 10/11 DXGI
  zawsze wylicza też WARP (renderer DX12 na procesorze). Karta bez sterownika DX12 (WDDM 2.x)
  odpada przy `D3D12CreateDevice`, ale WARP zostaje, więc `request_adapter` kończy się sukcesem,
  `run_native` nie zwraca błędu i drugie `run_native` z glow nie następuje. Nic tego nie zapisuje
  w `logs\app.log` (wpis jest tylko przy błędzie wgpu), więc z logu nie widać, że program rysuje
  procesorem.
- **Scenariusz błędu:**
  1. Szkolny laptop z Intel HD Graphics 3000/4000 (Sandy/Ivy Bridge; Windows 10 działa, ale
     Intel nie wydał dla nich sterownika DX12) albo stary Radeon HD 5000/6000. Wersja 1.0.x
     rysowała tam przez OpenGL na karcie.
  2. Po aktualizacji do 1.1.0 wgpu wybiera WARP. Okno działa, start jest potwierdzony, więc
     launcher niczego nie cofa.
  3. W trakcie odtwarzania program rysuje każdą klatkę (płynny kursor, uwaga 7) procesorem przy
     60 Hz. Budżet „CPU ≤ 3% w trakcie odtwarzania” (§3.5) jest tam prawie na pewno przekroczony.
     Na słabym dwurdzeniowym procesorze obok time-stretchu rośnie też ryzyko niedoborów
     dźwięku. Nauczyciel widzi wolniejszy program niż 1.0 i nie ma żadnego przełącznika.
  4. Ten sam skutek dotyczy maszyn wirtualnych z kartą 3D bez DX12, gdzie glow (OpenGL 3+)
     działałby na GPU. W maszynie bez żadnego GPU WARP to dobry wybór, bo OpenGL 1.1 z GDI
     nie uruchomi glow.
  - Skutki nie są zmierzone (nie ma tu takiej karty), ale wybór WARP wynika wprost z kodu wgpu.
- **Proponowana poprawka:** w `wgpu_options` ustawić `native_adapter_selector`, który odrzuca
  `DeviceType::Cpu`. Błąd `CustomNativeAdapterSelectionError` uruchamia wtedy istniejący zapas
  glow. Gdy glow też się nie uda (VM bez GPU), trzecia próba: wgpu z WARP. Do `logs\app.log`
  zapisywać przy każdym starcie użyty renderer i kartę (`AdapterInfo` z `cc.wgpu_render_state`).
  Test: jednostkowy dla selektora (lista z samą kartą `Cpu` → błąd, z `IntegratedGpu` + `Cpu`
  → zintegrowana) i ręczny w `dll_hardening` z `force_fallback_adapter: true` (WARP po
  `harden_dll_search` – też tylko System32) z pomiarem CPU.
- **Poprawione (`ui-dev`, 11.12.2026):** kolejność prób `tp_app::renderer::ATTEMPTS`:
  wgpu DX12 tylko na karcie sprzętowej (`native_adapter_selector` z czystą funkcją
  `choose_adapter`: karty zgodne z oknem, zintegrowana przed osobną, WARP odrzucony – typ `Cpu`
  albo identyfikator 0x1414/0x008C), potem glow, a wgpu z WARP dopiero, gdy glow też zwróci
  błąd. Wszystko w jednym procesie przed potwierdzeniem startu (launcher widzi jeden zwykły
  start). `logs\app.log` przy każdym starcie: `renderer: …; adapter: <nazwa> (<typ>, vendor,
  device, driver)`, przy zapasie `renderer <próba> failed: <błąd>; fallback: <następna>`; log
  ponad 1 MiB przechodzi do `app.old.log`. Testy: `renderer::tests` (m.in.
  `sam_warp_to_blad_proby_sprzetowej`, `wybor_karty_sprzetowej`, `kolejnosc_prob`,
  `karta_bez_powierzchni_odpada`), `fonts::tests::duzy_log_przechodzi_do_app_old_log`,
  `dll_hardening -- --ignored` (`wgpu_dx12_tylko_z_system32` – karta wybrana jak w oknie,
  `wgpu_warp_tylko_z_system32` – WARP po `harden_dll_search` też tylko z System32 i FXC).
  Ręcznie (okno z `TEACHERPLAY_DATA_DIR` w `D:\DevCache\temp`, wymuszenia tymczasowe, usunięte):
  zwykły start – Intel Arc, `IntegratedGpu`, DX12; wymuszony błąd karty – glow na Intel Arc
  (OpenGL 3.3); błąd karty + OpenGL programowy (GDI Generic 1.1, jak VM bez GPU) – glow
  zwraca błąd „requires opengl 2.0+”, start na WARP; za każdym razem te same okna procesu co
  zwykle, kod wyjścia 0. Uwaga: błąd glow z paniką w eframe (np. brak formatu pikseli) przy
  `panic = "abort"` kończy proces bez próby WARP – launcher liczy to wtedy jak awarię (jak
  przed poprawką); gdy zawiodą wszystkie trzy próby, kod wyjścia ≠ 0 i zwykły crash-fallback
  (powrót do poprzedniej wersji może pomóc, gdyby winna była nowa wersja).

---

## Drobne

### D1. Edycja przerwy w linii: przerwa dłuższa niż 30 s – strzałka ↑ ustawia 0,1 s, a kółko w górę skraca ją do 30 s

- **Pliki:** `crates/tp-app/src/detail/line.rs:45` (`GAP_EDIT_MAX_MS` = 30 s), `:48-58`
  (`step_gap` przycina do 0–30 s, `parse_gap` odrzuca > 30 s), `:359-378` (kółko), `:667-686`
  (strzałki w polu); źródło dłuższych przerw: `crates/tp-app/src/waveform/selection.rs:286`,
  `:314` (przerwa = zaznaczona pauza za częścią, do `MAX_GAP_MS` = 600 s) i import `.tpplaylist`.
- **Scenariusz:**
  1. Nagranie egzaminacyjne ma 45-sekundową pauzę na odpowiedź. Nauczyciel zaznacza część
     i pauzę za nią i przeciąga je na linię, więc przerwa wynosi 45 s, zgodnie z zasadą §13.
  2. Klik na pigułkę „45” otwiera pole z „45”. Strzałka ↑: `parse_gap("45")` i
     `parse_gap(initial)` dają `None`, `base = 0`, `step_gap(0, +1)` = 100 ms. Zapisuje się
     przerwa 0,1 s zamiast 45,1 s.
  3. Kółko nad pigułką (w górę albo w dół) daje `step_gap(45000, ±1)` → 30 000. Przerwa skraca
     się do 30 s, także przy ruchu „w górę”. Wpisanie „45” jest odrzucane jako błędne, choć
     baza przyjmuje do 600 s.
  4. Touchpad wysyła zdarzenia kółka w wielu klatkach z rzędu. Każda klatka to osobna komenda
     `detail_set_gap` i osobny krok Ctrl+Z (dziesiątki kroków i transakcji przy jednym geście).
  - Wszystko cofa Ctrl+Z, więc danych to nie niszczy.
- **Propozycja:** wspólna granica z `tp_core::MAX_GAP_MS` (albo `step_gap` nie zmniejsza
  wartości powyżej granicy przy kroku w górę i liczy od bieżącej przerwy, a nie od 0). Kroki
  kółka sumować w `MouseWheelUnit::Point` do pełnego ząbka. Test: `step_gap(45_000, ±1)`,
  strzałka w polu z wartością > 30 s.
- **Poprawione (`ui-dev`, 11.12.2026):** reguła „pole ogranicza tylko zmiany użytkownika”:
  krok (kółko, strzałka) liczy się od bieżącej przerwy; w górę nie wychodzi ponad 30 s, a
  przerwa już dłuższa zostaje bez zmian (↑ nic nie robi), w dół skraca się o 0,1 s (45 → 44,9 s);
  wpisać można 0–30 s, niezmieniony tekst („45”) niczego nie zmienia. Strzałka w polu z
  tekstem spoza zakresu liczy od bieżącej przerwy części, nie od 0. Kółko w punktach
  (touchpad) zbiera ruch do pełnego kroku (40 pt), więc jeden gest nie daje kroku Ctrl+Z w
  każdej klatce. Testy `detail::line::tests::przerwa_ponad_30_s_nie_jest_psuta_krokiem`,
  `strzalki_w_polu_przy_przerwie_ponad_30_s` (prawdziwe pole edycji, ↑/↓),
  `kolko_i_touchpad_krokami`.

### D2. „Zapisz jako…” – kopia kilkoma komendami: po przerwaniu procesu zostaje niepełna playlista z historią, a części bez nagrania w bibliotece nie trafiają do kopii

- **Pliki:** `crates/tp-app/src/panels/ops.rs:60-120` (`save_playlist_as`, `copy_detail`,
  `fill_line`), `crates/tp-app/src/app.rs:1803-1825`.
- **Co sprawdzone:** źródłowa playlista jest tylko czytana (`detail_lists`, `detail_line`), a
  komendy idą wyłącznie do nowej playlisty, więc danych źródła nie da się stracić. Błąd w połowie
  (`Err`) usuwa nową playlistę (kaskada: pozycje, opisy, linia, listy). Historia nowej playlisty
  jest czyszczona na końcu, a źródłowa pozostaje nietknięta.
- **Scenariusz:**
  1. Playlista ma 150 zapisanych list. Kopia to ok. 4 transakcje na listę w wątku UI. Gdy w
     tym czasie proces zostanie zamknięty (zawieszenie, zanik zasilania laptopa,
     `panic = "abort"`), zostaje playlista o nadanej nazwie z częścią list i z historią kroków
     kopiowania. Ctrl+Z w niej cofa pojedyncze kroki kopii. Użytkownik może jej nie odróżnić od
     pełnej.
  2. `let _ = store.delete_playlist(id)` pomija błąd usuwania (np. „database is locked” przy
     trwającym imporcie w tle, D1 poprzedniego przeglądu). Niepełna kopia zostaje wtedy bez
     ostrzeżenia, a komunikat dotyczy tylko pierwotnego błędu.
  3. Części linii i list, których nagranie usunięto z biblioteki („Usuń mimo to”, W1 poprzedniego
     przeglądu), źródło trzyma jako hash z „brak nagrania”. Po ponownym dodaniu pliku znowu
     grają. W kopii przepadają na stałe (`media_by_hash` → pominięcie), a dymek
     `detail-skipped` mówi tylko o „pominiętych częściach”. Odbiega to od kryterium „ta sama
     linia szczegółowa i zapisane listy”.
- **Propozycja:** `Store::duplicate_playlist(source, name)` w `tp-store` – jedna transakcja
  kopiująca wiersze (pozycje z pauzami, znacznikami i opisami, `detail_item` z hashami, także
  bez nagrania, `detail_list`), bez historii. Przy okazji raport do `logs\app.log`, gdy
  usunięcie niepełnej kopii się nie uda.
- **Poprawione (11.12.2026):** `Store::duplicate_playlist` / `duplicate_playlist_with` w
  `tp-store/src/duplicate.rs` kopiuje pozycje z modyfikacjami, linię i zapisane listy jedną
  transakcją, razem z plikami z listy spoza playlisty; historia kopii pusta, błąd nie zostawia
  nic (nie trzeba już usuwać niepełnej kopii). Części bez nagrania są kopiowane jako „brak
  nagrania”, a dymek `pl-copy-missing-recordings` podaje ich liczbę. `ops::save_playlist_as`
  korzysta z nowego API; testy w `tp-store/tests/duplicate_playlist.rs` i `tp-app`.

### D3. Znacznik czasu kursora czasem pochodzi z nowszego callbacku niż pozycja – rzadki „przystanek” i skok kursora o ok. jeden okres bufora

- **Pliki:** `crates/tp-audio/src/engine/player.rs:886-887` (`status()`: najpierw
  `self.position()`, potem osobno `self.position_at()`), `:831-841` (`position_at` ładuje `pos`
  drugi raz i zwraca znacznik dla tej nowej wartości), `crates/tp-app/src/playhead.rs:104-113`.
- **Scenariusz:** callback urządzenia trafia między dwa odczyty w `status()` (okno kilku µs co
  ok. 10 ms, więc mniej więcej raz na kilkaset klatek). `PlayerStatus` niesie wtedy pozycję P1
  ze znacznikiem chwili P2. Interpolacja jest o jeden okres bufora za kursorem, a `Playhead` nie
  cofa się, więc kursor stoi przez klatkę, a w następnej przeskakuje o klatkę + okres bufora.
  Przy 144 Hz (6,9 ms) i buforze WASAPI 10–20 ms to skok większy niż jedna klatka (kryterium
  uwagi 7). Licznik czasu skacze razem z kursorem. Bez wpływu na dźwięk, alokacje i blokady:
  w `rt.rs` jest tylko `Instant::now()` i dwa zapisy atomowe.
- **Propozycja:** jeden odczyt `pos` w `status()` i z niego zarówno pozycja (`map_position`),
  jak i `position_ns(pos)`, np. `fn position_with_time(&self) -> (u64, Option<Instant>)`.
- **Poprawione:** seqlock na atomikach w `rt.rs` (`Shared::publish_position` w callbacku:
  licznik `pos_seq` nieparzysty → `pos` + `pos_ns` → parzysty; `Shared::position_stamped` ponawia
  odczyt po stronie UI), a `Player::status()` bierze pozycję i znacznik z jednego odczytu
  (`position_pair`). API dla `tp-app` bez zmian. Test
  `engine::rt::tests::pozycja_i_znacznik_zawsze_z_jednego_zapisu` (pisarz i czytelnik w dwóch
  wątkach; z wyłączonym sprawdzeniem licznika test pada) oraz `callback_bez_alokacji` i
  `watek_audio_bez_alokacji` (0 alokacji).

### D4. Raport importu/eksportu w dymku znika po 5 s także przy zminimalizowanym oknie

- **Pliki:** `crates/tp-app/src/toast.rs:241-272` (czas liczony od `show`, niezależnie od tego,
  czy okno jest widoczne); eframe przy zminimalizowanym oknie dalej wywołuje UI
  (`sleep_if_invisible_or_minimized`), więc dymek dostaje czas startu i wygasa niewidziany.
- **Scenariusz:** import dużego `.tpplaylist` z nagraniami trwa kilkadziesiąt sekund. Nauczyciel
  minimalizuje okno. Raport `pnl-imported-missing` („brakuje N nagrań”) pojawia się i wygasa,
  zanim okno wróci. Przed uwagą 15 tekst czekał na pasku do następnej akcji. Błędy z decyzją
  i błędy importu zostają na pasku, więc giną tylko informacje.
- **Propozycja:** liczyć `shown` od pierwszej klatki, w której okno jest widoczne i ma fokus
  (`viewport().minimized`/`focused`), albo zatrzymywać zegar dymków przy zminimalizowanym oknie.
- **Poprawione (`ui-dev`, 11.12.2026):** zegar dymków stoi, gdy okno jest zminimalizowane
  (`Toasts::set_window_visible` co klatkę z `viewport().minimized`): dymek widoczny przed
  minimalizacją dostaje resztę swoich 5 s po powrocie okna, a raport, który przyszedł w tle,
  pełne 5 s od powrotu; w tle bez zaplanowanych klatek. Fokus nie jest wymagany (okno widoczne
  obok innego programu liczy czas). Test `toast::tests::czas_plynie_tylko_przy_widocznym_oknie`.

### D5. Rozmiar `teacherplay-app.exe`: zapas 507 KiB do 15 MiB, a PLAN §3.5 mówi „15 MB”

- **Pliki:** `scripts/release-common.ps1:18` (`App = 15 * 1048576`), `PLAN.md` §3.5 („`.exe`
  aplikacji ≤ 15 MB”), `Cargo.toml` (`opt-level = "s"` dla naga/wgpu-core/wgpu-hal).
- **Pomiar:** `teacherplay-app.exe` (release, kod `5f9a776`) = 15 209 472 B = 14,505 MiB.
  Zapas wynosi 519 168 B (3,3%). Podpis Authenticode dodaje zwykle 10–20 KB, a kontrola
  budżetu w `build-release.ps1:126` jest przed podpisem, więc teraz to nie zagraża.
- **Ryzyko:**
  1. Przy dziesiętnym odczycie „15 MB” z PLAN (15 000 000 B) budżet jest już przekroczony
     o 209 KB, więc jednostkę trzeba ujednolicić.
  2. Każda kolejna funkcja z nową zależnością (np. zmiana wersji wgpu/naga, nowe ikony
     wkompilowane w exe) może przekroczyć 15 MiB. `build-release.ps1` zatrzyma wtedy wydanie,
     dopiero gdy release jest już gotowy do podpisu.
- **Propozycja:** w PLAN §3.5 zapisać „15 MiB” (jak skrypty). Do CI dodać informacyjny krok z
  rozmiarem exe release, żeby wzrost było widać przy każdym PR. Gdyby zabrakło miejsca, można
  dać `opt-level = "s"` kolejnym crate'om wgpu (`egui-wgpu`, `gpu-allocator`). Każde takie
  cięcie trzeba sprawdzić pomiarem CPU. Wejścia WGSL w `naga` nie da się wyłączyć, bo
  egui-wgpu podaje shader w WGSL.
- **Poprawione (`ui-dev`, 11.12.2026):** `teacherplay-app.exe` release 15 213 056 B (HEAD
  `44f5a2f`) → **13 865 984 B** (13,22 MiB, poniżej 15 000 000 B i 15 MiB; zapas 1,13 MB).
  Sposób: `opt-level = "s"` w `Cargo.toml` dla 31 crate'ów działających przy starcie, zapisie,
  imporcie lub aktualizacji (SQLite, zip/deflate/zopfli, SHA-256, Fluent, SVG/PNG, tagi
  nagrań, `tp-store`, `tp-update`, `tp-launcher`, `tp-i18n`); silnik dźwięku, time-stretch,
  dekodery, `tp-app`, egui/epaint, `egui-wgpu` i winit bez zmian (próba z nimi dawała tylko
  60 KB więcej oszczędności). `lto`, `codegen-units = 1`, `strip`, `panic` już były zgodne z
  §3.5. Bez zmian zależności (`Cargo.lock`, licencje bez zmian). Pomiar
  (`scripts\perf-budgets.ps1 -NoBuild`): CPU silnika 0,25–2,0× ≤ 0,07%, opóźnienia przewijania
  ≤ 10,4 ms, przeskok + bufor karty 43 ms, CPU programu w odtwarzaniu 0,67%, w bezczynności
  0,007%, launcher 817 152 B; `frame_budget` (release): najdłuższa klatka 5,0 ms. Otwarte dla
  autora: (1) jednostka w PLAN §3.5 („15 MB” vs 15 MiB w skryptach) – teraz spełnione w obu;
  (2) dalsze ~ kilkaset KB dałoby wyłączenie zopfli (`zip` z `deflate-flate2-zlib-rs` zamiast
  `deflate` w `tp-store` i `tp-update` – poza zakresem tej poprawki); (3) zduplikowane
  `miniz_oxide` 0.8/0.9 (png vs flate2) i `hashbrown` – z zależności, bez wpływu z naszej strony.

---

## Sprawdzone bez zastrzeżeń (krótko)

**Renderer wgpu/DX12 i zapas glow**
- DLL tylko z System32 w każdej ścieżce: `harden_dll_search` jest pierwszą instrukcją `main` i
  obejmuje cały proces, czyli obie próby `run_native` w tym samym procesie i każdy kolejny
  proces z launchera. wgpu-hal ładuje po nazwie `d3d12.dll`, `dxgi.dll`, `dcomp.dll` i
  `d3dcompiler_47.dll` (FXC). `dxcompiler.dll` tylko przy `Dx12Compiler::Dxc*`, czego nie ma.
  `renderdoc.dll` tylko „już załadowany”. Agility SDK jest wyłączone (`agility_sdk: None`, exe
  nie eksportuje `D3D12SDKVersion`). glow ładuje `opengl32.dll` (System32), a sterownik ICD
  pełną ścieżką z DriverStore. Bez zmiennych `WGPU_*` (`instance_descriptor` budowany wprost).
  Potwierdza to test `wgpu_dx12_tylko_z_system32` (uruchomiony, ok).
- Błędy startu wgpu (brak adaptera, `request_device` z limitami, brak formatu powierzchni,
  `create_surface`) wracają z `run_native` jako `Err`, zanim powstanie program (`created`
  ustawiane dopiero w kreatorze, po `set_window`). Wtedy zapas glow, a baza i wątki programu
  jeszcze nie istnieją.
- Utrata urządzenia (TDR, aktualizacja sterownika w trakcie lekcji) to w wgpu
  `ErrorType::DeviceLost`, który nie trafia do domyślnego, panikującego handlera
  (`wgpu_core.rs:304`). Panika (`panic = "abort"`) jest możliwa tylko przy błędzie walidacji
  albo braku pamięci GPU. Przy starcie dzieje się to przed kreatorem: proces kończy się kodem
  ≠ 0 bez potwierdzenia, launcher liczy awarię i po 2 z rzędu wraca do 1.0.x. Migracja jeszcze
  się nie odbyła, więc dane są bezpieczne. Po starcie panika następuje już po `confirm_started`
  i nie cofa wersji. Na sprawnym DX12 i na WARP egui tych błędów nie wywołuje.
- Zapas nie zostawia okien ani procesów: okno pierwszej próby jest niewidoczne (eframe pokazuje
  okno po pierwszej klatce) i znika razem z `Arc<Window>` przy `?` w `init_run_state`. AccessKit
  i wątek `tp-started` powstają dopiero później. Pętla winit jest wspólna (`run_and_return`),
  bez dodatkowego procesu.
- Obejście `RESIZE_CALM` działa tylko z glow (`frame.gl().is_some()`), a przy zminimalizowanym
  oknie eframe usypia pętlę (bez kręcenia CPU mimo `request_repaint` co klatkę).

**Migracja 4 i powrót do 1.0.x**
- `MIGRATION_4` tworzy tylko tabelę `part_note` (`STRICT`, `CHECK` długości 1–200 znaków, zgodne
  z `normalize_part_note` liczącym znaki Unicode, `UNIQUE(item_id, at_frame)`, kaskada
  z `playlist_item`; `foreign_keys` włączone w `db.rs:163`). `playlist_item` nigdzie nie jest
  „REPLACE”-owane, więc kaskada nie skasuje opisów przy edycji pozycji.
- 1.0.0 i 1.0.1 mają schemat 2 (`git show v1.0.0`). Test `part_notes::migracja_baz_1_0_i_1_1_z_kopia_i_powrotem`
  (uruchomiony): kopia `snapshots\<poprzednia>\` w starym schemacie przed migracją, dane i stary
  zapis historii (bez `notes`, `#[serde(default)]`) działają po migracji, powrót (`find_restore_point`
  + `restore_snapshot`) przywraca schemat 2 i odkłada bazę z opisami do `rolled-back-*`,
  a ponowna aktualizacja migruje przywróconą bazę od nowa. `write_snapshot` zastępuje
  starszą kopię o tej samej etykiecie, więc druga aktualizacja z 1.0.1 nie przywróci kiedyś
  nieaktualnej kopii.
- Komendy opisów: `Change::PartNote` sprawdza stan „przed” (rozbieżność → `HistoryMismatch`),
  odwrotność symetryczna, limit `MAX_PART_NOTES` przy nowym opisie, kotwica `< MAX_SOURCE_FRAMES`,
  kopia opisów w `ItemSnapshot` (usunięcie pozycji i cofnięcie je przywraca), `CopyItem` kopiuje
  opisy.

**Import `.tpplaylist` v3**
- `FORMAT_VERSION` = 3, starsze 1/2 bez zmian (`notes` z `#[serde(default)]`), nowsze odrzucane.
  Eksport pisze najniższą potrzebną wersję (1.0 odrzuci plik z opisami jawnie, nie gubi ich
  po cichu).
- Limity przed zapisem: 100 000 opisów w pliku i `MAX_PART_NOTES` na pozycję (licząc przed
  usunięciem duplikatów), dokument JSON ≤ 64 MiB. Tekst przez `normalize_part_note` (sterujące
  i znaki kierunku tekstu usunięte, ≤ 200 znaków), pusty / kotwica poza `MAX_SOURCE_FRAMES` /
  za znaną długością nagrania → pominięcie z `InvalidPartNote`, ta sama ramka → ostatni wygrywa
  (`BTreeMap`, zgodnie z `UNIQUE`). Zapis w transakcji importu. Opisy nie wnoszą nowych nagrań,
  więc sonda treści z W2 (`vet_imported_playlist`: wszystkie nagrania spoza `before`) obejmuje
  cały import bez zmian.

**Odtwarzanie i interfejs**
- `rt.rs`: w callbacku tylko `Instant::now()` (QPC) i dwa zapisy atomowe Release, bez alokacji
  i blokad (`engine_rt_noalloc` ok). `Playhead`: nie cofa się poza przewinięciem (> 2 × 0,1 s),
  nie przekracza `range.end`/długości, wyprzedzenie ≤ 0,1 s × tempo, zerowanie przy pauzie,
  tempie, trybie i zakresie. Kursor widma, linii i licznik z jednego `smoothed_status`.
- Grupy po „Wykryj części”: grupy rozłączne (sort + dedup), odcinki przypisane środkiem, każdy klik
  wraca do zwykłego zaznaczenia, przeciągnięcie jednej grupy daje jeden blok, przerwa po bloku
  ≤ `MAX_GAP_MS`.
- Opisy części: pole opisu kluczowane początkiem części (po zmianie podziału część nie zostanie
  pomylona; wtedy brak komendy), `note_command` → jedna komenda, `f2_target` według fokusu
  (widmo → opis, listy → nazwa, linia → nic), pozycja powstaje przy pierwszym opisie jak przy
  pauzach.
- Dymki: stos ≤ 3, kolejka FIFO bez duplikatów, ten sam tekst odnawia czas, warstwa
  `Order::Tooltip` bez widgetów (bez fokusu i blokady wejścia), klatka na końcu dymka wpuszcza
  czekający. Błędy z decyzją i błędy bazy/importu zostają oknem lub paskiem (uwaga 15).
- Logika z `4694502`: `bar_time` bez przepełnienia (≤ 24 h × 384 kHz × 1000), suwak tempa po
  indeksach `TEMPO_STEPS`, czcionka zmienna czytana z katalogu systemowego i sprawdzana
  `check_font` + oś `wght` przed przekazaniem do egui.

## Obszary niesprawdzone albo sprawdzone pobieżnie

- Prawdziwa maszyna bez DX12 (stare GPU, VM, pulpit zdalny, Piaskownica): ani wybór WARP (W1),
  ani zapas glow nie były uruchamiane. Zapas glow znam tylko z opisu próby wymuszonej porażką
  w PROGRESS.md.
- Zachowanie po utracie urządzenia DX12 (TDR) w trakcie lekcji: z kodu wynika brak paniki, ale
  nie sprawdzono, czy okno po tym dalej się odświeża (egui-wgpu nie odtwarza urządzenia).
- `dll_hardening` tylko w profilu debug (warstwa walidacji wgpu włączona). Wariant release
  (`InstanceFlags` puste) nieuruchamiany, ale zestaw ładowanych bibliotek się nie zmienia.
- Wygląd, położenie dymków, `layout_view.rs`, `settings.rs` (karty, listy rozwijane),
  `panels/view.rs`, `waveform/mod.rs` (przeciąganie, kółko, suwak przewijania), pole opisu
  w oknie – przejrzane pobieżnie, w oknie nieoglądane.
- Testy pomiarowe `#[ignore]` (`frame_budget`, `perf_budgets`), pomiar CPU/RAM wgpu – nieuruchamiane.
- Powrót do 1.0.x prawdziwym `teacherplay-app.exe` 1.0.1 i instalatorem – niewykonany (instalacja
  autora nietknięta); ocena opiera się na teście i niezmienionym `snapshot.rs`/`db.rs`.
