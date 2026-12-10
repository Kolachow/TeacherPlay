# Przegląd kodu – Faza 7 (poprawność, bezpieczeństwo aktualizacji)

Data: 10.12.2026. Rola: `reviewer` (Opus 5.5, effort high). Kod nie był zmieniany.

Zakres i kolejność według zlecenia: aktualizacje i uruchamianie, utrata danych, audio, kod z Fazy 0 i kod napisany przez Sonnet, reszta pobieżnie. Uruchomione: `cargo deny check` (advisories, bans, licenses, sources: ok), `cargo test -p tp-audio --test engine_player` (6 razy bez obciążenia: ok; 3 razy przy obciążeniu 22 rdzeni: 1 błąd, patrz D1).

Wagi:
- **krytyczne** – realny atak albo utrata danych w normalnym użyciu;
- **ważne** – błąd z konkretnym scenariuszem, który trzeba naprawić przed 1.0;
- **drobne** – niskie ryzyko albo jakość.

„Do sprawdzenia” oznacza, że kod jest sprawdzony, ale część scenariusza zależy od zachowania Windows albo GitHuba, którego tu nie da się potwierdzić.

## Podsumowanie

| Waga | Liczba | ID |
|---|---|---|
| krytyczne | 2 | K1, K2 |
| ważne | 4 | W1, W2, W3, W4 |
| drobne | 8 | D1–D8 |

---

## Krytyczne

### K1. Bezpośredni start `teacherplay-app.exe` (np. przypięcie do paska zadań) omija sprawdzanie podpisu i ufa plikowi `TeacherPlay.exe` z katalogu zapisywalnego dla wszystkich

- **Pliki:**
  - `crates/tp-launcher/src/client.rs:66-91` (`from_app_exe`, wiersze 83-84);
  - `crates/tp-launcher/src/client.rs:108-113` (`restart_command`);
  - `crates/tp-app/src/update/mod.rs:329` i `:337-341`;
  - `crates/tp-update/src/install.rs:205-210`;
  - brak `AppUserModelID` i `RelaunchCommand` w całym `crates/` (grep).
- **Opis:**
  - Okno programu nie ustawia `AppUserModelID` ani `System.AppUserModel.RelaunchCommand`. Windows przypina więc do paska zadań (i zapisuje na liście skoków) ścieżkę działającego procesu, czyli `…\versions\<w>\teacherplay-app.exe`, a nie launcher.
  - Start z takiego przypięcia nie przechodzi przez `VerifyingSpawner`.
  - `LaunchContext::detect()` nie ma wtedy zmiennych launchera i używa `from_app_exe`. Ta funkcja uznaje za launcher plik `<katalog stanu>\TeacherPlay.exe`, jeśli istnieje.
  - W instalacji „dla wszystkich” katalog stanu to `%ProgramData%\TeacherPlay`, w którym każdy użytkownik może pisać (`installer/TeacherPlay.iss:141`).
- **Scenariusz ataku (instalacja „dla wszystkich”):**
  1. Nauczyciel A (administrator) przypina działający TeacherPlay do paska zadań.
  2. Uczeń albo inny użytkownik B, gdy A jest wylogowany, podmienia `C:\ProgramData\TeacherPlay\versions\1.3.0\teacherplay-app.exe` na własny program. Plik nie jest wtedy w użyciu, a ACL `users-modify` na to pozwala.
  3. A klika przypiętą ikonę i uruchamia kod B ze swoimi uprawnieniami, bez żadnej kontroli podpisu.
  4. Wariant bez podmiany exe: B kładzie `C:\ProgramData\TeacherPlay\TeacherPlay.exe`. Gdy A, uruchomiony z przypięcia, kliknie „Wróć do poprzedniej wersji” albo „Uruchom ponownie teraz”, `restart_command` uruchamia plik B.
  5. Ten sam plik staje się wzorcem wydawcy w `Updater::for_launch_context` (`install.rs:206`). Niepodpisany wzorzec oznacza `ExpectedPublisher::AnyTrusted`.
- **Skutek także w trybie per-user:** przypięcie przestaje działać po drugiej aktualizacji, bo `sweep` usuwa stary katalog wersji. To kłóci się z zasadą stałego skrótu z §4.1.
- **Proponowana poprawka:**
  1. Ustawiać na oknie (`SHGetPropertyStoreForWindow`) `AppUserModelID` oraz `RelaunchCommand`/`RelaunchDisplayNameResource`, wskazujące launcher z `TEACHERPLAY_LAUNCHER`. Ten sam `AppUserModelID` ustawić w skrótach instalatora (`[Icons] AppUserModelID:`).
  2. W `from_app_exe` nie przyjmować `<katalog stanu>\TeacherPlay.exe`, gdy katalog stanu nie jest katalogiem programu (zwracać `launcher_exe: None`).
  3. W tp-app przy starcie bez zmiennych launchera, gdy exe leży pod `%ProgramData%`, uruchomić launcher z `Program Files` i zakończyć się. Można też odmówić startu.
- **Status:** naprawione – wszystkie 3 punkty. (1) Nowy `tp_launcher::shell`: okno ma `AppUserModelID` `TeacherPlay.TeacherPlay`, `RelaunchCommand` (cudzysłowiony launcher), `RelaunchDisplayNameResource` i `RelaunchIconResource`; skróty instalatora mają ten sam `AppUserModelID` – nowe przypięcia wskazują launcher, także w instalacjach zaktualizowanych przez tp-update. (2) `from_app_exe` nie przyjmuje launchera z katalogu stanu w `%ProgramData%`. (3) `StartPlan` w tp-app: start bez zmiennych launchera → per-user: launcher z katalogu stanu (katalog użytkownika), „dla wszystkich”: tylko launcher z `HKLM\Software\TeacherPlay\InstallDir` (nowy wpis instalatora, Program Files); odmowa (komunikat `launcher-error-*`, istniejące klucze) tylko bez wpisu w rejestrze albo po ponownym skoku (`TEACHERPLAY_RELAUNCHED`, bez pętli). Wybrano uruchomienie launchera, nie odmowę: stare przypięcia u zwykłego użytkownika działają dalej i przechodzą przez sprawdzenie podpisu i wersji. Pozostaje: stare przypięcie znika po `sweep` jego katalogu wersji (przypiąć ponownie), stare przypięcie i nowe okno mogą chwilowo być osobnymi przyciskami. Testy: `client::k1_tests::{launcher_podlozony_w_programdata_jest_ignorowany, dla_wszystkich_bez_wpisu_w_rejestrze_odmowa, per_user_przez_launcher_z_katalogu_stanu, start_przez_launcher_i_bez_instalacji}`, `shell::tests::{okno_przypina_launcher, aumid_zgodny_z_instalatorem}`.
- **Weryfikacja P2:** OK – `StartPlan::decide`: kontekst launchera → start; „dla wszystkich” tylko launcher z `HKLM\Software\TeacherPlay\InstallDir` (ścieżka bezwzględna, plik istnieje), ponowny skok → odmowa (bez pętli); `from_app_exe_with` ignoruje launcher z `%ProgramData%`. `shell.rs`: `RelaunchCommand` w cudzysłowie, AUMID zgodny z `[Icons]`. Deinstalator usuwa wpis `InstallDir` (`uninsdeletevalue` + usunięcie całego `Software\TeacherPlay` w HKLM/HKCU/HKU) i `{app}\launcher.json` (`uninstall.iss:903`); `TPUVerify` zapisze w logu każdą pozostałość. Skutek uboczny AUMID – P2-D1.

### K2. Deinstalator (administrator) planuje usunięcie przy restarcie ścieżek w katalogach kontrolowanych przez zwykłych użytkowników

- **Pliki:**
  - `installer/include/uninstall.iss:225-237` (`TPULeave` → `MoveFileEx(…, DELAY_UNTIL_REBOOT)`), wywoływane z `:299`, `:305`, `:343`, `:346`;
  - miejsca: `:467-492` (profile innych użytkowników), `:864`/`:874` (`%ProgramData%\TeacherPlay`);
  - ACL: `installer/TeacherPlay.iss:141`.
- **Opis:**
  - Natychmiastowe usuwanie jest dobrze zabezpieczone: brak wchodzenia w dowiązania i uchwyt bez `FILE_SHARE_DELETE`.
  - Gdy plik albo katalog nie da się usunąć, w trybie „dla wszystkich” deinstalator jako administrator wpisuje jego **ścieżkę** do `PendingFileRenameOperations`.
  - Usunięcie wykonuje przy starcie systemu `smss.exe` (SYSTEM), już bez ochrony uchwytem i bez RedirectionGuard procesu deinstalatora.
  - Ścieżki leżą w katalogach, które zwykły użytkownik kontroluje:
    - `C:\Users\<B>\AppData\Roaming\TeacherPlay\…`;
    - `C:\ProgramData\TeacherPlay\…`. `users-modify` na samym katalogu daje prawo DELETE, więc użytkownik może go usunąć i założyć na jego miejscu junction.
- **Scenariusz ataku:**
  1. Użytkownik B trzyma otwarty (bez współdzielenia) plik `%APPDATA%\TeacherPlay\x\y.dll`.
  2. Administrator odinstalowuje program „dla wszystkich”. Usunięcie się nie udaje, więc `TPULeave` planuje usunięcie `C:\Users\B\AppData\Roaming\TeacherPlay\x\y.dll` po restarcie.
  3. B zwalnia plik, usuwa katalog `TeacherPlay` i tworzy junction `…\Roaming\TeacherPlay` → `C:\Windows\System32` (z katalogiem `x`) albo inny cel.
  4. Po restarcie SYSTEM usuwa wskazany plik poza katalogami TeacherPlay. To znany sposób na podniesienie uprawnień przez dowolne usunięcie pliku.
  5. To samo działa dla `%ProgramData%\TeacherPlay`.
- **Do sprawdzenia:** czy `smss` w obsługiwanych wersjach Windows podąża za junction przy `PendingFileRenameOperations`. Publiczne prace o tej klasie błędów wskazują, że tak.
- **Proponowana poprawka:**
  - Nigdy nie wołać `MoveFileEx(DELAY_UNTIL_REBOOT)` dla ścieżek poza katalogami chronionymi przed zwykłym użytkownikiem. Dotyczy to profili innych użytkowników i `%ProgramData%\TeacherPlay`. Zostawić tylko wpis w logu, tak jak w trybie per-user.
  - Dodatkowo naprawić ACL (W2).
- **Status:** naprawione – `TPULeave` planuje usunięcie przy restarcie tylko, gdy `TPUMayDelayDelete` potwierdzi: tryb „dla wszystkich” i ścieżka bezwzględna, bez `..`, wewnątrz `{commonpf64}`/`{commonpf32}` (zapis tylko dla administratorów). Profile użytkowników, `%ProgramData%\TeacherPlay`, TEMP, pulpit publiczny – tylko wpis w logu. ACL – W2. Test: uprząż `D:\DevCache\temp\tps-harness` (12 przypadków „K2 …”, m.in. profil innego użytkownika, ProgramData, prefiks `Program Files Evil`, `..`).
- **Weryfikacja P2:** OK – `TPUMayDelayDelete` przepuszcza tylko ścieżki w `{commonpf64}`/`{commonpf32}` w trybie administratora. Ta sama procedura usuwania ma jednak inną lukę (pominięta blokada uchwytem) – P2-W1; zapis README w cudzym profilu – P2-W2.

---

## Ważne

### W1. Launcher w trybie „dla wszystkich” nie wiąże numeru wersji z podpisanym programem – obniżenie wersji i zablokowanie aktualizacji przez dowolnego użytkownika

- **Pliki:**
  - `crates/tp-launcher/src/guard.rs:79-107` (sprawdzane są tylko pliki katalogu i wydawca);
  - `crates/tp-launcher/src/state.rs:399-432`;
  - `crates/tp-update/src/install.rs:129-144`.
