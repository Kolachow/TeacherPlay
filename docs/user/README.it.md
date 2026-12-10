# TeacherPlay – guida per l'insegnante

[English](../../README.md) · [Polski](README.pl.md) · [Español](README.es.md) · **Italiano** · [Français](README.fr.md) · [Deutsch](README.de.md)

TeacherPlay è un lettore di registrazioni per le lezioni di lingue straniere (Windows 10 e 11, 64 bit). Trova le pause nella registrazione, le mostra sulla forma d'onda e permette di accorciarle, allungarle o saltarle. File: **MP3, WAV, OGG, FLAC, M4A/AAC, WMA**. Solo audio: i file video non sono supportati.

## Installazione e primo avvio
1. Avvia il programma di installazione `TeacherPlay-<versione>-setup.exe` e scegli la lingua.
2. Installa solo per te (senza diritti di amministratore) oppure per tutti gli utenti del computer (servono i diritti di amministratore).
3. Apri il programma dal collegamento TeacherPlay sul desktop o nel menu Start.

Il programma usa la lingua scelta durante l'installazione. Puoi cambiarla in **Impostazioni → Aspetto → Lingua** (subito, senza riavviare). Alla chiusura il programma ricorda dove eri e la volta successiva riapre la stessa registrazione, la stessa posizione e la stessa vista.

## Uso quotidiano
- **Aggiungere registrazioni:** **+ Aggiungi** (Ctrl+O) oppure trascina i file nella finestra. Il programma copia le registrazioni nella propria libreria, quindi poi puoi spostare gli originali.
- **Forma d'onda:** suono e pause hanno colori diversi. Clic = vai a quel punto. Ctrl+rotellina del mouse = zoom, rotellina o trascinamento = scorrimento. Clic destro = menu.
- **Pause:** sotto la forma d'onda è indicata la durata di ogni frammento. Fai clic sulla durata di una pausa, scrivi quella nuova (ad es. `2,5` o `1:05`, al massimo 10 min) e premi Invio. Una pausa più lunga riceve silenzio in più, una più corta viene tagliata. **×** salta la pausa durante la riproduzione (un altro clic la ripristina). Nel menu: **Cambia durata…**, **Ripristina durata originale**. Il file originale non viene mai modificato.
- **Rilevamento delle pause:** il cursore **Soglia silenzio** (più alto = più pause) e **Silenzio min.** (il silenzio più breve che conta come pausa).
- **Linea di dettaglio:** doppio clic su un frammento (oppure **Mostra nella linea di dettaglio** nel menu) lo mostra a tutta larghezza. Clic = nuovo segnaposto con descrizione (ad es. «Esercizio 2a»), trascinamento = spostamento, clic destro = descrizione, colore, eliminazione. I segnaposto compaiono anche come linee sottili sulla forma d'onda. **Chiudi** nasconde la linea.
- **Velocità:** da 0,25× a 2,0× a passi di 0,25×, senza cambiare l'altezza della voce.
- **Divisione automatica:** **Trova parti** (Ctrl+D) apre l'**Anteprima parti**. Imposta **Pausa tra le parti ≥** e **Parte min.**, poi **Applica** o **Annulla**. Vengono creati i segnaposto «Parte 1, 2…»; i tuoi segnaposto restano. Un solo Ctrl+Z annulla tutta la divisione.
- **Playlist:** ogni playlist ha la propria copia delle modifiche (pause, segnaposto, nomi). La prima modifica crea «La mia playlist». **Salva come…** crea una nuova playlist dall'elenco dei file. Clic destro su un file → **Invia alla playlist**. **Importa** / **Esporta** salva la playlist in un file `.tpplaylist`: **Solo modifiche** oppure **Con registrazioni** (per portarla su un altro computer).
- **Annullare:** **Annulla** / **Ripeti** (pulsanti ↶ ↷, Ctrl+Z / Ctrl+Y). Il suggerimento del pulsante dice che cosa verrà annullato.

