# TeacherPlay – instrukcja dla nauczyciela

[English](../../README.md) · **Polski** · [Español](README.es.md) · [Italiano](README.it.md) · [Français](README.fr.md) · [Deutsch](README.de.md)

TeacherPlay to odtwarzacz nagrań na lekcje języków obcych (Windows 10 i 11, 64-bit). Sam znajduje w nagraniu pauzy, pokazuje je na widmie i pozwala je skracać, wydłużać albo pomijać. Pliki: **MP3, WAV, OGG, FLAC, M4A/AAC, WMA**. Tylko dźwięk – pliki wideo nie są obsługiwane.

## Instalacja i pierwsze uruchomienie
1. Uruchom instalator `TeacherPlay-<wersja>-setup.exe` i wybierz język.
2. Wybierz instalację tylko dla siebie (bez uprawnień administratora) albo dla wszystkich użytkowników komputera (wymaga administratora).
3. Program uruchomisz skrótem TeacherPlay na pulpicie albo w menu Start.

Program mówi w języku wybranym w instalatorze. Zmienisz go w **Ustawienia → Wygląd → Język** (od razu, bez ponownego uruchamiania). Przy zamknięciu program zapamiętuje stan i po uruchomieniu wraca do tego samego nagrania, miejsca i widoku.

## Podstawowa praca
- **Dodawanie nagrań:** **+ Dodaj** (Ctrl+O) albo przeciągnięcie plików do okna. Program kopiuje nagrania do swojej biblioteki, więc oryginały możesz potem przenieść.
- **Widmo:** dźwięk i pauzy mają różne kolory. Klik = przejście w to miejsce. Ctrl+kółko myszy = przybliżenie, kółko lub przeciągnięcie = przewijanie. Prawy przycisk = menu.
- **Pauzy:** pod widmem widać długość każdego fragmentu. Kliknij długość pauzy i wpisz nową (np. `2,5` albo `1:05`, najwyżej 10 min), zatwierdź Enter. Dłuższa pauza dostaje dodatkową ciszę, krótsza jest obcinana. **×** pomija pauzę przy odtwarzaniu (drugie kliknięcie ją przywraca). W menu: **Zmień długość…**, **Przywróć oryginalną długość**. Plik źródłowy nigdy nie jest zmieniany.
- **Wykrywanie pauz:** suwak **Próg ciszy** (wyżej = więcej pauz) i **Min. cisza** (najkrótsza cisza, która liczy się jako pauza).
- **Linia szczegółowa:** dwuklik na fragmencie (albo **Pokaż w linii szczegółowej** w menu) pokazuje go na całą szerokość. Klik = nowy znacznik z opisem (np. „Zadanie 2a”), przeciągnięcie = przesunięcie, prawy przycisk = opis, kolor, usunięcie. Znaczniki widać też jako cienkie kreski na widmie. **Zamknij** chowa linię.
- **Tempo:** od 0,25× do 2,0× co 0,25×, bez zmiany wysokości głosu.
- **Auto-podział:** **Wykryj części** (Ctrl+D) pokazuje **Podgląd części**. Ustaw **Przerwa między częściami ≥** i **Min. część**, potem **Zastosuj** albo **Anuluj**. Powstają znaczniki „Część 1, 2…”, a Twoje własne znaczniki zostają. Cały podział cofa jedno Ctrl+Z.
- **Playlisty:** każda playlista ma własną kopię zmian (pauzy, znaczniki, nazwy). Pierwsza zmiana tworzy „Moja playlista”. **Zapisz jako…** tworzy nową playlistę z listy plików. Prawy przycisk na pliku → **Wyślij do playlisty**. **Importuj** / **Eksportuj** zapisuje playlistę do pliku `.tpplaylist` – **Tylko zmiany** albo **Z nagraniami** (do przeniesienia na inny komputer).
- **Cofanie:** **Cofnij** / **Ponów** (przyciski ↶ ↷, Ctrl+Z / Ctrl+Y). Podpowiedź przycisku mówi, co zostanie cofnięte.

