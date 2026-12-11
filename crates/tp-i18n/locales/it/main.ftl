# TeacherPlay – testi dell'interfaccia (italiano).
# Ogni chiave deve esistere in tutti i 6 file (test in tp-i18n).
# Glossario: pausa = pauza, parte = część, segnaposto = znacznik,
#            velocità = tempo, playlist = playlista, forma d'onda = widmo.

## Main window
app-empty-hint = Apri un file audio o trascinalo nella finestra.
app-analyzing = Analisi della registrazione: { $name }…
app-file-filter = File audio
app-default-playlist = La mia playlist

## Errors
err-video-not-supported = Sono supportati solo file audio.
err-unsupported-format = Formato non supportato: { $ext }
err-open-file = Impossibile aprire il file: { $error }
err-file-dialog = Impossibile aprire la finestra dei file. I dettagli sono nel registro del programma.
err-see-log = i dettagli sono nel registro del programma
err-data = Errore nei dati del programma: { $error }
err-edit = Impossibile salvare la modifica: { $error }

## Waveform
wf-seconds = { $value } s
wf-hint-edit-length = Clicca per inserire una nuova durata della pausa
wf-hint-original-length = Durata originale: { $value }
wf-hint-skip = Salta questa pausa durante la riproduzione
wf-hint-unskip = Questa pausa viene saltata: clicca per ripristinarla
wf-invalid-length = Inserisci la durata in secondi, ad es. 2,5 (max 10 min)
wf-menu-skip = Salta pausa
wf-menu-unskip = Ripristina pausa
wf-menu-edit-length = Cambia durata…
wf-menu-restore = Ripristina durata originale

## Detail line and markers
detail-close = Chiudi
detail-hint-marker = Trascina per spostare · clic per andarci · tasto destro: nome, colore, elimina
detail-marker-default = Segnaposto { $number }
detail-label-empty = Il nome del segnaposto non può essere vuoto
detail-menu-edit-label = Cambia nome…
detail-menu-color = Colore:
detail-color-default = Colore del tema
detail-color-pick = Usa questo colore
detail-menu-seek = Vai al segnaposto
detail-menu-delete = Elimina segnaposto

