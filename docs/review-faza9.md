# Przegląd kodu – Faza 9 (wersja 1.1: odtwarzanie, dane, cofanie, aktualizacje, brak konsoli)

Data: 10.12.2026. Rola: `reviewer` (Opus 5.5, effort high). Kod nie był zmieniany.

Zakres: `git diff 133d504..HEAD` (commit wydania 1.0.1 → `509e285`; w repozytorium nie ma tagu
`v1.0.1`, jest tylko `v1.0.0`), bez zmian wyglądu i bez nieskomitowanych zmian w `crates\tp-app\`
(nad nimi pracuje równolegle `ui-dev`). Kolejność według zlecenia: utrata danych, silnik czasu
rzeczywistego, UI a dane, aktualizacje i start, testy.

Uruchomione (osobny katalog `CARGO_TARGET_DIR` na D, usunięty po pracy):
- `cargo test -p tp-store -p tp-core -p tp-audio -p tp-update -p tp-launcher --no-fail-fast`:
  434 testy ok, 0 błędów, 8 pominiętych (`#[ignore]`, jak dotąd).
- Mały program sprawdzający (crate tymczasowy, katalog danych tymczasowy) mierzący import
  `.tpplaylist` z linią i zapisanymi listami – patrz D1.
- Testów `tp-app` nie uruchamiano: `ui-dev` właśnie zmienia ten crate, a wynik dotyczyłby jego
  nieskomitowanego kodu.

Wagi (jak w `review-faza7.md`):
- **krytyczne** – realny atak albo utrata danych w normalnym użyciu;
- **ważne** – błąd z konkretnym scenariuszem, który trzeba naprawić przed wydaniem;
- **drobne** – niskie ryzyko albo jakość.

## Podsumowanie

| Waga | Liczba | ID |
|---|---|---|
| krytyczne | 0 | – |
| ważne | 2 | W1, W2 |
| drobne | 4 | D1–D4 |

---

## Ważne

### W1. Usunięcie nagrania z biblioteki nie sprawdza linii szczegółowej ani zapisanych list – plik znika bez ostrzeżenia, a zapisane fragmenty tracą dźwięk

- **Pliki:**
  - `crates/tp-app/src/panels/ops.rs:118-123` (`check_removal`) i `:129-143` (`delete_media`);
  - `crates/tp-app/src/app.rs:1415-1442` (`ask_remove_from_library`, okno `Dialog::RemoveMedia`);
  - `crates/tp-store/src/history.rs:246-259` (`history_references_media`: tylko `Change::media()`,
    czyli wstawienie/usunięcie pozycji);
  - `crates/tp-store/src/library.rs:356-399` (`remove_media_with` sprawdza tylko `playlist_item`);
  - `crates/tp-store/src/detail.rs:511-520` – `detail_references_media` istnieje („UI może
    uprzedzić przed usunięciem”), ale nikt jej nie woła (grep w `crates/tp-app/src`: 0 wywołań).
- **Opis:** część linii i zapisanej listy wskazuje nagranie hashem, bez klucza obcego (świadomy
  projekt). Ale kontrola przed usunięciem nagrania z biblioteki patrzy tylko na pozycje playlist
  i historię pozycji. Nagranie używane wyłącznie przez linię albo zapisane listy jest więc
  usuwane razem z plikiem `library\<sha>.<ext>`, a okno potwierdzenia o tym nie mówi.
- **Scenariusz błędu:**
  1. Nauczyciel otwiera `lekcja3.mp3` z pendrive'a. Pierwsza edycja tworzy „Moją playlistę”,
     a on dodaje 4 części dialogu do linii i zapisuje je jako „Fragmenty 1”.
  2. Usuwa pozycję `lekcja3.mp3` z playlisty. Linia i lista zostają, tak jak w projekcie.
  3. W „Wczytanych plikach” wybiera „Usuń z biblioteki”. `check_removal` widzi tylko krok
     historii z pozycją, więc okno mówi wyłącznie o czyszczeniu historii. Nauczyciel potwierdza.
  4. Plik w bibliotece zostaje skasowany. „Fragmenty 1” i linia pokazują „brak nagrania”,
     a PLAY je pomija. Bez pendrive'a z oryginałem tych fragmentów nie da się już odtworzyć.
  5. Ten sam skutek bez kroku 2: nagranie z importu `.tpplaylist`, które jest tylko w linii
     albo w liście (nie jest pozycją), znika bez żadnego ostrzeżenia o fragmentach.
