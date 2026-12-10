; TeacherPlay installer custom messages – it.
; Keys must be identical in all 6 files (pl, en, es, it, fr, de).
[CustomMessages]
AppComment=Lettore di registrazioni per le lezioni di lingue straniere
StateWriteFailed=Impossibile salvare il file %1 (codice di errore %2). Il programma ricostruirà il suo stato al primo avvio.
StateDirUnsafe=L'installazione non è riuscita a preparare in modo sicuro la cartella %1 ed è stata interrotta. Chiudi i programmi che potrebbero usare questa cartella e avvia di nuovo l'installazione.
FloorDowngrade=TeacherPlay è già installato su questo computer e richiede la versione %1 o successiva. Questo programma di installazione contiene la versione precedente %2. Per installare una versione precedente, disinstalla prima il programma.
; Uninstall page (include\uninstall.iss).
UninFormTitle=Disinstallazione di %1
UninFormIntro=Il programma verrà rimosso da questo computer. Scegli se rimuovere anche le registrazioni e le impostazioni.
UninAudio=Rimuovi i file audio copiati nel programma
UninAudioInfo=Libreria delle registrazioni: %1 file, %2 MB.
UninAudioInfoAll=Librerie delle registrazioni di tutti gli utenti: %1 file, %2 MB.
UninConfig=Rimuovi le mie impostazioni e playlist da questo computer
UninConfigAll=Rimuovi le impostazioni e le playlist di tutti gli utenti
UninConfigInfo=Database del programma: playlist, impostazioni e copie di backup.
UninKeepNote=Gli elementi non selezionati resteranno nella cartella %1.
UninSharedNote=Su questo computer TeacherPlay è installato anche per tutti gli utenti e usa gli stessi dati, perciò queste caselle non sono selezionate per impostazione predefinita.
UninButton=&Disinstalla
UninAppRunning=TeacherPlay è aperto. Chiudilo (anche negli altri account utente) e fai clic su «Riprova».%n%nSe fai clic su «Ignora», alcuni file potrebbero non essere rimossi.
UninDecimalSep=,
UninReadmeTitle=TeacherPlay – libreria delle registrazioni
UninReadme1=Questa cartella contiene i file audio copiati in TeacherPlay. È stata conservata durante la disinstallazione del programma (%1), come hai scelto.
UninReadme2=I nomi dei file sono checksum SHA-256 del loro contenuto e l'estensione indica il formato (ad es. .mp3, .wav). I file si possono aprire con qualsiasi lettore audio.
UninReadme3=I nomi originali dei file e le playlist erano salvati nelle impostazioni del programma, che sono state eliminate.
UninReadme4=Quando questi file non ti servono più, puoi eliminare l'intera cartella TeacherPlay.
; Newer version check on GitHub (include\github-check.iss).
GHNewerFound=È disponibile una versione più recente di %1: %2 (questo programma di installazione contiene la versione %3).
GHDownloading=Download del programma di installazione della versione più recente...
GHProgress=%1 MB di %2 MB
GHVerifying=Verifica del checksum e della firma digitale...
GHStarting=Avvio del programma di installazione della versione %1...
GHSkip=&Salta
GHSkipHint=Fai clic su «Salta» per installare invece la versione %1 da questo programma di installazione.