- **Opis:**
  - tp-update sprawdza `ProductVersion` = wersja wydania (`verify.rs:119-126`). Launcher tego nie robi i nie zna żadnej minimalnej wersji.
  - `current.json` i `versions\` w `%ProgramData%` są zapisywalne dla Users.
- **Scenariusze:**
  1. **Obniżenie wersji dla wszystkich.** Użytkownik B kopiuje podpisany `teacherplay-app.exe` ze starego wydania (np. 1.0.0 ze znanym błędem) do `versions\9.9.9\` i ustawia `"active":"9.9.9"`. Albo po prostu usuwa `current.json`, a odbudowa wybiera najwyższy katalog. Launcher uruchamia stary program każdemu użytkownikowi, także administratorowi.
  2. **Zablokowanie aktualizacji.** tp-update widzi aktywną 9.9.9, więc `decide` zwraca `UpToDate` dla każdego prawdziwego wydania i aktualizacje stają na zawsze.
  3. **Wymuszony powrót.** B podkłada `x.dll` do katalogu aktywnej wersji. Guard odmawia 2 razy, a `apply_fallback` wpisuje poprawną wersję do `failed_versions`. Automatyczna instalacja tej wersji jest od tej pory zablokowana (`BlockReason::FailedBefore`), a `sweep` usuwa jej katalog.
- **Proponowana poprawka:**
  - W `check_for_launch` porównywać `ProductVersion` uruchamianego exe z nazwą katalogu wersji (`tp_update::pe_version` przenieść do tp-launcher).
  - Minimalną dozwoloną wersję zapisywać tam, gdzie piszą tylko administratorzy. Instalator może ją zapisać w `launcher.json` w `Program Files`.
  - Odmowy guarda nie liczyć jako „awarii” wersji (nie dopisywać do `failed_versions`) – to atak, a nie błąd programu.
- **Status:** naprawione – wszystkie 3 punkty. `pe_version` przeniesiony do tp-launcher (tp-update go reeksportuje); guard przy wymaganym podpisie porównuje `ProductVersion` z nazwą katalogu wersji. Odmowa guarda (`GuardDenied`) to nowy status próby `rejected`: wersja pomijana w tym starcie, bez `failed_versions`, launcher próbuje następnej; wszystkie odrzucone = błąd startu z opisem. Próg: instalator „dla wszystkich” zapisuje `{app}\launcher.json` z `min_version` = niższa z (instalowana, poprzednia obecna na dysku); launcher pomija niższe wersje (`Layout::min_version`). Pozostaje: tp-update nie podnosi progu (nie pisze do Program Files bez UAC – decyzja autora), więc obniżenie w przedziale [próg, najnowsza] jest możliwe. Testy: `guard::tests::wersja_programu_musi_odpowiadac_katalogowi`, `launch_fake::{odmowa_straznika_to_nie_awaria, podlozona_wyzsza_wersja_nie_blokuje_startu, wszystkie_odrzucone_blad_z_opisem, wersja_ponizej_progu_z_launcher_json_jest_pomijana}`, `layout::tests::minimalna_wersja_tylko_dla_wszystkich`, uprząż `tps-harness` („W1 …”).
- **Weryfikacja P2:** problem – próg `min_version` liczy instalator z danych, które może zmienić zwykły użytkownik (`current.json` i sam fakt istnienia pliku w `versions\`), więc próg da się obniżyć dowolnie przy każdej instalacji administratora (P2-W3). Guard (`ProductVersion` = katalog) i status `rejected` działają poprawnie. Ocena zostawionej luki (tp-update nie podnosi progu) – w sekcji Przebieg 2.
- **Status (próg z jedną poprzednią wersją, decyzja autora 10.12.2026):** próg użytkownika (`version-floor.json`, format 2) = poprzednia zatwierdzona wersja; start wersji wyższej niż ostatnia podnosi go do ostatniej. Crash-fallback i „Wróć…” do bezpośrednio poprzedniej wersji działają także po udanym starcie nowej, starsze (podmiana `current.json`, podłożony katalog, kolejne „Wróć…”) są odrzucane; próg z Program Files bez zmian. Testy: `tp-update --test one_previous_version` (4 scenariusze).

### W2. ACL `users-modify` na samym katalogu `%ProgramData%\TeacherPlay` pozwala zwykłemu użytkownikowi podmienić cały katalog stanu na junction

- **Pliki:**
  - `installer/TeacherPlay.iss:141`;
  - zapisy administratora przez ten katalog: `:183-190` (`StateDir`), `:142` (`[Dirs] versions`), `[Files]` do `{code:StateDir}\versions\…`, `:286-322` (`WriteCurrentJson`);
  - deinstalator (K2).
- **Opis:** wpis `Permissions: users-modify` dotyczy katalogu i wszystkiego, co w nim jest (dziedziczenie z prawem DELETE na samym katalogu). Użytkownik może usunąć albo przemianować `C:\ProgramData\TeacherPlay` i założyć tam junction.
- **Scenariusz:**
  1. Uczeń usuwa pusty albo własny katalog i tworzy junction `C:\ProgramData\TeacherPlay` → wybrany katalog.
  2. Administrator uruchamia instalator nowszej wersji (reinstalacja albo przełączenie z `github-check`).
  3. Na Windows 10 bez RedirectionGuard Inno pisze jako administrator `versions\X\teacherplay-app.exe`, `current.json` i `current.json.tmp-installer` w miejscu wskazanym przez ucznia.
- **Proponowana poprawka:**
  - Dać Users prawa tylko do zawartości (ACE `(OI)(CI)(IO)M` przez `icacls` w `[Run]`/kodzie albo osobne `[Dirs]` z `Permissions` na podkatalogach). Sam katalog `TeacherPlay` ma zostać własnością administratorów bez prawa DELETE dla Users.
  - Przed zapisem sprawdzać, że katalog stanu nie jest dowiązaniem (`TPUIsRealDir` już istnieje).
- **Status:** naprawione – nowy `installer\include\state.iss`, `PrepareToInstall` („dla wszystkich”, przed kopiowaniem): `TeacherPlay\`, `versions\`, `versions\<wersja>\` muszą być zwykłymi katalogami (dowiązanie usuwane – samo, nie cel; brak – tworzony), każdy otwarty bez `FILE_SHARE_DELETE` do końca instalacji (nie da się ich przemianować ani podmienić na junction w trakcie). ACL przez `icacls` (bez `/T`): właściciel Administratorzy, `/reset`, Users na samych katalogach `(RD,X,RA,REA,RC,S,WD,AD)` – bez DELETE; pliki w `TeacherPlay\` `(OI)(NP)(IO)(M)`, zawartość `versions\` `(OI)(CI)(IO)(M)` – `versions\` zostaje zapisywalny (decyzja autora). Wpis `users-modify` z `[Dirs]` usunięty, stary ACE (OI)(CI)M zastępowany przy reinstalacji. Niepowodzenie przerywa instalację (`StateDirUnsafe`, 6 plików `.isl`; es/it/fr/de – tymczasowo EN). Program w `versions\<wersja>\` jako dowiązanie – usuwany przed kopiowaniem. Test: uprząż `D:\DevCache\temp\tps-harness` (junction jako katalog stanu i jako `versions\`, plik zamiast katalogu, blokada zmiany nazwy, ACL i dziedziczenie sprawdzone przez `Get-Acl`). Do sprawdzenia na VM: ustawienie właściciela (wymaga administratora).
- **Weryfikacja P2:** OK – sprawdzone doświadczalnie na D: dziedziczenie ACL ustawiane przez `icacls` nie przechodzi przez junction (cel bez zmian); przechodzi przez dowiązanie twarde, ale zwykły użytkownik nie utworzy dowiązania twardego do pliku bez prawa zapisu (`mklink /H` do pliku systemowego – odmowa dostępu). Uchwyty bez `FILE_SHARE_DELETE` blokują zmianę nazwy. Zostaje tylko zablokowanie instalacji przez innego użytkownika (`StateDirUnsafe`) – akceptowalne.

### W3. Kopia sprzed migracji jest nadpisywana po częściowo nieudanej migracji – znika jedyny punkt powrotu dla starszej wersji

- **Pliki:**
  - `crates/tp-store/src/db.rs:112-123` (kopia przy każdym otwarciu, gdy `0 < schemat < SCHEMA_VERSION`);
  - `crates/tp-store/src/db.rs:200-214` (każda migracja w osobnej transakcji);
  - `crates/tp-store/src/snapshot.rs:138-156` (`write_snapshot` zawsze zastępuje kopię o tej etykiecie);
  - `crates/tp-store/src/snapshot.rs:214-230` (`find_restore_point` odrzuca kopie ze schematem > obsługiwany).
- **Scenariusz** (realny od pierwszego wydania z ≥ 2 nowymi migracjami):
  1. Wersja 1.0 ma schemat 2, wersja 1.2 ma schemat 4. Pierwszy start 1.2: kopia `snapshots\1.0\` (schemat 2), migracja 3 zatwierdzona, migracja 4 kończy się błędem (np. pełny dysk albo `foreign_key_check`). Baza zostaje w schemacie 3, program pokazuje błąd.
  2. Drugi start 1.2: `open_inner` widzi schemat 3 < 4 i **zastępuje** `snapshots\1.0\` kopią w schemacie 3.
  3. Użytkownik albo crash-fallback wraca do 1.0. Mamy `SchemaTooNew` (3 > 2). Kopia `1.0` ma schemat 3 i jest odrzucona, kopii przed aktualizacją z hooka nie ma (ta sama etykieta, nadpisana). Wynik: `SchemaTooNew`, a 1.0 nie ma bazy.
  4. Dane nie znikają, ale obie wersje są bezużyteczne bez ręcznej pracy.
- **Proponowana poprawka:**
  - Nie zastępować kopii, której schemat jest niższy od schematu bieżącej bazy. Można też dodać schemat do nazwy katalogu (`<wersja>-s<n>`).
  - Albo wykonywać wszystkie brakujące migracje w jednej transakcji.
- **Status:** naprawione – oba warianty: wszystkie brakujące migracje w jednej transakcji (`db::apply_migrations`, schemat pośredni nie powstaje), a `write_snapshot` nie zastępuje kopii o niższym schemacie – nowa trafia do `<etykieta>-s<schemat>\` (też punkt przywracania). Nazwa `<wersja>\` bez zmian; tp-update i launcher nie szukają kopii po nazwie (robi to tylko `find_restore_point` w tp-store), więc bez zmian po ich stronie. Testy: `db::tests::kilka_migracji_w_jednej_transakcji`, `snapshot::kopia_o_nizszym_schemacie_nie_jest_zastepowana`.
- **Weryfikacja P2:** OK – `apply_migrations` w jednej transakcji z kontrolą kluczy obcych po każdym kroku; `write_snapshot` nie zastępuje kopii o niższym schemacie (`<etykieta>-s<n>`), `find_restore_point` preferuje dokładną etykietę. Testy sprawdzają oba warianty.

### W4. Kontrola licencji w CI nie zadziała na `windows-latest`

- **Plik:** `.github/workflows/ci.yml:14-15`.
- **Opis:** `EmbarkStudios/cargo-deny-action` to akcja uruchamiana w kontenerze Docker (Linux). Runner `windows-latest` nie obsługuje akcji kontenerowych.
- **Scenariusz:** pierwszy push kończy job `check` błędem kroku cargo-deny (CI zawsze czerwone) albo zmusza do wyłączenia kroku. Wtedy wymóg z §3.4 („CI blokuje zależność z niezgodną licencją”) nie jest spełniony.
- **Do sprawdzenia:** przy pierwszym przebiegu CI (repozytorium nie ma jeszcze remote).
- **Proponowana poprawka:**
  - Osobny job `deny` na `ubuntu-latest` z tą akcją (z `targets` z `deny.toml`).
  - Albo na Windows: `cargo install cargo-deny --locked` i `cargo deny check licenses`.
- **Status:** naprawione – osobny job `deny` na `ubuntu-latest`: `cargo install cargo-deny --locked --version 0.22.3` (wersja przypięta, ta sama co lokalnie; binarium w cache `Swatinem/rust-cache`), potem `cargo deny --locked check licenses bans sources` (graf dla Windows z `[graph] targets`). Bez akcji Docker. Akcje w workflow są przypięte do tagów, nie SHA – zostawiono tak samo. Bez `advisories` (zmienna baza RustSec; pełne `check` robi `build-release.ps1`). Test: składnia sprawdzona parserem js-yaml (node, istniejący na D), polecenie `cargo deny --locked check licenses bans sources` lokalnie: ok; CI nie uruchomiono (brak remote).
- **Weryfikacja P2:** OK – job `deny` na `ubuntu-latest`, wersja przypięta; lokalnie `cargo deny --locked check licenses bans sources` – ok (P2).

---

## Drobne

### D1. Niestabilny test `engine_player::pozycja_zgodna_z_tempem_i_pauza_ja_zatrzymuje` – przyczyna znaleziona

- **Pliki:**
  - `crates/tp-audio/src/engine/output.rs:202-208` (wirtualne urządzenie);
  - `crates/tp-audio/tests/engine_player.rs:171-182` i `:190`.
- **Opis:**
  - Wirtualne urządzenie, gdy jego wątek się spóźni, ustawia `next = now`, czyli **gubi** spóźniony czas zamiast nadrobić okresy.
  - Test porównuje przyrost pozycji z czasem zegarowym (`Instant`), z tolerancją 12%.
  - Przy obciążonym procesorze (równoległe testy w jednym binarium, `cargo test --workspace`, 2-rdzeniowy runner CI) wątek urządzenia jest wywłaszczany. Pozycja przyrasta wolniej niż zegar, a dodatkowo mogą pojawić się niedobory (asercja `underruns == 0`).
- **Potwierdzenie:** przy 22 obciążających procesach wynik „tempo 1: pozycja przyrasta 0.704 s/s” (1 z 3 przebiegów). Bez obciążenia 6/6 ok.
- **Skutek:** dotyczy tylko testu, prawdziwe urządzenie WASAPI ma własny zegar. Na CI test będzie często padał.
- **Proponowana poprawka:**
  - Mierzyć prędkość względem liczby ramek oddanych przez wirtualne urządzenie (licznik w `VirtualDevice`), a nie względem `Instant`.
  - Albo nadrabiać zaległe okresy (najwyżej kilka) zamiast `next = now`.
  - Asercję niedoborów przenieść do testu oznaczonego `#[ignore]` albo uruchamianego pojedynczo.
