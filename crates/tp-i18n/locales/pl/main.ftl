# TeacherPlay – teksty interfejsu (polski).
# Każdy klucz musi istnieć we wszystkich 6 plikach (test w tp-i18n).

## Okno główne
app-empty-hint = Otwórz plik dźwiękowy albo przeciągnij go do okna.
app-analyzing = Analiza nagrania: { $name }…
app-file-filter = Pliki dźwiękowe
app-default-playlist = Moja playlista

## Błędy
err-video-not-supported = Obsługiwane są tylko pliki dźwiękowe.
err-unsupported-format = Nieobsługiwany format pliku: { $ext }
err-open-file = Nie udało się otworzyć pliku: { $error }
err-file-dialog = Nie udało się otworzyć okna wyboru plików. Szczegóły w dzienniku programu.
# Zastępuje techniczny opis błędu w komunikatach z { $error }.
err-see-log = szczegóły w dzienniku programu
err-data = Błąd danych programu: { $error }
err-edit = Nie udało się zapisać zmiany: { $error }

## Widmo i długości pod nim
wf-seconds = { $value } s
wf-hint-edit-length = Kliknij, aby wpisać nową długość pauzy
wf-hint-original-length = Oryginalna długość: { $value }
wf-hint-skip = Pomiń tę pauzę przy odtwarzaniu
wf-hint-unskip = Pauza jest pomijana – kliknij, aby ją przywrócić
wf-invalid-length = Wpisz długość w sekundach, np. 2,5 (najwyżej 10 min)
wf-menu-skip = Pomiń pauzę
wf-menu-unskip = Przywróć pauzę
wf-menu-edit-length = Zmień długość…
wf-menu-restore = Przywróć oryginalną długość

## Linia szczegółowa i znaczniki
detail-close = Zamknij
detail-hint-marker = Przeciągnij, aby przesunąć · kliknij, aby przejść · prawy przycisk: opis, kolor, usunięcie
detail-marker-default = Znacznik { $number }
detail-label-empty = Opis znacznika nie może być pusty
detail-menu-edit-label = Zmień opis…
detail-menu-color = Kolor:
detail-color-default = Kolor domyślny motywu
detail-color-pick = Ustaw ten kolor
detail-menu-seek = Przejdź do znacznika
detail-menu-delete = Usuń znacznik

## Pasek sterowania (akcje, tooltipy)
act-open-file = Otwórz plik…
act-play = Odtwórz
act-pause = Wstrzymaj
act-to-start = Na początek nagrania
act-prev-file = Poprzednie nagranie
act-next-file = Następne nagranie
act-seek-back-30 = Cofnij o 30 s
act-seek-back-10 = Cofnij o 10 s
act-seek-back-5 = Cofnij o 5 s
act-seek-fwd-5 = Do przodu o 5 s
act-seek-fwd-10 = Do przodu o 10 s
act-seek-fwd-30 = Do przodu o 30 s
act-skip-pause = Pomiń pauzę
act-skip-track = Pomiń ścieżkę
act-prev-part = Cofnij fragment
act-tempo-down = Wolniej (−0,25×)
act-tempo-up = Szybciej (+0,25×)
act-undo = Cofnij
act-redo = Ponów
act-zoom-in = Przybliż widmo
act-zoom-out = Oddal widmo
act-detect-parts = Wykryj części
tip-remote = pilot: { $keys }
tip-history = { $action }: { $what }
key-space = Spacja
ctl-tempo = Tempo
ctl-tempo-tip = Tempo odtwarzania 0,25×–2,0× (wysokość dźwięku się nie zmienia)
ctl-silence-threshold = Próg ciszy
ctl-silence-threshold-tip = Poziom poniżej głośnych fragmentów, od którego dźwięk uznawany jest za ciszę. Wyżej = więcej pauz.
ctl-silence-min = Min. cisza
ctl-silence-min-tip = Najkrótsza cisza, która jest pauzą

## Miejsca zastępcze paneli (do zastąpienia przez panele plików i playlist)

## Opisy zmian w podpowiedziach cofania i ponawiania
history-pause-length = zmiana długości pauzy
history-pause-skip = pominięcie pauzy
history-pause-restore = przywrócenie pauzy
history-marker-add = dodanie znacznika
history-marker-edit = zmiana znacznika
history-marker-remove = usunięcie znacznika
history-auto-split = podział na części
history-item-add = dodanie pliku do playlisty
history-item-remove = usunięcie pliku z playlisty
history-item-move = przeniesienie pliku
history-item-rename = zmiana nazwy pliku
history-send-to-playlist = wysłanie do playlisty
history-playlist-rename = zmiana nazwy playlisty
history-batch = zmiany zbiorcze

