# Grafiki – komplet (etap 2)

Faza 4, zadanie „Grafiki w Canva”, PLAN.md §7.1. Wybór autora: **logo A** (szafirowy kafelek, trójkąt „play”
przechodzący w falę dźwięku z przerwą) i **styl ikon 2** (pełne wypełnienie, zaokrąglone rogi).
Wykonano 9.12.2026 przez konektor Canva (edytor Canva: własne kształty wektorowe i tekst). Bez generatora AI,
bez elementów Pro/premium, bez zdjęć i szablonów stockowych. Licencja grafik: CC BY-SA 4.0 (§7.1).

## Projekty w Canva

| Projekt | Link (edycja) | Strony |
|---|---|---|
| Ikony przycisków (`DAHdRiJCYtM`) | https://www.canva.com/d/aNVsX2l__0gF2p5 | 1 = próbka stylu 2 (podgląd AI z etapu 1, nieużywana), 2–26 = ikony, każda strona nazwana jak plik |
| Logo, ikona, instalator, baner (`DAHdRhKzzvk`) | https://www.canva.com/d/sHkLN6Qb4fqCCox | 1 = propozycja logo A z etapu 1 (raster AI, tylko odniesienie), 2 app-icon, 3 app-icon-small, 4 logo-color, 5 logo-light, 6 logo-dark, 7 installer-wizard, 8 installer-small, 9 banner |

## Co jest w folderze

### `icons/` – ikony przycisków (25 szt.)
- `png/<nazwa>.png` – 960×960 px, RGBA, **białe (#FFFFFF) na przezroczystym tle**, siatka 24 px (1 jednostka = 40 px).
  Nazwy dokładnie jak w `crates/tp-app/assets/icons/`: `play`, `pause`, `prev-file`, `next-file`, `to-start`,
  `back-5`, `back-10`, `back-30`, `fwd-5`, `fwd-10`, `fwd-30`, `skip-pause`, `skip-track`, `prev-part`,
  `tempo-down`, `tempo-up`, `undo`, `redo`, `open`, `zoom-in`, `zoom-out`, `detect-parts`
  oraz 3 nowe (jeszcze bez wpisu w enumie `Icon`): `add` (+), `close` (×), `menu` (☰).
- `pdf/icons-all.pdf` – te same 25 ikon jako **wektory** (strona N = kolejność jak wyżej; strony 240×240 pt z
  grafitowym tłem `#2B2B2E`, które trzeba pominąć przy konwersji).
- Opis kształtów: `prev-file`/`next-file` = kreska + trójkąt (⏮/⏭), `to-start` = kreska + strzałka w lewo,
  `prev-part` = podwójny trójkąt w lewo (⏪), `skip-track` = podwójny trójkąt w prawo (⏩), `skip-pause` = dwie kreski
  pauzy + łuk ze strzałką, `back-*`/`fwd-*` = okrągła strzałka z liczbą sekund w środku, `tempo-down`/`tempo-up` =
  tarcza prędkościomierza ze wskazówką w lewo/prawo i znakiem −/+, `detect-parts` = fala dźwięku przecięta
  przerywaną linią, `open` = folder, `zoom-*` = lupa z +/−.
- Czytelność: kształty o grubości ≥1,5 jednostki siatki; ikony jednobarwne, więc kolor nadaje motyw (tint) i działają
  w trybie jasnym i ciemnym. Najdrobniejsze elementy: liczby w `back-*`/`fwd-*` oraz znak +/− w `tempo-*`
  – w 16 px mogą wymagać sprawdzenia w programie.

### `logo/`
- `logo-color.png` – kolor: szafirowy kafelek `#1F4FB0`, biały znak, napis `#1E1E24` (na jasne tło).
- `logo-light.png` – wersja jasna (na ciemne tło): biały kafelek, szafirowy znak, biały napis.
- `logo-dark.png` – wersja ciemna jednobarwna (na jasne tło): grafitowy kafelek `#1E1E24`, biały znak, grafitowy napis.
- Wszystkie: 2400×720 px, przezroczyste tło (wokół logo zostaje pusty margines – do przycięcia).
- `teacherplay-graphics-vector.pdf` – wektorowy PDF stron 2–9 projektu (ikona, małe logo ikony, 3 wersje logo,
  instalator, baner): źródło do SVG logo.
- Napis „TeacherPlay” jest tekstem Canva (domyślny krój Canva, pogrubiony), nie krzywymi.

### `app-icon/`
- `app-icon-1024.png`, `app-icon-256.png` – pełny znak (kafelek + trójkąt + 3 kreski fali z przerwą), przezroczyste tło.
- `app-icon-small-1024.png`, `app-icon-small-256.png` – wariant uproszczony do 16–32 px (2 grubsze kreski,
  kafelek prawie do krawędzi), żeby był czytelny w 16 px.

### `installer/`
- `wizard-image-328x628.png` (200%) i `wizard-image-164x314.png` (100%) – `WizardImageFile`: szafirowe tło, biały znak,
  półprzezroczysta fala dźwięku u dołu.
- `wizard-small-110x110.png` (200%) – `WizardSmallImageFile`: ikona programu na białym tle.
- Eksport 55×55 z Canva nie powiódł się (błąd eksportu), skale pośrednie też nie zostały wyeksportowane.

### `banner/`
- `banner-1280x640.png` – baner README / podgląd repozytorium: szafirowe tło, biały kafelek z logo,
  napis „TeacherPlay” i podtytuł „Lesson audio player for language teachers”, delikatna fala dźwięku.

## Ograniczenia Canva
- Konektor Canva **nie eksportuje SVG** (dostępne: PDF, PNG, JPG, GIF, PPTX, MP4). Dlatego są PNG w dużej
  rozdzielczości na przezroczystym tle oraz PDF z wektorami.
- Przezroczyste tło PNG zadziałało (ikony, logo, ikona aplikacji). Grafiki instalatora i baner są celowo bez przezroczystości.

## Do zrobienia przy konwersji (`scaffolder`)
1. **Ikony SVG**: wyciągnąć ścieżki z `icons/pdf/icons-all.pdf` (np. `mutool`/`pdftocairo -svg`), usunąć tło strony,
   przeskalować do `viewBox="0 0 24 24"` (strona 240 pt = 24 jednostki), ustawić `fill="#FFFFFF"`, uprościć
   (`usvg`/`svgcleaner`), zamienić liczby w `back-*`/`fwd-*` (tekst) na krzywe, zapisać pod tymi samymi nazwami
   w `crates/tp-app/assets/icons/` i przejść testy `kazda_ikona_ma_poprawny_plik` oraz
   `nazwy_plikow_sa_unikalne_i_pokrywaja_katalog`. `add`/`close`/`menu` wymagają dopisania do enumu `Icon`.
   Alternatywnie wektoryzacja PNG 960 px (kształty są proste, jednobarwne).
2. **`app.ico`**: 16, 24, 32 z `app-icon-small-*`, 48, 64, 128, 256 z `app-icon-*` (crate `ico`).
3. **BMP instalatora**: `WizardImageFile` 164×314 + skale 125/150/200% (z 328×628), `WizardSmallImageFile` 55×55
   + skale (z 110×110).
4. **Logo SVG**: z `logo/teacherplay-graphics-vector.pdf` (strony 3–5 = color/light/dark), przyciąć margines,
   napis zamienić na krzywe; PNG 1024 px = przycięte i zmniejszone `logo-*.png`.
5. Baner gotowy do użycia bez konwersji.
