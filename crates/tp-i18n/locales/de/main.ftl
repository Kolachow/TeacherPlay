# TeacherPlay – Texte der Oberfläche (Deutsch).
# Jeder Schlüssel muss in allen 6 Dateien stehen (Test in tp-i18n).
# Glossar: Pause = pauza, Teil = część, Marke = znacznik,
#          Tempo = tempo, Playlist = playlista, Wellenform = widmo.

## Main window
app-empty-hint = Öffnen Sie eine Audiodatei oder ziehen Sie sie ins Fenster.
app-analyzing = Aufnahme wird analysiert: { $name }…
app-file-filter = Audiodateien
app-default-playlist = Meine Playlist

## Errors
err-video-not-supported = Nur Audiodateien werden unterstützt.
err-unsupported-format = Nicht unterstütztes Format: { $ext }
err-open-file = Datei konnte nicht geöffnet werden: { $error }
err-file-dialog = Das Dateifenster konnte nicht geöffnet werden. Details stehen im Programmprotokoll.
err-see-log = Details stehen im Programmprotokoll
err-data = Fehler in den Programmdaten: { $error }
err-edit = Änderung konnte nicht gespeichert werden: { $error }

## Waveform
wf-seconds = { $value } s
wf-hint-edit-length = Klicken, um eine neue Pausenlänge einzugeben
wf-hint-original-length = Ursprüngliche Länge: { $value }
wf-hint-skip = Diese Pause beim Abspielen überspringen
wf-hint-unskip = Diese Pause wird übersprungen – klicken zum Wiederherstellen
wf-invalid-length = Länge in Sekunden eingeben, z. B. 2,5 (höchstens 10 min)
wf-menu-skip = Pause überspringen
wf-menu-unskip = Pause wiederherstellen
wf-menu-edit-length = Länge ändern…
wf-menu-restore = Ursprüngliche Länge wiederherstellen

## Detail line and markers
detail-close = Schließen
detail-hint-marker = Ziehen zum Verschieben · Klick zum Springen · Rechtsklick: Name, Farbe, Löschen
detail-marker-default = Marke { $number }
detail-label-empty = Der Name der Marke darf nicht leer sein
detail-menu-edit-label = Name ändern…
detail-menu-color = Farbe:
detail-color-default = Farbe des Designs
detail-color-pick = Diese Farbe verwenden
detail-menu-seek = Zur Marke springen
detail-menu-delete = Marke löschen

## Control bar
act-open-file = Datei öffnen…
act-play = Abspielen
act-pause = Anhalten
act-to-start = Zum Anfang
act-prev-file = Vorherige Aufnahme
act-next-file = Nächste Aufnahme
act-seek-back-30 = 30 s zurück
act-seek-back-10 = 10 s zurück
act-seek-back-5 = 5 s zurück
act-seek-fwd-5 = 5 s vor
act-seek-fwd-10 = 10 s vor
act-seek-fwd-30 = 30 s vor
act-skip-pause = Pause überspringen
act-skip-track = Titel überspringen
act-prev-part = Vorheriger Abschnitt
act-tempo-down = Langsamer (−0,25×)
act-tempo-up = Schneller (+0,25×)
act-undo = Rückgängig
act-redo = Wiederholen
act-zoom-in = Vergrößern
act-zoom-out = Verkleinern
act-detect-parts = Teile erkennen
tip-remote = Fernbedienung: { $keys }
tip-history = { $action }: { $what }
key-space = Leertaste
ctl-tempo = Tempo
ctl-tempo-tip = Tempo 0,25×–2,0× (die Tonhöhe bleibt gleich)
ctl-silence-threshold = Stilleschwelle
ctl-silence-threshold-tip = Pegel unter den lauten Stellen, ab dem Ton als Stille gilt. Höher = mehr Pausen.
ctl-silence-min = Min. Stille
ctl-silence-min-tip = Kürzeste Stille, die als Pause gilt

## Placeholders

## Undo/redo descriptions
history-pause-length = Pausenlänge geändert
history-pause-skip = Pause übersprungen
history-pause-restore = Pause wiederhergestellt
history-marker-add = Marke gesetzt
history-marker-edit = Marke geändert
history-marker-remove = Marke gelöscht
history-auto-split = Aufteilung in Teile
history-item-add = Datei zur Playlist hinzugefügt
history-item-remove = Datei aus Playlist entfernt
history-item-move = Datei verschoben
history-item-rename = Datei umbenannt
history-send-to-playlist = an Playlist gesendet
history-playlist-rename = Playlist umbenannt
history-batch = Sammeländerungen