## Panele: pliki i playlisty
pnl-files-title = Wczytane pliki
pnl-add = + Dodaj
pnl-add-tip = Dodaj pliki dźwiękowe (Ctrl+O)
pnl-add-title = Dodaj pliki dźwiękowe
pnl-files-empty = Brak plików. Kliknij „+ Dodaj” albo przeciągnij pliki dźwiękowe do okna.
pnl-playlists-title = Playlisty
pnl-playlists-empty = Brak playlist. Zmień pauzę albo użyj „Zapisz jako…”.
pnl-save-as = Zapisz jako…
pnl-save-as-tip = Utwórz nową playlistę z plików z listy (razem z ich zmianami)
pnl-import = Importuj
pnl-import-tip = Importuj playlistę z pliku .tpplaylist
pnl-import-title = Importuj playlistę
pnl-export = Eksportuj
pnl-export-tip = Eksportuj otwartą playlistę do pliku .tpplaylist
pnl-export-title = Eksportuj playlistę
pnl-playlist-filter = Playlisty TeacherPlay

## Menu kontekstowe
pnl-menu-open = Otwórz
pnl-menu-send = Wyślij do playlisty
pnl-menu-new-playlist = Nowa playlista…
pnl-menu-rename = Zmień nazwę…
pnl-menu-up = Przesuń w górę
pnl-menu-down = Przesuń w dół
pnl-menu-remove-list = Usuń z listy
pnl-menu-remove-library = Usuń z biblioteki…
pnl-menu-export = Eksportuj…
pnl-menu-pl-delete = Usuń…

## Okna dialogowe
pnl-dlg-ok = OK
pnl-dlg-cancel = Anuluj
pnl-dlg-saveas-title = Zapisz jako nową playlistę
pnl-dlg-newpl-title = Nowa playlista
pnl-dlg-rename-pl-title = Zmień nazwę playlisty
pnl-dlg-rename-file-title = Zmień nazwę pliku
pnl-dlg-rename-file-hint = Pusta nazwa przywraca nazwę pliku.
pnl-dlg-delete-title = Usuń playlistę
pnl-dlg-delete-text = Usunąć playlistę „{ $name }” z { $count ->
         [one] { $count } plikiem
         [few] { $count } plikami
         [many] { $count } plikami
        *[other] { $count } pliku
    }? Jej zmiany i historia cofania przepadną. Tego nie można cofnąć.
pnl-dlg-delete-confirm = Usuń
pnl-dlg-remove-title = Usuń z biblioteki
pnl-dlg-remove-text = Usunąć „{ $name }” z biblioteki? Zapisana kopia nagrania i jego analiza zostaną skasowane.
pnl-dlg-remove-history = Historia cofania odwołuje się do tego nagrania. Usunięcie wyczyści historię cofania wszystkich playlist.
pnl-dlg-remove-confirm = Usuń
pnl-dlg-remove-in-line = Nagranie jest użyte w { $lines ->
        [one] linii szczegółowej
       *[other] liniach szczegółowych { $lines } playlist
    }. Te części pokażą „brak nagrania” i nie zagrają.
pnl-dlg-remove-in-lists = Nagranie jest użyte w { $lists ->
        [one] zapisanej liście fragmentów
       *[other] { $lists } zapisanych listach fragmentów
    }. Te części pokażą „brak nagrania” i nie zagrają.
pnl-dlg-remove-in-line-lists = Nagranie jest użyte w { $lines ->
        [one] linii szczegółowej
       *[other] liniach szczegółowych { $lines } playlist
    } i w { $lists ->
        [one] zapisanej liście fragmentów
       *[other] { $lists } zapisanych listach fragmentów
    }. Te części pokażą „brak nagrania” i nie zagrają.
pnl-dlg-remove-anyway = Usuń mimo to
pnl-dlg-export-title = Eksportuj playlistę
pnl-dlg-export-text = Co ma zawierać plik?
pnl-dlg-export-mods = Tylko zmiany
pnl-dlg-export-full = Z nagraniami

