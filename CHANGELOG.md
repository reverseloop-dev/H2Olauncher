# Changelog — H2O Launcher

Tutte le modifiche rilevanti del progetto. Formato basato su Keep a Changelog.

## [1.1] — 2026-12-27

Aggiornamento grafico e correzioni sfondi.

### Aggiunte e redesign

- **Material Design 3 su tutta l'app**: palette tonali M3 per i cinque temi, forme arrotondate (card 16–20, bottoni pill, dialoghi 28), bottoni filled/tonal/outlined, chip filtro, barra di ricerca M3, card risultati, dialoghi e anteprima M3, note/post-it e Risorse riprogettati nello stile Material You.
- **Icone e dialoghi ripuliti**: header M3 coerente in impostazioni e Informazioni (pulsanti circolari `?` e `X` allineati e della stessa dimensione), editor post-it allineato, contrasto migliore per checkbox, radio, chip e slider in tutti i temi.
- **GIF in loop nel README**: Risorse (30s), Cartelle/lettere (15s), post-it colorati, creazione nota audio e trascrizione nota audio.
- **Screenshot README** aggiornati con la nuova grafica M3 (post-it colorati con testi diversi, impostazioni con descrizioni, Cerca, temi, anteprima e guida).
- **README riorganizzato**: per ogni funzione spiegazione, screenshot e GIF animata in loop; sezioni tecniche in menu a scomparsa; requisiti Android 8.0+ (API 26) in evidenza; tabella benchmark misurata su Redmi 9C (avvio, riposo, ricerca, registrazione, trascrizione) e contatto `4lbis@linuxmail.com`.

### Correzioni

- **Sfondi**: corretto il rendering in tutti i temi (Rosso/Blu/Verde non coprono più il wallpaper con un gradiente; Ink Paper rispetta Immagine/Colore); il cambio tema applica lo sfondo coordinato; la scelta di sfondo H2O/immagine telefono/sistema/colore funziona e resta salvata.
- **Opacità sfondo**: nuovo default 75%; il vecchio 100% diventa 50% con migrazione una tantum; fino al 100% lo sfondo è ben visibile.
- **Colore data**: segue automaticamente il colore del tema (Rosso→rossa, Blu→blu, Verde→verde, Default→azzurra, Ink→inchiostro).
- **Watermark sfondi**: `reverseloop-dev` ingrandito e reso molto trasparente al centro e in basso sui cinque sfondi ridisegnati (Rosso, Blu, Verde, Ink Paper 1/2).
- Inclusi anche i fix a picker cartelle, rilevanza della ricerca semantica, anteprima con “Apri cartella” e leggibilità dei dialoghi Cerca.

---

## [1.0] — 2026-12-27

Prima versione pubblica completa del launcher H2O.

### Aggiunte

- **Launcher Android nativo in Rust** (`eframe`/`egui` + `NativeActivity`), con bridge JNI minimo in Kotlin.
- **Sei pagine**: Home/Preferiti, Usate spesso, Cartelle/Tutte le app, Note, Risorse, Cerca.
- **Impostazioni per pagina**: ingranaggio in alto a destra con solo le opzioni della pagina; impostazioni globali e Accessibilità solo su Home; opzioni proprie per Cerca; footer `written by reverseloop-dev`.
- **Note**: post-it con 4 colori, anteprima, modifica, data, limite visivo 20 righe con scroll verticale; note audio con 6 colori e icona **tavolozza da pittore**; ordinamento sezioni “Post-it prima” / “Note audio prima”.
- **Dettatura e trascrizione locale**:
  - **tinyASR** offline predefinito (modello Telegram `en-es-it-pt`), con dettatura **live semi-realtime** durante la registrazione.
  - **Whisper locale** (`whisper.cpp`/`whisper-rs`) con modello `ggml-base-q5_1` (~60 MB) scaricato al primo uso.
  - Spinner animato e stato visibile durante registrazione/trascrizione; Salva/Esci/chiusura bloccati finché la trascrizione è in corso.
  - Trascrizione anche delle note audio registrate.