## Układy i motywy
**Ustawienia → Wygląd**:
- **Układ okna:** **Klasyczny** (pliki i playlisty u góry), **Studio** (boczny panel z zakładkami, wysokie widmo; dla szerokich ekranów), **Lekcja** (duże widmo i przyciski, listy pod „☰”, bez narzędzi edycji – najlepszy z pilotem). Zmiana układu nie zmienia nagrania ani miejsca odtwarzania.
- **Tryb:** **Jasny**, **Ciemny**, **Systemowy**. **Motyw:** **Rubinowy**, **Szafirowy**, **Szmaragdowy**, **Ametystowy**, **Cytrynowy**, **Onyksowy**.

## Skróty klawiszowe i pilot
| Akcja | Klawiatura | Pilot |
|---|---|---|
| Odtwórz / Wstrzymaj | Spacja | B, `.`, F5, Shift+F5 |
| Pomiń pauzę | Enter | PageDown |
| Cofnij fragment (poprzedni fragment z dźwiękiem) | Backspace | PageUp |
| Pomiń ścieżkę (następny fragment z dźwiękiem) | Ctrl+Enter | |
| Cofnij / do przodu o 5 · 10 · 30 s | ← → · Shift+← → · Alt+← → | |
| Na początek nagrania | Home | |
| Poprzednie / następne nagranie | Ctrl+← / Ctrl+→ | |
| Wolniej / szybciej (0,25×) | [ / ] | |
| Cofnij / Ponów | Ctrl+Z / Ctrl+Y | |
| Przybliż / oddal widmo | Ctrl+= / Ctrl+− | |
| Dodaj pliki · Wykryj części | Ctrl+O · Ctrl+D | |

Pilot prezentacyjny działa od razu, bo wysyła zwykłe klawisze. Skróty nie działają, gdy piszesz w polu tekstowym. W układzie **Lekcja** cofanie i **Wykryj części** są wyłączone. Klawisze pilota zmienisz w **Ustawienia → Sterowanie → Klawisze pilota** (**Dodaj klawisz**, **Przywróć domyślne**). Tam też wybierzesz, czy **Przewijanie ±5/10/30 s liczone w czasie** dotyczy **harmonogramu (po zmianach pauz)**, czy **oryginalnego nagrania**.

## Aktualizacje
Program sam sprawdza przy starcie, czy jest nowa wersja, i pobiera ją w tle. Nowa wersja działa od następnego uruchomienia, więc lekcja nie zostanie przerwana. Na górze okna pojawi się informacja z przyciskiem **Wróć do poprzedniej wersji** (to samo w **Ustawienia → Aktualizacje**). Po powrocie automatyczne aktualizacje są wyłączone („przypięta” wersja), a przy starcie widać mały komunikat o nowej wersji z przyciskiem **Zainstaluj**. Ręcznie włączysz je polem **Instaluj aktualizacje automatycznie**. Jeśli nowa wersja się nie uruchomi, program sam wraca do poprzedniej. Aktualizacje działają tylko w programie zainstalowanym instalatorem. Przy instalacji dla wszystkich użytkowników aktualizacje automatyczne włącza i wyłącza tylko administrator.

## Deinstalacja
Odinstaluj TeacherPlay w ustawieniach Windows (Aplikacje). Pojawi się okno z dwoma polami, oba zaznaczone:
- **Usuń pliki dźwiękowe skopiowane do programu**
- **Usuń moje ustawienia i playlisty z tego komputera**

Oba zaznaczone = program znika bez śladu. Odznaczone pole zostawia na komputerze dane: same nagrania (z plikiem `README.txt`) albo playlisty i ustawienia. Twoje oryginalne pliki (te, z których dodano nagrania) nie są ruszane. Przy deinstalacji cichej (`/SILENT`, `/VERYSILENT`) wszystko jest usuwane; `/KEEPAUDIO` zostawia nagrania, `/KEEPCONFIG` ustawienia i playlisty.

## Dane i licencja
Wszystkie dane są w folderze `%APPDATA%\TeacherPlay` (biblioteka nagrań, playlisty, ustawienia, kopie zapasowe sprzed aktualizacji). Aktualizacja i ponowna instalacja ich nie kasują. TeacherPlay jest wolnym oprogramowaniem na licencji GPL-3.0-or-later. Grafiki programu są na licencji CC BY-SA 4.0. Licencje użytych bibliotek są w pliku `THIRD-PARTY-NOTICES.txt` w folderze programu.