## Komunikaty
pnl-sent = Wysłano do playlisty „{ $name }”.
pnl-exported = Wyeksportowano playlistę „{ $name }” ({ $count ->
         [one] { $count } plik
         [few] { $count } pliki
         [many] { $count } plików
        *[other] { $count } pliku
    }).
pnl-exported-missing = Wyeksportowano playlistę „{ $name }” ({ $count ->
         [one] { $count } plik
         [few] { $count } pliki
         [many] { $count } plików
        *[other] { $count } pliku
    }); { $missing ->
         [one] { $missing } nagrania
         [few] { $missing } nagrań
         [many] { $missing } nagrań
        *[other] { $missing } nagrania
    } brakowało w bibliotece i nie ma ich w pliku.
pnl-imported = Zaimportowano playlistę „{ $name }” ({ $count ->
         [one] { $count } plik
         [few] { $count } pliki
         [many] { $count } plików
        *[other] { $count } pliku
    }).
pnl-imported-missing = Zaimportowano playlistę „{ $name }” ({ $count ->
         [one] { $count } plik
         [few] { $count } pliki
         [many] { $count } plików
        *[other] { $count } pliku
    }); { $missing ->
         [one] brakuje { $missing } nagrania
         [few] brakuje { $missing } nagrań
         [many] brakuje { $missing } nagrań
        *[other] brakuje { $missing } nagrania
    } – zmiany zostały zachowane.
pnl-err-in-use = Nagranie jest użyte w playlistach: { $names }. Najpierw usuń je z nich.
pnl-err-in-use-short = Nagranie jest użyte w playliście.
pnl-err-name = Podaj nazwę playlisty (do 200 znaków).
pnl-err-too-new = Ten plik playlisty pochodzi z nowszej wersji TeacherPlay.
pnl-err-playlist = Błąd playlisty: { $error }
pnl-err-export-too-large = Nie wyeksportowano playlisty: plik byłby za duży, żeby dało się go potem wczytać. Usuń część zapisanych fragmentów albo pozycji i spróbuj ponownie.
pnl-err-import-too-large = Nie zaimportowano playlisty: plik jest za duży albo ma za dużo elementów.
pnl-err-missing-file = Brak pliku „{ $name }” w bibliotece.

## Auto-podział na części
split-part-label = Część { $number }
split-title = Podgląd części
split-gap = Przerwa między częściami ≥
split-gap-tip = Pauza co najmniej tak długa rozdziela części zadania. Krótsze pauzy (między zdaniami) zostają w części.
split-min-part = Min. część
split-min-part-tip = Krótsza część (np. sam tytuł ćwiczenia) łączy się z sąsiednią.
split-summary = Części: { $parts } (nowe znaczniki: { $added }, przesunięte: { $moved }, usunięte: { $removed })
split-user-markers = Twoje znaczniki ({ $count }) zostają bez zmian.
split-none = Nie znaleziono części – w nagraniu nie ma dźwięku powyżej progu ciszy.
split-up-to-date = Znaczniki części są już aktualne.
split-apply = Zastosuj
split-apply-tip = Zapisuje znaczniki „Część 1…N” jako jeden krok – całość cofa jedno Ctrl+Z.
split-cancel = Anuluj
split-applied = Dodano podział na części: { $parts }.
split-stale = Części zmieniły się od pokazania podglądu (np. próg ciszy) – sprawdź podgląd i zatwierdź ponownie.

## Ustawienia i układy okna
set-open = Ustawienia
set-open-tip = Wygląd programu (układ okna, tryb, motyw), język i aktualizacje
set-title = Ustawienia
set-appearance = Wygląd
set-mode = Tryb
set-theme = Motyw
set-language = Język
mode-light = Jasny
mode-system = Systemowy
mode-dark = Ciemny
theme-ruby = Rubinowy
theme-sapphire = Szafirowy
theme-emerald = Szmaragdowy
theme-amethyst = Ametystowy
theme-citrine = Cytrynowy
theme-onyx = Onyksowy
set-layout = Układ okna
layout-classic = Klasyczny
layout-classic-desc = Pliki i playlisty u góry, pod nimi pasek sterowania, widmo i linia szczegółowa.
layout-studio = Studio
layout-studio-desc = Pliki i playlisty w bocznym panelu z zakładkami, wysokie widmo, sterowanie na dole. Dla szerokich ekranów.
layout-lesson = Lekcja
layout-lesson-desc = Do prowadzenia zajęć: duże widmo i przyciski, listy schowane pod „☰”, bez narzędzi edycji.
lesson-menu-tip = Pokaż lub schowaj pliki i playlisty
pnl-err-history-refs = Nie usunięto nagrania: historia cofania odwołuje się do niego.