- **Status:** naprawione – wariant 1: urządzenie wirtualne ma licznik ramek `VirtualClock` (pole `clock` w `OutputKind::Virtual`, odczyt spójny z pozycją jak blokada sekwencyjna); test mierzy prędkość względem ramek urządzenia, czeka na nowe tempo i wyciszenie pauzy w czasie urządzenia, okno z niedoborem powtarza. Silnik (`rt.rs`, `player.rs`) bez zmian; `next = now` zostawione (prawdziwa karta też nie nadrabia callbacków seriami). Zmierzone dokładnie 1,0000/1,5000/0,5000 s/s, więc tolerancja 12% → 2%. To samo w `wyjscie_48k_z_plikiem_44k_przez_resampler` (przed poprawką 2/10 błędów przy obciążeniu, np. 0,736 s/s). Niedobory: osobny `bez_niedoborow_przy_odtwarzaniu` (`#[ignore]`). Testy `engine_player` biegną po kolei. Obciążenie 33 procesy na 22 wątkach (+ `cargo clippy` w tle): testy prędkości 60/60 ok; asercje opóźnienia < 50 ms padły 6/60 – wymaganie czasu rzeczywistego, nie przyczyna D1. Test: `engine_player::pozycja_zgodna_z_tempem_i_pauza_ja_zatrzymuje`.
- **Weryfikacja P2:** OK w zakresie przeglądu – silnik bez zmian, poprawka dotyczy pomiaru w teście (`VirtualClock`); testów `engine_player` nie uruchamiano ponownie w P2.

### D2. Wydawca porównywany tylko po Subject DN, bez wystawcy

- **Pliki:**
  - `crates/tp-update/src/verify.rs:96-103`;
  - `crates/tp-launcher/src/trust.rs:255-258`;
  - `installer/include/github-check.iss:1108`.