- **Ricerca locale semantica e visiva**:
  - Modello semantico multilingue **multilingual-e5-small** (ONNX int8) per testo e documenti, con ricerca ibrida semantica + lessicale.
  - **Modello visivo ML Kit** on-device per foto: etichette di oggetti/scene + OCR; miniatura nei risultati.
  - Anteprima del risultato al tocco: foto grande o testo del documento, con pulsante **Apri cartella** che apre il file manager nella posizione del file.
  - Scelta cartelle da indicizzare: **DCIM, Pictures, Documents, Download, WhatsApp, Telegram** più **cartella personalizzata** tramite picker Android.
  - Pulsante **?** accanto all’ingranaggio con guida integrata (modello visivo, modello semantico ed esempi foto/documento).
  - Documenti supportati: `jpg`, `jpeg`, `png`, `webp`, `pdf`, `txt`, `md`, `eml`, `json`, `csv`, `html`, `htm`, `log`.
- **Temi**: Default, Rosso, Blu, Verde, **Ink Paper** (carta e inchiostro); quadrante di navigazione piccolo e colorato col tema.
- **Sfondi**: Mare, Spiaggia, Tramonto, temi Rosso/Blu/Verde e due Ink Paper; rimosse Acqua e Arcobaleno.
- **Selettore pagine a quadrante**: disco in basso al centro, numero pagina scorrevole sincronizzato allo swipe (da destra in avanti, da sinistra indietro), lancetta rotante e navigazione al tocco.
- **Risorse**: monitoraggio CPU, RAM, spazio, batteria, traffico rete e grafici; toggle microfono; pulsante fotocamera.
- **Accessibilità**: font **OpenDyslexic** attivabile dalle impostazioni.
- **Licenza**: GNU GPL-3.0-or-later, con `LICENSE` e `THIRD_PARTY_NOTICES.md`.

### Miglioramenti

- **Dettatura più veloce**: worker persistente, cache di modelli tinyASR/Whisper, thread multipli; dettatura PCM diretta; Whisper passato da `small` a `base-q5_1` (~9–10 s per audio breve invece di ~47 s).
- **Indicizzazione più rapida e pulita**: scansione ricorsiva delle cartelle scelte, deduplicazione dei file, limite di sicurezza a 800 file, log accurate.
- **Ricerca più pertinente**: centratura dei vettori (mean-centering), soglia semantica, filtro stopword, corrispondenza lessicale su parole intere, sinonimi italiani per etichette visive.
- **Layout**: riserva inferiore su tutte le pagine per non coprire mai il selettore; nessuna sovrapposizione con i pallini/quadrante.
- **Ink Paper**: palette grigio evidenti per post-it/audio, bordi visibili, texture carta, icone barra di sistema scure, campo post-it con bordo completo.
- **Blocco click-through**: le finestre modali (impostazioni, editor, conferme, ricerca) bloccano i tocchi sulla pagina sottostante.
- **Wallpaper**: sfondi tematici con testo `reverseloop-dev`.

### Correzioni

- Rimossa la scritta `by tuxlab.site` sopra il selettore pagine.
- Risolte sovrapposizioni di contenuti e scroll con il selettore pagine in Cerca/Risorse/Note.
- Rimossa la scritta temporanea sopra i pulsanti microfono/fotocamera.
- Microfono: attiva/disattiva reale verificato; fotocamera: su Android 10+ apre il menu Privacy per il blocco quando l’app non è Device Owner/Profile Owner.
- Dettatura: premere Salva/Esci durante registrazione non cancella più la nota; testo accodato al completamento.
- Picker cartella personalizzata: al ritorno non si torna più in Home perdendo il dialogo Cerca.
- Ricerca: corretti falsi positivi semantici (es. `auto` non restituisce più farmacia/bollette non pertinenti); `auto che corre` trova l’auto.
- Icona colore note audio sostituita con tavolozza da pittore.
- Aggiunto spinner animato durante trascrizione/registrazione e anteprima risultato.
- Corretti i rientri grafici Ink Paper (bordi, contrasto, selettore).
- Rimossi Vosk e modelli vecchi; rimossi gli sfondi Acqua e Arcobaleno; aggiornati permessi, download con SHA-256 e avvio worker.
- Aggiunti anteprima risultati con pulsante “Apri cartella”, selezione cartelle personalizzate e guida integrata nella ricerca.

### Note

- Il blocco fotocamera diretto richiede H2O come Device Owner/Profile Owner; in caso contrario il pulsante apre il menu Privacy di Android.
- I modelli (embedding, Whisper) si scaricano al primo uso solo con connessione dati; foto e documenti non lasciano il dispositivo.
- La trascrizione audio è locale ma può contenere imprecisioni (modelli piccoli per telefono).
- TalkBack: eframe con `NativeActivity` non espone AccessKit su Android; l’accessibilità agisce su font OpenDyslexic.