## Launcher (TeacherPlay.exe) – okno błędu, gdy programu nie da się uruchomić
launcher-error-title = TeacherPlay
launcher-error-no-version = Nie można uruchomić programu TeacherPlay: nie znaleziono zainstalowanej wersji. Zainstaluj TeacherPlay ponownie. Twoje nagrania, playlisty i ustawienia nie zostały zmienione.
launcher-error-start-failed = Program TeacherPlay (wersja { $version }) nie uruchomił się ({ $detail }). Spróbuj ponownie albo zainstaluj TeacherPlay jeszcze raz. Twoje nagrania, playlisty i ustawienia nie zostały zmienione.
launcher-error-other = TeacherPlay nie może odczytać informacji o instalacji. Spróbuj ponownie albo zainstaluj TeacherPlay jeszcze raz. Twoje nagrania, playlisty i ustawienia nie zostały zmienione.

## Aktualizacje (baner, powrót do poprzedniej wersji, Ustawienia → Aktualizacje)
upd-updated = TeacherPlay został zaktualizowany do wersji { $version }.
upd-roll-back = Wróć do poprzedniej wersji
upd-roll-back-tip = Uruchamia ponownie wersję { $version }. Automatyczne aktualizacje zostaną wyłączone.
upd-dismiss = Ukryj
upd-available = Dostępna jest nowa wersja { $version }.
upd-available-failed = Dostępna jest wersja { $version }, ale wcześniej nie uruchomiła się poprawnie, więc nie zostanie zainstalowana automatycznie.
upd-available-admin = Dostępna jest nowa wersja { $version }. Administrator wyłączył aktualizacje automatyczne na tym komputerze.
upd-install = Zainstaluj
upd-downloading = Pobieranie aktualizacji { $version }…
upd-verifying = Sprawdzanie aktualizacji { $version }…
upd-installing = Instalowanie aktualizacji { $version }…
upd-installed = Wersja { $version } jest gotowa. Zacznie działać po ponownym uruchomieniu programu.
upd-restart = Uruchom ponownie teraz
upd-restart-manual = Zamknij TeacherPlay i uruchom go ponownie, aby dokończyć.
upd-fallback = Wersja { $from } nie uruchomiła się poprawnie, dlatego TeacherPlay wrócił do wersji { $to }.
upd-fallback-restored = Wersja { $from } nie uruchomiła się poprawnie, dlatego TeacherPlay wrócił do wersji { $to } i przywrócił dane sprzed aktualizacji. Zmiany zrobione w wersji { $from } zachowano w kopii „{ $folder }” (folder snapshots w danych programu).
upd-restored = Przywrócono dane sprzed aktualizacji. Zmiany zrobione w nowszej wersji zachowano w kopii „{ $folder }” (folder snapshots w danych programu).
upd-err-integrity = Aktualizacja nie powiodła się: pobrany plik jest uszkodzony. Program spróbuje ponownie przy następnym uruchomieniu.
upd-err-signature = Aktualizacja została odrzucona: podpis cyfrowy pliku jest nieprawidłowy.
upd-err-disk = Aktualizacja nie powiodła się: brak miejsca na dysku albo uprawnień do zapisu.
upd-err-snapshot = Aktualizacja wstrzymana: nie udało się zapisać kopii danych. Twoje dane nie zostały zmienione.
upd-err-internal = Aktualizacja nie powiodła się z powodu błędu programu.
upd-err-network = Nie udało się pobrać aktualizacji. Sprawdź połączenie z internetem i spróbuj ponownie.
upd-err-busy = Aktualizacja jest już wykonywana w innym oknie TeacherPlay.
upd-err-schema-too-new = Dane programu pochodzą z nowszej wersji TeacherPlay, a nie ma ich kopii dla tej wersji. Zainstaluj nowszą wersję. Dane nie zostały zmienione.
upd-err-db-in-use = Nie można przywrócić danych sprzed aktualizacji, bo używa ich inne okno TeacherPlay. Zamknij wszystkie okna programu i uruchom go ponownie.
upd-err-state = Nie udało się zmienić ustawień aktualizacji: { $error }
upd-err-changed = Wersje programu zmieniły się w międzyczasie. Uruchom program ponownie i spróbuj jeszcze raz.
upd-confirm-title = Wróć do poprzedniej wersji
upd-confirm-text = TeacherPlay uruchomi się ponownie w wersji { $version }, a automatyczne aktualizacje zostaną wyłączone (można je włączyć w Ustawieniach). Jeśli nowsza wersja zmieniła zapis danych, wrócą dane sprzed aktualizacji, a zmiany zrobione od tamtej pory zostaną zachowane w osobnej kopii.
upd-confirm-ok = Wróć i uruchom ponownie
upd-confirm-cancel = Anuluj
set-updates = Aktualizacje
set-version = Wersja programu: { $version }
set-updates-unmanaged = Aktualizacje działają tylko w programie zainstalowanym instalatorem.
set-auto-update = Instaluj aktualizacje automatycznie
set-auto-update-tip = Wyłączone: program zostaje przy tej wersji („przypięta”), a o nowej wersji informuje mały komunikat u góry okna.
set-auto-update-admin = To ustawienie dotyczy wszystkich użytkowników komputera i może je zmienić tylko administrator (uruchom TeacherPlay jako administrator).
set-roll-back = Wróć do wersji { $version }…

