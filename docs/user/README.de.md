# TeacherPlay – Anleitung für Lehrkräfte

[English](../../README.md) · [Polski](README.pl.md) · [Español](README.es.md) · [Italiano](README.it.md) · [Français](README.fr.md) · **Deutsch**

TeacherPlay ist ein Player für Aufnahmen im Fremdsprachenunterricht (Windows 10 und 11, 64 Bit). Er findet die Pausen in einer Aufnahme, zeigt sie in der Wellenform und lässt sie kürzen, verlängern oder überspringen. Dateien: **MP3, WAV, OGG, FLAC, M4A/AAC, WMA**. Nur Audio – Videodateien werden nicht unterstützt.

## Installation und erster Start
1. Starten Sie das Installationsprogramm `TeacherPlay-<Version>-setup.exe` und wählen Sie die Sprache.
2. Installieren Sie nur für sich (ohne Administratorrechte) oder für alle Benutzer des Computers (Administratorrechte nötig).
3. Starten Sie das Programm über die Verknüpfung TeacherPlay auf dem Desktop oder im Startmenü.

Das Programm verwendet die im Installationsprogramm gewählte Sprache. Ändern können Sie sie unter **Einstellungen → Aussehen → Sprache** (sofort, ohne Neustart). Beim Schließen merkt sich das Programm, wo Sie waren, und öffnet beim nächsten Start dieselbe Aufnahme, Position und Ansicht.

## Tägliche Arbeit
- **Aufnahmen hinzufügen:** **+ Hinzufügen** (Strg+O) oder Dateien ins Fenster ziehen. Das Programm kopiert die Aufnahmen in seine eigene Bibliothek; die Originale können Sie danach verschieben.
- **Wellenform:** Ton und Pausen haben unterschiedliche Farben. Klick = an diese Stelle springen. Strg+Mausrad = Zoom, Mausrad oder Ziehen = Blättern. Rechtsklick = Menü.
- **Pausen:** Unter der Wellenform steht die Länge jedes Abschnitts. Klicken Sie auf die Länge einer Pause, geben Sie die neue ein (z. B. `2,5` oder `1:05`, höchstens 10 Min.) und drücken Sie die Eingabetaste. Eine längere Pause bekommt zusätzliche Stille, eine kürzere wird abgeschnitten. **×** überspringt die Pause beim Abspielen (ein weiterer Klick stellt sie wieder her). Im Menü: **Länge ändern…**, **Ursprüngliche Länge wiederherstellen**. Die Originaldatei wird nie verändert.
- **Pausenerkennung:** der Regler **Stilleschwelle** (höher = mehr Pausen) und **Min. Stille** (die kürzeste Stille, die als Pause zählt).
- **Detailzeile:** Ein Doppelklick auf einen Abschnitt (oder **In der Detailzeile zeigen** im Menü) zeigt ihn über die ganze Breite. Klick = neue Marke mit Beschreibung (z. B. „Aufgabe 2a“), Ziehen = verschieben, Rechtsklick = Beschreibung, Farbe, Löschen. Marken erscheinen auch als dünne Striche in der Wellenform. **Schließen** blendet die Zeile aus.
- **Tempo:** von 0,25× bis 2,0× in Schritten von 0,25×, ohne Änderung der Tonhöhe.
- **Automatische Teilung:** **Teile erkennen** (Strg+D) öffnet die **Vorschau der Teile**. Stellen Sie **Pause zwischen Teilen ≥** und **Min. Teil** ein, dann **Anwenden** oder **Abbrechen**. Es entstehen Marken „Teil 1, 2…“; Ihre eigenen Marken bleiben erhalten. Ein einziges Strg+Z macht die ganze Teilung rückgängig.
- **Playlists:** Jede Playlist hat ihre eigene Kopie der Änderungen (Pausen, Marken, Namen). Die erste Änderung legt „Meine Playlist“ an. **Speichern unter…** erstellt eine neue Playlist aus der Dateiliste. Rechtsklick auf eine Datei → **An Playlist senden**. **Importieren** / **Exportieren** speichert die Playlist als `.tpplaylist`-Datei – **Nur Änderungen** oder **Mit Aufnahmen** (zum Mitnehmen auf einen anderen Computer).
- **Rückgängig:** **Rückgängig** / **Wiederholen** (Schaltflächen ↶ ↷, Strg+Z / Strg+Y). Der Tooltip der Schaltfläche zeigt, was rückgängig gemacht wird.

