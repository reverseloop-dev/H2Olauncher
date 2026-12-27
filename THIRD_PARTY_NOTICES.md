# Third-party notices

## tinyASR

- Component: `tinyasr` Rust crate (version 0.1.0), model `en-es-it-pt`
  (`en-es-it-pt.tzf`), optional paragraph model `tinypar.tpar`, and bundled
  Silero VAD ONNX model `silero_vad.onnx`.
- Origin/attribution: Telegram / tinyASR project by dkaraush
  (https://github.com/dkaraush/tinyasr, https://github.com/TelegramMessenger/TinyASR).
- License: GNU General Public License v3.0 or later (GPL-3.0-or-later).
- Source: https://github.com/dkaraush/tinyasr
- Asset files in `app/src/main/assets/tinyasr/` (gzip sources; APK packages them decompressed)
  together with the upstream `LICENSE` text.
- Because H2O Launcher is a combined work with tinyASR (GPL-3.0-or-later),
  H2O Launcher is distributed under GPL-3.0-or-later; see `LICENSE`.

## Whisper

- Component: `whisper.cpp` (MIT) via Rust crate `whisper-rs` 0.16.0
  (Unlicense per i metadati del crate; upstream `whisper.cpp` MIT).
- Model: `ggml-base-q5_1.bin` (~60 MB) from OpenAI Whisper weights (MIT),
  distributed by `ggerganov/whisper.cpp`:
  https://huggingface.co/ggerganov/whisper.cpp
- Downloaded on first use into `externalFilesDir/whisper/` (not bundled in the APK).

## Google ML Kit

- Component: Google ML Kit Image Labeling (`com.google.mlkit:image-labeling`
  17.0.9) and Text Recognition (`com.google.mlkit:text-recognition` 16.0.1),
  with Play Services Tasks (`com.google.android.gms:play-services-tasks` 18.2.0);
  bundled in the APK for on-device image labeling and OCR.
- Terms: Google APIs Terms of Service
  (https://developers.google.com/terms) and Google ML Kit terms
  (https://developers.google.com/ml-kit/terms).

## Embedding model

- Component: Rust crate `fastembed` 8.1.2 (Apache-2.0) for local ONNX embeddings.
- Model: `Xenova/multilingual-e5-small` (`model_quantized.onnx`, tokenizer/config JSON),
  MIT License, downloaded on demand from
  https://huggingface.co/Xenova/multilingual-e5-small (not bundled in the APK).

## Fonts

- OpenDyslexic, SIL Open Font License 1.1 (`app/src/main/assets/fonts/`).