# Faza 7: przegląd 3 (P3-W4, P3-D3), sterowanie w ustawieniach
err-files-skipped = Pominięto plików: { $count } – to nie są pliki dźwiękowe albo nie da się ich odczytać.
err-import-video = Playlista zawiera plik wideo zamiast nagrania – nie zaimportowano jej.
err-import-not-audio = Playlista zawiera nagranie, którego nie da się odczytać – nie zaimportowano jej.
pnl-queued = Trwa inne zadanie – pliki zostaną dodane po jego zakończeniu.
set-controls = Sterowanie
set-jump = Przewijanie ±5/10/30 s liczone w czasie
set-jump-schedule = harmonogramu (po zmianach pauz)
set-jump-original = oryginalnego nagrania
set-remote = Klawisze pilota
set-remote-hint = Pilot prezentacyjny wysyła zwykłe klawisze. Kliknij „Dodaj klawisz” i naciśnij przycisk pilota.
set-remote-add = Dodaj klawisz
set-remote-press = Naciśnij klawisz…
set-remote-clear = Wyczyść
set-remote-none = brak
set-remote-conflict = Klawisz { $key } jest już przypisany do: { $action }. Przypisać go tutaj?
set-remote-assign = Przypisz
set-remote-cancel = Anuluj
set-remote-reset = Przywróć domyślne

## Sprawdzanie aktualizacji na żądanie (Ustawienia → Aktualizacje)
upd-check-now = Sprawdź aktualizacje teraz
upd-check-checking = Sprawdzanie aktualizacji…
upd-check-up-to-date = Masz najnowszą wersję { $version }.
upd-check-ready = Dostępna jest wersja { $version }. Została pobrana i zacznie działać po ponownym uruchomieniu programu.
upd-check-paused = Dostępna jest wersja { $version }. Aktualizacje automatyczne są wyłączone, więc nie zostanie zainstalowana.
upd-check-offline = Brak połączenia z GitHub. Sprawdź połączenie z internetem i spróbuj ponownie.
upd-check-error = Nie udało się sprawdzić aktualizacji.

## O programie
about-title = O programie
about-name-version = { $name } { $version }
about-author = Autor: { $author }
about-license = Licencja: { $license }
about-license-text = Pełny tekst licencji
about-notices = Licencje użytych bibliotek
about-repository = Kod źródłowy w serwisie GitHub