- **Proponowana poprawka:** w `check_removal` dodać trzeci stan, „używane w linii lub zapisanych
  fragmentach” (`store.detail_references_media(media)`), najlepiej z nazwami playlist. Okno
  ma o tym wprost uprzedzić. Można też zablokować usunięcie jak przy `MediaInUse`. Dodać test
  `panels::ops` dla nagrania używanego tylko w linii i tylko w zapisanej liście.

- **Poprawione (`rust-dev`, 10.12.2026):** `check_removal` liczy też części linii i list
  (`ops::detail_usage`: `detail_references_media`, potem linie playlist i zapisane listy).
  `RemovalCheck::Confirm(RemovalWarnings { clears_history, detail: DetailUsage { lines, lists } })`;
  okno mówi, gdzie nagranie jest użyte (`pnl-dlg-remove-in-line`/`-in-lists`/`-in-line-lists`),
  przycisk „Usuń mimo to” (`pnl-dlg-remove-anyway`) i „Anuluj”; po zgodzie części pokazują
  „brak nagrania”. Testy: `tp-app --test panels_store`
  `usuwanie_z_biblioteki_uprzedza_o_linii_i_zapisanych_listach`,
  `tekst_okna_usuwania_mowi_gdzie_nagranie_jest_uzyte`.

### W2. Import `.tpplaylist`: nagrania używane tylko w linii szczegółowej albo w zapisanych listach omijają sondę treści (wideo) i zostają w bibliotece po odrzuceniu importu

