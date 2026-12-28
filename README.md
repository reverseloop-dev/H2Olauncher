<h1 align="center">Privacy by Design - local-first <br>Accessibility by Design - cognitive-friendly.</h1>
<p align="center"><em>Post-it, trascrizione audio e ricerca visiva/semantica su modelli locali, zero cloud.</em></p>

<p align="center">
  <img src="logo.jpeg" alt="H2O Launcher — Semplice, veloce, minimalista" width="360">
</p>
<p align="center">
  <a href="https://github.com/reverseloop-dev"><img src="logo-rl-dev.png" alt="reverseloop-dev — github.com/reverseloop-dev" width="300"></a>
</p>

# H2O Launcher

**Android 8.0 o successivo (API 26)** · APK universale per **`arm64-v8a` e `x86_64`** · [Release v1.1](https://github.com/reverseloop-dev/H2Olauncher/releases/tag/v1.1) · [Repository GitHub](https://github.com/reverseloop-dev/H2Olauncher/tree/main)

**H2O Launcher** è un launcher Android gratuito e open source creato da **reverseloop-dev**, progettato con **Material Design 3**. Mette al primo posto **privacy, velocità e pieno controllo** del telefono.

Nasce da un'esigenza personale: trascrivere post-it, note e note audio senza installare app di terze parti che potessero inviare quei contenuti all'esterno. Per questo H2O integra modelli che lavorano **direttamente sul dispositivo**: la trascrizione vocale e la ricerca semantica non richiedono servizi cloud, e la connessione serve solo al download iniziale dei modelli.

Data e ora non sono widget separati: sono **integrati nel launcher** e fanno parte della Home, così orologio, data, tema e sfondo restano un tutt'uno e non serve aggiungere, spostare o gestire widget inutili.

## Punti di forza

- **Privacy locale**: foto, documenti, embedding, post-it e trascrizioni restano sul telefono. Nessun invio a servizi esterni.

> [!IMPORTANT]
> **Oltre a post-it e note audio, questi tre sono il TOP di H2O.**
>
> - **Trascrizione vocale con tinyASR di Telegram**: H2O usa **tinyASR**, il modello ASR di Telegram, per la dettatura e la trascrizione delle note audio in italiano, inglese, spagnolo e portoghese. È il predefinito, funziona offline e offre l'anteprima live durante la dettatura.  
>   [GitHub dkaraush/tinyasr](https://github.com/dkaraush/tinyasr) · [Hugging Face](https://huggingface.co/TelegramMessenger/TinyASR) · [benchmark](https://dkaraush.github.io/tinyasr/benchmark.html). In alternativa è disponibile **Whisper locale** per termini medici, tecnici, astronomici e vocabolario specialistico.
> - **Ricerca semantica locale**: H2O usa il modello **multilingual-e5-small** (ONNX int8) tramite [fastembed-rs](https://github.com/Anush008/fastembed-rs) per la ricerca ibrida semantica + lessicale di documenti, email (`.eml`), testi/esportazioni di chat, post-it e trascrizioni di note audio.  
>   [Hugging Face `intfloat/multilingual-e5-small`](https://huggingface.co/intfloat/multilingual-e5-small) · [versione Xenova](https://huggingface.co/Xenova/multilingual-e5-small).
> - **Ricerca visiva e OCR on-device**: le foto vengono indicizzate con etichette visive e OCR di [ML Kit](https://developers.google.com/ml-kit/vision/image-labeling/android) senza caricarle online.

- **Ricerca in post-it e note audio**: la ricerca include il testo dei post-it e le trascrizioni delle note audio. I risultati sono **colorati per categoria** — giallo per i post-it, blu per le note audio — e toccandoli si apre direttamente la nota originale.
- **Preferiti e ordine delle note**: ogni post-it e nota audio ha una **stellina** accanto al cestino per aggiungerlo ai preferiti; i preferiti restano in cima alla rispettiva lista, gli altri sono ordinati dal più recente al più vecchio per data di creazione.
- **Data e ora integrate, non widget**: orologio e data fanno parte del launcher e della Home, coordinati con tema e sfondo; nessun widget separato da aggiungere o gestire.
- **Leggero, veloce, reattivo**: interfaccia nativa in Rust (`eframe`/`egui`), avvio rapido, ricerca ibrida semantica + lessicale e trascrizione con modelli in cache e worker persistente.
- **Molte funzioni, pieno controllo**: sei pagine (Home/Preferiti, Usate spesso, Cartelle, Note, Risorse, Cerca), temi e sfondi, monitoraggio CPU/RAM/batteria/rete, blocco microfono e fotocamera, font OpenDyslexic.

**L'obiettivo** è una ricerca semantica completa dei file del telefono — foto, documenti, email, chat, post-it e note audio — con modelli locali. **tinyASR** e il modello semantico locale sono il pezzo forte del launcher: H2O vuole restare leggero, veloce, reattivo e accessibile, con molte funzionalità e il pieno controllo dei propri dati.

La versione **1.1** include **temi, note con dettatura e trascrizione, e ricerca semantica e visiva locale.** Il progetto è in evoluzione; possono restare bug e la ricerca continua a essere migliorata.

| Requisito | Valore |
|---|---|
| Sistema | Android 8.0 o successivo (API 26) |
| ABI | `arm64-v8a` e `x86_64` (APK universale) |
| Licenza | GNU GPL-3.0-or-later |

## Home, temi e navigazione

Scegli tra Default, Rosso, Blu, Verde e Ink Paper. I temi a colori coordinano quadrante e data; Ink Paper usa carta, inchiostro e una scala di grigi. La Home ospita fino a 8 preferiti. Il selettore circolare in basso consente di passare tra le sei pagine con un tocco o uno swipe. **Data e ora non sono widget separati**: sono integrati nella Home e coordinati con tema e sfondo, per un tutt'uno senza widget da aggiungere o gestire.

<p align="center">
  <img src="docs/screenshots/home-default.webp" width="160" alt="Home Default con sfondo Mare">
  <img src="docs/screenshots/home-red.webp" width="160" alt="Home con tema Rosso">
  <img src="docs/screenshots/home-blue.webp" width="160" alt="Home con tema Blu">
  <img src="docs/screenshots/home-green.webp" width="160" alt="Home con tema Verde">
  <img src="docs/screenshots/home-ink.webp" width="160" alt="Home con tema Ink Paper">
</p>
<p align="center"><em>Home nei cinque temi: Default, Rosso, Blu, Verde e Ink Paper. I temi a colori coordinano quadrante e data; gli sfondi ridisegnati mostrano in trasparenza il watermark <code>reverseloop-dev</code>.</em></p>

La pagina **Risorse** visualizza CPU, RAM, spazio, batteria e traffico di rete con grafici. La pagina **Cartelle** organizza le app per lettera; le cartelle-lettera si aprono e si richiudono con un conto alla rovescia.

<p align="center"><img src="docs/screenshots/resources.gif" width="300" alt="Grafici animati di CPU, RAM, batteria e rete; GIF in loop di 30 secondi"></p>
<p align="center"><em>Monitoraggio delle risorse (GIF animata in loop) — 30 secondi.</em></p>

<p align="center"><img src="docs/screenshots/lettere.gif" width="300" alt="Apertura e chiusura delle cartelle-lettera; GIF in loop di 15 secondi"></p>
<p align="center"><em>Cartelle-lettera e conto alla rovescia per la chiusura (GIF animata in loop) — 15 secondi.</em></p>

## Note, post-it e note audio

La pagina Note combina appunti rapidi e registrazioni. Puoi scegliere l’ordine delle sezioni: **“Post-it prima”** o **“Note audio prima”**. Le note audio possono essere trascritte in un post-it conservando la registrazione. Ogni post-it e nota audio ha una **stellina** accanto al cestino per aggiungerlo ai preferiti: i preferiti restano in cima alla rispettiva lista, gli altri sono ordinati dal più recente al più vecchio per data di creazione. La ricerca include post-it e trascrizioni delle note audio e mostra i risultati colorati per categoria.

- **post-it** con 4 colori, data, modifica, anteprima e altezza massima 20 righe con scroll verticale;
- **note audio** con 6 colori e icona **tavolozza da pittore**;
- **preferiti** con stellina accanto al cestino: preferiti in cima, poi dal più recente al più vecchio;
- **ricerca** in post-it e trascrizioni delle note audio, con risultati colorati per categoria e apertura della nota originale;
- **ordine sezioni** configurabile: “Post-it prima” o “Note audio prima”;
- **dettatura e trascrizione** tinyASR (offline, predefinito, con anteprima live durante la dettatura) o Whisper locale (per termini medici, tecnici, astronomici e vocabolario specialistico).

<p align="center">
  <img src="docs/screenshots/notes-postit.webp" width="240" alt="Quattro post-it colorati con testi diversi">
  <img src="docs/screenshots/notes-audio.webp" width="240" alt="Note audio colorate con icona tavolozza e anteprima dei post-it">
  <img src="docs/screenshots/audio-colors.webp" width="240" alt="Dialogo Colore nota audio con i sei colori disponibili">
</p>
<p align="center"><em>A sinistra: quattro post-it colorati, ognuno con un testo diverso. Al centro: note audio colorate con l’icona tavolozza. A destra: la tavolozza completa con i 6 colori per le note audio.</em></p>

<p align="center">
  <img src="docs/screenshots/note-editor.webp" width="260" alt="Editor del post-it con scelta colore e dettatura">
  <img src="docs/screenshots/settings-notes.webp" width="260" alt="Impostazioni Note con descrizioni di tinyASR, Whisper e ordine delle sezioni">
</p>
<p align="center"><em>Editor del post-it e menu delle impostazioni Note con le descrizioni delle opzioni di dettatura, trascrizione e ordine sezioni.</em></p>

<p align="center">
  <img src="docs/screenshots/postit.gif" width="220" alt="Creazione di un post-it colorato; GIF animata in loop">
  <img src="docs/screenshots/audio.gif" width="220" alt="Creazione di una nota audio; GIF animata in loop">
  <img src="docs/screenshots/trascrizione.gif" width="220" alt="Trascrizione di una nota audio in un post-it; GIF animata in loop">
</p>
<p align="center"><em>Creazione di un post-it, registrazione di una nota audio e trascrizione in un post-it (GIF animate in loop).</em></p>

## Impostazioni

Le impostazioni sono organizzate in **schede per pagina** e mostrano descrizioni accanto alle opzioni. Dalla Home trovi le scelte generali, tema, preferiti, orologio, sfondo e accessibilità; le pagine Note e Cerca hanno opzioni dedicate. Nell’intestazione, **?** apre la guida e **X** chiude il pannello; in fondo compare la firma `written by reverseloop-dev`.

<p align="center">
  <img src="docs/screenshots/settings-main.webp" width="280" alt="Impostazioni principali con opzioni e descrizioni">
  <img src="docs/screenshots/settings-theme.webp" width="280" alt="Impostazioni per la scelta del tema">
</p>
<p align="center">
  <img src="docs/screenshots/settings-background.webp" width="280" alt="Impostazioni per la scelta dello sfondo e dell’opacità">
  <img src="docs/screenshots/info.webp" width="280" alt="Finestra Informazioni su H2O con funzioni principali e contatti">
</p>
<p align="center"><em>Impostazioni principali, tema, sfondo e finestra Informazioni; ogni schermata spiega le opzioni disponibili. Il menu Note con le descrizioni è mostrato nella sezione precedente.</em></p>

## Cerca foto, documenti, post-it e note audio

La ricerca è **locale e privata**: foto, documenti, post-it e trascrizioni delle note audio vengono analizzati e cercati sul dispositivo, non caricati online. Una ricerca può trovare immagini tramite etichette visive e testo OCR, e documenti, post-it e note audio tramite significato e corrispondenze lessicali.

### Indicizzazione automatica incrementale

- **Selezione cartelle** — quando selezioni o aggiungi una cartella, H2O avvia subito l’**indicizzazione totale** delle sorgenti attive; se cambi selezione, la rifà.
- **Aggiunte successive** — finché la cartella resta selezionata, H2O controlla automaticamente le novità e indicizza solo i file nuovi o modificati, rimuovendo quelli cancellati. Non serve premere nulla.
- **Prima di ogni ricerca** — quando una cartella esterna è selezionata e l’accesso ai file è concesso, H2O esegue un rapido controllo incrementale, così una foto appena scattata è ricercabile subito.
- **Controllo automatico** — con una cartella esterna selezionata e accessibile, oltre al controllo prima della ricerca H2O verifica le novità all’avvio e periodicamente ogni 20 secondi.
- **Forza indicizzazione ora** — il pulsante ricrea da zero l’indice di tutte le cartelle selezionate, utile come fallback manuale.
- **Velocità** — i file invariati riusano etichette, OCR, testo e embedding già calcolati; il modello non viene caricato se non ci sono file nuovi o modificati.

> [!IMPORTANT]
> **La ricerca di H2O sfrutta due modelli locali complementari: uno visivo e uno semantico.**
>
> - **Modello visivo on-device (ML Kit)**: per le foto riconosce oggetti e scene (etichette `Vehicle`/`Car`, ecc.) e legge il testo con OCR, arricchendo i risultati in italiano.
> - **Modello semantico locale (`multilingual-e5-small`) + ricerca lessicale**: per documenti, testi, post-it e trascrizioni cerca per significato, non solo per parole esatte.
>
> Per esempio, la query **`auto`** restituisce due risultati distinti:
>
> - **`foto_1`** → la foto di un’auto rossa trovata dal modello visivo on-device tramite etichette/scene ML Kit (`Vehicle`/`Car`) e arricchimento in italiano;
> - **`sms_export`** → un messaggio di testo che ricorda “domani scade il bollo auto…” trovato con ricerca semantica e lessicale.
>
> Sono due fonti diverse che corrispondono a “auto”: **la foto non raffigura un bollo auto**. Altri esempi: **`auto che corre`** per una foto; **`farmacia`**, **`bolletta luce`** e **`contratto affitto`** per documenti e testi.

I risultati sono **colorati per categoria**: **giallo per i post-it**, **blu per le note audio**; foto e documenti mantengono la scheda del tema. Toccando un risultato **post-it** si apre direttamente il post-it originale; toccando un risultato **nota audio** si apre la nota audio originale. Per foto e documenti si apre l’anteprima con **Apri cartella**.

I risultati mostrano una miniatura o un estratto; per foto e documenti, toccandoli si apre l’anteprima, da cui puoi usare **Apri cartella**. In Cerca puoi selezionare le cartelle da indicizzare e consultare la guida **?**.

<p align="center">
  <img src="docs/screenshots/search-results.webp" width="280" alt="Risultati della ricerca auto: foto_1 dell’auto rossa e sms_export sul bollo">
  <img src="docs/screenshots/search-preview.webp" width="280" alt="Anteprima di un risultato fotografico con pulsante Apri cartella">
</p>
<p align="center"><em>Risultati distinti per immagini e testi, con anteprima e accesso alla cartella.</em></p>

<p align="center">
  <img src="docs/screenshots/search-options.webp" width="280" alt="Opzioni di ricerca con selezione delle cartelle">
  <img src="docs/screenshots/search-help.webp" width="280" alt="Guida integrata che spiega come funziona la ricerca">
</p>
<p align="center"><em>Scelta delle cartelle e guida integrata alla ricerca.</em></p>

## Temi, sfondi e accessibilità

Oltre ai cinque temi, puoi scegliere sfondi inclusi — Mare, Spiaggia, Tramonto, Rosso, Blu, Verde e due varianti Ink Paper — oppure un’immagine, lo sfondo di sistema o un colore. Il tema applica uno sfondo coordinato, ma puoi sostituirlo. L’opacità predefinita è **75%**; la migrazione dalle versioni precedenti converte una sola volta il vecchio **100% in 50%**. Puoi regolare l’opacità fino al **100%**. I cinque sfondi ridisegnati Rosso, Blu, Verde e Ink Paper 1/2 includono il watermark semitrasparente `reverseloop-dev`. Il font **OpenDyslexic** si attiva dalle impostazioni.

## Benchmark indicativo

Misure raccolte su **Redmi 9C M2006C3MG**, Android 13, **MediaTek Helio G35 (mt6765)**, circa **2,8 GB di RAM**, schermo **720 × 1600**. Sono indicative, non misure di laboratorio.

| Operazione | Tempo / carico | RAM PSS |
|---|---:|---:|
| Avvio a freddo | 0,25 s (`am start -W`, TotalTime 246 ms) | — |
| Home a riposo | CPU ~1,8% (10 s) | ~268 MB |
| Ricerca semantica `auto` (10 documenti di prova, 2 risultati) | ~6,5 s; CPU media ~133% multi-core, incluso il caricamento del modello | ~685 MB |
| Registrazione nota audio di 6 s | CPU ~7%; nota salvata in ~1 s | ~700 MB, modelli in cache |
| Trascrizione tinyASR di una nota audio di 8 s | ~1,2 s caricamento + ~1,2 s trascrizione (28 caratteri), 6 thread; totale ~2,4 s | — |

PSS comprende i modelli residenti in memoria; risultati e consumi possono variare in base al dispositivo e allo stato della cache.

<details>
<summary>Metodo di misurazione</summary>

Avvio misurato con `am start -W`; CPU letta da `/proc/<pid>/stat`, memoria da `dumpsys meminfo` e tempi delle operazioni dai log dell’app. I valori sono una fotografia di queste prove, non un benchmark controllato.

</details>

## Dettagli tecnici

<details>
<summary>Architettura e compilazione</summary>

H2O Launcher è un’app Android nativa con interfaccia Rust (`eframe`/`egui`), `NativeActivity` e un bridge JNI in Kotlin per le API di sistema.

Per installare la release **v1.1**, scarica l’APK universale `h2o-launcher-1.1-universal.apk` dalla [pagina GitHub Releases](https://github.com/reverseloop-dev/H2Olauncher/releases/tag/v1.1). Con ADB:

```bash
adb install -r h2o-launcher-1.1-universal.apk
```

Per impostarlo come launcher: **Impostazioni Android → App → App predefinite → Home → H2O Launcher**. Il percorso può variare in base al produttore.

Per compilare dal sorgente servono JDK 21, Android SDK (platform 35 e build-tools 35.0.0), NDK 27.2.12479018, Rust con target Android `arm64-v8a` e `x86_64`, `cargo-ndk` e CMake 3.x.

```bash
export H2O_STORE_PASSWORD='...'
export ANDROID_HOME=$HOME/android-sdk
export ANDROID_NDK_HOME=$ANDROID_HOME/ndk/27.2.12479018
./scripts/build-android.sh
# -> dist/h2o-launcher-1.1-universal.apk
```

Lo script configura la compilazione Android di whisper-rs. La password del keystore non è inclusa nel progetto; sono disponibili le variabili opzionali `H2O_KEYSTORE`, `H2O_KEY_ALIAS` e `H2O_KEY_PASSWORD`.

</details>

<details>
<summary>Modelli, librerie e licenze di terze parti</summary>

- Ricerca semantica: [multilingual-e5-small](https://huggingface.co/intfloat/multilingual-e5-small), disponibile anche tramite [Xenova](https://huggingface.co/Xenova/multilingual-e5-small), e [fastembed-rs](https://github.com/Anush008/fastembed-rs).
- Ricerca visiva e OCR: [ML Kit Image Labeling](https://developers.google.com/ml-kit/vision/image-labeling/android) e [ML Kit Text Recognition](https://developers.google.com/ml-kit/vision/text-recognition/v2/android).
- tinyASR: modello Telegram multilingue italiano, inglese, spagnolo e portoghese; [GitHub](https://github.com/dkaraush/tinyasr), [Hugging Face](https://huggingface.co/TelegramMessenger/TinyASR), [benchmark del modello](https://dkaraush.github.io/tinyasr/benchmark.html). Licenza GPL-3.0-or-later.
- Whisper locale: [Whisper](https://github.com/openai/whisper), [whisper.cpp](https://github.com/ggml-org/whisper.cpp) e [modelli ggml](https://huggingface.co/ggerganov/whisper.cpp). H2O usa `ggml-base-q5_1.bin` (MIT), scaricato con verifica SHA-256; il primo download richiede una connessione.
- Altre attribuzioni e licenze sono elencate in [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).

</details>

<details>
<summary>Permessi e privacy</summary>

Al primo uso, alcune funzioni richiedono permessi o accessi di sistema: microfono per dettatura e note audio; accesso ai file per scegliere cartelle di ricerca; accesso ai dati di utilizzo per mostrare i nomi delle app in Risorse.

I permessi dichiarati comprendono `QUERY_ALL_PACKAGES` (elenco app), `INTERNET` (download iniziale dei modelli), `RECORD_AUDIO` e `MODIFY_AUDIO_SETTINGS` (audio e mute), `PACKAGE_USAGE_STATS` (app frequenti e nomi in Risorse), `MANAGE_EXTERNAL_STORAGE` (cartelle di ricerca su Android 11+), `READ_EXTERNAL_STORAGE` (fino ad Android 12) e `MANAGE_DEVICE_POLICY_CAMERA`/`MANAGE_DEVICE_POLICY_ACROSS_USERS` (blocco fotocamera con privilegi Device Owner).

Su Android 10 e successivi, un’app normale non può bloccare direttamente la fotocamera di sistema: il pulsante apre il menu Privacy di Android per gestirne l’accesso. Se H2O è configurato come **Device Owner**, può applicare direttamente il blocco.

Foto, documenti, embedding e trascrizioni restano sul dispositivo. Solo il download iniziale del modello di ricerca semantica e, se scegli Whisper, del relativo modello richiede una connessione.

</details>

<details>
<summary>FAQ tecnica</summary>

**La ricerca funziona offline?**
Sì, dopo aver scaricato il modello semantico; anche l’analisi visiva, la ricerca e le trascrizioni avvengono sul dispositivo. Il download iniziale dei modelli richiede una connessione.

**Devo premere un pulsante dopo una nuova foto?**
No. Se la cartella (es. `DCIM`) è selezionata, H2O aggiorna l’indice automaticamente in modo incrementale: all’avvio, periodicamente e prima di ogni ricerca. Il pulsante **Forza indicizzazione ora** serve solo a ricreare tutto da zero. Se selezioni una nuova cartella, parte una prima indicizzazione totale automatica.

**La ricerca include post-it e note audio?**
Sì. H2O cerca nel testo dei post-it e nelle trascrizioni delle note audio, oltre che in foto e documenti. I risultati sono colorati per categoria: **giallo per i post-it**, **blu per le note audio**; toccandoli si apre la nota originale. Le note audio non trascritte non hanno testo da cercare. Le trascrizioni audio create prima di questo aggiornamento possono comparire come post-it: ritrascrivile per collegarle alla nota audio.

**Quali cartelle e formati può cercare?**
DCIM, Pictures, Documents, Download, WhatsApp, Telegram e una cartella scelta con il selettore Android; la cartella interna di H2O è sempre inclusa. Per le cartelle condivise serve l’accesso ai file. Ogni scansione considera fino a 800 file, partendo dai più recenti. Formati: `jpg`, `jpeg`, `png`, `webp`, `pdf`, `txt`, `md`, `eml`, `json`, `csv`, `html`, `htm` e `log`.

**Perché la fotocamera apre il menu Privacy?**
Su Android 10 o successivo, un’app normale non può disattivare direttamente la fotocamera di sistema. H2O apre il menu Privacy di Android; con i privilegi Device Owner può applicare direttamente il blocco.

**TalkBack è supportato?**
No. L’interfaccia basata su `eframe` e `NativeActivity` non espone AccessKit su Android. È disponibile il font OpenDyslexic.

**Quanto sono precise ricerca e trascrizione?**
I modelli possono sbagliare parole o non riconoscere contenuti insoliti; i risultati dipendono anche dai file indicizzati. La ricerca è in evoluzione.

</details>

## Progetto e licenza

È prevista una possibile riscrittura in [Blood](https://github.com/anomalyco/blood) quando il linguaggio sarà maturo e affidabile.

H2O Launcher è distribuito secondo **GNU GPL-3.0-or-later**. Consulta [LICENSE](LICENSE) e [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md) per il testo della licenza e le attribuzioni. **Sviluppo e design: reverseloop-dev.**

Il changelog della versione pubblica è in [CHANGELOG.md](CHANGELOG.md).

## Contatti

4lbis@linuxmail.com