## Panels
pnl-files-title = Geladene Dateien
pnl-add = + Hinzufügen
pnl-add-tip = Audiodateien hinzufügen (Strg+O)
pnl-add-title = Audiodateien hinzufügen
pnl-files-empty = Keine Dateien. Klicken Sie auf „+ Hinzufügen“ oder ziehen Sie Audiodateien ins Fenster.
pnl-playlists-title = Playlists
pnl-playlists-empty = Keine Playlists. Ändern Sie eine Pause oder nutzen Sie „Speichern unter…“.
pnl-save-as = Speichern unter…
pnl-save-as-tip = Neue Playlist aus den Dateien der Liste erstellen (mit ihren Änderungen)
pnl-import = Importieren
pnl-import-tip = Playlist aus einer .tpplaylist-Datei importieren
pnl-import-title = Playlist importieren
pnl-export = Exportieren
pnl-export-tip = Geöffnete Playlist in eine .tpplaylist-Datei exportieren
pnl-export-title = Playlist exportieren
pnl-playlist-filter = TeacherPlay-Playlists

## Context menu
pnl-menu-open = Öffnen
pnl-menu-send = An Playlist senden
pnl-menu-new-playlist = Neue Playlist…
pnl-menu-rename = Umbenennen…
pnl-menu-up = Nach oben
pnl-menu-down = Nach unten
pnl-menu-remove-list = Aus Liste entfernen
pnl-menu-remove-library = Aus Bibliothek entfernen…
pnl-menu-export = Exportieren…
pnl-menu-pl-delete = Löschen…

## Dialogs
pnl-dlg-ok = OK
pnl-dlg-cancel = Abbrechen
pnl-dlg-saveas-title = Als neue Playlist speichern
pnl-dlg-newpl-title = Neue Playlist
pnl-dlg-rename-pl-title = Playlist umbenennen
pnl-dlg-rename-file-title = Datei umbenennen
pnl-dlg-rename-file-hint = Ein leerer Name stellt den Dateinamen wieder her.
pnl-dlg-delete-title = Playlist löschen
pnl-dlg-delete-text = Playlist „{ $name }“ mit { $count ->
         [one] { $count } Datei
        *[other] { $count } Dateien
    } löschen? Ihre Änderungen und der Rückgängig-Verlauf gehen verloren. Das lässt sich nicht rückgängig machen.
pnl-dlg-delete-confirm = Löschen
pnl-dlg-remove-title = Aus Bibliothek entfernen
pnl-dlg-remove-text = „{ $name }“ aus der Bibliothek entfernen? Die gespeicherte Kopie der Aufnahme und ihre Analyse werden gelöscht.
pnl-dlg-remove-history = Der Rückgängig-Verlauf nutzt diese Aufnahme. Beim Entfernen wird der Verlauf aller Playlists geleert.
pnl-dlg-remove-confirm = Entfernen
pnl-dlg-export-title = Playlist exportieren
pnl-dlg-export-text = Was soll die Datei enthalten?
pnl-dlg-export-mods = Nur Änderungen
pnl-dlg-export-full = Mit Aufnahmen

## Messages
pnl-sent = An Playlist „{ $name }“ gesendet.
pnl-exported = Playlist „{ $name }“ exportiert ({ $count ->
         [one] { $count } Datei
        *[other] { $count } Dateien
    }).
pnl-exported-missing = Playlist „{ $name }“ exportiert ({ $count ->
         [one] { $count } Datei
        *[other] { $count } Dateien
    }); in der Bibliothek fehlten { $missing ->
         [one] { $missing } Aufnahme
        *[other] { $missing } Aufnahmen
    }, sie sind nicht in der Datei.
pnl-imported = Playlist „{ $name }“ importiert ({ $count ->
         [one] { $count } Datei
        *[other] { $count } Dateien
    }).
pnl-imported-missing = Playlist „{ $name }“ importiert ({ $count ->
         [one] { $count } Datei
        *[other] { $count } Dateien
    }); es fehlen { $missing ->
         [one] { $missing } Aufnahme
        *[other] { $missing } Aufnahmen
    } – die Änderungen wurden behalten.