## Control bar
act-open-file = Apri file…
act-play = Riproduci
act-pause = Pausa
act-to-start = All'inizio
act-prev-file = Registrazione precedente
act-next-file = Registrazione successiva
act-seek-back-30 = Indietro 30 s
act-seek-back-10 = Indietro 10 s
act-seek-back-5 = Indietro 5 s
act-seek-fwd-5 = Avanti 5 s
act-seek-fwd-10 = Avanti 10 s
act-seek-fwd-30 = Avanti 30 s
act-skip-pause = Salta pausa
act-skip-track = Salta traccia
act-prev-part = Frammento precedente
act-tempo-down = Più lento (−0,25×)
act-tempo-up = Più veloce (+0,25×)
act-undo = Annulla
act-redo = Ripeti
act-zoom-in = Ingrandisci
act-zoom-out = Riduci
act-detect-parts = Trova parti
tip-remote = telecomando: { $keys }
tip-history = { $action }: { $what }
key-space = Spazio
ctl-tempo = Velocità
ctl-tempo-tip = Velocità da 0,25× a 2,0× (l'intonazione non cambia)
ctl-silence-threshold = Soglia silenzio
ctl-silence-threshold-tip = Livello sotto le parti forti oltre il quale il suono conta come silenzio. Più alto = più pause.
ctl-silence-min = Silenzio min.
ctl-silence-min-tip = Il silenzio più breve che conta come pausa

## Placeholders

## Undo/redo descriptions
history-pause-length = modifica durata pausa
history-pause-skip = pausa saltata
history-pause-restore = pausa ripristinata
history-marker-add = segnaposto aggiunto
history-marker-edit = segnaposto modificato
history-marker-remove = segnaposto eliminato
history-auto-split = divisione in parti
history-item-add = file aggiunto alla playlist
history-item-remove = file tolto dalla playlist
history-item-move = file spostato
history-item-rename = file rinominato
history-send-to-playlist = invio alla playlist
history-playlist-rename = playlist rinominata
history-batch = modifiche multiple

## Panels
pnl-files-title = File caricati
pnl-add = + Aggiungi
pnl-add-tip = Aggiungi file audio (Ctrl+O)
pnl-add-title = Aggiungi file audio
pnl-files-empty = Nessun file. Clicca «+ Aggiungi» o trascina file audio nella finestra.
pnl-playlists-title = Playlist
pnl-playlists-empty = Nessuna playlist. Modifica una pausa o usa «Salva come…».
pnl-save-as = Salva come…
pnl-save-as-tip = Crea una nuova playlist con i file dell'elenco (e le loro modifiche)
pnl-import = Importa
pnl-import-tip = Importa una playlist da un file .tpplaylist
pnl-import-title = Importa playlist
pnl-export = Esporta
pnl-export-tip = Esporta la playlist aperta in un file .tpplaylist
pnl-export-title = Esporta playlist
pnl-playlist-filter = Playlist di TeacherPlay

## Context menu
pnl-menu-open = Apri
pnl-menu-send = Invia alla playlist
pnl-menu-new-playlist = Nuova playlist…
pnl-menu-rename = Rinomina…
pnl-menu-up = Sposta su
pnl-menu-down = Sposta giù
pnl-menu-remove-list = Togli dall'elenco
pnl-menu-remove-library = Togli dalla libreria…
pnl-menu-export = Esporta…
pnl-menu-pl-delete = Elimina…

## Dialogs
pnl-dlg-ok = OK
pnl-dlg-cancel = Annulla
pnl-dlg-saveas-title = Salva come nuova playlist
pnl-dlg-newpl-title = Nuova playlist
pnl-dlg-rename-pl-title = Rinomina playlist
pnl-dlg-rename-file-title = Rinomina file
pnl-dlg-rename-file-hint = Un nome vuoto ripristina il nome del file.
pnl-dlg-delete-title = Elimina playlist
pnl-dlg-delete-text = Eliminare la playlist «{ $name }» con { $count ->
         [one] { $count } file
        *[other] { $count } file
    }? Le modifiche e la cronologia di annullamento andranno perse. Non si può annullare.
pnl-dlg-delete-confirm = Elimina
pnl-dlg-remove-title = Togli dalla libreria
pnl-dlg-remove-text = Togliere «{ $name }» dalla libreria? La copia salvata della registrazione e la sua analisi verranno cancellate.
pnl-dlg-remove-history = La cronologia di annullamento usa questa registrazione. Toglierla svuoterà la cronologia di tutte le playlist.
pnl-dlg-remove-confirm = Togli
pnl-dlg-remove-in-line = La registrazione è usata { $lines ->
        [one] nella linea di dettaglio
       *[other] nelle linee di dettaglio di { $lines } playlist
    }. Quelle parti mostreranno «registrazione mancante» e non verranno riprodotte.
pnl-dlg-remove-in-lists = La registrazione è usata { $lists ->
        [one] in { $lists } elenco di frammenti salvato
       *[other] in { $lists } elenchi di frammenti salvati
    }. Quelle parti mostreranno «registrazione mancante» e non verranno riprodotte.
pnl-dlg-remove-in-line-lists = La registrazione è usata { $lines ->
        [one] nella linea di dettaglio
       *[other] nelle linee di dettaglio di { $lines } playlist
    } e { $lists ->
        [one] in { $lists } elenco di frammenti salvato
       *[other] in { $lists } elenchi di frammenti salvati
    }. Quelle parti mostreranno «registrazione mancante» e non verranno riprodotte.
pnl-dlg-remove-anyway = Togli comunque
pnl-dlg-export-title = Esporta playlist
pnl-dlg-export-text = Cosa deve contenere il file?
pnl-dlg-export-mods = Solo modifiche
pnl-dlg-export-full = Con registrazioni

## Messages
pnl-sent = Inviato alla playlist «{ $name }».
pnl-exported = Playlist «{ $name }» esportata ({ $count ->
         [one] { $count } file
        *[other] { $count } file
    }).
pnl-exported-missing = Playlist «{ $name }» esportata ({ $count ->
         [one] { $count } file
        *[other] { $count } file
    }); mancavano nella libreria { $missing ->
         [one] { $missing } registrazione
        *[other] { $missing } registrazioni
    }, che non sono nel file.
pnl-imported = Playlist «{ $name }» importata ({ $count ->
         [one] { $count } file
        *[other] { $count } file
    }).
pnl-imported-missing = Playlist «{ $name }» importata ({ $count ->
         [one] { $count } file
        *[other] { $count } file
    }); mancano { $missing ->
         [one] { $missing } registrazione
        *[other] { $missing } registrazioni
    }, ma le modifiche sono state conservate.
pnl-err-in-use = La registrazione è usata nelle playlist: { $names }. Toglila prima da lì.
pnl-err-in-use-short = La registrazione è usata in una playlist.
pnl-err-name = Inserisci il nome della playlist (max 200 caratteri).
pnl-err-too-new = Questo file di playlist viene da una versione più recente di TeacherPlay.
pnl-err-playlist = Errore playlist: { $error }
pnl-err-export-too-large = La playlist non è stata esportata: il file sarebbe troppo grande per essere importato di nuovo. Elimina alcuni frammenti salvati o brani e riprova.
pnl-err-import-too-large = La playlist non è stata importata: il file è troppo grande o contiene troppi elementi.
pnl-err-missing-file = Manca il file «{ $name }» nella libreria.

## Auto split
split-part-label = Parte { $number }
split-title = Anteprima parti
split-gap = Pausa tra le parti ≥
split-gap-tip = Una pausa almeno così lunga separa le parti dell'esercizio. Le pause più brevi (tra le frasi) restano nella parte.
split-min-part = Parte min.
split-min-part-tip = Una parte più breve (ad es. solo il titolo dell'esercizio) si unisce a quella vicina.
split-summary = Parti: { $parts } (segnaposto nuovi: { $added }, spostati: { $moved }, eliminati: { $removed })
split-user-markers = I tuoi segnaposto ({ $count }) restano invariati.
split-none = Nessuna parte trovata: non c'è suono sopra la soglia di silenzio.
split-up-to-date = I segnaposto delle parti sono già aggiornati.
split-apply = Applica
split-apply-tip = Salva i segnaposto «Parte 1…N» in un solo passo: un Ctrl+Z annulla tutto.
split-cancel = Annulla
split-applied = Divisione in parti aggiunta: { $parts }.
split-stale = Le parti sono cambiate dopo l'anteprima (ad es. la soglia di silenzio): controlla e conferma di nuovo.

## Settings and layouts
set-open = Impostazioni
set-open-tip = Aspetto (layout della finestra, modalità, tema), lingua e aggiornamenti
set-title = Impostazioni
set-appearance = Aspetto
set-mode = Modalità
set-theme = Tema
set-language = Lingua
mode-light = Chiaro
mode-system = Sistema
mode-dark = Scuro
theme-ruby = Rubino
theme-sapphire = Zaffiro
theme-emerald = Smeraldo
theme-amethyst = Ametista
theme-citrine = Citrino
theme-onyx = Onice
set-layout = Layout finestra
layout-classic = Classico
layout-classic-desc = File e playlist in alto, sotto la barra di controllo, la forma d'onda e la linea di dettaglio.
layout-studio = Studio
layout-studio-desc = File e playlist in un pannello laterale a schede, forma d'onda alta, controlli in basso. Per schermi larghi.
layout-lesson = Lezione
layout-lesson-desc = Per fare lezione: forma d'onda e pulsanti grandi, elenchi nascosti sotto «☰», senza strumenti di modifica.
lesson-menu-tip = Mostra o nascondi file e playlist
pnl-err-history-refs = Registrazione non tolta: la cronologia di annullamento la usa.

## Launcher (TeacherPlay.exe) – message box when the program cannot start
launcher-error-title = TeacherPlay
launcher-error-no-version = Impossibile avviare TeacherPlay: non è stata trovata nessuna versione installata del programma. Installa di nuovo TeacherPlay. Le tue registrazioni, playlist e impostazioni non sono state modificate.
launcher-error-start-failed = TeacherPlay (versione { $version }) non si è avviato ({ $detail }). Riprova oppure installa di nuovo TeacherPlay. Le tue registrazioni, playlist e impostazioni non sono state modificate.
launcher-error-other = TeacherPlay non riesce a leggere le informazioni sull'installazione. Riprova oppure installa di nuovo TeacherPlay. Le tue registrazioni, playlist e impostazioni non sono state modificate.

## Updates (banner, going back to the previous version, Settings → Updates)
upd-updated = TeacherPlay è stato aggiornato alla versione { $version }.
upd-roll-back = Torna alla versione precedente
upd-roll-back-tip = Riavvia la versione { $version }. Gli aggiornamenti automatici verranno disattivati.
upd-dismiss = Nascondi
upd-available = È disponibile la nuova versione { $version }.
upd-available-failed = È disponibile la versione { $version }, ma in precedenza non si è avviata correttamente, quindi non verrà installata automaticamente.
upd-available-admin = È disponibile la nuova versione { $version }. Un amministratore ha disattivato gli aggiornamenti automatici su questo computer.
upd-install = Installa
upd-downloading = Download dell'aggiornamento { $version }…
upd-verifying = Verifica dell'aggiornamento { $version }…
upd-installing = Installazione dell'aggiornamento { $version }…
upd-installed = La versione { $version } è pronta. Verrà usata dopo il riavvio del programma.
upd-restart = Riavvia ora
upd-restart-manual = Chiudi TeacherPlay e riavvialo per completare.
upd-fallback = La versione { $from } non si è avviata correttamente, quindi TeacherPlay è tornato alla versione { $to }.
upd-fallback-restored = La versione { $from } non si è avviata correttamente, quindi TeacherPlay è tornato alla versione { $to } e ha ripristinato i tuoi dati di prima dell'aggiornamento. Le modifiche fatte nella versione { $from } sono state conservate nella copia «{ $folder }» (cartella snapshots nei dati del programma).
upd-restored = I tuoi dati di prima dell'aggiornamento sono stati ripristinati. Le modifiche fatte nella versione più recente sono state conservate nella copia «{ $folder }» (cartella snapshots nei dati del programma).
upd-err-integrity = Aggiornamento non riuscito: il file scaricato è danneggiato. Il programma riproverà al prossimo avvio.
upd-err-signature = Aggiornamento rifiutato: la firma digitale del file non è valida.
upd-err-disk = Aggiornamento non riuscito: spazio su disco insufficiente o nessun permesso di scrittura.
upd-err-snapshot = Aggiornamento interrotto: non è stato possibile salvare una copia dei tuoi dati. I tuoi dati non sono stati modificati.
upd-err-internal = Aggiornamento non riuscito a causa di un errore del programma.
upd-err-network = Impossibile scaricare l'aggiornamento. Controlla la connessione a internet e riprova.
upd-err-busy = Un aggiornamento è già in corso in un'altra finestra di TeacherPlay.
upd-err-schema-too-new = I dati del programma vengono da una versione più recente di TeacherPlay e non ne esiste una copia per questa versione. Installa la versione più recente. I tuoi dati non sono stati modificati.
upd-err-db-in-use = Impossibile ripristinare i tuoi dati di prima dell'aggiornamento perché un'altra finestra di TeacherPlay li sta usando. Chiudi tutte le finestre del programma e riavvialo.
upd-err-state = Impossibile modificare le impostazioni degli aggiornamenti: { $error }
upd-err-changed = Nel frattempo le versioni installate del programma sono cambiate. Riavvia il programma e riprova.
upd-confirm-title = Torna alla versione precedente
upd-confirm-text = TeacherPlay si riavvierà nella versione { $version } e gli aggiornamenti automatici verranno disattivati (puoi riattivarli nelle Impostazioni). Se la versione più recente ha cambiato il modo di salvare i dati, torneranno i tuoi dati di prima dell'aggiornamento e le modifiche fatte da allora verranno conservate in una copia a parte.
upd-confirm-ok = Torna indietro e riavvia
upd-confirm-cancel = Annulla
set-updates = Aggiornamenti
set-version = Versione del programma: { $version }
set-updates-unmanaged = Gli aggiornamenti funzionano solo se il programma è stato installato con il programma di installazione.
set-auto-update = Installa automaticamente gli aggiornamenti
set-auto-update-tip = Disattivato: il programma resta a questa versione («bloccata») e un piccolo messaggio in alto nella finestra ti avvisa di una nuova versione.
set-auto-update-admin = Questa impostazione vale per tutti gli utenti del computer e può cambiarla solo un amministratore (avvia TeacherPlay come amministratore).
set-roll-back = Torna alla versione { $version }…

# Phase 7: review 3 (P3-W4, P3-D3), controls in settings
err-files-skipped = File ignorati: { $count }. Non sono file audio o non si possono leggere.
err-import-video = La playlist contiene un file video invece di una registrazione: non è stata importata.
err-import-not-audio = La playlist contiene una registrazione che non si può leggere: non è stata importata.
pnl-queued = È in corso un'altra operazione: i file verranno aggiunti al termine.
set-controls = Comandi
set-jump = Salti ±5/10/30 s calcolati sul tempo
set-jump-schedule = di riproduzione (dopo le modifiche alle pause)
set-jump-original = della registrazione originale
set-remote = Tasti del telecomando
set-remote-hint = Un telecomando per presentazioni invia normali tasti. Fai clic su «Aggiungi tasto» e premi il pulsante del telecomando.
set-remote-add = Aggiungi tasto
set-remote-press = Premi un tasto…
set-remote-clear = Cancella
set-remote-none = nessuno
set-remote-conflict = Il tasto { $key } è già assegnato a: { $action }. Assegnarlo qui?
set-remote-assign = Assegna
set-remote-cancel = Annulla
set-remote-reset = Ripristina

## On-demand update check (Settings → Updates)
upd-check-now = Controlla aggiornamenti
upd-check-checking = Controllo aggiornamenti…
upd-check-up-to-date = Hai già l'ultima versione ({ $version }).
upd-check-ready = La versione { $version } è disponibile. È stata scaricata e funzionerà dopo il riavvio del programma.
upd-check-paused = La versione { $version } è disponibile. Gli aggiornamenti automatici sono disattivati, quindi non verrà installata.
upd-check-offline = Nessuna connessione a GitHub. Controlla la connessione a Internet e riprova.
upd-check-error = Impossibile controllare gli aggiornamenti.

## About
about-title = Informazioni
about-name-version = { $name } { $version }
about-author = Autore: { $author }
about-license = Licenza: { $license }
about-license-text = Testo completo della licenza
about-notices = Licenze delle librerie usate
about-repository = Codice sorgente su GitHub

## Selection on the waveform, detail line with many parts, saved fragments (1.1)
wf-hint-select = Clic: seleziona · Ctrl+clic: aggiungi o togli · Maiusc+clic: seleziona un intervallo · Doppio clic: riproduci solo questa parte
wf-menu-add-detail = Aggiungi alla linea di dettaglio
wf-menu-play-selection = Riproduci selezione
wf-menu-clear-selection = Togli selezione (Esc)
mk-hint-add = Doppio clic per aggiungere un segnaposto
detail-title-empty = Linea di dettaglio
detail-title-line = Linea di dettaglio · parti: { $parts } · registrazioni: { $recordings } · { $length }
detail-empty-line = Seleziona le parti sulla forma d'onda e trascinale qui, oppure scegli «Aggiungi alla linea di dettaglio» con il tasto destro.
detail-hint-line = Clic: imposta il segnaposto Inizio · Trascina: cambia l'ordine · Tasto destro: menu
detail-clear = Svuota
detail-clear-tip = Togli tutte le parti dalla linea di dettaglio (Ctrl+Z le ripristina)
detail-close-tip = Comprimi la linea di dettaglio
detail-show = Mostra
detail-show-tip = Mostra la linea di dettaglio
detail-start = Inizio
detail-gap-invalid = Inserisci la pausa in secondi, ad es. 0,6
detail-menu-remove-part = Togli dalla linea di dettaglio (Canc)
detail-menu-clear-start = Togli il segnaposto Inizio
detail-part-caption = { $name } · parte { $number } · { $length }
detail-part-caption-short = { $name } · { $length }
detail-part-missing = { $name } · registrazione mancante: saltata
detail-skipped = Parti senza registrazione saltate: { $count }
detail-part-unreadable = { $name } · impossibile aprire: saltata
detail-skipped-unreadable = Parti saltate perché non riproducibili: { $count }. Impossibile aprire: { $names }.
pl-copy-missing-recordings = Playlist copiata; { $count ->
         [one] { $count } parte attende
        *[other] { $count } parti attendono
    } registrazioni che non sono nella libreria.
pl-copy-files-not-added = File non aggiunti alla copia della playlist perché non sono più nella libreria: { $count }.
detail-nothing-to-play = La linea di dettaglio non ha parti da riprodurre.
detail-no-parts-selected = Seleziona sulla forma d'onda almeno una parte con suono.
dl-title = Frammenti salvati
dl-save = Salva
dl-save-tip = Salva la linea di dettaglio attuale come nuovo elenco
dl-empty = Nessun frammento salvato. Salva la linea di dettaglio con il pulsante del dischetto.
dl-row-tip = { $name } – parti: { $count }. Doppio clic per caricarlo nella linea di dettaglio.
dl-menu-load = Carica nella linea di dettaglio
dl-menu-play = Riproduci
dl-menu-rename = Rinomina (F2)
dl-menu-replace = Sostituisci con la linea di dettaglio attuale
dl-menu-remove = Elimina elenco (Canc)
dl-dlg-rename-title = Rinomina elenco
dl-default-name = Frammenti
act-clear-selection = Togli selezione
act-delete-selected = Elimina selezionati
act-rename = Rinomina
history-detail-add = parti aggiunte alla linea di dettaglio
history-detail-remove = parte tolta dalla linea di dettaglio
history-detail-move = modifica ordine della linea di dettaglio
history-detail-clear = linea di dettaglio svuotata
history-detail-gap = modifica pausa tra le parti
history-detail-start = modifica segnaposto Inizio
history-detail-list-save = frammenti salvati
history-detail-list-rename = elenco frammenti rinominato
history-detail-list-remove = elenco frammenti eliminato
history-detail-list-replace = elenco frammenti sostituito
history-detail-list-move = elenco frammenti spostato
history-detail-list-load = elenco frammenti caricato
history-part-note-set = descrizione parte aggiunta
history-part-note-edit = descrizione parte modificata
history-part-note-remove = descrizione parte eliminata

# 1.1 – round 2 after testing (panels, Settings, gaps, part descriptions)
pnl-more = Altri comandi
pnl-dlg-saveas-hint = Inserisci il nome della playlist…
dl-open = Apri
dl-open-tip = Carica l'elenco selezionato nella linea di dettaglio (come il doppio clic)
detail-gap-tip = Pausa dopo la parte: clic per scrivere la durata (Invio salva, Esc annulla); la rotellina del mouse o le frecce ↑/↓ la cambiano di 0,1 s (0–30 s)
wf-menu-describe = Descrivi parte… (F2)
wf-note-hint = Descrizione della parte (Invio salva, Esc annulla, vuota la elimina)
set-remote-edit = Tasti del telecomando…