## Zaznaczenie na widmie, linia szczegółowa z wieloma częściami, zapisane fragmenty (1.1)
wf-hint-select = Klik: zaznacz · Ctrl+klik: dodaj lub usuń · Shift+klik: zaznacz zakres · Dwuklik: odtwórz tylko tę część
wf-menu-add-detail = Dodaj do linii szczegółowej
wf-menu-play-selection = Odtwórz zaznaczenie
wf-menu-clear-selection = Usuń zaznaczenie (Esc)
mk-hint-add = Kliknij dwukrotnie, aby dodać znacznik
detail-title-empty = Linia szczegółowa
detail-title-line = Linia szczegółowa · części: { $parts } · nagrania: { $recordings } · { $length }
detail-empty-line = Zaznacz części na widmie i przeciągnij je tutaj albo wybierz z menu (prawy przycisk) „Dodaj do linii szczegółowej”.
detail-hint-line = Klik: ustaw znacznik Start · Przeciągnij: zmień kolejność · Prawy przycisk: menu
detail-clear = Wyczyść
detail-clear-tip = Usuń wszystkie części z linii szczegółowej (Ctrl+Z je przywraca)
detail-close-tip = Zwiń linię szczegółową
detail-show = Pokaż
detail-show-tip = Pokaż linię szczegółową
detail-start = Start
detail-gap-invalid = Wpisz przerwę w sekundach, np. 0,6
detail-menu-remove-part = Usuń z linii szczegółowej (Delete)
detail-menu-clear-start = Usuń znacznik Start
detail-part-caption = { $name } · część { $number } · { $length }
detail-part-caption-short = { $name } · { $length }
detail-part-missing = { $name } · brak nagrania – pomijana
detail-skipped = Pominięto części bez nagrania: { $count }
detail-part-unreadable = { $name } · nie można otworzyć – pomijana
detail-skipped-unreadable = Pominięto części, których nie można odtworzyć: { $count }. Nie udało się otworzyć: { $names }.
pl-copy-missing-recordings = Skopiowano playlistę; { $count ->
         [one] { $count } część czeka
         [few] { $count } części czekają
         [many] { $count } części czeka
        *[other] { $count } części czeka
    } na nagrania, których nie ma w bibliotece.
pl-copy-files-not-added = Nie dodano do kopii playlisty plików, których nie ma już w bibliotece: { $count }.
detail-nothing-to-play = Linia szczegółowa nie ma części do odtworzenia.
detail-no-parts-selected = Zaznacz na widmie co najmniej jedną część z dźwiękiem.
dl-title = Zapisane fragmenty
dl-save = Zapisz
dl-save-tip = Zapisz bieżącą linię szczegółową jako nową listę
dl-empty = Brak zapisanych fragmentów. Zapisz linię szczegółową przyciskiem z dyskietką.
dl-row-tip = { $name } – części: { $count }. Kliknij dwukrotnie, aby wczytać do linii szczegółowej.
dl-menu-load = Wczytaj do linii szczegółowej
dl-menu-play = Odtwórz
dl-menu-rename = Zmień nazwę (F2)
dl-menu-replace = Zastąp bieżącymi fragmentami
dl-menu-remove = Usuń listę (Delete)
dl-dlg-rename-title = Zmień nazwę listy
dl-default-name = Fragmenty
act-clear-selection = Usuń zaznaczenie
act-delete-selected = Usuń zaznaczone
act-rename = Zmień nazwę
history-detail-add = dodanie części do linii szczegółowej
history-detail-remove = usunięcie części z linii szczegółowej
history-detail-move = zmiana kolejności linii szczegółowej
history-detail-clear = wyczyszczenie linii szczegółowej
history-detail-gap = zmiana przerwy między częściami
history-detail-start = zmiana znacznika Start
history-detail-list-save = zapis fragmentów
history-detail-list-rename = zmiana nazwy listy fragmentów
history-detail-list-remove = usunięcie listy fragmentów
history-detail-list-replace = zastąpienie listy fragmentów
history-detail-list-move = przeniesienie listy fragmentów
history-detail-list-load = wczytanie listy fragmentów
history-part-note-set = dodanie opisu części
history-part-note-edit = zmiana opisu części
history-part-note-remove = usunięcie opisu części

# 1.1 – runda 2 po teście (panele, Ustawienia, przerwy, opisy części)
pnl-more = Więcej poleceń
pnl-dlg-saveas-hint = Podaj nazwę playlisty…
dl-open = Otwórz
dl-open-tip = Wczytaj zaznaczoną listę do linii szczegółowej (tak samo jak dwuklik)
detail-gap-tip = Przerwa po części: kliknij, aby wpisać długość (Enter zapisuje, Esc anuluje); kółko myszy albo strzałki ↑/↓ zmieniają ją o 0,1 s (0–30 s)
wf-menu-describe = Opisz część… (F2)
wf-note-hint = Opis części (Enter zapisuje, Esc anuluje, pusty usuwa)
set-remote-edit = Klawisze pilota…
