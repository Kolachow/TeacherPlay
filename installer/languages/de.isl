; TeacherPlay installer custom messages – de.
; Keys must be identical in all 6 files (pl, en, es, it, fr, de).
[CustomMessages]
AppComment=Audioplayer für den Fremdsprachenunterricht
StateWriteFailed=Die Datei %1 konnte nicht gespeichert werden (Fehlercode %2). Das Programm stellt seinen Zustand beim ersten Start wieder her.
StateDirUnsafe=Das Setup konnte den Ordner %1 nicht sicher vorbereiten und wurde abgebrochen. Schließen Sie alle Programme, die diesen Ordner verwenden könnten, und starten Sie das Setup erneut.
FloorDowngrade=TeacherPlay ist auf diesem Computer bereits installiert und erfordert Version %1 oder neuer. Dieses Setup enthält die ältere Version %2. Um eine ältere Version zu installieren, deinstallieren Sie zuerst das Programm.
; Uninstall page (include\uninstall.iss).
UninFormTitle=%1 deinstallieren
UninFormIntro=Das Programm wird von diesem Computer entfernt. Wählen Sie, ob auch Aufnahmen und Einstellungen entfernt werden sollen.
UninAudio=Ins Programm kopierte Audiodateien entfernen
UninAudioInfo=Aufnahmebibliothek: %1 Dateien, %2 MB.
UninAudioInfoAll=Aufnahmebibliotheken aller Benutzer: %1 Dateien, %2 MB.
UninConfig=Meine Einstellungen und Playlists von diesem Computer entfernen
UninConfigAll=Einstellungen und Playlists aller Benutzer entfernen
UninConfigInfo=Programmdatenbank: Playlists, Einstellungen und Sicherungskopien.
UninKeepNote=Nicht markierte Elemente bleiben im Ordner %1.
UninSharedNote=TeacherPlay ist auf diesem Computer auch für alle Benutzer installiert und nutzt dieselben Daten, daher sind diese Kästchen standardmäßig nicht markiert.
UninButton=&Deinstallieren
UninAppRunning=TeacherPlay ist geöffnet. Schließen Sie es (auch in anderen Benutzerkonten) und klicken Sie auf „Wiederholen“.%n%nWenn Sie auf „Ignorieren“ klicken, werden einige Dateien möglicherweise nicht entfernt.
UninDecimalSep=,
UninReadmeTitle=TeacherPlay – Aufnahmebibliothek
UninReadme1=Dieser Ordner enthält Audiodateien, die in TeacherPlay kopiert wurden. Er wurde beim Deinstallieren des Programms (%1) auf Ihren Wunsch behalten.
UninReadme2=Die Dateinamen sind SHA-256-Prüfsummen ihres Inhalts, die Endung zeigt das Format (z. B. .mp3, .wav). Die Dateien lassen sich mit jedem Audioplayer öffnen.
UninReadme3=Die ursprünglichen Dateinamen und Playlists waren in den Programmeinstellungen gespeichert, die entfernt wurden.
UninReadme4=Wenn Sie diese Dateien nicht mehr brauchen, können Sie den ganzen Ordner TeacherPlay löschen.
; Newer version check on GitHub (include\github-check.iss).
GHNewerFound=Eine neuere Version von %1 ist verfügbar: %2 (dieses Installationsprogramm enthält Version %3).
GHDownloading=Installationsprogramm der neueren Version wird heruntergeladen...
GHProgress=%1 MB von %2 MB
GHVerifying=Prüfsumme und digitale Signatur werden geprüft...
GHStarting=Installationsprogramm für Version %1 wird gestartet...
GHSkip=&Überspringen
GHSkipHint=Klicken Sie auf „Überspringen“, um stattdessen Version %1 aus diesem Installationsprogramm zu installieren.
