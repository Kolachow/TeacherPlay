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
pnl-dlg-remove-in-line = Die Aufnahme wird { $lines ->
        [one] in der Detailzeile
       *[other] in den Detailzeilen von { $lines } Playlists
    } verwendet. Diese Teile zeigen „Aufnahme fehlt“ und werden nicht abgespielt.
pnl-dlg-remove-in-lists = Die Aufnahme wird { $lists ->
        [one] in einer gespeicherten Ausschnittliste
       *[other] in { $lists } gespeicherten Ausschnittlisten
    } verwendet. Diese Teile zeigen „Aufnahme fehlt“ und werden nicht abgespielt.
pnl-dlg-remove-in-line-lists = Die Aufnahme wird { $lines ->
        [one] in der Detailzeile
       *[other] in den Detailzeilen von { $lines } Playlists
    } und { $lists ->
        [one] in einer gespeicherten Ausschnittliste
       *[other] in { $lists } gespeicherten Ausschnittlisten
    } verwendet. Diese Teile zeigen „Aufnahme fehlt“ und werden nicht abgespielt.
pnl-dlg-remove-anyway = Trotzdem entfernen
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
pnl-err-export-too-large = Die Playlist wurde nicht exportiert: Die Datei wäre zu groß, um sie wieder zu importieren. Löschen Sie einige gespeicherte Ausschnitte oder Einträge und versuchen Sie es erneut.
pnl-err-import-too-large = Die Playlist wurde nicht importiert: Die Datei ist zu groß oder enthält zu viele Elemente.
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
upd-check-now = Jetzt nach Updates suchen
upd-check-checking = Suche nach Updates…
upd-check-up-to-date = Sie haben die neueste Version ({ $version }).
upd-check-ready = Version { $version } ist verfügbar. Sie wurde heruntergeladen und wird nach einem Neustart des Programms verwendet.
upd-check-paused = Version { $version } ist verfügbar. Automatische Updates sind ausgeschaltet, daher wird sie nicht installiert.
upd-check-offline = Keine Verbindung zu GitHub. Prüfen Sie die Internetverbindung und versuchen Sie es erneut.
upd-check-error = Die Suche nach Updates ist fehlgeschlagen.

## About
about-title = Über das Programm
about-name-version = { $name } { $version }
about-author = Autor: { $author }
about-license = Lizenz: { $license }
about-license-text = Vollständiger Lizenztext
about-notices = Lizenzen der verwendeten Bibliotheken
about-repository = Quellcode auf GitHub

## Selection on the waveform, detail line with many parts, saved fragments (1.1)
wf-hint-select = Klick: auswählen · Strg+Klick: hinzufügen oder entfernen · Umschalt+Klick: Bereich auswählen · Doppelklick: nur diesen Teil abspielen
wf-menu-add-detail = Zur Detailzeile hinzufügen
wf-menu-play-selection = Auswahl abspielen
wf-menu-clear-selection = Auswahl aufheben (Esc)
mk-hint-add = Doppelklicken, um eine Marke zu setzen
detail-title-empty = Detailzeile
detail-title-line = Detailzeile · Teile: { $parts } · Aufnahmen: { $recordings } · { $length }
detail-empty-line = Teile in der Wellenform auswählen und hierher ziehen oder per Rechtsklick „Zur Detailzeile hinzufügen“ wählen.
detail-hint-line = Klick: Startmarke setzen · Ziehen: Reihenfolge ändern · Rechtsklick: Menü
detail-clear = Leeren
detail-clear-tip = Alle Teile aus der Detailzeile entfernen (Strg+Z holt sie zurück)
detail-close-tip = Detailzeile einklappen
detail-show = Anzeigen
detail-show-tip = Detailzeile anzeigen
detail-start = Start
detail-gap-invalid = Pause in Sekunden eingeben, z. B. 0,6
detail-menu-remove-part = Aus Detailzeile entfernen (Entf)
detail-menu-clear-start = Startmarke entfernen
detail-part-caption = { $name } · Teil { $number } · { $length }
detail-part-caption-short = { $name } · { $length }
detail-part-missing = { $name } · Aufnahme fehlt – wird übersprungen
detail-skipped = Teile ohne Aufnahme übersprungen: { $count }
detail-part-unreadable = { $name } · kann nicht geöffnet werden – wird übersprungen
detail-skipped-unreadable = Nicht abspielbare Teile übersprungen: { $count }. Konnte nicht geöffnet werden: { $names }.
pl-copy-missing-recordings = Playlist kopiert; { $count ->
         [one] { $count } Teil wartet
        *[other] { $count } Teile warten
    } auf Aufnahmen, die nicht in der Bibliothek sind.
pl-copy-files-not-added = Nicht in die Playlist-Kopie übernommene Dateien, da nicht mehr in der Bibliothek: { $count }.
detail-nothing-to-play = Die Detailzeile enthält keine Teile zum Abspielen.
detail-no-parts-selected = Wählen Sie in der Wellenform mindestens einen Teil mit Ton aus.
dl-title = Gespeicherte Ausschnitte
dl-save = Speichern
dl-save-tip = Aktuelle Detailzeile als neue Liste speichern
dl-empty = Noch keine Ausschnitte gespeichert. Speichern Sie die Detailzeile mit dem Diskettensymbol.
dl-row-tip = { $name } – Teile: { $count }. Doppelklick lädt die Liste in die Detailzeile.
dl-menu-load = In Detailzeile laden
dl-menu-play = Abspielen
dl-menu-rename = Umbenennen (F2)
dl-menu-replace = Durch aktuelle Detailzeile ersetzen
dl-menu-remove = Liste löschen (Entf)
dl-dlg-rename-title = Liste umbenennen
dl-default-name = Ausschnitte
act-clear-selection = Auswahl aufheben
act-delete-selected = Auswahl löschen
act-rename = Umbenennen
history-detail-add = Teile zur Detailzeile hinzugefügt
history-detail-remove = Teil aus Detailzeile entfernt
history-detail-move = Reihenfolge der Detailzeile geändert
history-detail-clear = Detailzeile geleert
history-detail-gap = Pause zwischen Teilen geändert
history-detail-start = Startmarke geändert
history-detail-list-save = Ausschnitte gespeichert
history-detail-list-rename = Ausschnittliste umbenannt
history-detail-list-remove = Ausschnittliste gelöscht
history-detail-list-replace = Ausschnittliste ersetzt
history-detail-list-move = Ausschnittliste verschoben
history-detail-list-load = Ausschnittliste geladen
history-part-note-set = Teilbeschreibung hinzugefügt
history-part-note-edit = Teilbeschreibung geändert
history-part-note-remove = Teilbeschreibung entfernt

# 1.1 – round 2 after testing (panels, Settings, gaps, part descriptions)
pnl-more = Weitere Befehle
pnl-dlg-saveas-hint = Playlist-Namen eingeben…
dl-open = Öffnen
dl-open-tip = Ausgewählte Liste in die Detailzeile laden (wie Doppelklick)
detail-gap-tip = Pause nach dem Teil: klicken, um die Länge einzugeben (Eingabe speichert, Esc bricht ab); Mausrad oder Pfeile ↑/↓ ändern sie um 0,1 s (0–30 s)
wf-menu-describe = Teil beschreiben… (F2)
wf-note-hint = Teilbeschreibung (Eingabe speichert, Esc bricht ab, leer entfernt)
set-remote-edit = Presenter-Tasten…