pnl-err-in-use = Die Aufnahme wird in Playlists genutzt: { $names }. Entfernen Sie sie zuerst dort.
pnl-err-in-use-short = Die Aufnahme wird in einer Playlist genutzt.
pnl-err-name = Geben Sie einen Playlist-Namen ein (bis 200 Zeichen).
pnl-err-too-new = Diese Playlist-Datei stammt aus einer neueren TeacherPlay-Version.
pnl-err-playlist = Playlist-Fehler: { $error }
pnl-err-missing-file = Datei „{ $name }“ fehlt in der Bibliothek.

## Auto split
split-part-label = Teil { $number }
split-title = Vorschau der Teile
split-gap = Pause zwischen Teilen ≥
split-gap-tip = Eine mindestens so lange Pause trennt die Teile der Übung. Kürzere Pausen (zwischen Sätzen) bleiben im Teil.
split-min-part = Min. Teil
split-min-part-tip = Ein kürzerer Teil (z. B. nur der Titel der Übung) wird mit dem Nachbarteil verbunden.
split-summary = Teile: { $parts } (neue Marken: { $added }, verschoben: { $moved }, gelöscht: { $removed })
split-user-markers = Ihre Marken ({ $count }) bleiben unverändert.
split-none = Keine Teile gefunden – kein Ton über der Stilleschwelle.
split-up-to-date = Die Teil-Marken sind schon aktuell.
split-apply = Anwenden
split-apply-tip = Speichert die Marken „Teil 1…N“ in einem Schritt – ein Strg+Z macht alles rückgängig.
split-cancel = Abbrechen
split-applied = Aufteilung in Teile hinzugefügt: { $parts }.
split-stale = Die Teile haben sich seit der Vorschau geändert (z. B. Stilleschwelle) – prüfen und erneut bestätigen.

## Settings and layouts
set-open = Einstellungen
set-open-tip = Aussehen (Fensterlayout, Modus, Design), Sprache und Updates
set-title = Einstellungen
set-appearance = Aussehen
set-mode = Modus
set-theme = Design
set-language = Sprache
mode-light = Hell
mode-system = System
mode-dark = Dunkel
theme-ruby = Rubin
theme-sapphire = Saphir
theme-emerald = Smaragd
theme-amethyst = Amethyst
theme-citrine = Citrin
theme-onyx = Onyx
set-layout = Fensterlayout
layout-classic = Klassisch
layout-classic-desc = Dateien und Playlists oben, darunter Steuerleiste, Wellenform und Detailzeile.
layout-studio = Studio
layout-studio-desc = Dateien und Playlists in einer Seitenleiste mit Tabs, hohe Wellenform, Steuerung unten. Für breite Bildschirme.
layout-lesson = Unterricht
layout-lesson-desc = Für den Unterricht: große Wellenform und Tasten, Listen unter „☰“ versteckt, ohne Bearbeitungswerkzeuge.
lesson-menu-tip = Dateien und Playlists zeigen oder ausblenden
pnl-err-history-refs = Aufnahme nicht entfernt: der Rückgängig-Verlauf nutzt sie.

## Launcher (TeacherPlay.exe) – message box when the program cannot start
launcher-error-title = TeacherPlay
launcher-error-no-version = TeacherPlay kann nicht starten: Es wurde keine installierte Programmversion gefunden. Installieren Sie TeacherPlay erneut. Ihre Aufnahmen, Playlists und Einstellungen wurden nicht geändert.
launcher-error-start-failed = TeacherPlay (Version { $version }) konnte nicht starten ({ $detail }). Versuchen Sie es erneut oder installieren Sie TeacherPlay neu. Ihre Aufnahmen, Playlists und Einstellungen wurden nicht geändert.
launcher-error-other = TeacherPlay kann die Installationsdaten nicht lesen. Versuchen Sie es erneut oder installieren Sie TeacherPlay neu. Ihre Aufnahmen, Playlists und Einstellungen wurden nicht geändert.

