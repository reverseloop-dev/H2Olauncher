# H2O Launcher — alpha2 (Rust)

Launcher Android nativo scritto in Rust (eframe/egui + `NativeActivity`).
Kotlin resta solo come bridge JNI minimo per PackageManager, icone, wallpaper, orario, inset e avvio app.

## Pagine

1. **Home**
   - Metà superiore: widget fisso con ora e data (es. `07 NOV 26`). Non è modificabile.
   - Sotto: fino a **8 app preferite** in griglia 4×2.
   - Pulsante `⋯` in alto a destra per le impostazioni.

2. **Usate spesso**
   - App ordinate per numero di avvii, con fallback alfabetico se non ci sono ancora dati d'uso.
   - **Cartelle personalizzate** create dall'utente, con nome obbligatorio e univoco.
   - Le app non assegnate a cartelle restano come icone libere.
   - Scroll verticale quando il contenuto supera lo schermo.
   - Tap su una cartella: pannello con le app contenute.

3. **Tutte le app**
   - Sezioni alfabetiche continue in un unico scroll verticale.
   - Ogni lettera con app ha un'intestazione grande; le lettere vuote non compaiono.
   - Scorrendo da M verso il basso si arriva a N, verso l'alto a L.

## Correzioni applicate dalla review precedente

- Tap affidabili: rimossa la disattivazione dei tile durante il pointer-down.
- Swipe con lock sull'asse: uno scroll verticale non cambia più pagina.
- JNI: local frame per ogni chiamata, pulizia eccezioni Java pendenti, classe Bridge in `GlobalRef`.
- `AndroidApp` aggiornabile tramite `RwLock` (niente `OnceLock` obsoleto).
- Decodifica PNG/JPEG spostata sui thread worker; UI riceve RGBA.
- Refresh bloccato fino al completamento del caricamento icone.
- Cache di pacchetti, gruppi alfabetici e app frequenti; niente ordinamenti per frame.
- Inset di sistema letti da `WindowInsets` (API 30+) con fallback.
- Layout responsive: orologio, icone e griglie calcolati sullo spazio disponibile.
- Firma release: password solo da variabili d'ambiente, build release bloccata se manca la firma.
- Etichette attività, icona e nome app `H2O Launcher`.

## Architettura

```
src/lib.rs                 UI, pagine, preferiti, cartelle, uso, persistenza, gesture
src/bridge.rs              JNI (Rust)
app/.../Bridge.kt          API Android (Kotlin)
app/src/main/AndroidManifest.xml   NativeActivity HOME/DEFAULT/LAUNCHER
scripts/build-android.sh   cargo-ndk + Gradle + verifica firma/allineamento
legacy-kotlin/             vecchia alpha Compose, solo riferimento
```

- Renderer: `eframe`/`wgpu` (backend Vulkan/GLES via wgpu).
- ABI: `arm64-v8a`, `armeabi-v7a`, `x86`, `x86_64` (APK universale).
- Stato: `filesDir/h2o.state` (preferiti, uso, cartelle JSON, colonne, scala icone, font accessibilità).
- Trascrizione audio: **Vosk offline** (modello italiano piccolo in `assets/model-it`, Apache 2.0). L'audio viene decodificato in PCM 16 kHz e trascritto sul dispositivo, senza microfono e senza servizi esterni.
- Font accessibilità: OpenDyslexic (licenza SIL OFL) in `assets/fonts`, attivabile da Impostazioni → Accessibilità.

## Build

Prerequisiti:

- JDK 21
- Android SDK: platform 35, build-tools 35.0.0, NDK 27.2.12479018
- Rust con target Android e `cargo-ndk`

```bash
export H2O_STORE_PASSWORD='...'
./scripts/build-android.sh
# -> dist/h2o-launcher-0.2.0-alpha41-universal.apk
```

La password del keystore non è nel progetto. Variabili opzionali:
`H2O_KEYSTORE`, `H2O_KEY_ALIAS`, `H2O_KEY_PASSWORD`.

Build manuale:

```bash
export ANDROID_HOME=$HOME/android-sdk
export ANDROID_NDK_HOME=$ANDROID_HOME/ndk/27.2.12479018
cargo ndk --platform 26 -t arm64-v8a -t armeabi-v7a -t x86 -t x86_64 \
  -o app/src/main/jniLibs build --release
H2O_STORE_PASSWORD='...' ./gradlew assembleRelease
```

## Installazione

```bash
adb install -r dist/h2o-launcher-0.2.0-alpha41-universal.apk
```

Poi: Impostazioni Android → App → App predefinite → Home → `H2O Launcher`.

## Note alpha2

- Trascrizione: Vosk è offline e leggero, ma meno preciso di Whisper. Il modello italiano (~88 MB non compresso) viene copiato in `filesDir` alla prima trascrizione; l'APK passa a ~79 MB.
- TalkBack: eframe con `NativeActivity` non espone AccessKit su Android; il tab Accessibilità agisce solo sul font OpenDyslexic.
- Back hardware: gestito `Escape`/chiusura overlay; il mapping del tasto Back dipende da winit e va verificato su device.
