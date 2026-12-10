# Propozycje wyglądu okna TeacherPlay 1.1

Faza 9, zadanie „Makiety 3 stylów okna (Canva)”. Układ Klasyczny (PLAN.md §5, §13), okno 1920×1200 (16:10).

## Projekt w Canva

| Element | Wartość |
|---|---|
| Projekt | „Tapeta pulpitu TeacherPlay 1.1” (ID `DAHdWGHn464`; nazwa została po pierwszej, nieużytej stronie) |
| Edycja | https://www.canva.com/d/eYzuYqaqnJeFl6D |
| Podgląd | https://www.canva.com/d/bBpwTCkgHfkBKgV |
| Strony | 2 = A, 3 = B, 4 = C, 5–7 = plansze „Ustawienia → O programie” A/B/C. Strona 1 to nieużywany szkic. |

## Pliki (eksport PNG 2×)

| Plik | Rozmiar | Zawartość |
|---|---|---|
| `mockup-A.png` | 3840×2400 | Styl A, całe okno |
| `mockup-B.png` | 3840×2400 | Styl B, całe okno |
| `mockup-C.png` | 3840×2400 | Styl C, całe okno |
| `mockup-A-detail.png` | 2400×1600 | Styl A, Ustawienia → O programie |
| `mockup-B-detail.png` | 2400×1600 | Styl B, Ustawienia → O programie |
| `mockup-C-detail.png` | 2400×1600 | Styl C, Ustawienia → O programie |

## Elementy na każdej makiecie

Każda makieta zawiera te same elementy:

- pasek tytułu z logo A (szafirowy kafelek);
- panel plików i playlist;
- linijka czasu nad widmem;
- widmo z częściami i pauzami:
  - etykiety długości pauz;
  - jedna zaznaczona część;
  - kursor odtwarzania;
- linia szczegółowa z 3 częściami z 2 nagrań (podpisy nagrań, znacznik startu);
- pasek sterowania:
  - odtwarzanie;
  - tempo 0,25–2,0×;
  - „Pomiń pauzę”;
  - przewijanie ±5/10/30 s;
  - cofnij i ponów;
  - suwaki progu ciszy.

Ikony są w stylu 2 („pełne wypełnienie”, jednobarwne SVG na siatce 24 px). Wymiary poniżej podaję w punktach logicznych (1×), tak jak `egui` (`points`).

---

## A — „Fluent Jasny” (motyw Szafirowy)

Jasny styl w duchu Windows 11:

- tło okna w kolorze „mica”;
- białe, zaokrąglone karty;
- delikatne, dwuwarstwowe cienie;
- spokojny szafirowy akcent.

Wygląda jak natywna aplikacja systemowa.

| Rola | Hex |
|---|---|
| Tło okna | `#F3F3F3` |
| Karta / panel | `#FFFFFF`, obrys `#E3E3E6` |
| Akcent (przyciski główne, zaznaczenie, widmo) | `#1F4FB0` |
| Wiersz zaznaczony | `#E6EDFA` |
| Przycisk drugorzędny | `#F5F6F8`, obrys `#DADCE0` |
| Tekst główny / pomocniczy | `#1B1B1F` / `#5F6368` |

Wymiary i efekty:

- **Promienie:** karty 8, przyciski 6, pola 4.
- **Odstępy:**
  - margines okna i odstęp między kartami: 16;
  - wewnętrzny padding kart: 12–16;
  - wiersze listy co 32.
- **Cienie** (2 warstwy pod każdą kartą):
  - `#000` alfa 0.07, przesunięcie y +1, promień 9;
  - `#000` alfa 0.042, przesunięcie y +4, promień 10.

  W `egui` odpowiada temu `Shadow { offset: [0, 2], blur: 8, spread: 0, color: rgba(0,0,0,18) }`.
- **Krój:** w makiecie domyślny krój Canva (sans, podobny do Inter). We wdrożeniu użyj Segoe UI Variable (systemowy) albo Inter.
- **Rozmiary pisma:**
  - tekst 14;
  - etykiety 12;
  - nagłówki paneli 15 pogrubione;
  - tytuł okna 13.

## B — „Studio Nocne” (motyw Ametystowy)

Ciemny styl studyjny:

- prawie czarne tło;
- panele rozdzielone liniami 1 px zamiast cieni;
- kontrastowe fioletowe widmo;
- jasnoliliowa zaznaczona część z poświatą;
- żółty kursor i turkusowy kolor drugiego nagrania.