## Layout e temi
**Impostazioni → Aspetto**:
- **Layout finestra:** **Classico** (file e playlist in alto), **Studio** (pannello laterale con schede, forma d'onda alta; per schermi larghi), **Lezione** (forma d'onda e pulsanti grandi, elenchi sotto «☰», senza strumenti di modifica; ideale con un telecomando). Cambiare layout non cambia la registrazione né la posizione.
- **Modalità:** **Chiaro**, **Scuro**, **Sistema**. **Tema:** **Rubino**, **Zaffiro**, **Smeraldo**, **Ametista**, **Citrino**, **Onice**.

## Scorciatoie da tastiera e telecomando
| Azione | Tastiera | Telecomando |
|---|---|---|
| Riproduci / Pausa | Spazio | B, `.`, F5, Maiusc+F5 |
| Salta pausa | Invio | PagGiù (PageDown) |
| Frammento precedente (frammento con suono precedente) | Backspace | PagSu (PageUp) |
| Salta traccia (frammento con suono successivo) | Ctrl+Invio | |
| Indietro / avanti 5 · 10 · 30 s | ← → · Maiusc+← → · Alt+← → | |
| All'inizio della registrazione | Home | |
| Registrazione precedente / successiva | Ctrl+← / Ctrl+→ | |
| Più lento / più veloce (0,25×) | [ / ] | |
| Annulla / Ripeti | Ctrl+Z / Ctrl+Y | |
| Ingrandisci / riduci la forma d'onda | Ctrl+= / Ctrl+− | |
| Aggiungi file · Trova parti | Ctrl+O · Ctrl+D | |

Un telecomando per presentazioni funziona subito, perché invia tasti normali. Le scorciatoie non funzionano mentre scrivi in un campo di testo. Nel layout **Lezione** l'annullamento e **Trova parti** sono disattivati. Puoi cambiare i tasti del telecomando in **Impostazioni → Comandi → Tasti del telecomando** (**Aggiungi tasto**, **Ripristina**). Lì scegli anche se i **Salti ±5/10/30 s calcolati sul tempo** usano il tempo **di riproduzione (dopo le modifiche alle pause)** o **della registrazione originale**.

## Aggiornamenti
All'avvio il programma controlla se c'è una nuova versione e la scarica in background. La nuova versione funziona dall'avvio successivo, quindi la lezione non viene mai interrotta. In alto nella finestra compare un avviso con il pulsante **Torna alla versione precedente** (anche in **Impostazioni → Aggiornamenti**). Dopo il ritorno gli aggiornamenti automatici sono disattivati (versione «bloccata») e a ogni avvio compare un piccolo avviso sulla nuova versione con il pulsante **Installa**. Puoi riattivarli con **Installa automaticamente gli aggiornamenti**. Se una nuova versione non si avvia, il programma torna da solo a quella precedente. Gli aggiornamenti funzionano solo se il programma è stato installato con il programma di installazione. Se TeacherPlay è installato per tutti gli utenti, solo un amministratore può attivare o disattivare gli aggiornamenti automatici.

## Disinstallazione
Disinstalla TeacherPlay dalle impostazioni di Windows (App). Compare una finestra con due caselle, entrambe selezionate:
- **Rimuovi i file audio copiati nel programma**
- **Rimuovi le mie impostazioni e playlist da questo computer**

Entrambe selezionate = il programma viene rimosso senza lasciare traccia. Una casella non selezionata lascia quei dati sul computer: solo le registrazioni (con un file `README.txt`) oppure le playlist e le impostazioni. I tuoi file originali (da cui hai aggiunto le registrazioni) non vengono toccati. La disinstallazione silenziosa (`/SILENT`, `/VERYSILENT`) elimina tutto; `/KEEPAUDIO` conserva le registrazioni, `/KEEPCONFIG` le impostazioni e le playlist.

## Dati e licenza
Tutti i dati si trovano nella cartella `%APPDATA%\TeacherPlay` (libreria delle registrazioni, playlist, impostazioni, copie di backup precedenti agli aggiornamenti). Gli aggiornamenti e la reinstallazione non li cancellano. TeacherPlay è software libero con licenza GPL-3.0-or-later. Le grafiche del programma sono distribuite con licenza CC BY-SA 4.0. Le licenze delle librerie usate sono nel file `THIRD-PARTY-NOTICES.txt` nella cartella del programma.