## Updates (banner, going back to the previous version, Settings → Updates)
upd-updated = TeacherPlay wurde auf Version { $version } aktualisiert.
upd-roll-back = Zurück zur vorherigen Version
upd-roll-back-tip = Startet Version { $version } neu. Automatische Updates werden ausgeschaltet.
upd-dismiss = Ausblenden
upd-available = Eine neue Version { $version } ist verfügbar.
upd-available-failed = Version { $version } ist verfügbar, ist aber zuvor nicht richtig gestartet. Sie wird daher nicht automatisch installiert.
upd-available-admin = Eine neue Version { $version } ist verfügbar. Ein Administrator hat automatische Updates auf diesem Computer ausgeschaltet.
upd-install = Installieren
upd-downloading = Update { $version } wird heruntergeladen…
upd-verifying = Update { $version } wird geprüft…
upd-installing = Update { $version } wird installiert…
upd-installed = Version { $version } ist bereit. Sie wird nach dem Neustart des Programms verwendet.
upd-restart = Jetzt neu starten
upd-restart-manual = Schließen Sie TeacherPlay und starten Sie es erneut, um abzuschließen.
upd-fallback = Version { $from } ist nicht richtig gestartet, daher ist TeacherPlay zu Version { $to } zurückgekehrt.
upd-fallback-restored = Version { $from } ist nicht richtig gestartet, daher ist TeacherPlay zu Version { $to } zurückgekehrt und hat Ihre Daten von vor dem Update wiederhergestellt. Änderungen aus Version { $from } wurden in der Kopie „{ $folder }“ aufbewahrt (Ordner snapshots in den Programmdaten).
upd-restored = Ihre Daten von vor dem Update wurden wiederhergestellt. Änderungen aus der neueren Version wurden in der Kopie „{ $folder }“ aufbewahrt (Ordner snapshots in den Programmdaten).
upd-err-integrity = Das Update ist fehlgeschlagen: Die heruntergeladene Datei ist beschädigt. Das Programm versucht es beim nächsten Start erneut.
upd-err-signature = Das Update wurde abgelehnt: Die digitale Signatur der Datei ist ungültig.
upd-err-disk = Das Update ist fehlgeschlagen: Nicht genug Speicherplatz oder keine Schreibberechtigung.
upd-err-snapshot = Das Update wurde angehalten: Eine Kopie Ihrer Daten konnte nicht gespeichert werden. Ihre Daten wurden nicht geändert.
upd-err-internal = Das Update ist wegen eines Programmfehlers fehlgeschlagen.
upd-err-network = Das Update konnte nicht heruntergeladen werden. Prüfen Sie die Internetverbindung und versuchen Sie es erneut.
upd-err-busy = In einem anderen TeacherPlay-Fenster läuft bereits ein Update.
upd-err-schema-too-new = Die Programmdaten stammen aus einer neueren TeacherPlay-Version und es gibt keine Kopie für diese Version. Installieren Sie die neuere Version. Ihre Daten wurden nicht geändert.
upd-err-db-in-use = Ihre Daten von vor dem Update können nicht wiederhergestellt werden, weil ein anderes TeacherPlay-Fenster sie nutzt. Schließen Sie alle Programmfenster und starten Sie das Programm erneut.
upd-err-state = Die Update-Einstellungen konnten nicht geändert werden: { $error }
upd-err-changed = Die installierten Programmversionen haben sich inzwischen geändert. Starten Sie das Programm neu und versuchen Sie es erneut.
upd-confirm-title = Zurück zur vorherigen Version
upd-confirm-text = TeacherPlay startet in Version { $version } neu und automatische Updates werden ausgeschaltet (Sie können sie in den Einstellungen wieder einschalten). Wenn die neuere Version die Art der Datenspeicherung geändert hat, kehren Ihre Daten von vor dem Update zurück, und seitdem gemachte Änderungen werden in einer separaten Kopie aufbewahrt.
upd-confirm-ok = Zurück und neu starten
upd-confirm-cancel = Abbrechen
set-updates = Updates
set-version = Programmversion: { $version }
set-updates-unmanaged = Updates funktionieren nur, wenn das Programm mit dem Installationsprogramm installiert wurde.
set-auto-update = Updates automatisch installieren
set-auto-update-tip = Aus: Das Programm bleibt bei dieser Version („fixiert“), und eine kleine Meldung oben im Fenster informiert Sie über eine neue Version.
set-auto-update-admin = Diese Einstellung gilt für alle Benutzer dieses Computers und kann nur von einem Administrator geändert werden (TeacherPlay als Administrator starten).
set-roll-back = Zurück zu Version { $version }…

