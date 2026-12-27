# H2O Launcher

<p align="center">
  <img src="logo.jpeg" width="180" alt="Logo H2O Launcher">
</p>

<p align="center">
  <a href="https://github.com/reverseloop-dev/H2Olauncher/releases/tag/v1.0"><img src="https://img.shields.io/badge/release-v1.0-blue" alt="Release v1.0"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-GPL--3.0--or--later-green" alt="Licenza GPL-3.0-or-later"></a>
  <img src="https://img.shields.io/badge/Android-8.0%2B%20(API%2026)-3ddc84" alt="Android 8.0+ (API 26)">
</p>

**H2O Launcher** è un launcher Android nativo scritto in **Rust** (`eframe`/`egui` + `NativeActivity`), con un bridge JNI minimo in Kotlin per le API di sistema. È un progetto personale gratuito e portato avanti con priorità: un launcher veloce, leggibile, con supporto al font **OpenDyslexic** e capace di **cercare davvero** tra foto e documenti del telefono, anche offline.

> **Stato 1.0** — prima versione pubblica completa. Il progetto è in evoluzione: la grafica è volutamente essenziale/spartana e possono esserci bug residui. La ricerca semantica e visiva continua a essere migliorata e testata.
>
> **Futuro**: quando il linguaggio [Blood](https://github.com/anomalyco/blood) sarà maturo e affidabile, è prevista la riscrittura di H2O in Blood.

<p align="center">
  <img src="docs/screenshots/themes.png" width="100%" alt="Temi di H2O Launcher: Default, Rosso, Blu, Verde e Ink Paper">
</p>
<p align="center"><em>Cinque temi coordinati: Default, Rosso, Blu, Verde e Ink Paper. Nei temi a colori il quadrante segue la tinta; Ink Paper resta in scala di grigi.</em></p>

---

## Caratteristiche principali

- **6 pagine**: Home/Preferiti, Usate spesso, Cartelle/Tutte le app, Note, Risorse, Cerca.
- **Impostazioni per pagina**: ogni pagina ha il proprio ingranaggio in alto a destra con **solo** le opzioni di quella pagina. Impostazioni globali e Accessibilità sono solo su Home; Cerca ha le proprie opzioni.
- **Ricerca semantica e visiva locale**:
  - modello visivo **ML Kit** on-device per oggetti/scene nelle foto e OCR del testo;
  - modello semantico **multilingual-e5-small** per documenti e testo, ibridato con ricerca lessicale;
  - risultati per pertinenza, miniature, **anteprima al tocco** e pulsante **Apri cartella**;
  - cartelle selezionabili (DCIM, Pictures, Documents, Download, WhatsApp, Telegram o personalizzata) e guida **?** integrata.
- **Note**:
  - **post-it** con 4 colori, data, modifica, anteprima e altezza massima 20 righe con scroll verticale;
  - **note audio** con 6 colori e icona **tavolozza da pittore**;
  - ordine sezioni configurabile: “Post-it prima” o “Note audio prima”;
  - dettatura e trascrizione **tinyASR** (offline, predefinito, con anteprima live durante la dettatura) o **Whisper locale** (per termini medici, tecnici, astronomici e vocabolario specialistico);
  - spinner animato e blocco di chiusura durante registrazione/trascrizione per non perdere il testo.
- **Temi e sfondi**: Default, Rosso, Blu, Verde, **Ink Paper** (carta e inchiostro con scala di grigi leggibile); sfondi Mare, Spiaggia, Tramonto, Rosso, Blu, Verde e due Ink Paper (con testo `reverseloop-dev`).
- **Selettore pagine a quadrante**: disco in basso al centro, stile orologio antico, con animazione sincronizzata allo swipe (vedi [Temi, sfondi e selettore pagine](#temi-sfondi-e-selettore-pagine)).
- **Risorse**: monitoraggio CPU, RAM, spazio, batteria, traffico di rete e grafici; toggle microfono; accesso al menu Privacy per il blocco fotocamera.
- **Accessibilità**: font **OpenDyslexic** attivabile dalle impostazioni.
- **Licenza** GNU GPL-3.0-or-later — vedi [LICENSE](LICENSE) e [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).

---

---|---|
| Sistema | Android 8.0 o successivo (API 26) |
| ABI | `arm64-v8a` e `x86_64` (APK universale) |
| Launcher predefinito | Impostazioni Android → App → App predefinite → Home → H2O Launcher (il percorso può variare con il produttore) |

Al primo uso dei servizi che lo richiedono concedi i permessi: microfono (dettatura/note audio), Accesso a tutti i file (cartelle Cerca), Accesso utilizzo (nomi app in Risorse). I modelli embedding/Whisper vengono scaricati al primo utilizzo (serve connessione).

---

## Screenshot

### Home e Risorse

<p align="center">
  <img src="docs/screenshots/home-default.png" width="300" alt="Home tema Default con sfondo Mare">
  &nbsp;&nbsp;
  <img src="docs/screenshots/resources.png" width="300" alt="Pagina Risorse con grafici CPU, RAM, batteria e rete">
</p>
<p align="center"><em>A sinistra: Home in tema Default con sfondo Mare. A destra: Risorse con monitoraggio in tempo reale e grafici.</em></p>

<p align="center">
  <img src="docs/screenshots/home-red.png" width="220" alt="Home tema Rosso">
  <img src="docs/screenshots/home-blue.png" width="220" alt="Home tema Blu">
  <img src="docs/screenshots/home-green.png" width="220" alt="Home tema Verde">
</p>
<p align="center"><em>I tre temi a colori con sfondo dedicato: Rosso, Blu e Verde.</em></p>

### Note, post-it e note audio

<p align="center">
  <img src="docs/screenshots/notes-postit.png" width="300" alt="Note con post-it colorati">
  &nbsp;&nbsp;
  <img src="docs/screenshots/notes-audio.png" width="300" alt="Note audio con 6 colori e icone tavolozza">
</p>
<p align="center"><em>Post-it in 4 colori e note audio in 6 colori con icona tavolozza da pittore.</em></p>

<p align="center">
  <img src="docs/screenshots/note-editor.png" width="300" alt="Editor nuovo post-it con colori e dettatura">
  &nbsp;&nbsp;
  <img src="docs/screenshots/settings-notes.png" width="300" alt="Impostazioni Note: tinyASR, Whisper e ordine sezioni">
</p>
<p align="center"><em>Editor post-it con colori e Dettatura; impostazioni Note con motore di trascrizione e ordine sezioni.</em></p>

### Ricerca locale: foto, documenti, cartelle e anteprima

<p align="center">
  <img src="docs/screenshots/search-results.png" width="300" alt="Risultati ricerca auto: foto e SMS bollo">
  &nbsp;&nbsp;
  <img src="docs/screenshots/search-preview.png" width="300" alt="Anteprima risultato foto con pulsante Apri cartella">
</p>
<p align="center"><em>Query <code>auto</code>: la foto dell'auto (modello visivo) e l'SMS del bollo (ricerca semantica). Al tocco si apre l'Anteprima con <strong>Apri cartella</strong>.</em></p>

<p align="center">
  <img src="docs/screenshots/search-options.png" width="300" alt="Impostazioni ricerca con scelta cartelle">
  &nbsp;&nbsp;
  <img src="docs/screenshots/search-help.png" width="300" alt="Guida Come funziona la ricerca">
</p>
<p align="center"><em>Selezione cartelle in Ricerca locale e guida integrata <strong>?</strong> con spiegazione ed esempi.</em></p>

### Ink Paper

<p align="center">
  <img src="docs/screenshots/home-ink.png" width="300" alt="Home tema Ink Paper">
</p>
<p align="center"><em>Ink Paper: carta, inchiostro, scala di grigi e bordi visibili; selettore pagine e colori seguono la modalità tema.</em></p>

---

## Installazione

Scarica l'APK della versione **1.0** dalla pagina [GitHub Releases](https://github.com/reverseloop-dev/H2Olauncher/releases/tag/v1.0):

```bash
# esempio con adb
adb install -r h2o-launcher-1.0-universal.apk
```

| Requisito | Valore |
|---

## Pagine e impostazioni

1. **Home / Preferiti** — orologio e data fissi, fino a 8 app preferite in griglia 4×2. Ingranaggio in alto a destra con impostazioni globali: **Generali** (pagina iniziale), **Tema**, **Preferiti**, **Orologio**, **Sfondo**, **Accessibilità** (OpenDyslexic).
2. **Usate spesso** — app ordinate per uso, cartelle personalizzate, rinomina/elimina, pannello cartella. Ingranaggio con solo le opzioni di questa pagina.
3. **Cartelle / Tutte le app** — griglia alfabetica A–Z apribile e vista “Tutte le app” continua, con cartelle per lettera. Ingranaggio con opzioni griglia/colonne.
4. **Note** — post-it e note audio, dettatura, trascrizione, colori, ordine sezioni. Ingranaggio con solo le opzioni Note.
5. **Risorse** — monitoraggio in tempo reale: CPU, RAM, spazio, batteria, grafici e traffico rete; pulsanti **MICROFONO MUTO/ATTIVO** e **FOTOCAMERA (ATTIVA/BLOCCATA)**.
6. **Cerca** — ricerca locale semantica/visiva, anteprima risultati, scelta cartelle; pulsanti **?** (guida) e ingranaggio (opzioni ricerca).

Ogni menu impostazioni termina con la firma centrata `written by reverseloop-dev`.

---

## Ricerca semantica e visiva

La ricerca di H2O è **locale**: foto e documenti restano sul dispositivo e non vengono caricati online. Solo il download iniziale del modello semantico richiede connessione dati.

### Come funziona

- **Foto e immagini — modello visivo locale (ML Kit)**\
  Ogni foto viene analizzata con etichettatura di oggetti/scene e OCR del testo presente. Le etichette visive vengono arricchite con termini italiani per migliorare la ricerca.\
  **Esempio foto**: cerchi `auto` oppure `auto che corre` e compare la foto dell'auto anche se non contiene testo; se nella foto c'è un cartello con scritto `officina`, la trovi anche cercando `officina`.
- **Documenti e testi — modello semantico multilingue**\
  I documenti vengono trasformati in vettori con `multilingual-e5-small` (embedding 384d, quantizzato ONNX) e confrontati per significato; la ricerca combina similarità semantica e corrispondenza lessicale, con soglia di pertinenza, stopword e sinonimi.\
  **Esempio documento**: cerchi `bolletta luce` e compare una fattura che parla di “energia elettrica” anche se non usa quelle parole; cerchi `farmacia` e trovi la ricevuta della farmacia; cerchi `contratto affitto` e trovi contratto e chat pertinenti.
- **Risultati**: ordinati per punteggio di pertinenza; le foto mostrano una miniatura, i documenti un estratto. Toccando un risultato si apre l'**Anteprima** (foto grande o testo) con il pulsante **Apri cartella** che apre il file manager del telefono nella cartella del file.

### Cartelle e formati

Dall'ingranaggio di **Cerca** puoi selezionare:

- **DCIM (foto)**
- **Pictures (immagini)**
- **Documents (documenti)**
- **Download**
- **WhatsApp (foto e documenti)**
- **Telegram (foto e documenti)**
- **Scegli cartella…** per una cartella personalizzata (picker Android)
- la cartella H2O `externalFilesDir/search/docs` è sempre inclusa

Per le cartelle condivise serve **Accesso a tutti i file** (pulsante *Abilita accesso file* nella finestra). Dopo la scelta premi **Indicizza ora**. Limite di sicurezza: 800 file per indicizzazione.\
**Formati supportati**: `jpg`, `jpeg`, `png`, `webp`, `pdf`, `txt`, `md`, `eml`, `json`, `csv`, `html`, `htm`, `log`.

**Modelli e librerie**: [intfloat/multilingual-e5-small](https://huggingface.co/intfloat/multilingual-e5-small) · [Xenova/multilingual-e5-small](https://huggingface.co/Xenova/multilingual-e5-small) · [fastembed-rs](https://github.com/Anush008/fastembed-rs) · [ML Kit Image Labeling](https://developers.google.com/ml-kit/vision/image-labeling/android) · [ML Kit Text Recognition](https://developers.google.com/ml-kit/vision/text-recognition/v2/android).

---

## Dettatura e trascrizione

La dettatura è disponibile nell'editor post-it (nuovo o modifica) e la trascrizione nelle note audio. Il motore si sceglie in **Note → ingranaggio**:

| Motore | Predefinito | Download | Note |
|---|---|---|---|
| **tinyASR** | Sì | Incluso nell'APK (modello Telegram `en-es-it-pt`) | Offline, veloce, **anteprima live** durante la dettatura; adatto all'uso quotidiano |
| **Whisper locale** | No | `ggml-base-q5_1` (~60 MB) al primo uso | Locale via `whisper.cpp`/`whisper-rs`; richiede connessione la prima volta; utile per termini medici, tecnici, astronomici e vocabolario specialistico |

- **tinyASR**: modello Telegram multilingue it/en/es/pt, GPL-3.0-or-later. Riferimenti: [GitHub tinyASR](https://github.com/dkaraush/tinyasr), [TelegramMessenger/TinyASR su Hugging Face](https://huggingface.co/TelegramMessenger/TinyASR), [benchmark tinyASR](https://dkaraush.github.io/tinyasr/benchmark.html).
- **Whisper**: [openai/whisper](https://github.com/openai/whisper), [ggml-org/whisper.cpp](https://github.com/ggml-org/whisper.cpp), [modelli ggml su Hugging Face](https://huggingface.co/ggerganov/whisper.cpp). Modello `ggml-base-q5_1.bin` (MIT), scaricato con verifica SHA-256.
- **Velocità**: modelli tenuti in cache da un worker persistente con più thread; tinyASR trascrive in streaming mentre parli, Whisper base trascrive un audio breve in circa 9–10 secondi. Spinner animato e blocco di chiusura durante l'elaborazione.
- La dettatura viene aggiunta al post-it al termine; le note audio possono essere trascritte in post-it conservando l'audio.

---

## Temi, sfondi e selettore pagine

- **Temi**: Default, Rosso, Blu, Verde, **Ink Paper**. Nei temi a colori il quadrante segue la tinta; Ink Paper usa carta/inchiostro con scala di grigi leggibile.
- **Sfondi inclusi**: Mare, Spiaggia, Tramonto, Rosso, Blu, Verde, Ink Paper 1, Ink Paper 2 (testo `reverseloop-dev`).
- **Selettore pagine**: quadrante circolare in basso al centro, stile orologio antico, con numero pagina scorrevole sincronizzato allo swipe — il numero entra da destra quando avanzi, da sinistra quando torni indietro — e lancetta rotante; i tocchi sul bordo permettono di saltare alla pagina.

---

## Risorse, privacy e fotocamera

- **Risorse** mostra CPU, RAM, spazio, batteria, traffico rete e grafici in tempo reale; l'accesso utilizzo (se concesso) permette di vedere i nomi delle app in uso.
- **Microfono**: il pulsante attiva/disattiva il mute di sistema (`AudioManager.isMicrophoneMute`); stato riflesso dall'etichetta.
- **Fotocamera**: su Android 10+ un'app normale non può bloccare direttamente la fotocamera di sistema. Se H2O **non** è Device Owner/Profile Owner, il pulsante **FOTOCAMERA** apre il **menu Privacy di Android** (“Accesso alla fotocamera”), dove l'utente può disattivare l'accesso. Se H2O è Device Owner/Profile Owner, il pulsante attiva/disattiva direttamente il blocco.
- **Permessi** (da `AndroidManifest.xml`): `QUERY_ALL_PACKAGES` (elenco app), `INTERNET` (download iniziale modelli), `RECORD_AUDIO` e `MODIFY_AUDIO_SETTINGS` (dettatura, note audio, mute), `PACKAGE_USAGE_STATS` (app frequenti/nomi in Risorse), `MANAGE_EXTERNAL_STORAGE` (cartelle scelte in Cerca, Android 11+), `READ_EXTERNAL_STORAGE` (maxSdk 32, Android ≤12), `MANAGE_DEVICE_POLICY_CAMERA` e `MANAGE_DEVICE_POLICY_ACROSS_USERS` (blocco fotocamera come Device Owner).
- **Nessun contenuto** di foto/documenti viene caricato online; gli embedding e le trascrizioni avvengono sul dispositivo.

---

## FAQ

**La ricerca funziona offline?**\
Sì: foto e documenti vengono indicizzati e cercati sul dispositivo. Solo il primo download dei modelli (embedding semantico, e Whisper se scelto) richiede connessione.

**Perché il pulsante FOTOCAMERA apre il menu Privacy invece di bloccare subito?**\
Perché su Android 10+ un'app normale non può disattivare direttamente la fotocamera di sistema. Se H2O non è Device Owner/Profile Owner, apre il menu Privacy di Android dove puoi disattivarne l'accesso; con H2O Device Owner/Profile Owner il blocco è diretto.

**TalkBack è supportato?**\
No: eframe con `NativeActivity` non espone AccessKit su Android. L'accessibilità di H2O agisce sul font OpenDyslexic (e sulla leggibilità generale dell'interfaccia).

**Perché la licenza è GPL-3.0-or-later?**\
Per compatibilità con tinyASR (GPL-3.0-or-later). I sorgenti dell'opera derivata devono restare disponibili con la stessa licenza.

**Quanto sono precise dettatura e ricerca?**\
Sono modelli locali leggeri: possono sbagliare alcune parole o non riconoscere contenuti molto diversi dal linguaggio naturale; la ricerca è in miglioramento continuo. L'indicizzazione si ferma a 800 file per volta.

---

## Build dal sorgente

Prerequisiti:

- JDK 21
- Android SDK: platform 35, build-tools 35.0.0, NDK 27.2.12479018
- Rust con target Android (`arm64-v8a`, `x86_64`) e `cargo-ndk`
- CMake 3.x (pacchetto di sistema o portable in `target/cmake/*/bin/cmake`, rilevato dallo script)

```bash
export H2O_STORE_PASSWORD='...'
export ANDROID_HOME=$HOME/android-sdk
export ANDROID_NDK_HOME=$ANDROID_HOME/ndk/27.2.12479018
./scripts/build-android.sh
# -> dist/h2o-launcher-1.0-universal.apk
```

Per whisper-rs lo script esporta `WHISPER_DONT_GENERATE_BINDINGS=1` e usa un wrapper CMake toolchain Android per ABI (`ANDROID_ABI`, `ANDROID_PLATFORM=android-26`). La password del keystore non è nel progetto: variabili opzionali `H2O_KEYSTORE`, `H2O_KEY_ALIAS`, `H2O_KEY_PASSWORD`.

---

## Changelog

Tutti i cambiamenti, i miglioramenti e i bug corretti della prima versione pubblica sono in **[CHANGELOG.md](CHANGELOG.md)**.

---

## Licenza e crediti

H2O Launcher è distribuito secondo **GNU General Public License v3.0 o successiva** (GPL-3.0-or-later), per compatibilità con tinyASR (GPL-3.0-or-later). Testo in [LICENSE](LICENSE); attribuzioni in [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md). I sorgenti dell'opera derivata devono restare disponibili con la stessa licenza.

- tinyASR (GPL-3.0-or-later) · Whisper / whisper.cpp (MIT) · fastembed-rs (Apache-2.0) · multilingual-e5-small (MIT) · ML Kit (Google APIs Terms) · OpenDyslexic (SIL OFL 1.1).
- Sviluppo e design: **reverseloop-dev** — `written by reverseloop-dev`.
- Bug e idee: [GitHub Issues](https://github.com/reverseloop-dev/H2Olauncher/issues).