- **Pliki:**
  - `crates/tp-app/src/intake.rs:83-117` (`vet_imported_playlist` sprawdza tylko
    `store.items(report.playlist)`);
  - `crates/tp-store/src/exchange.rs:1092-1139` (`plan_line` → `register_media`: nagrania części
    trafiają do tej samej listy `media`, co nagrania pozycji, i są rozpakowywane do `library\`).
- **Opis:** od Fazy 7 (P3-W4) nagranie z importu musi przejść `tp_audio::probe`: wideo
  w kontenerze dźwiękowym i nieczytelne pliki odrzucają cały import. Wersja 2 formatu wnosi
  nagrania, które nie są pozycjami playlisty, tylko częściami linii lub list. `fresh`
  w `vet_imported_playlist` liczy się wyłącznie z pozycji, więc tych nagrań nikt nie sprawdza.
- **Scenariusz błędu:**
  1. Plik `.tpplaylist` „z nagraniami” ma pustą listę `items`, a `detail.items` wskazuje
     `audio/<sha>.m4a`, który jest MP4 z obrazem (zgodny hash, rozmiar do 1 GiB).
  2. `tp-store` sprawdza hash i limity bajtów, rozszerzenie `m4a` przechodzi. Plik trafia do
     `library\`, a `vet_imported_playlist` nie ma czego sondować i zwraca `Ok`. Zasada „tylko
     dźwięk” (CLAUDE.md, §3 zlecenia, P3-W4) zostaje ominięta. Wideo nie zagra (dekoder odrzuci
     je przy PLAY), ale leży w bibliotece.
  3. Wariant ze śmieciami: gdy w tym samym pliku jedna pozycja jest nieczytelna, sprzątanie
     usuwa playlistę (kaskadowo także części) i tylko nagrania pozycji z `fresh`. Nagrania
     samych części zostają w tabeli `media` i w `library\`, do 4 GiB. Nie widać ich w żadnym
     panelu, więc użytkownik nie może ich usunąć.
- **Proponowana poprawka:** w `vet_imported_playlist` za nowe nagrania (`fresh`) uznać wszystkie
  nagrania spoza `before`, czyli `media_ids(store) − before`, a nie tylko nagrania pozycji. Te
  same nagrania sprzątać po odrzuceniu. Dodać test w `intake.rs` z linią lub listą wskazującą
  nagranie, które nie jest pozycją (wideo i plik nieczytelny).

- **Poprawione (`rust-dev`, 10.12.2026):** `vet_imported_playlist` sonduje wszystkie nagrania
  dodane przez import (`list_media − before`), także te tylko z linii i list; po odrzuceniu
  usuwa playlistę (kaskadowo linię i listy) i wszystkie te nagrania z `library\`. Test:
  `tp-app intake::tests::import_playlisty_sprawdza_nagrania_linii_i_zapisanych_list`.

---

## Drobne

### D1. Import linii i list jest kwadratowy, a duży eksport nie daje się z powrotem zaimportować

- **Pliki:** `crates/tp-store/src/exchange.rs:846-871` (`insert_planned_line`: każda część osobnym
  `Edit::AddDetailItem`); `crates/tp-store/src/command.rs:1500` (każde dodanie czyta całą linię
  `read_detail_rows`); `crates/tp-store/src/exchange.rs:238` (`max_json_bytes` = 8 MiB).
- **Pomiar (release, dysk D):** playlista z linią 1000 części i 25 zapisanymi listami po 1000
  części eksportuje się poprawnie, a jej import trwa **8,5 s**. Przez ten czas zadanie w tle
  trzyma transakcję zapisu, a `busy_timeout` wynosi 5 s. W tym czasie każdy zapis z wątku UI
  (komenda, autozapis sesji podczas odtwarzania) czeka do 5 s, a potem kończy się błędem
  „database is locked”. Przy 35 listach po 1000 części eksport też się udaje, ale import tego
  samego pliku odrzuca go („przekracza limit: playlist.json”).
- **Scenariusz:** spreparowany plik albo bardzo duża kolekcja fragmentów: okno zamiera na kilka
  sekund i pojawiają się błędy zapisu. Kopia zapasowa zrobiona eksportem bywa nie do
  wczytania. Danych to nie niszczy (transakcja importu jest całościowa).
- **Propozycja:** w imporcie wstawiać części linii jednym przebiegiem (pozycje 0..n bez ponownego
  czytania linii). Limit `playlist.json` zgrać z limitami 1000 × 200 albo sprawdzać rozmiar
  dokumentu przy eksporcie i ostrzegać.
- **Poprawione (`rust-dev`, 10.12.2026):** import wstawia linię i listy wsadowo (przygotowane
  zapytania w jednej transakcji, pozycje 0..n, bez czytania linii po każdej części); dodawanie
  części komendą liczy części jednym `COUNT`. Eksport pisze zwarty JSON i sprawdza dokument
  domyślnymi limitami importu (`check_export_limits` – pliku, którego import by nie przyjął,
  nie zapisuje), limit `playlist.json` podniesiony do 64 MiB (linia + 200 list × 1000 części).
  Testy: `tp-store --test detail_limits` `duzy_eksport_linii_i_list_wraca_importem_w_czasie_liniowym`
  (40 list × 1000 + linia: import 0,75 s w debug), `exchange::tests::*`.

### D2. Długość sekwencji bez górnej granicy: zakres części do `i64::MAX` z importu, gdy długość nagrania jest nieznana

- **Pliki:** `crates/tp-store/src/exchange.rs:1116` (przyjmuje `end` ≤ `i64::MAX`);
  `crates/tp-core/src/detail.rs:271-274` (bez przycięcia, gdy biblioteka nie zna długości –
  nagranie z importu, jeszcze nieotwierane); `crates/tp-audio/src/engine/sequence.rs:370-391`
  (`limit = s.frames.unwrap_or(u64::MAX)`, `t += len + gap` bez sprawdzenia przepełnienia).
- **Scenariusz:** w `.tpplaylist` dwie części mają `end` ≈ 9,2·10¹⁸ i wskazują nagranie, którego
  dekoder nie podaje długości (`symph.rs:120`, `mf.rs:129` zwracają wtedy `None`). Po PLAY na
  linii suma długości przepełnia `u64`. W kompilacji testowej program panikuje, w release
  wartość się zawija i układ osi ma błędne pozycje. Przy jednej takiej części sekwencja „gra”
  ciszę przez astronomiczny czas, a długość na ekranie jest absurdalna.
- **Propozycja:** w `plan_line` (import) odrzucać zakresy dłuższe niż rozsądny limit (np. 24 h
  przy 384 kHz). W `assemble` używać `checked_add`/`saturating_add` i odrzucać segment z błędem.
- **Poprawione (`rust-dev`, 10.12.2026):** `tp_core::MAX_SOURCE_FRAMES` = 24 h przy 384 kHz;
  `FrameRange::new` odrzuca koniec ponad granicę, `FrameRange::fit` przycina do znanej długości
  (albo do granicy), `plan_sequence` przycina zawsze, `len`/`clamp`/`len_frames` bez
  przepełnienia także dla zakresów zbudowanych z pól, `SequencePlan::len_frames_at` (u128).
  Import przycina części do znanej długości nagrania (za końcem – pominięcie z ostrzeżeniem),
  `detail_add` sprawdza zakres ponownie i przycina koniec; stare wiersze bazy są przycinane przy
  odczycie. Testy: `tp-core detail::tests::spreparowane_zakresy_sa_odrzucane_albo_przycinane_bez_paniki`,
  `tp-store --test detail_limits` (`spreparowane_zakresy_z_importu_…`, `zakresy_z_api_…`).
  Otwarte: `checked_add` w `tp-audio` `engine/sequence.rs` (poza zakresem; przy zakresach
  z granicą suma się nie przepełnia).

### D3. Jedno nagranie, którego nie da się otworzyć, blokuje odtwarzanie całej linii

- **Pliki:** `crates/tp-app/src/app/detail_ops.rs:262-271` (`play_line`: błąd `load_sequence` →
  komunikat i powrót do pliku); `crates/tp-audio/src/engine/sequence.rs:334-347` (`assemble`
  przerywa przy pierwszym błędzie `open_source`); `crates/tp-core/src/detail.rs` (`plan_sequence`
  pomija tylko brakujące pliki, ścieżkę sprawdza `is_file()` w `tp-store/src/detail.rs:496`).
- **Scenariusz:** linia ma 12 części z 3 nagrań. Plik jednego z nich jest uszkodzony albo to
  WMA/M4A na Windows „N” bez Media Feature Pack, albo to wideo z W2. PLAY na linii pokazuje
  tylko „nie można otworzyć pliku” i nic nie gra. Części brakujących nagrań są tymczasem
  pomijane z komunikatem `detail-skipped`.
- **Propozycja:** budować układ z pominięciem segmentów, których nie da się otworzyć. Błąd
  segmentu i tak niesie jego numer (`SequenceError::segment`), więc można je zgłosić
  w `skipped` i grać resztę.

- **Poprawione (`rust-dev`, 10.12.2026):** `detail::play::load_skipping_unreadable` – odcinki
  nagrania, którego nie da się otworzyć, są pomijane wszystkie naraz (każdy plik próbowany raz),
  reszta linii gra; części oznaczone `detail-part-unreadable`, jeden komunikat
  `detail-skipped-unreadable` (liczba i nazwy nagrań), błędy do dziennika; to samo przy zmianie
  linii w trakcie (`set_sequence`). Przy okazji punkt z D2: `engine/sequence.rs` sumuje długości
  bez przepełnienia (segment przycinany do końca osi, nasycenie w `end`/`gap_end`/`time_of`/
  `map_time`, bez alokacji). Testy: `tp-app detail::play::tests::linia_gra_mimo_nagrania_ktorego_nie_da_sie_otworzyc`,
  `--test detail_markers_store` `linia_gra_mimo_uszkodzonego_nagrania`,
  `tp-audio engine::sequence::tests::dlugie_zakresy_bez_przepelnienia_sumy`.

### D4. Pamięć podręczna widm nagrań linii nigdy się nie unieważnia

- **Pliki:** `crates/tp-app/src/app/detail_ops.rs:185-208` (`load_recordings`: wpis `None` albo
  wynik detekcji ciszy zostaje w `self.detail.recordings` na zawsze); grep: brak `clear`/usuwania.
- **Scenariusz:**
  1. Import `.tpplaylist` z linią: nagrania nie mają jeszcze `peaks`, więc w pamięci zapisuje
     się `None`. Użytkownik otwiera nagranie (cache widma powstaje), ale linia do restartu
     programu nie pokazuje przebiegu ani numerów części.
  2. Po zmianie progu ciszy podpis „część N” na linii nadal liczy się według starego progu.
  3. Pamięć rośnie o widma wszystkich nagrań, które kiedykolwiek były na linii którejkolwiek
     otwieranej playlisty.
- **Propozycja:** czyścić wpisy przy zmianie progu ciszy i po zbudowaniu cache widma nagrania;
  `None` traktować jako „spróbuj ponownie”. Ograniczyć pamięć do nagrań bieżącej linii i list.

- **Poprawione (`rust-dev`, 10.12.2026):** `detail::recordings::LineRecordings` – wpis ważny,
  dopóki plik `.peaks` ma ten sam rozmiar i czas zmiany; brak cache nie jest zapamiętywany
  (ponowna próba przy odświeżeniu), zmiana progu ciszy przelicza podział z poziomów w pamięci
  (`set_silence` → `rebuild_line_rows`), pamięć tylko dla nagrań bieżącej linii. Test:
  `tp-app --test detail_markers_store` `widma_linii_odswiezaja_sie_po_pojawieniu_i_zmianie_cache`.

---

## Sprawdzone bez zastrzeżeń (krótko)

**Utrata danych**
- Migracja 3 (`schema.rs`): jedna transakcja razem z wcześniejszymi (`apply_migrations`).
  Kopia `snapshots\<poprzednia>\` powstaje przed migracją (`db.rs:113-122`), a błąd kopii
  zatrzymuje start. Przeniesienie `session_state.detail` → `legacy_detail` tylko skleja teksty,
  więc uszkodzony zapis nie zatrzymuje migracji, a nieczytelny jest ignorowany. Kolumny
  `STRICT` + `CHECK` (zakres, przerwa ≤ 600 000, rozszerzenia audio, znacznik w zakresie),
  częściowy indeks unikalny znacznika startu, `AUTOINCREMENT`, kaskady z `playlist`
  i `detail_list`.
- `legacy_detail`/`adopt_legacy_detail`: odczyt odporny na brak lub uszkodzenie danych. Sprawdza
  istnienie nagrania, pozycji i playlisty. Przejęcie tylko do pustej linii, w jednej
  transakcji z usunięciem klucza, więc dzieje się raz. Bez kroku historii, co nie rozspójnia
  historii, bo identyfikatory się nie powtarzają.
- Powrót do 1.0.x (§4.3): `snapshot.rs` i `db.rs::open_for_app` bez zmian od 1.0.1, więc 1.0.x
  zrobi to samo co test `migracja_bazy_1_0_z_kopia_i_powrot_do_1_0`. Na `SchemaTooNew`
  przywraca kopię sprzed migracji (etykieta `pre_migration_label` = poprzednia wersja
  z `current.json`), a bazę 1.1 odkłada do `rolled-back-*`.
- Komendy `detail_*`/`detail_list_*`:
  - każda to jedna transakcja `execute`, a `Change::apply` sprawdza stan „przed”, więc
    rozbieżność daje `HistoryMismatch` i nic się nie zmienia;
  - odwrotności są kompletne, a kolejność zmian zgadza się z indeksem znacznika startu
    (najpierw zdjęcie, potem nowy; przy wczytaniu listy najpierw usunięcia);
  - `DetailListDelete` wymaga pustej listy, cofnięcie wstawia listę przed częściami;
  - limity 1000 części i 200 list, normalizacja nazw, kontrola playlisty przy każdym
    identyfikatorze (`working_detail`, `existing_list`);
  - komenda bez skutku nie trafia do historii, undo i redo działają po ponownym otwarciu
    (testy `detail_line`).
- `.tpplaylist` w wersji 2:
  - limity list i części są sprawdzane przed walidacją;
  - zły hash i rozszerzenie wideo odrzucają cały plik;
  - nieprawidłowy zakres, przerwa albo znacznik dają pominięcie z ostrzeżeniem, a nazwy są
    oczyszczane;
  - wpisy archiwum mają nazwy z zatwierdzonego hasha;
  - eksport zapisuje `version: 1` bez linii i list (1.0 go czyta), a `version: 2` z nimi (1.0
    odrzuca go jawnie);
  - pliki v1 importują się bez zmian.

**Silnik**
- Wątek urządzenia: w `rt.rs` tylko 2 poprawki bez alokacji i blokad (pusty blok końca rozpoczyna
  generację, wzmocnienie 0 za końcem). Test `engine_rt_noalloc` liczy alokacje w wątku
  urządzenia. `Timeline`/`RangePlan` alokują wyłącznie w wątku renderującym.
- Wyścigi `seqload`:
  - kolejność blokad jest stała (stan strumienia → stan wczytywania), a wątek wczytujący
    nigdy nie bierze blokady stanu strumienia;
  - dekodowanie i sinc działają poza blokadą;
  - czekanie na fragment ma limit 1 s, po nim jest cisza i `DecodeError`;
  - zakończenie wątku przez `Drop` (flaga + `notify_all`) nie ma zakleszczenia.
- Limit 32 MiB: okno ¾ w przód i ¼ wstecz, eviction po przekroczeniu. Ponad limit może zostać
  najwyżej jeden fragment i bufor `SourceReader`.
- Przeliczenia: `mul_div_round` i `duration_ms_to_frames` na u128, `FrameRange` ≤ `i64::MAX`,
  sinc w f64 (pozycje do 2⁵³). Wyjątek opisuje D2.
- Koniec zakresu: wyciszenie 5 ms do zera dokładnie w punkcie końca na osi planu, a wejście
  time-stretchu za końcem to zera. `RangeEnded` ustawia pauzę z pozycją `end`.
- Zmiana listy w trakcie: dopasowanie po `id`, `same_content` przed wymianą bez przerwy,
  `map_time` po ramce źródła, gdy zmienił się początek zakresu. Nowy format oznacza nowy
  strumień w tym samym miejscu, a koniec już wyrenderowany oznacza przeskok.

**UI a dane**
- `Selection::engine_ranges` liczy przez `schedule.to_schedule`, więc pauza pominięta ma długość
  0 i odpada. `detail_parts` bierze przerwę z `played_ms` zaznaczonej pauzy za częścią, 0, gdy
  pauza nie jest zaznaczona, a 600 ms przy samych częściach. Upuszczenie na pozycję `n` daje
  kolejne indeksy `n + i` (poprawne przy semantyce „po wyjęciu”).
- Fokus: klik na widmie lub linijce = widmo, linia lub upuszczenie = linia. PLAY według
  `play_target`. Wstrzymana sekwencja gra dalej, nowy znacznik Start w pauzie ustawia
  następne PLAY od znacznika.
- Zaznaczenie w sesji: ms rosnąco bez powtórzeń, przycięcie do długości nagrania, czyszczenie
  przy innym pliku. Esc, Delete i F2 nie działają w trakcie edycji tekstu
  (`egui_wants_keyboard_input`).

**Aktualizacje i start**
- `check_now`:
  - nie startuje drugiego wątku, gdy trwa automatyczne sprawdzenie albo „Zainstaluj”
    (`busy()`), tylko pokazuje jego wynik;
  - po `Installed` nie sprawdza ponownie;
  - przy `pinned`, zasadzie administratora i `failed_versions` przebieg `run_auto` daje
    `Available`, czyli tylko informację;
  - błędy sieci nie pokazują banera (`manual = false`);
  - `spawn_auto_with`/`spawn_install_with` działają tak samo jak dawne
    `*_for_context_with`, a testy liczą zapytania do serwera.
- Bez konsoli:
  - `windows_subsystem = "windows"` poza testami;
  - hak paniki zapisuje do `logs\app.log` (działa także z `panic = "abort"`), a `eprintln!`
    bez konsoli nie panikuje;
  - błąd `eframe` trafia do logu, a bez launchera także do okna komunikatu (z launcherem
    komunikat pokaże launcher);
  - `CREATE_NO_WINDOW` w `StdSpawner`, `restart_command`, `relaunch`;
  - skrypty uruchamiają exe przez `ProcessStartInfo`, nie zależą od konsoli.
- „O programie”: katalog z `LaunchContext::launcher_exe` (launcher w `%ProgramData%` jest
  ignorowany od K1), stałe nazwy plików i `is_file()`, a bez nich stały URL repozytorium.
  `ShellExecuteW("open")` bez parametrów (`lpParameters = NULL`) w osobnym wątku, więc nie ma
  miejsca na wstrzyknięcie argumentów.

**Testy a kryteria §13:** dwuklik i koniec przy 0,25/1,0/2,0× (`engine_range`, bit w bit
z wersją z szumem za końcem); linia z 2 nagrań 44,1/48 kHz, start od środka, zmiana listy
(`engine_sequence`); cofanie i restart (`detail_line`, ponowne otwarcie bazy); migracja i powrót do
1.0 (`detail_line`, kod `snapshot.rs` 1.0.1); `update_check_now` liczy zapytania. Kryterium „bez
trzasków na przeskokach” testy sprawdzają tylko w potoku offline (patrz niżej).

## Obszary niesprawdzone albo sprawdzone pobieżnie

- Wygląd (makieta A, ostre ikony, widmo przy 100/150/200%) – poza zakresem, pracuje `ui-dev`.
- Testy `tp-app` (`detail_markers_store`, `layout_overlap`, `update_check_now`, `i18n_keys`) –
  nieuruchamiane (zmiany `ui-dev` w drzewie roboczym), przejrzane tylko ich założenia.
- Widgety `detail/line.rs`, `detail/layout.rs`, `detail/marker_strip.rs`, `waveform/mod.rs`
  (przeciąganie, liczenie indeksu upuszczenia, dwuklik a klik) i `panels/detail_lists.rs`
  (dwuklik, F2, przeciąganie list) – przejrzane pobieżnie albo wcale.
- Koniec zakresu w ścieżce z resamplerem wyjścia (urządzenie 48 kHz, plik 44,1 kHz – częsty
  układ w trybie współdzielonym WASAPI): testy używają renderera offline albo urządzenia
  wirtualnego w częstotliwości pliku; brak testu i odsłuchu na prawdziwym urządzeniu.
- Czas otwierania plików sekwencji w wątku UI (`SequenceLayout::build` przy PLAY na linii
  z wieloma nagraniami M4A/WMA przez Media Foundation) – niezmierzony.
- Przeliczanie sinc dla źródeł > 48 kHz (np. 96–384 kHz) – tylko odczyt kodu.
- Powrót do 1.0.x prawdziwym plikiem `teacherplay-app.exe` 1.0.1 – niewykonany (instalacja autora
  nietknięta); ocena opiera się na niezmienionym kodzie `snapshot.rs`/`db.rs` i teście.
- `tp-audio/examples/play.rs`, `perf_budgets` (release) – nieprzeglądane i nieuruchamiane.
- `cargo deny` – nieuruchamiany (brak zmian w `Cargo.toml`/`Cargo.lock` w zakresie przeglądu).