# Phase 7: review 3 (P3-W4, P3-D3), controls in settings
err-files-skipped = Übersprungene Dateien: { $count } – keine Audiodateien oder nicht lesbar.
err-import-video = Die Playlist enthält eine Videodatei statt einer Aufnahme – sie wurde nicht importiert.
err-import-not-audio = Die Playlist enthält eine Aufnahme, die nicht gelesen werden kann – sie wurde nicht importiert.
pnl-queued = Eine andere Aufgabe läuft – die Dateien werden danach hinzugefügt.
set-controls = Steuerung
set-jump = Sprünge ±5/10/30 s gemessen in
set-jump-schedule = Abspielzeit (nach Pausenänderungen)
set-jump-original = Zeit der Originalaufnahme
set-remote = Presenter-Tasten
set-remote-hint = Ein Presenter sendet normale Tasten. Klicken Sie auf „Taste hinzufügen“ und drücken Sie die Taste am Presenter.
set-remote-add = Taste hinzufügen
set-remote-press = Taste drücken…
set-remote-clear = Löschen
set-remote-none = keine
set-remote-conflict = Die Taste { $key } ist bereits zugewiesen: { $action }. Hier zuweisen?
set-remote-assign = Zuweisen
set-remote-cancel = Abbrechen
set-remote-reset = Zurücksetzen

## On-demand update check (Settings → Updates)
upd-check-now = Check for updates now
upd-check-checking = Checking for updates…
upd-check-up-to-date = You have the latest version { $version }.
upd-check-ready = Version { $version } is available. It has been downloaded and will start working after the program restarts.
upd-check-paused = Version { $version } is available. Automatic updates are turned off, so it will not be installed.
upd-check-offline = No connection to GitHub. Check your internet connection and try again.
upd-check-error = Could not check for updates.

## About
about-title = About
about-name-version = { $name } { $version }
about-author = Author: { $author }
about-license = License: { $license }
about-license-text = Full license text
about-notices = Third-party library licenses
about-repository = Source code on GitHub

## Selection on the waveform, detail line with many parts, saved fragments (1.1)
wf-hint-select = Click: select · Ctrl+click: add or remove · Shift+click: select a range · Double-click: play only this part
wf-menu-add-detail = Add to detail line
wf-menu-play-selection = Play selection
wf-menu-clear-selection = Clear selection (Esc)
mk-hint-add = Double-click to add a marker
detail-title-empty = Detail line
detail-title-line = Detail line · parts: { $parts } · recordings: { $recordings } · { $length }
detail-empty-line = Select parts on the waveform and drag them here, or right-click and choose “Add to detail line”.
detail-hint-line = Click: set the Start marker · Drag: change the order · Right-click: menu
detail-clear = Clear
detail-clear-tip = Remove all parts from the detail line (Ctrl+Z brings them back)
detail-close-tip = Collapse the detail line
detail-show = Show
detail-show-tip = Show the detail line
detail-start = Start
detail-gap-invalid = Enter the gap in seconds, e.g. 0.6
detail-menu-remove-part = Remove from detail line (Delete)
detail-menu-clear-start = Remove the Start marker
detail-part-caption = { $name } · part { $number } · { $length }
detail-part-caption-short = { $name } · { $length }
detail-part-missing = { $name } · recording missing – skipped
detail-skipped = Parts without a recording were skipped: { $count }
detail-nothing-to-play = The detail line has no parts to play.
detail-no-parts-selected = Select at least one part with sound on the waveform.
dl-title = Saved fragments
dl-save = Save
dl-save-tip = Save the current detail line as a new list
dl-empty = No saved fragments yet. Build a detail line and click “Save”.
dl-row-tip = { $name } – parts: { $count }. Double-click to load it into the detail line.
dl-menu-load = Load into detail line
dl-menu-play = Play
dl-menu-rename = Rename (F2)
dl-menu-replace = Replace with current fragments
dl-menu-remove = Delete list (Delete)
dl-dlg-rename-title = Rename list
dl-default-name = Fragments
act-clear-selection = Clear selection
act-delete-selected = Delete selected
act-rename = Rename
history-detail-add = parts added to detail line
history-detail-remove = part removed from detail line
history-detail-move = detail line order change
history-detail-clear = detail line cleared
history-detail-gap = gap length change
history-detail-start = Start marker change
history-detail-list-save = fragments saved
history-detail-list-rename = fragment list renamed
history-detail-list-remove = fragment list deleted
history-detail-list-replace = fragment list replaced
history-detail-list-move = fragment list moved
history-detail-list-load = fragment list loaded