## Layouts und Designs
**Einstellungen → Aussehen**:
- **Fensterlayout:** **Klassisch** (Dateien und Playlists oben), **Studio** (Seitenleiste mit Registerkarten, hohe Wellenform; für breite Bildschirme), **Unterricht** (große Wellenform und Schaltflächen, Listen unter „☰“, ohne Bearbeitungswerkzeuge; am besten mit einer Fernbedienung). Ein Layoutwechsel ändert weder die Aufnahme noch die Position.
- **Modus:** **Hell**, **Dunkel**, **System**. **Design:** **Rubin**, **Saphir**, **Smaragd**, **Amethyst**, **Citrin**, **Onyx**.

## Tastenkürzel und Fernbedienung
| Aktion | Tastatur | Fernbedienung |
|---|---|---|
| Abspielen / Pause | Leertaste | B, `.`, F5, Umschalt+F5 |
| Pause überspringen | Eingabe | Bild↓ (PageDown) |
| Vorheriger Abschnitt (vorheriger Abschnitt mit Ton) | Rücktaste | Bild↑ (PageUp) |
| Titel überspringen (nächster Abschnitt mit Ton) | Strg+Eingabe | |
| Zurück / vor 5 · 10 · 30 s | ← → · Umschalt+← → · Alt+← → | |
| Zum Anfang der Aufnahme | Pos1 | |
| Vorherige / nächste Aufnahme | Strg+← / Strg+→ | |
| Langsamer / schneller (0,25×) | [ / ] | |
| Rückgängig / Wiederholen | Strg+Z / Strg+Y | |
| Wellenform vergrößern / verkleinern | Strg+= / Strg+− | |
| Dateien hinzufügen · Teile erkennen | Strg+O · Strg+D | |

Ein Präsentations-Presenter funktioniert sofort, weil er normale Tasten sendet. Tastenkürzel wirken nicht, solange Sie in ein Textfeld schreiben. Im Layout **Unterricht** sind Rückgängig und **Teile erkennen** ausgeschaltet. Die Tasten des Presenters ändern Sie unter **Einstellungen → Steuerung → Presenter-Tasten** (**Taste hinzufügen**, **Zurücksetzen**). Dort legen Sie auch fest, ob **Sprünge ±5/10/30 s gemessen in** der **Abspielzeit (nach Pausenänderungen)** oder der **Zeit der Originalaufnahme** erfolgen.

## Updates
Beim Start prüft das Programm, ob es eine neue Version gibt, und lädt sie im Hintergrund herunter. Die neue Version läuft ab dem nächsten Start – der Unterricht wird also nie unterbrochen. Oben im Fenster erscheint ein Hinweis mit der Schaltfläche **Zurück zur vorherigen Version** (auch unter **Einstellungen → Updates**). Danach sind automatische Updates ausgeschaltet (die Version ist „fixiert“), und bei jedem Start erscheint ein kleiner Hinweis auf die neue Version mit der Schaltfläche **Installieren**. Wieder einschalten können Sie sie mit **Updates automatisch installieren**. Startet eine neue Version nicht, kehrt das Programm von selbst zur vorherigen zurück. Updates funktionieren nur, wenn das Programm mit dem Installationsprogramm installiert wurde. Ist TeacherPlay für alle Benutzer installiert, kann nur ein Administrator automatische Updates ein- oder ausschalten.

## Deinstallation
Deinstallieren Sie TeacherPlay in den Windows-Einstellungen (Apps). Es erscheint ein Fenster mit zwei Kästchen, beide angehakt:
- **Ins Programm kopierte Audiodateien entfernen**
- **Meine Einstellungen und Playlists von diesem Computer entfernen**

Beide angehakt = das Programm wird spurlos entfernt. Ein nicht angehaktes Kästchen behält diese Daten auf dem Computer: nur die Aufnahmen (mit einer Datei `README.txt`) oder die Playlists und Einstellungen. Ihre Originaldateien (aus denen Sie Aufnahmen hinzugefügt haben) bleiben unberührt. Die stille Deinstallation (`/SILENT`, `/VERYSILENT`) entfernt alles; `/KEEPAUDIO` behält die Aufnahmen, `/KEEPCONFIG` die Einstellungen und Playlists.

## Daten und Lizenz
Alle Daten liegen im Ordner `%APPDATA%\TeacherPlay` (Aufnahmebibliothek, Playlists, Einstellungen, Sicherungskopien von vor Updates). Updates und eine Neuinstallation löschen sie nicht. TeacherPlay ist freie Software unter der Lizenz GPL-3.0-or-later. Die Grafiken des Programms stehen unter der Lizenz CC BY-SA 4.0. Die Lizenzen der verwendeten Bibliotheken stehen in der Datei `THIRD-PARTY-NOTICES.txt` im Programmordner.