- **Scenariusz:** dowolny urząd zaufany w Windows wystawia komuś certyfikat do podpisu kodu z identycznym DN (np. „Open Source Developer, Jan Kowalski” – imię i nazwisko nie są unikalne). Podpisany nim program przechodzi tp-update, launcher i przełączenie instalatora. Wymaga to jeszcze przejęcia wydania na GitHubie albo zapisu w `versions\` (tryb „dla wszystkich”).
- **Proponowana poprawka:** dodatkowo wymagać zgodności wystawcy (`Signer.issuer` – organizacja Certum) albo przypiąć klucz publiczny i zapisać nowy przy odnowieniu w `release-signing.json`.
- **Status:** naprawione – wariant 1 (organizacja wystawcy). `Signer::same_publisher`: ten sam Subject DN i ta sama organizacja (`O=`) z Issuer DN (bez `O=` – cały DN), w launcherze (`PublisherRequirement`), tp-update (`check_update_signature`) i `github-check.iss` (PowerShell `TPSame`). Organizacja, nie pełny DN wystawcy, bo Certum zmienia nazwy pośrednich CA przy odnowieniu; przypięcie klucza odrzucono – zmienia się przy każdym odnowieniu. Testy: `trust::tests::{dn_wystawcy, ten_sam_dn_od_innego_urzedu_to_inny_wydawca}`, `verify::tests::regula_podpisu_aktualizacji`, uprząż `tps-harness` („D2 …”), uprząż `tpg-harness` (99/99, prawdziwe podpisy).
- **Weryfikacja P2:** OK – `Signer::same_publisher` = ten sam Subject DN i ta sama organizacja `O=` wystawcy; `dn_attribute` obsługuje cudzysłowy i `+`.

### D3. `publish.ps1` zawsze oznacza wydanie jako `--latest`

- **Plik:** `scripts/publish.ps1:201`.
- **Scenariusz:** autor wydaje poprawkę 1.0.1 dla starszej linii, gdy istnieje już 1.1.0. `releases/latest` wskazuje wtedy 1.0.1. Instalacje 1.0.0 dostają 1.0.1 i nigdy 1.1.0, nowe instalatory 1.0.x nie przełączają się na 1.1.0. tp-update i `github-check.iss` czytają wyłącznie `releases/latest`.
- **Proponowana poprawka:** przed publikacją odczytać `gh api repos/$Repo/releases/latest` i przerwać (albo pominąć `--latest`), gdy publikowana wersja nie jest wyższa.
- **Status:** naprawione – `publish.ps1` odczytuje `releases/latest` (`Get-LatestReleaseTag`, tylko GET) i decyduje `Resolve-LatestFlag` (release-common.ps1): wyższa wersja albo pierwsze wydanie → `--latest`; niższa → przerwanie, chyba że podano nowy przełącznik `-NotLatest` (poprawka starszej linii, `--latest=false`); `-NotLatest` przy wyższej wersji albo pierwszym wydaniu → przerwanie. Test: `D:\DevCache\temp\tpd3-harness\test.ps1` (11 przypadków, m.in. 1.0.1 przy v1.1.0, 1.10.0 po v1.9.0), `publish.ps1 -Version 0.1.0 -DryRun` (krok „obecne latest: brak wydań; publikacja z --latest”).
- **Weryfikacja P2:** OK – `Resolve-LatestFlag` i `Compare-ReleaseVersion` (porównanie liczbowe, 1.10.0 > 1.9.0) poprawne we wszystkich gałęziach; `Get-LatestReleaseTag` tylko GET.

### D4. Instalator zmienia `current.json` bez blokady `current.lock`

- **Plik:** `installer/TeacherPlay.iss:286-322` (odczyt, potem `AtomicWrite`).
- **Scenariusz:**
  1. Reinstalacja albo instalacja nowszej wersji, gdy u innego użytkownika (tryb „dla wszystkich”) właśnie działa `tp-update` (`StateStore::update(activate)`) albo launcher zapisuje próbę.
  2. Instalator czyta stary plik, a tp-update zapisuje aktywację.
  3. Instalator nadpisuje plik bez niej, więc nowa wersja zostaje pobrana, ale nieaktywna. W drugą stronę tp-update może nadpisać `active` ustawione przez instalator.
- **Proponowana poprawka:** w `WriteCurrentJson` otworzyć `current.lock` i zablokować go (`LockFileEx` przez `external`), z limitem czasu jak w launcherze.
- **Status:** naprawione – `WriteCurrentJsonIn` (state.iss) bierze `LockFile` na całym zakresie `current.lock` (ta sama blokada co `File::try_lock` w launcherze i tp-update), czeka do 10 s, po limicie zapisuje bez blokady z wpisem w logu (instalacja ważniejsza niż wyścig, launcher i tak odbuduje stan). Plik tymczasowy ma nieprzewidywalną nazwę (`current.json.tmp-installer-<czas>-<los>`, sprawdzany brak). Testy: `store::tests::blokada_instalatora_wyklucza_launcher` (Rust, oba kierunki), uprząż `tps-harness` („D4 …”, blokada trzymana przez inny proces).
- **Weryfikacja P2:** OK – `LockFile` na całym zakresie odpowiada `File::try_lock` (LockFileEx); nazwa pliku tymczasowego nieprzewidywalna. Zapis bez blokady po 10 s świadomie zostawiony.

### D5. Usuwanie nagrania: historie wszystkich playlist czyszczone przed próbą usunięcia, a wiersz bazy usuwany przed plikiem

- **Pliki:**
  - `crates/tp-app/src/panels/ops.rs:131-139`;
  - `crates/tp-store/src/library.rs:346-353`.
- **Scenariusz:**
  1. Użytkownik potwierdza usunięcie nagrania z czyszczeniem historii.
  2. `clear_history` czyści cofanie wszystkich playlist.
  3. `remove_media` usuwa wiersz `media`, a `remove_file` kończy się błędem innym niż `NotFound` (np. antywirus trzyma plik).
  4. Wynik: komunikat błędu, historie cofania utracone, plik nagrania zostaje w `library\` jako sierota bez wpisu w bazie. Nie jest usuwany ani widoczny.
- **Proponowana poprawka:** najpierw sprawdzić i przenieść plik (np. na `*.trash`), potem jedną transakcją usunąć wiersz i historie. Plik usuwać na końcu, a błąd usunięcia tylko logować.
- **Status:** naprawione – nowe `Store::remove_media_with(id, MediaHistory::{Keep, ClearAll})`: plik przenoszony na `<plik>.trash-<pid>-<n>` (błąd = nic nie zmienione), potem jedna transakcja `IMMEDIATE` usuwa wpis i (przy `ClearAll`) historię wszystkich playlist, błąd = plik wraca; pliki kasowane po zatwierdzeniu, błąd pomijany. Pozostałe `*.trash-*` sprząta otwarcie bazy i kolejne usuwanie (plik z istniejącym wpisem wraca na miejsce). tp-app `ops::delete_media` woła nową metodę zamiast pętli `clear_history`. Testy: `history::usuniecie_nagrania_z_zablokowanym_plikiem_niczego_nie_zmienia`, `history::przerwane_usuwanie_nagrania_jest_naprawiane_przy_otwarciu`.
- **Weryfikacja P2:** OK – kolejność plik → transakcja → kasowanie poprawna, błąd przywraca plik. Uwaga przy dwóch instancjach programu – P2-D2.

### D6. Import `.tpplaylist` zapisuje w bazie rozmiar nagrania z pliku JSON, a nie rzeczywisty

- **Plik:** `crates/tp-store/src/exchange.rs:725` i `:851-860`.
- **Scenariusz:** spreparowany albo uszkodzony `playlist.json` ma `size_bytes` = 10¹⁸. Wartość trafia do `media.size_bytes`, nawet gdy nagranie zostało wypakowane i ma znany rozmiar `size` (`extract_recording` go zwraca). Wszystko, co pokazuje albo sumuje rozmiar biblioteki z bazy, pokazuje bzdury.
- **Proponowana poprawka:** przy wypakowanym nagraniu wstawiać rzeczywisty `size`. Dla nagrań bez pliku wstawiać 0 i uzupełnić rozmiar przy dodaniu pliku.
- **Status:** naprawione – `size_bytes` z JSON nie trafia do bazy: wypakowane nagranie ma rzeczywisty rozmiar (też gdy uzupełnia istniejący wpis bez pliku), nagranie bez pliku 0, `import_file` uzupełnia rozmiar przy odtworzeniu pliku. Dodatkowo import w jednej transakcji: wypakowanie i sprawdzenie, położenie plików, potem jedna transakcja (wpisy `media`, playlista, pozycje, bez `undo_log`); błąd usuwa pliki położone przez import. Testy: `playlists::import_zapisuje_rzeczywisty_rozmiar_nagrania`, `playlists::nieudany_import_niczego_nie_zostawia`.
- **Weryfikacja P2:** OK – rozmiar liczony z pliku, import w trzech etapach, pliki położone przez nieudany import usuwane; testy sprawdzają oba przypadki.

### D7. Guard: przy błędzie `GetFinalPathNameByHandleW` program jest uruchamiany pierwotną ścieżką

- **Plik:** `crates/tp-launcher/src/guard.rs:96`.
- **Scenariusz:** gdy ustalenie prawdziwej ścieżki się nie uda, `CreateProcess` dostaje ścieżkę przez `%ProgramData%\TeacherPlay`. Junction nad `versions\` (W2) nie jest sprawdzany, a blokada uchwytu chroni tylko prawdziwą ścieżkę sprawdzonego pliku. Przepięcie junction między sprawdzeniem a startem uruchomi inny plik. Sytuacja jest rzadka, bo funkcja prawie nie zawodzi.
- **Proponowana poprawka:** przy błędzie `final_path` odmawiać startu (`denied`) zamiast wracać do pierwotnej ścieżki.
- **Status:** naprawione – `resolved_path` zamienia błąd `final_path` w odmowę guarda (bez startu, status `rejected` jak w W1). Test: `guard::tests::bez_prawdziwej_sciezki_odmowa`.
- **Weryfikacja P2:** OK – `resolved_path` zwraca odmowę przy błędzie `final_path`, `launch.rs` traktuje ją jak `rejected`; test sprawdza ścieżkę błędu.

### D8. `deny.toml` dopuszcza licencje spoza §3.4; czcionka Ubuntu w programie – do sprawdzenia zgodności z GPL

- **Pliki:** `deny.toml` (lista `allow`), zależność `epaint_default_fonts` (licencje `OFL-1.1`, `Ubuntu-font-1.0` według `cargo deny list`).
- **Opis:** PLAN §3.4 zakłada MIT/Apache/MPL. Domyślne czcionki egui są wbudowane w `teacherplay-app.exe`, a FSF uznaje licencję Ubuntu Font za niezgodną z GPL. To kwestia licencyjna, nie błąd kodu.
- **Proponowana poprawka:** decyzja autora. Można wyłączyć cechę `default_fonts` egui i dołączyć czcionkę na licencji zgodnej z GPL albo świadomie zaakceptować wyjątek i opisać go w README/LICENSE.
- **Status:** naprawione (decyzja autora 10.12.2026) – `default_fonts` wyłączone (`epaint_default_fonts` poza drzewem), `tp_app::fonts` wczytuje Segoe UI z `SHGetKnownFolderPath(FOLDERID_Fonts)`, zastępczo Arial/Tahoma, bez czcionki – wpis w `logs\app.log` i prostokąty zamiast paniki; „☰” z Segoe UI Symbol na żądanie (`FontProvider`). Monospace = ta sama czcionka (tylko czas/tempo, cyfry stałej szerokości). `▾` zamienione na `▼` (brak w Segoe UI). Testy: `tests/font_coverage.rs` (glify wszystkich znaków z 6 plików .ftl, nazw języków i literałów UI; brak emoji), `fonts::tests`. `deny.toml` bez `OFL-1.1`, `Ubuntu-font-1.0`, `LicenseRef-UFL-1.0`. Licencje zależności: `THIRD-PARTY-NOTICES.txt` (`scripts\third-party-notices.ps1`, cargo-about).

---

## Sprawdzone bez ustaleń (krótko)

- **tp-update:**
  - adresy budowane przez program;
  - tylko HTTPS (także przekierowania), TLS 1.2+;
  - limity rozmiaru z API;
  - SHA-256 z `SHA256SUMS`;
  - archiwum płaskie z listą dozwolonych nazw, `create_new`, limity na zapisanych bajtach;
  - weryfikacja podpisu i `ProductVersion` przy zablokowanym uchwycie;
  - `MoveFileEx` bez zastępowania;
  - ponowne sprawdzenie reguł pod blokadą stanu;
  - sprzątanie bez wchodzenia w junction;
  - odrzucanie szkiców, pre-release i obniżeń.
- **tp-launcher:**
  - atomowy zapis (`.tmp` + `FlushFileBuffers` + `MoveFileExW(REPLACE|WRITE_THROUGH)`);
  - odbudowa uszkodzonego `current.json`;
  - brak pętli crash-fallback (`previous = None`, limit procesów);
  - późne potwierdzenie zeruje licznik.
- **Instalator (`github-check.iss`):** limit 3 s, parser JSON, blokada pobranego pliku przed weryfikacją i uruchomieniem, ochrona przed pętlą `/TPNOCHECK`, cytowanie ścieżek w PowerShell.
- **Skrypty `sign.ps1` i `publish.ps1`:** kontrola sum zip ↔ bin, jeden certyfikat, szkic przed publikacją.
- **tp-store:**
  - przywracanie kopii (scalenie WAL, `rolled-back-*`, jeden `rename`);
  - komendy i historia w jednej transakcji `IMMEDIATE`;
  - normalizacja NaN w `session_state`;
  - import: limity, zip bomb, weryfikacja hasha, sprzątanie po błędzie.
- **Deinstalator:** natychmiastowe usuwanie bez wchodzenia w dowiązania, lista ścieżek zabronionych, pomijanie profili z własną instalacją.
- **Audio `rt.rs`:** callback bez alokacji i blokad (test `callback_bez_alokacji`), wyciszanie przy przeskoku, generacje bloków.
- **tp-app:**
  - `expect` tylko po sprawdzeniu warunku (`app.rs:871`, `detail/mod.rs:320`, `waveform/mod.rs:920`, `actions.rs:267`);
  - brak napisów UI na sztywno poza tytułem okna „TeacherPlay”;
  - rejestr tylko do odczytu (`RegGetValueW`), brak `SHAddToRecentDocs` i skrótów.
- **Środowisko:** `dev-env.ps1` i `check-dev-env.ps1` – wszystko na D. `cargo deny check` – ok.

## Nieprzejrzane albo przejrzane pobieżnie

- `tp-audio`: `player.rs` (poprawność seek i tempa poza callbackiem), `reader.rs`, `stretch.rs`, `resample.rs`, dekodery.
- `tp-store`: `command.rs` i `session.rs` w szczegółach, `playlist.rs`.
- `tp-app`: `panels/view.rs`, `panels/files.rs`, `controls/` (poza `actions.rs` i grepem), `waveform`, `detail`, `autosplit`, `app.rs` (tylko grep).
- `tp-core` (tylko grep).
- `tp-update/winhttp.rs` (tylko flagi bezpieczeństwa).
- `tp-launcher/language.rs`.
- `scripts/build-release.ps1`, `release-common.ps1`.
- Formularz deinstalacji i sprawdzanie działającego programu przez WMI w `uninstall.iss`.
- Parser JSON i SemVer w `github-check.iss` (autor ma uprząż 99/99).

## Przebieg 2 (weryfikacja i obszary uzupełniające)

Rola `reviewer`, tylko odczyt kodu (bez zmian). Uruchomione: `cargo test -p tp-launcher -p tp-store` (wszystko ok), `cargo deny --locked check licenses bans sources` (ok). Doświadczenia na D (`D:\DevCache\temp\p2-acl-test`, `p2-share-test`): dziedziczenie ACL przez junction i dowiązanie twarde, konflikt trybów współdzielenia przy uchwycie z `DELETE`. Clippy nie uruchamiano (równolegle budował inny podagent).

### Wynik weryfikacji poprawek

| Poprawka | Wynik |
|---|---|
| K1, K2, W2, W3, W4, D1–D7 | OK (szczegóły przy każdym ustaleniu powyżej) |
| W1 | problem – próg `min_version` z danych zapisywalnych dla użytkowników (P2-W3) |

Deinstalacja: wpis `HKLM\Software\TeacherPlay\InstallDir` znika (flaga `uninsdeletevalue` i `TPUDeleteRegistry` usuwa cały `Software\TeacherPlay`), `{app}\launcher.json` usuwa `TPUDeleteStateFiles` (`uninstall.iss:903`). Test „deinstalacja bez śladu” (pisany równolegle, jeszcze go nie ma w repozytorium) musi wprost sprawdzać: wartość `InstallDir` i cały klucz `HKLM\Software\TeacherPlay`, `{app}\launcher.json`, `{app}\launcher.json.tmp-installer-*`, `%ProgramData%\TeacherPlay\current.json.tmp-installer-*` oraz – jeśli test otwiera okna wyboru pliku – `%APPDATA%\Microsoft\Windows\Recent` i `AutomaticDestinations` (P2-D1).

### Ocena zostawionej luki: tp-update nie podnosi `min_version`

- **Teraz:** znaczenie małe. Starszych podpisanych wydań nie ma, więc nie ma do czego obniżać.
- **Z czasem:** rośnie z każdym wydaniem z poprawką bezpieczeństwa. W instalacji „dla wszystkich” aktualizowanej przez tp-update próg zostaje na wersji z instalatora. Zwykły użytkownik B może podłożyć w `versions\` dowolne podpisane wydanie z przedziału [próg, najnowsze] i ustawić je jako `active` w `current.json`. Może też ustawić `"pinned": true`, wtedy wszyscy zostają na bieżącej wersji. Widoczny jest tylko baner. Razem z P2-W3 przedział zaczyna się w praktyce od dowolnej wersji.
- **Propozycja (do decyzji autora):** próg per użytkownik, którego inni nie mogą zapisać (HKCU albo `%LOCALAPPDATA%`), np. najwyższa wersja, którą ten użytkownik uruchomił poprawnie. Launcher nie schodzi poniżej `max(launcher.json, próg użytkownika)`. Podnoszenie progu w Program Files przez tp-update nadal niepotrzebne.

### Ważne

#### P2-W1. Deinstalator idzie dalej w głąb katalogu, gdy nie uda się go zablokować uchwytem – usuwanie plików przez podmieniony katalog
- **Plik:** `installer\include\uninstall.iss:345–371` (`TPUDeleteTreeInner`).
- **Opis:** `TPUCreateFile` bez `FILE_SHARE_DELETE` ma zablokować podmianę katalogu. Gdy zwróci `-1`, kod mimo to wylicza zawartość i schodzi rekurencyjnie (`if H <> -1 then TPUCloseHandle(H)` – brak innej reakcji). Odmowę łatwo wymusić. Wystarczy wcześniej otwarty uchwyt z prawem `DELETE`, a wtedy otwarcie bez `FILE_SHARE_DELETE` kończy się błędem 32, choć wyliczanie (`FindFirst`) działa. Sprawdzone doświadczalnie na D.
- **Scenariusz:** usuwanie w trybie „dla wszystkich” zawsze przechodzi `%ProgramData%\TeacherPlay\versions\`, a tam zwykły użytkownik B może tworzyć katalogi (`(OI)(CI)(IO)(M)`). B tworzy `versions\x\` z plikami o nazwach plików docelowych i trzyma na `x` uchwyt z `DELETE`. Na jednym z plików zakłada oplock. Gdy deinstalator (administrator) dotknie tego pliku, B zmienia nazwę `x` i tworzy w tym miejscu junction do wybranego katalogu. Kolejne `TPUDeleteTreeInner(Path + '\' + Name)` sprawdzają tylko ostatni składnik ścieżki, więc administrator usuwa pliki w katalogu docelowym. Skutek: usuwanie dowolnych plików z uprawnieniami administratora, ta sama klasa co K2. **Ograniczenie:** Inno domyślnie włącza RedirectionGuard (`[Setup] RedirectionGuard`, w `TeacherPlay.iss` nie wyłączony; `Setup.e32` wywołuje `SetProcessMitigationPolicy`). Na Windows z tą ochroną junction utworzony przez zwykłego użytkownika nie jest śledzony, więc atak działa tylko na kompilacjach Windows bez RedirectionGuard. Komentarz `uninstall.iss:33–37` opiera bezpieczeństwo przede wszystkim na uchwycie, a ten da się ominąć.
- **Poprawka:** gdy `H = -1`, nie schodzić w głąb (tylko wpis w logu i `TPULeave` bez opóźnienia). Ewentualnie usuwać względem uchwytu (`FileDispositionInfo` na uchwycie otwartym z `OPEN_REPARSE_POINT`).

#### P2-W2. README w bibliotece innego użytkownika: stała nazwa pliku tymczasowego i brak blokady katalogu
- **Plik:** `installer\include\uninstall.iss:913–943` (`TPUWriteLibraryReadme`), wywołanie `:993` w `TPUDeleteUserData` dla każdego profilu z `TPURoaming`.
- **Opis:** administrator zapisuje `<profil>\AppData\Roaming\TeacherPlay\library\README.txt.tmp-uninstall` (nazwa stała, `SaveStringsToUTF8File` nadpisuje) i `MoveFileEx(..., REPLACE_EXISTING)` na `README.txt`. Jedyne zabezpieczenie to `TPUIsRealDir` sprawdzane wcześniej, bez uchwytu.
- **Scenariusz:** B (właściciel profilu) trzyma oplock na pliku usuwanym tuż wcześniej w tej samej procedurze (`:991–992`). W tym czasie podmienia `library` na junction, np. do `\RPC Control`, gdzie tworzy dowiązania symboliczne obiektów o nazwach `README.txt.tmp-uninstall` i `README.txt`. Administrator tworzy wtedy albo nadpisuje dowolny plik treścią README, a `MoveFileEx` może zastąpić dowolny plik. Skutek: zniszczenie lub podmiana pliku systemowego (treść poza kontrolą B, więc głównie DoS). Działa tylko bez RedirectionGuard, tak jak P2-W1.
- **Poprawka:** w trybie „dla wszystkich” nie pisać README w cudzych profilach (tylko log). Albo otworzyć `library` uchwytem bez `FILE_SHARE_DELETE` z `OPEN_REPARSE_POINT`, sprawdzić brak dowiązania i tworzyć plik z `CREATE_NEW` pod losową nazwą.

#### P2-W3. Próg `min_version` liczony z `current.json` i z samego istnienia pliku – zwykły użytkownik obniża go dowolnie
- **Plik:** `installer\include\state.iss:393–412` (`TPSWriteCurrentJsonLocked`), zapis `launcher.json` w `ssPostInstall`.
- **Opis:** `Floor = TPSMinVersion(Active, Previous)`. `Previous` pochodzi z `current.json` (zapisywalny dla Users) i wystarczy, że istnieje plik `versions\<Previous>\teacherplay-app.exe` (`FileExists`, bez podpisu i bez `ProductVersion`).
- **Scenariusz:** B zapisuje w `current.json` `"active":"0.0.1"` (albo przy tej samej wersji `"previous":"0.0.1"`) i tworzy pusty plik `versions\0.0.1\teacherplay-app.exe`. Przy najbliższej instalacji lub naprawie przez administratora `launcher.json` dostaje `min_version` 0.0.1. Potem B podkłada stare podpisane wydanie i ustawia je jako `active` dla wszystkich. Poprawka W1 (próg) nie działa.
- **Poprawka:** próg tylko z zaufanych danych: `Floor = max(min_version z dotychczasowego {app}\launcher.json, min(Active, Previous))`. `Previous` przyjmować tylko, gdy jest ≥ dotychczasowemu progowi. Najlepiej sprawdzić podpis i `ProductVersion` pliku `Previous`, albo zrezygnować z `Previous` w progu i przyjąć `Floor = Active`.

### Drobne

#### P2-D1. Okna wyboru pliku dodają pliki do „Ostatnich” Windows i do listy skoków TeacherPlay – ślad po deinstalacji
- **Plik:** `crates\tp-app\src\app.rs:1343`, `:1370`, `:1619` (rfd). rfd 0.17.2 (`backend\win_cid\dialog_ffi.rs:319/330/348`) ustawia tylko `FOS_PICKFOLDERS`/`FOS_ALLOWMULTISELECT`, nigdy `FOS_DONTADDTORECENT`.
- **Scenariusz:** nauczyciel dodaje nagranie lub importuje playlistę. Okno systemowe woła `SHAddToRecentDocs`, więc w `%APPDATA%\Microsoft\Windows\Recent` powstaje skrót do pliku. Od K1 proces ma jawny AUMID `TeacherPlay.TeacherPlay`, więc wpis trafia też do `Recent\AutomaticDestinations\<skrót AUMID>.automaticDestinations-ms`. Deinstalator tych plików nie usuwa, więc nie jest spełnione PLAN §4.5 („bez `SHAddToRecentDocs`”, „bez śladu”). Podobnie przypięcie do paska zadań (`User Pinned\TaskBar\*.lnk`, tworzy je użytkownik) zostaje ze wskazaniem na usunięty launcher.
- **Poprawka:** własne `IFileOpenDialog`/`IFileSaveDialog` z `FOS_DONTADDTORECENT` (rfd nie ma tej opcji) albo łatka rfd. Dodatkowo deinstalator usuwa plik `AutomaticDestinations` dla AUMID. Ewentualnie poprawić zdanie w PLAN §4.5 o przypięciach.
- **Status:** otwarte – ocena kosztu, bez zmian w kodzie. rfd 0.17.2 nie pozwala dodać flagi (opcje ustawiane na sztywno w `dialog_ffi.rs`, brak haka). Warianty: (a) własny moduł `tp-app/src/file_dialog.rs` na crate `windows` 0.62 (już w drzewie przez tp-audio; cechy `Win32_UI_Shell`, `Win32_UI_Shell_Common`, `Win32_System_Com`): `CoCreateInstance(FileOpenDialog/FileSaveDialog)`, `GetOptions | FOS_DONTADDTORECENT | FOS_FORCEFILESYSTEM | FOS_NOCHANGEDIR` (+ `FOS_ALLOWMULTISELECT`/`FOS_OVERWRITEPROMPT`), `SetFileTypes`, `SetTitle`, `SetFileName`/`SetDefaultExtension`, `Show(hwnd)`, `GetResults` → `SIGDN_FILESYSPATH`; ok. 150–200 linii + test ręczny, rfd można usunąć z zależności (−1 crate); (b) łatka rfd przez `[patch.crates-io]` z kopią crate'a w repo (3 linie zmiany, ale utrzymanie forka). Zalecane (a), osobne zadanie dla `ui-dev`/`rust-dev`. Plik `AutomaticDestinations` dla AUMID – po stronie deinstalatora (`release-eng`).
- **Status (ui-dev, 10.12.2026):** poprawione wariantem (a). `crates\tp-app\src\file_dialog.rs`: `IFileOpenDialog`/`IFileSaveDialog` (crate `windows` 0.62) z `FOS_DONTADDTORECENT | FOS_FORCEFILESYSTEM | FOS_NOCHANGEDIR` (+ `FOS_ALLOWMULTISELECT` przy dodawaniu nagrań, `FOS_OVERWRITEPROMPT` przy eksporcie), okno modalne względem okna programu (HWND z `eframe::Frame`). Wszystkie 3 miejsca (dodawanie nagrań, import i eksport `.tpplaylist`) przeniesione; błąd COM → wpis w `logs\app.log` i komunikat `err-file-dialog`, bez paniki. `rfd` usunięte z zależności (`deny.toml` nie miał wyjątków dla rfd). Testy: `file_dialog::tests` (flagi ustawione na obiekcie COM, bez pokazywania okna). Ręcznie: `Recent` przed/po uruchomieniu i zamknięciu programu – bez nowych wpisów TeacherPlay; krok „otwórz okno i anuluj” przerwany przez autora (do powtórzenia ręcznie).

#### P2-D2. Sprzątanie `*.trash-*` przy otwarciu bazy cofa usuwanie trwające w drugiej instancji programu
- **Plik:** `crates\tp-store\src\library.rs:449–474` (`recover_library_trash`).
- **Scenariusz:** program nie wymusza jednej instancji (brak mutexu i blokady). Instancja A przeniosła plik do `*.trash-<pid>-<n>` i czeka na transakcję. Instancja B się otwiera, widzi wpis w bazie i brak pliku docelowego, więc przywraca plik. A zatwierdza usunięcie wpisu, a jej `remove_file(trash)` nie znajduje pliku. W bibliotece zostaje plik bez wpisu w bazie (sierota, zajmuje miejsce, nikt go nie sprząta).
- **Poprawka:** pomijać pliki z PID żyjącego procesu innego niż własny (PID jest w nazwie) albo sprzątać tylko pod blokadą zapisu bazy (`BEGIN IMMEDIATE`) z ponownym sprawdzeniem.
- **Status:** naprawione – `recover_library_trash` pomija pliki `*.trash-<pid>-<n>`, gdy `<pid>` to inny, nadal działający proces (`OpenProcess` + `GetExitCodeProcess`; brak dostępu = „działa”, nieistniejący PID = pozostałość). Blokada zapisu bazy nie wystarczała (A przenosi plik przed swoją transakcją). Testy: `library::tests::sprzatanie_pomija_pliki_zywego_procesu`, `pid_z_nazwy_odlozonego_pliku`; dotychczasowy `przerwane_usuwanie_nagrania_jest_naprawiane_przy_otwarciu` bez zmian.

#### P2-D3. `build-release.ps1`: komunikat „Katalog wydania nie został zmieniony” bywa nieprawdziwy
- **Plik:** `scripts\build-release.ps1:140–147`, `:153–158`.
- **Scenariusz:** przy `-Force` istniejący katalog wydania dostaje nazwę `.old-<PID>`, po czym druga zmiana nazwy (`stage` → `relDir`) się nie udaje, bo antywirus albo Eksplorator trzyma uchwyt w katalogu tymczasowym. `catch` usuwa wtedy `stage` i pisze, że katalog wydania się nie zmienił. W rzeczywistości poprzednie (np. już podpisane) wydanie jest pod nazwą `.old-<PID>`, a `sign.ps1`/`publish.ps1` go nie znajdą. Odwrotnie: gdy podmiana się uda, a zawiedzie tylko `Remove-Item $old`, skrypt zgłasza „PRZERWANY” i kod 1, choć nowe wydanie jest na miejscu.
- **Poprawka:** w `catch` przywrócić `.old-<PID>` na `relDir`, gdy `relDir` nie istnieje; błąd `Remove-Item $old` tylko jako ostrzeżenie.

### Obszary uzupełniające bez ustaleń

- **tp-audio** (`player.rs`, `reader.rs`, `resample.rs`, `stretch.rs`): brak potwierdzonych błędów. `resample.rs`: niezmiennik `pos ≥ 1` zachowany (`drop = floor(pos) − 1`), `i + 2 < len` chroni indeksy, `input_needed` zgodne z `pull`. `stretch.rs` (`best_alignment`, `set_schedule`, `Fifo`) przejrzany bez formalnego dowodu, granice wycinków nasycane. `player.rs`: `expect` tylko na niezmiennikach (niepusta lista harmonogramów). Czasu rzeczywistego nie mierzono ponownie.
- **tp-store** `command.rs`/`history.rs`: każda zmiana sprawdza stan „przed” (`HistoryMismatch`), cofanie i ponawianie w transakcji `IMMEDIATE`, `trim` z `OFFSET` poprawny (limit 0 = brak historii). Poza komendami nikt nie zmienia `playlist_item`/`marker`/`segment_override` (grep). `session.rs`: wartości z bazy normalizowane, błędny JSON → wartości domyślne. `playlist.rs` przejrzany pobieżnie.
- **tp-update** `winhttp.rs`: TLS 1.2+, zakaz HTTPS→HTTP, adres końcowy sprawdzany ponownie, limit `Content-Length` i licznik bajtów, nagłówki bez CR/LF, odrzucanie `user:pass@`. **tp-launcher** `language.rs`: `RegGetValueW` z `RRF_RT_REG_SZ`, poprawne rozmiary bufora.
- **Skrypty wydania** (poza P2-D3): `Test-AppZip` sprawdza limity tp-update, `Copy-Atomic`/`Move-Atomic` poprawne, wersja ściśle X.Y.Z i zgodna z Cargo.toml.
- **`uninstall.iss`, formularz i WMI** (`TPUAppRunning`): pusta ścieżka procesu w trybie administratora liczona jako działający program, czyli bezpiecznie.
- **tp-app/tp-core:** `expect`/`unwrap` poza testami tylko na niezmiennikach wewnętrznych. Dane z zewnątrz (`PeakCache::read_from`: limit `MAX_WINDOWS`, suma kontrolna; `parts.rs` `windows(2)`) bez paniki. Teksty UI przez Fluent (także tytuły i filtry okien plików), na sztywno tylko tytuł okna „TeacherPlay”. Zgodności UI z §2 nie sprawdzano wizualnie.

### Fakty do decyzji D8 (bez rozstrzygnięcia)

- `Cargo.toml:17`: `eframe` z `default-features = false`, ale z cechą `default_fonts`, więc w drzewie jest `epaint_default_fonts 0.38.0` (licencja crate'a: `(MIT OR Apache-2.0) AND OFL-1.1 AND Ubuntu-font-1.0`). tp-app nie woła `set_fonts`/`FontDefinitions` (grep), czyli używa czcionek domyślnych wbudowanych w `teacherplay-app.exe`.
- Wbudowane czcionki: `Ubuntu-Light.ttf` (Ubuntu Font Licence 1.0, `UFL.txt`), `Hack-Regular.ttf` (MIT + licencja Bitstream Vera, `Hack-Regular.txt`), `NotoEmoji-Regular.ttf` (OFL-1.1), `emoji-icon-font.ttf` i jej podzbiór `egui-icons.ttf` (MIT).
- `deny.toml` dopuszcza `OFL-1.1`, `Ubuntu-font-1.0`, `LicenseRef-UFL-1.0`, więc `cargo deny` przechodzi.
- FSF uznaje UFL 1.0 i OFL 1.1 za wolne, ale niezgodne z GPL. Czy czcionka wbudowana jako dane tworzy z programem jedno dzieło, czy to zwykłe zestawienie – kwestia do oceny autora.
- Archiwum aktualizacji zawiera tylko `teacherplay-app.exe` i `LICENSE`. W instalatorze nie ma pliku z licencjami stron trzecich (grep `UFL`/`OFL`/`third-party` w `installer\` – brak). UFL, OFL i MIT wymagają dołączenia informacji o prawach autorskich i tekstu licencji przy dystrybucji.
- Możliwe kierunki (do decyzji): wyłączyć `default_fonts` i dołączyć czcionkę o licencji zgodnej z GPL przez `set_fonts`, albo zostać przy obecnych i dodać plik z licencjami stron trzecich.

### Nadal nieprzejrzane albo przejrzane pobieżnie

- Dekodery `tp-audio` (`decode`), `rt.rs`, `output.rs` (zmienione w Fazie 7, D1).
- `tp-app`: widoki (`panels/view.rs`, `waveform`, `detail`, `autosplit`) w szczegółach i zgodność UI z §2 (wymaga uruchomienia programu).
- `tp-store/playlist.rs` i `exchange.rs` poza D6.
- `github-check.iss` (parser JSON i SemVer), `sign.ps1`, `publish.ps1` poza D3.
- Liczba ustaleń P2: krytyczne 0, ważne 3 (P2-W1–W3), drobne 3 (P2-D1–D3).

### Status poprawek P2 (release-eng, 10.12.2026)

| Ustalenie | Status | Poprawka |
|---|---|---|
| P2-W1 | poprawione | `TPUDeleteTreeInner`: gdy uchwytu katalogu nie da się otworzyć bez `FILE_SHARE_DELETE`, katalog zostaje razem z zawartością (bez wchodzenia w głąb), wpis w logu. |
| P2-W2 | poprawione | README tylko we własnym profilu (`TPUReadmeAllowed`: per-user albo `{userappdata}` administratora); w profilach innych użytkowników przy „dla wszystkich” – tylko log. Zapis pod uchwytem `library` bez `FILE_SHARE_DELETE` (po otwarciu ponowne sprawdzenie, że to nie dowiązanie), plik tymczasowy o losowej nazwie z `CREATE_NEW`. |
| P2-W3 (i W1) | poprawione | `state.iss`: próg = max(`min_version` z `launcher.json` w `{app}` i w katalogu z `HKLM\Software\TeacherPlay\InstallDir`, min(wersja instalowana, `DisplayVersion` z klucza deinstalacji w HKLM)); reinstalacja tej samej wersji zostawia próg. `current.json` i `versions\` nie wpływają na próg. Wersja niższa niż dotychczasowy próg – instalacja przerwana w `PrepareToInstall` (komunikat `FloorDowngrade`). `launcher.json` „dla wszystkich” w `[Files]` z `onlyifdoesntexist` – nieudany zapis nowego progu zostawia stary. |
| P2-D3 | poprawione | `Publish-ReleaseDir` (`release-common.ps1`): nieudana druga zmiana nazwy przywraca poprzednie wydanie; komunikat podaje, gdzie co jest; błąd usunięcia `.old-<PID>` – tylko ostrzeżenie. |
| Luka „tp-update nie podnosi `min_version`” | poprawione (próg użytkownika) | `tp_launcher::user_floor`: `%LOCALAPPDATA%\TeacherPlay\version-floor.json` = najwyższa wersja potwierdzona przez launcher albo ta, z której tp-update zaktualizował; launcher („dla wszystkich”) nie uruchamia niższej niż max(próg z Program Files, próg użytkownika), wyjątek – wersja z „Wróć…” (`rollback`), który kończy kolejny start wersji ≥ progu albo „Zainstaluj”. Skutek uboczny: wersja, która kiedyś wystartowała u tego użytkownika, nie jest celem automatycznego powrotu po awarii nowszej, która też już wystartowała (powrót tuż po aktualizacji działa). |
| `pinned` we wspólnym `current.json` | poprawione (decyzja autora 10.12.2026) | „Dla wszystkich”: `pinned` z `current.json` pomijane; zasada komputera `<katalog launchera>\policy.json` (`tp_launcher::policy`), zmienia ją tylko proces z prawem zapisu w Program Files; zwykły użytkownik – przełącznik nieaktywny (`set-auto-update-admin`), baner bez „Zainstaluj” (`upd-available-admin`, `BlockReason::PinnedByAdmin`, ręczna instalacja też zablokowana). Świadomy powrót działa jak `pinned` tego użytkownika. Deinstalator usuwa `policy.json`. |

Testy: uprzęże `D:\DevCache\temp\tpp2-harness\run.ps1` (45 sprawdzeń; na kodzie sprzed poprawek 7 błędów) i `d3-test.ps1` (13; dawny kod – 5 błędów); bez regresji `tps-harness`, `tpu-harness`, `tpg-harness`. Rust: `tp_launcher::user_floor`/`policy` (testy jednostkowe), `tp-launcher --test launch_fake` (5 nowych: `prog_uzytkownika_*`, `swiadomy_powrot_*`, `powrot_launchera_po_nieudanej_aktualizacji_*`), `tp-update --test shared_policy` (3), `tp-app --lib update` (3 nowe `dla_wszystkich_*`, baner `aktualizacje_wylaczone_przez_administratora`).

## Przebieg 3 (dekodery `tp-audio`, `rt.rs`, `output.rs`, widoki `tp-app`, zgodność z §2/§12)

Rola `reviewer`, Opus 5.5, effort high, 10.12.2026. Kod nie był zmieniany. Uruchomione: `cargo test -p tp-audio -p tp-app` (osobny katalog `target`, wszystko ok). Uprząż poza repozytorium: `D:\DevCache\temp\p3-harness` (crate z zależnością ścieżkową od `tp-audio`/`tp-core`; `p3-harness.exe` = 59 plików uszkodzonych i nietypowych, każdy w osobnym procesie z limitem 40 s: `open` → odczyt do końca → `PeakCache::analyze_file` → `Schedule::build` → `Renderer` (tempa 1,0/0,75/2,0/0,25, seek) → `Player` na urządzeniu wirtualnym; `p3-harness.exe tempo` = zgodność pozycji z dźwiękiem przy zmianach tempa; pliki w `files\` i `files2\`, wynik `run1.txt`). Pliki wideo do testu odrzucania: `oobe-intro.mp4` (H.264) i `FilmModeDetection.wmv` z katalogu Windows, skopiowane do `files2\` jako `.m4a`/`.aac`/`.wma`.

| Waga | Liczba | ID |
|---|---|---|
| krytyczne | 0 | – |
| ważne | 5 | P3-W1–P3-W5 |
| drobne | 3 | P3-D1–P3-D3 |

### Ważne

#### P3-W1. Częstotliwość z nagłówka pliku nie jest sprawdzana – WAV z częstotliwością 0 albo 1 Hz zabija proces, 2 GHz zawiesza wątek audio

- **Gdzie:** `crates\tp-audio\src\symph.rs:87-89` (odrzucane tylko `None`), `mf.rs:160` (tylko 0), `engine\stretch.rs:84` (`preset_default(channels, sample_rate)` dla dowolnej wartości), `engine\stretch.rs:331-345` (bufory `0,02 × rate`), `engine\player.rs:677-679` (`Load`: `Renderer::new`, `set_tempo`, `seek` → `Stretcher::prime`).
- **Scenariusz (potwierdzony uprzężą):** WAV z uszkodzonym nagłówkiem (`sample_rate` = 0 albo 1) przechodzi import, analizę (`PeakBuilder` bierze `max(1)`) i budowę harmonogramu. Pierwsze użycie stretchera (tempo ≠ 1,0, a przy tempie zapisanym w sesji ≠ 1,0 – już przy otwarciu, bo `Load` robi `seek` → `prime`) kończy proces wyjątkiem 0xC0000005 w kodzie C++ Signalsmith (`rate0.wav`, `rate1.wav`). `sample_rate` = 2 000 000 000: `Stretcher::new` przygotowuje bufory rzędu 0,12 × rate próbek – proces nie odpowiada przez 40 s (`rate_huge.wav`). Nietypowe, ale prawidłowe częstotliwości działają (100 Hz, 8 kHz/8 kanałów, 96 kHz/3 kanały/24 bity, 384 kHz).
- **Poprawka:** w `decode::open`/`open_with` (oba dekodery) odrzucać `sample_rate` spoza np. 1 000–768 000 Hz błędem `DecodeError::Codec` („nieobsługiwana częstotliwość”). Test w `tests\formats.rs` z plikami jak w uprzęży.
- **Status:** naprawione – `decode::open`/`open_with` (Symphonia i MF) odrzucają częstotliwość spoza 1 000–768 000 Hz (`MIN_SAMPLE_RATE`/`MAX_SAMPLE_RATE`) i 0 albo > 32 kanały błędem `DecodeError::Codec` („unsupported sample rate … damaged file header?”) przed utworzeniem dekodera; obrona w głąb: silnik ogranicza częstotliwość do tego zakresu przed Signalsmith Stretch (`Stretcher::new`, `SchedReader`), a próbki NaN/∞ zeruje i obcina do ±16, test: `robustness::czestotliwosc_spoza_zakresu_odrzucona_przy_otwarciu`, `robustness::time_stretch_odporny_na_zle_dane_strumienia` (bez poprawki: 0xC0000005).

#### P3-W2. Jeden uszkodzony pakiet AAC sprawia, że całe nagranie M4A się nie otwiera

- **Gdzie:** `crates\tp-audio\src\symph.rs:201-213` – pomijane są tylko `DecodeError` i `IoError` dekodera; inne błędy pakietu (np. `Unsupported("aac: program config")`) wracają jako `Err`. `peaks.rs:227` – `PeakCache::from_stream` przerywa analizę przy pierwszym błędzie (`?`), więc `load_in_background` (`tp-app\src\app.rs:1676-1679`) kończy się „Nie udało się otworzyć pliku”.
- **Scenariusz (potwierdzony):** `corruptmid.m4a` = `tone.m4a` z 2000 bajtami śmieci w 1/3 długości. `open` – ok, odczyt kończy się błędem po 20 480 z 66 560 ramek, analiza – błąd, plik nie do otwarcia. To samo uszkodzenie w MP3, FLAC, WAV i WMA: plik się otwiera i gra (uszkodzony fragment pominięty). M4A to domyślny format dyktafonu iPhone’a – jedna zła sekcja = cała lekcja niedostępna, choć odtwarzacz (`reader.rs:252-257`) umiałby zagrać resztę.
- **Poprawka:** w `read_chunk` pomijać pakiet przy każdym błędzie `decode()` poza `ResetRequired` (z limitem kolejnych błędów, np. 100, potem `Err`); ewentualnie `from_stream` traktuje błąd po co najmniej jednym poprawnym fragmencie jak koniec danych z ostrzeżeniem. Test z plikiem uszkodzonym w środku dla wszystkich 6 formatów.
- **Status:** naprawione – `symph::read_chunk` pomija każdy zły pakiet (błąd demultipleksera i dekodera poza `ResetRequired`) i wstawia w jego miejsce ciszę o długości pakietu (oś czasu bez zmian), po 100 kolejnych złych pakietach `Err`; to samo w `probe_channels`; `peaks::from_stream` traktuje błąd dekodowania po poprawnych danych jak koniec, test: `robustness::uszkodzony_srodek_nie_blokuje_otwarcia` (MP3, WAV, FLAC, M4A, WMA, OGG; M4A – ta sama długość i identyczny koniec).

#### P3-W3. Zmiana tempa między dwoma tempami ≠ 1,0× przeskakuje dźwięk o `outputLatency × Δtempo`, a pozycja tego nie uwzględnia – potem powtórka albo luka przy przejściu na 1,0×

- **Gdzie:** `crates\tp-audio\src\engine\stretch.rs:570` (`Path::Stretch { .. } => self.active_tempo = self.target` – bez korekty kursora), `stretch.rs:505` (pozycja = `out_pos + n × step`), `stretch.rs:562-566` (przejście stretch → 1,0× zaczyna od `out_pos`).
- **Mechanizm:** po `prime` przy tempie t₀ obowiązuje `out_pos = kursor − in_lat − out_lat·t₀`. Signalsmith po zmianie tempa na t₁ oddaje dźwięk odpowiadający `kursor − in_lat − out_lat·t₁`, a `out_pos` dalej rośnie od starej wartości. Różnica `out_lat·(t₁ − t₀)` (out_lat ≈ 63 ms) zostaje do najbliższego `seek` albo przejścia przez 1,0×.
- **Pomiar (`p3-harness.exe tempo`, kliki co 0,25 s, 44,1 kHz, `Renderer`):** 1,0 → 0,5 / 2,0 / 1,5 – błąd pozycji ≤ 3 ms. 2,0 → 0,25 – pozycja stale 109–111 ms źródła za dźwiękiem, a dźwięk przeskoczył o te 110 ms (klik z 6,125 s słychać 437 ms wyjścia za wcześnie). 1,5 → 0,75: −45 ms. 0,25 → 0,5: +15 ms. Potem 0,25 → 1,0: klik ze źródła 6,375 s słychać **dwa razy** (wyjście 298 920 w stretchu i 304 970 po przejściu na 1,0×).
- **Skutek:** przy 0,25× 110 ms źródła to 0,44 s rzeczywistego czasu przesunięcia kursora. Od `position()` zależą: aktywność „Pomiń pauzę” (`skip_pause_target`), „Cofnij fragment”, ±5/10/30 s i zapis pozycji w sesji. Słychać zgubioną albo powtórzoną sylabę. Wybór tempa z listy (np. 2,0 → 0,25) daje pełny błąd. Kroki `[`/`]` co 0,25 kumulują go względem tempa przy ostatnim `prime` (np. 0,75 → 0,25: −31 ms).
- **Poprawka:** przy zmianie tempa w ścieżce stretch przestawić stretcher jak przy przeskoku: `prime(out_pos, nowe_tempo)` z przenikaniem 20 ms i wyrównaniem fazy (jak bypass → stretch, `stretch.rs:515-547`). Druga możliwość: przesunąć kursor wejścia o `out_lat·(t₀ − t₁)`. Test w `engine_offline`: pozycja klików po sekwencji 2,0 → 0,25 → 1,0 i brak powtórzonego kliku. Uprząż do skopiowania: `tempo_position_test` w `D:\DevCache\temp\p3-harness\src\main.rs`.
- **Status:** naprawione – zmiana tempa ≠ 1,0 → inne ≠ 1,0 działa jak bypass → stretch: stara ścieżka gra jeszcze 20 ms do bufora przenikania, stretcher startuje od nowa (`prime`) w miejscu, które słychać, z wyrównaniem fazy i przenikaniem (`Renderer::start_stretch`); nowa zmiana ścieżki czeka na koniec trwającego przenikania; wszystko w wątku renderującym, callback bez zmian, test: `engine_offline::zmiana_tempa_2_na_025_na_1_ciaglosc_i_pozycja` (bez poprawki kliknięcie słychać dwa razy).

#### P3-W4. Plik wideo z rozszerzeniem dźwiękowym (i każdy plik, którego nie da się odczytać) trafia do biblioteki i na listę – odrzucenie dopiero przy otwarciu

- **Gdzie:** `crates\tp-app\src\app.rs:1652-1665` (`import_paths` → `store.import_file`, który sprawdza tylko rozszerzenie: `tp-store\src\library.rs:213-214`), `app.rs:478-492` (każde zaimportowane nagranie dodawane do panelu), odrzucenie dopiero w `load_in_background` (`app.rs:1676-1679`) i `finish_open` (`app.rs:634-643`).
- **Scenariusz:** prawdziwy MP4 z obrazem H.264 przemianowany na `.m4a`/`.aac` i WMV jako `.wma` – `tp_audio::open` zwraca poprawnie `VideoNotSupported` (sprawdzone uprzężą). Gdy jednak nauczyciel przeciągnie 5 plików, w tym 600 MB film `.m4a`, film jest najpierw kopiowany do `library\` i dopisywany do listy (przy otwartej playliście – także jako pozycja playlisty w historii). Komunikat pojawia się tylko dla pierwszego pliku albo przy kliknięciu. Plik zostaje w bibliotece, aż ktoś ręcznie użyje „Usuń z biblioteki”. To samo dotyczy pliku pustego, śmieci i uciętego M4A bez `moov`.
- **Poprawka:** w `import_paths` przed `import_file` wywołać `tp_audio::open(path)` (sama sonda, bez dekodowania). `VideoNotSupported` albo błąd → pominąć plik i zgłosić (licznik pominiętych w komunikacie). Alternatywnie `tp_store` przyjmuje funkcję sprawdzającą treść.
- **Status (ui-dev, 10.12.2026):** poprawione. `tp_app::intake`: każdy plik („+ Dodaj”, przeciągnij i upuść) przechodzi `tp_audio::probe` (nagłówki + pierwszy fragment) przed `import_file`; wideo, pusty, nieczytelny plik nie trafia do `library\` ani na listę, przy >1 odrzuconym komunikat z liczbą (`err-files-skipped`). Import `.tpplaylist`: nowe nagrania sprawdzane po rozpakowaniu, jedno nie-dźwiękowe = playlista i jej nowe nagrania usunięte, komunikat `err-import-video`/`err-import-not-audio`. Testy: `intake::tests` (w tym `wideo_z_rozszerzeniem_dzwiekowym` z `TP_VIDEO_SAMPLES` = pliki z `p3-harness\files2` – OK).

#### P3-W5. Rozmiar, położenie i maksymalizacja okna nie są zapisywane ani przywracane

- **Gdzie:** `crates\tp-app\src\main.rs:35-39` – zawsze `with_inner_size([1100.0, 700.0])`, bez pozycji i maksymalizacji. `SessionState.window` (`WindowGeometry` w tp-store) nie jest używane nigdzie w `tp-app\src` (grep `session.window`, `WindowGeometry`, `ViewportCommand` – tylko `Close`). eframe bez cechy `persistence` (`tp-app\Cargo.toml:18`).
- **Scenariusz:** nauczyciel ustawia okno zmaksymalizowane na projektorze albo w połowie ekranu, zamyka program. Po ponownym uruchomieniu (także po aktualizacji) okno ma 1100×700 w domyślnym miejscu. Narusza §3.3 („rozmiar/pozycja okna”) i kryterium §12 „Zamknięcie i ponowne otwarcie programu przywraca identyczny widok”.
- **Poprawka:** w `sync_session` zapisywać `ctx.input(|i| i.viewport().outer_rect / maximized)`. Przy starcie odczytać sesję przed `run_native` (albo w pierwszej klatce `ViewportCommand::OuterPosition/InnerSize/Maximized`), ze sprawdzeniem, czy okno mieści się na którymś monitorze (notatka Fazy 2: to zadanie UI).
- **Status (ui-dev, 10.12.2026):** poprawione. `tp_app::window_state`: zapis `GetWindowRect` (okno zwykłe; zmaksymalizowane = flaga, prostokąt sprzed maksymalizacji; zminimalizowane – bez zmian), przywracanie w pierwszej klatce `SetWindowPos` (dwa razy – zmiana skalowania przy przejściu na inny monitor) + `ViewportCommand::Maximized`; okno niewidoczne na żadnym monitorze → środek najbliższego (`fit_rect`). `WindowGeometry` w pikselach ekranu (komentarz w tp-store). Sprawdzone uruchomieniem z danymi tymczasowymi: zapis poza ekranem → okno na drugim monitorze, rozmiar stały przez 3 uruchomienia; maksymalizacja przywracana.

### Drobne

#### P3-D1. Ucięty plik OGG nie otwiera się wcale, nawet gdy brakuje 5% końca

- **Gdzie:** `crates\tp-audio\src\symph.rs:46-55` (błąd sondy), `decode.rs:121-129` (Media Foundation w Windows bez rozszerzeń nie czyta OGG, więc wraca pierwotny błąd).
- **Scenariusz (potwierdzony):** `trunc10/50/95.ogg` → „probe failed: unexpected end of file”. Ucięte MP3, WAV, FLAC i WMA (od 50%) otwierają się i grają to, co jest. Dotyczy niedokończonych nagrań i przerwanych kopii.
- **Poprawka:** przy `UnexpectedEof` z sondy OGG druga próba ze źródłem bez przewijania (`ReadOnlySource` – czytnik nie szuka wtedy ostatniej strony; do sprawdzenia, czy wystarczy do analizy i odtwarzania). Inaczej przynajmniej osobny komunikat „plik uszkodzony lub niepełny”.
- **Status:** naprawione – gdy sonda OGG zawodzi, `symph::open_truncated_ogg` (plik ≤ 64 MiB) obcina niepełną ostatnią stronę do ostatniego pełnego pakietu, ustawia jej granulę i EOS, przelicza CRC (`ogg_fix.rs`) i otwiera dane z pamięci; przy okazji przewijanie OGG trafia co do próbki (wcześniej o jeden pakiet za wcześnie); plik ucięty przed pierwszą stroną dźwięku dalej daje czytelny błąd, test: `robustness::uciety_ogg_gra_do_miejsca_uciecia`.

#### P3-D2. Ścieżka obrazu inna niż avc1/hvc1/hev1/mp4v/av01/vp08/vp09 w kontenerze MP4/M4A nie jest uznawana za wideo

- **Gdzie:** `symphonia-format-isomp4 0.6.1` `atoms\stsd.rs:87-108` – inne wpisy wizualne (`jpeg`, `png `, `s263`, ProRes) to `SampleEntry::Other`, `track_type()` = `None`. `crates\tp-audio\src\symph.rs:57-63` szuka tylko `TrackType::Video`.
- **Scenariusz:** plik `.3gp` z H.263 albo `.mov` z MJPEG/ProRes przemianowany na `.m4a` zostanie przyjęty i zagra samą ścieżkę dźwiękową. H.264/HEVC (typowe MP4) są odrzucane – potwierdzone na `oobe-intro.mp4` jako `.m4a` i `.aac`; WMV jako `.wma` odrzuca Media Foundation. Okładki w atomie `covr` i rozdziały `jpeg` w audiobookach słusznie nie są odrzucane.
- **Poprawka (opcjonalna):** jeśli §2 p. 1 ma być ściśle przestrzegany, w `symph.rs` traktować jako wideo także ścieżki z `hdlr` = `vide` bez parametrów kodeka (wymaga dostępu do typu handlera albo drugiej sondy przez MF `GetNativeMediaType(FIRST_VIDEO_STREAM)`). Inaczej zostawić i opisać.
- **Status:** naprawione – `sniff::has_video` przed otwarciem czyta tylko nagłówki: MP4/M4A/AAC w MP4 (każda ścieżka `hdlr` = `vide`/`pict`/`auxv`, poza obrazami rozdziałów z `tref/chap`), ASF/WMA (Stream Properties typu Video, JFIF, Degradable JPEG), OGG (Theora, Daala, OGM) → `VideoNotSupported`; nowe lekkie `tp_audio::probe_kind(path) -> MediaKind::{Audio, Video, Unsupported}` i `tp_audio::probe(path)`, test: `robustness::obraz_w_kontenerze_dzwiekowym_to_wideo`, `robustness::probe_kind_rozpoznaje_dzwiek_wideo_i_reszte`.

#### P3-D3. Pliki przeciągnięte w trakcie innego zadania w tle są po cichu pomijane

- **Gdzie:** `crates\tp-app\src\app.rs:455-457` – `add_paths` wraca bez komunikatu, gdy `self.job.is_some()`; wołane co klatkę dla upuszczonych plików (`app.rs:1491-1499`).
- **Scenariusz:** w trakcie importu dużego pliku albo eksportu playlisty z nagraniami nauczyciel przeciąga kolejne pliki do okna – nic się nie dzieje, brak komunikatu. Ctrl+O w tym czasie otwiera okno wyboru, a wybrane pliki też przepadają.
- **Poprawka:** kolejka ścieżek do zaimportowania po bieżącym zadaniu albo komunikat „Trwa inne zadanie – spróbuj za chwilę”. Nowy klucz Fluent w 6 plikach.
- **Status (ui-dev, 10.12.2026):** poprawione – kolejka (`intake::PathQueue`): pliki upuszczone albo wybrane w trakcie zadania czekają i są dodawane po jego końcu, komunikat `pnl-queued`.

### Sprawdzone bez ustaleń (krótko)

- **`rt.rs`:**
  - callback bez alokacji, blokad i wywołań systemowych poza `Instant::now()` przy pierwszej próbce generacji;
  - indeksy wycinków ograniczone przez `frames ≤ BLOCK_SAMPLES / channels` (`player.rs:900-953`) i `interleave` (`chunks_exact_mut(och).take(n)`);
  - niedobór liczony raz na callback i nie po końcu harmonogramu;
  - pusty blok `Unload` kończy generację;
  - pozycja pakowana z epoką.
- **`output.rs`:** WASAPI w cpal 0.18.2 zgłasza zmianę domyślnego urządzenia jako `StreamInvalidated`/`DeviceNotAvailable` (nie `DeviceChanged`), więc `stream_error` → ponowne otwarcie i wznowienie w miejscu `playing_position()` działa. Brak urządzenia – próba co 1 s. `resume()` po zniknięciu urządzenia w czasie wstrzymania → ponowne otwarcie.
- **Dekodery (uprząż, 59 plików):**
  - puste, śmieci, ucięte 3/10/50/95%, uszkodzone w środku, nagłówek bez danych, `data` = 0xFFFFFFF0, nieparzysta długość, 0 kanałów (odrzucony), 1 ramka, 8 kanałów, 3 kanały/24 bity → błąd albo poprawne odtwarzanie;
  - bez paniki w Rust i bez zawieszenia, poza P3-W1;
  - wideo odrzucane przez `open` (P3-W4, P3-D2);
  - uchwyty COM/MF: `IMFSourceReader` zwalniany przez `Drop` z windows-rs; `ComGuard` zrównoważony; `PropVariantClear` po odczycie długości.
- **`stretch.rs`:**
  - `seek` co do ramki przy 1,0×, ±25 ms przy 0,5× (istniejący test);
  - przejścia 1,0× ↔ stretch: błąd pozycji ≤ 3 ms (pomiar), przewijanie po zmianie tempa poprawne (`prime`);
  - `set_schedule` bez przerwy: przesunięcie `d` spójne dla `fifo`, `path`, `out_pos` i czytnika.
- **Widoki `tp-app`:**
  - `unwrap`/`expect` poza testami tylko na niezmiennikach;
  - teksty przez Fluent (poza tytułem okna i znakami „▼”, „−30”);
  - widmo i linia szczegółowa iterują tylko widoczny zakres; znaczniki O(M) na klatkę; cache kolumn z `PeakCache::query`; w spoczynku brak klatek;
  - cofanie i ponawianie przeładowuje panel, harmonogram i znaczniki; edytor znacznika zamykany, gdy znacznik zniknął (`detail/mod.rs:209-218`);
  - skróty wyłączone przy otwartym oknie dialogowym i polu tekstowym;
  - kontrast – test 12 motywów (Faza 4).

### Zgodność z §2 i §12 planu

| Wymaganie | Status | Gdzie / uwagi |
|---|---|---|
| §2.1 Formaty MP3, WAV, OGG, FLAC, M4A/AAC, WMA | jest | `tp-audio\src\format.rs:56-62`, `decode.rs:108-131`; test `tests\formats.rs` |
| §2.1 Wideo odrzucane z komunikatem | częściowo | komunikat `err-video-not-supported` (`app.rs:311-314`), ale plik najpierw kopiowany do biblioteki i listy (P3-W4); część kodeków obrazu nie wykrywana (P3-D2) |
| §2.2 Suwak progu ciszy + min. cisza | jest | `controls\bar.rs`, `app.rs:710-729`, zapis w `session.silence` |
| §2.3 Długość pauzy pod widmem, klik = edycja, „×” = pominięcie | jest | `waveform\mod.rs`, `waveform\edit.rs` (nie w „Lekcji” – zgodnie z §6) |
| §2.4 Tempo 0,25–2,0, krok 0,25, bez zmiany wysokości | jest | `controls\state.rs:8-30`, `stretch.rs`; pozycja przy zmianach tempa – P3-W3 |
| §2.5 Linia szczegółowa: jeden fragment, znaczniki z opisami | jest | `detail\mod.rs`, przycisk „Zamknij” (`detail/mod.rs:224`) |
| §2.6 Undo/Redo Ctrl+Z/Ctrl+Y + przyciski ↶ ↷ z podpowiedzią | jest | `controls\actions.rs`, `controls\bar.rs:171` (`tip-history`); działa tylko przy otwartej playliście (z założenia, §3.3) |
| §2.7 Playlisty z własną kopią, PPM „Wyślij do playlisty…” | jest | `panels\view.rs`, `panels\ops.rs`, `tp-store send_to_playlist` |
| §2.8 Dane w `%APPDATA%\TeacherPlay`, import/eksport | jest | `tp-store DataDir`, `exchange.rs`; „Importuj”/„Eksportuj” w panelu |
| §2.9 Kopiowanie do biblioteki | jest | `tp-store library.rs:213` |
| §2.10 Sterowanie: klawiatura, mysz, pilot | częściowo (mapowanie pilota – poprawione 10.12.2026: Ustawienia → Sterowanie → Klawisze pilota) | stałe klawisze pilota w `ACTIONS`; **mapowanie pilota nie jest konfigurowalne** (`Keymap::rebind` bez UI, brak sekcji w `settings.rs`); **klawisze multimedialne (VK_MEDIA_*) nieobsługiwane**; Esc z pilota bez akcji |
| §2.11 Jedno okno | jest | `main.rs` |
| §2.12 Nazwa, GPL-3.0 | jest | `LICENSE`, `Cargo.toml` |
| §2.13 Podpis ręcznie | jest | `scripts\sign.ps1` (uruchamia autor) |
| §2.14 Windows 10/11 x64 | jest | – |
| §2.15 Aktualizacje automatyczne, baner, tekst po powrocie | jest | `tp-app\src\update\` (Faza 5) |
| §2.16 Instalator: bieżący użytkownik / wszyscy | jest | `installer\` (Faza 6; test na VM u autora) |
| §2.17 Deinstalacja z dwoma pytaniami, bez śladu | jest | `installer\include\uninstall.iss`; test w Windows Sandbox u autora; P2-D1 (ślad w „Ostatnich”) poprawione, do potwierdzenia ręcznie |
| §2 Języki: 6, zmiana w locie | jest | `tp-i18n`, `settings.rs` (Wygląd → Język); test kompletu kluczy |
| §2 Wygląd: jasny/ciemny (+ systemowy) × 6 motywów | jest | `theme.rs`, test kontrastu |
| §2 Układy: autora + 2 | jest | `layouts.rs`, `app\views.rs` |
| §2.18 Grafiki z Canva | jest | `design\final\`, `assets\brand\`, ikony SVG |
| §2 (ustalenia) Znacznik z opisem i kolorem, kreski na widmie | jest | `detail\markers.rs`, `waveform\mod.rs:575-585` |
| §2 (ustalenia) „Pomiń ścieżkę” = początek następnego fragmentu z dźwiękiem | jest | `Player::skip_sound`, `tp-core schedule::next_sound_target` |
| §2 (ustalenia) Mapowanie pilota konfigurowalne w ustawieniach | jest (10.12.2026) | `settings.rs` (Sterowanie → Klawisze pilota: dodaj, wyczyść, konflikt z potwierdzeniem, „Przywróć domyślne”), `Keymap::set_remote`/`remote_overrides`, zapis `session.ui.remote_keys` |
| §3.3 Przełącznik czasu ±N s: harmonogram / oryginał | jest (10.12.2026: `settings::JumpBase`, zapis `session.ui.jump_base`) – wcześniej: brak | `app.rs:772` zawsze `TimeBase::Schedule`; w `settings.rs` brak przełącznika (silnik obsługuje `TimeBase::Original`) |
| §3.3 Sesja: układ, motyw, tryb, język, playlista, panel, plik, pozycja, zoom, linia szczegółowa, tempo, próg | jest | `app.rs:165-276`, `sync_session` (`app.rs:825-840`) |
| §3.3 Sesja: rozmiar i pozycja okna | jest (10.12.2026) | P3-W5 poprawione |
| §12 Wszystkie 6 formatów, WMA; wideo odrzucone czytelnie | częściowo | P3-W4, P3-D2; uszkodzone M4A/OGG – P3-W2, P3-D1 |
| §12 Zmiana progu < 100 ms dla 60 min | jest | `tp-core\tests\perf_budgets.rs` (1,2 ms) |
| §12 Edycja pauzy, „×”, „Pomiń pauzę”, „Pomiń ścieżkę” w trakcie odtwarzania przy 0,25–2,0× | jest (z zastrzeżeniem) | `engine_player`, `engine_offline`; pozycja po zmianie tempa ≠ 1,0 → ≠ 1,0 odbiega do 110 ms (P3-W3) |
| §12 Auto-podział cofany jednym Ctrl+Z / ↶ | jest | `tests\autosplit_store.rs` |
| §12 Ponowne otwarcie przywraca identyczny widok | częściowo | bez okna (P3-W5); podgląd auto-podziału i jego parametry nie są w sesji (zgodnie z notatką Fazy 3) |
| §12 Aktualizacja 1.0.0 → 1.0.1 bez zmian danych i skrótu, rollback | jest | `tp-app --test update_keeps_data_and_shortcut` |
| §12 Instalator: 6 języków, oba tryby, GitHub ≤ 3 s | jest | Faza 6 (uprząż 2,9 s); test na VM u autora |
| §12 Deinstalacja bez śladu (także inni użytkownicy) | jest (do potwierdzenia) | `scripts\sandbox\` – uruchamia autor; P2-D1 poprawione (własne okno plików, do potwierdzenia ręcznie) |
| §12 Wszystkie `.exe` podpisane | jest (procedura) | `scripts\sign.ps1`; wykonuje autor |

### Nieprzejrzane albo przejrzane pobieżnie (Przebieg 3)

- `tp-app`: `panels\view.rs` i `panels\files.rs` (tylko grep i ścieżki zdarzeń), `update\view.rs`, `update\banner.rs`, `app\views.rs` (bez zachowania przy bardzo małym oknie).
- Zachowanie skrótów, gdy fokus ma przycisk po Tab (`egui_wants_keyboard_input` = dowolny fokus) – nie sprawdzano w działającym programie. Programu z oknem nie uruchamiano.
- `resample.rs` przy wejściu 0 Hz (zakryje to poprawka P3-W1), `Player::set_schedule` przy szybkim przesuwaniu suwaka (więcej niż 4 epoki w kolejce).
- Pkt 4 zlecenia: `exchange.rs` poza D6, `playlist.rs`, `github-check.iss`, `sign.ps1`, `publish.ps1` – nie przeglądane w tym przebiegu.
- Clippy i `cargo deny` nie uruchamiano (bez zmian w kodzie; równolegle pracował inny podagent).