Jest najbardziej „profesjonalny”, w stylu DAW.

| Rola | Hex |
|---|---|
| Tło okna | `#0E0E13` |
| Pasek tytułu | `#0A0A0E` |
| Panel | `#17171F`, linie podziału `#262633` |
| Kontrolki | `#22222D`, obrys `#33334A` |
| Wiersz zaznaczony | `#2A2140` |
| Akcent | `#A77BE8` |
| Widmo | `#8E6BE0` |
| Zaznaczona część | widmo `#E2D2FF` na tle `#33275A` (poświata) |
| Tło pauzy | `#121219` |
| Kursor odtwarzania | `#FFD166` |
| Drugie nagranie (linia szczegółowa) | `#45D3C0` |
| Tekst główny / pomocniczy | `#ECECF4` / `#9A9AB2` |

Wymiary i efekty:

- **Promienie:** 6 (przyciski, kontrolki); panele bez zaokrągleń, dosunięte do siebie.
- **Odstępy:**
  - brak marginesu okna;
  - odstęp między panelami 1 (linia);
  - padding wewnętrzny 12.
- **Cienie:** brak. Głębię dają różnice jasności paneli. Poświatę zaznaczenia uzyskasz półprzezroczystą warstwą akcentu (alfa około 0.25) pod częścią.
- **Krój i rozmiary pisma:** jak w A, ale liczby czasu najlepiej krojem z cyframi tabelarycznymi (np. `Inter` z `tnum` albo `JetBrains Mono`).

## C — „Klasa” (motyw Szmaragdowy)

Jasny, przyjazny styl „edukacyjny”:

- miętowe tło;
- duże, mocno zaokrąglone karty;
- przyciski w kształcie pigułek;
- okrągły przycisk odtwarzania 68 px;
- pismo większe o około 12%.

Pauzy są w ciepłym żółtym, kursor koralowy, a drugie nagranie pomarańczowe. Wszystko jest czytelne z daleka, na przykład na tablicy.

| Rola | Hex |
|---|---|
| Tło okna | `#EAF5EF` |
| Karta | `#FFFFFF`, obrys `#D3E8DC` |
| Akcent | `#0F8A5F` |
| Widmo | `#2FA97A` |
| Zaznaczona część (tło) | `#CDEFDD` |
| Kontrolki | `#F1F8F4`, obrys `#CBE3D6` |
| Wiersz zaznaczony | `#D6F1E4` |
| Pauza | tło `#FFF4D6`, linia `#E9C46A` |
| Kursor odtwarzania | `#F2545B` |
| Drugie nagranie i znacznik startu | `#F08C3A` |
| Tekst główny / pomocniczy | `#1D2B24` / `#56685F` |

Wymiary i efekty:

- **Promienie:**
  - karty 20;
  - przyciski: pigułki (promień = połowa wysokości) albo 20;
  - wiersze listy 12;
  - przycisk odtwarzania: koło 68.
- **Odstępy:**
  - margines okna i odstęp między kartami: 24;
  - padding kart 20;
  - wiersze listy co 40.
- **Cienie** (2 warstwy):
  - `#000` alfa 0.06, y +1, promień 21;
  - `#000` alfa 0.036, y +4, promień 22.

  W `egui`: `Shadow { offset: [0, 3], blur: 14, spread: 0, color: rgba(0,0,0,14) }`.
- **Krój i rozmiary pisma:** jak w A, ale rozmiary ×1.12 (tekst 16, etykiety 13–14, nagłówki 17).

---

## Uwagi dla `ui-dev`

- Kolory akcentu można podmieniać na pozostałe motywy (Rubinowy, Cytrynowy, Onyksowy i inne). Strukturę stylu (promienie, odstępy, cienie) warto trzymać osobno od palety motywu.
- **Linie 1 px:** Canva wymusza minimalną wysokość kształtu 8 px. Cienkie linie na makietach są więc rysowane jako ścieżka 1 px wewnątrz pudełka 8 px. Ścieżki suwaków progu ciszy na makietach głównych wyszły przez to grubsze (8 px). We wdrożeniu przyjmij ścieżkę 4 px.
- Na makietach jest domyślny krój Canva. Kroje docelowe są podane w opisie każdego stylu.
