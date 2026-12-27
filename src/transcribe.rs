use std::fs::File;
use std::io::Read;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

static STATE: AtomicI32 = AtomicI32::new(0);
static GENERATION: AtomicU64 = AtomicU64::new(0);
static STREAM_STOP: AtomicBool = AtomicBool::new(false);
static TEXT: Mutex<Option<String>> = Mutex::new(None);
static ERROR: Mutex<Option<String>> = Mutex::new(None);
static PARTIAL: Mutex<Option<String>> = Mutex::new(None);
static WORKER: OnceLock<Option<Mutex<Sender<Job>>>> = OnceLock::new();

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Engine {
    TinyAsr,
    Whisper,
}

enum Job {
    AudioNote {
        name: String,
        engine: Engine,
        generation: u64,
    },
    RawPcm {
        name: String,
        engine: Engine,
        generation: u64,
    },
    Stream {
        name: String,
        generation: u64,
    },
}

struct Worker {
    tiny: Option<tinyasr::Models>,
    whisper: Option<(String, whisper_rs::WhisperContext)>,
}

fn clamp_threads(min: usize, max: usize) -> usize {
    std::thread::available_parallelism()
        .map(|value| value.get())
        .unwrap_or(min)
        .clamp(min, max)
}

fn set_text(value: Option<String>) {
    *TEXT.lock().unwrap_or_else(|error| error.into_inner()) = value;
}

fn set_error(value: Option<String>) {
    *ERROR.lock().unwrap_or_else(|error| error.into_inner()) = value;
}

fn set_partial(value: Option<String>) {
    *PARTIAL.lock().unwrap_or_else(|error| error.into_inner()) = value;
}

pub fn state() -> i32 {
    STATE.load(Ordering::SeqCst)
}

pub fn result() -> Option<String> {
    if state() == 2 {
        TEXT.lock()
            .unwrap_or_else(|error| error.into_inner())
            .clone()
    } else {
        None
    }
}

pub fn error() -> Option<String> {
    if state() == 3 {
        ERROR
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .clone()
    } else {
        None
    }
}

pub fn partial() -> Option<String> {
    if state() == 1 {
        PARTIAL
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .clone()
    } else {
        None
    }
}

pub fn clear() {
    GENERATION.fetch_add(1, Ordering::SeqCst);
    set_text(None);
    set_error(None);
    set_partial(None);
    STATE.store(0, Ordering::SeqCst);
}

pub fn stop_stream() {
    STREAM_STOP.store(true, Ordering::SeqCst);
}

fn begin_job() -> Option<u64> {
    if STATE.swap(1, Ordering::SeqCst) == 1 {
        return None;
    }
    let generation = GENERATION.fetch_add(1, Ordering::SeqCst) + 1;
    set_text(None);
    set_error(None);
    set_partial(None);
    STREAM_STOP.store(false, Ordering::SeqCst);
    Some(generation)
}

fn fail_to_queue() -> bool {
    set_error(Some("Avvio trascrizione non riuscito".to_string()));
    STATE.store(3, Ordering::SeqCst);
    false
}

fn send_job(job: Job) -> bool {
    let worker = WORKER.get_or_init(|| {
        let (tx, rx) = mpsc::channel();
        match std::thread::Builder::new()
            .name("transcribe-worker".to_string())
            .spawn(move || worker_loop(rx))
        {
            Ok(_) => Some(Mutex::new(tx)),
            Err(error) => {
                log::warn!("transcribe worker failed: {error}");
                None
            }
        }
    });
    match worker {
        Some(lock) => lock
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .send(job)
            .is_ok(),
        None => false,
    }
}

pub fn start(name: &str, engine: Engine) -> bool {
    let Some(generation) = begin_job() else {
        return false;
    };
    if !send_job(Job::AudioNote {
        name: name.to_string(),
        engine,
        generation,
    }) {
        return fail_to_queue();
    }
    true
}

pub fn start_pcm(name: &str, engine: Engine) -> bool {
    let Some(generation) = begin_job() else {
        return false;
    };
    if !send_job(Job::RawPcm {
        name: name.to_string(),
        engine,
        generation,
    }) {
        return fail_to_queue();
    }
    true
}

pub fn start_stream(name: &str) -> bool {
    let Some(generation) = begin_job() else {
        return false;
    };
    if !send_job(Job::Stream {
        name: name.to_string(),
        generation,
    }) {
        return fail_to_queue();
    }
    true
}

fn worker_loop(rx: Receiver<Job>) {
    let mut worker = Worker {
        tiny: None,
        whisper: None,
    };
    while let Ok(job) = rx.recv() {
        match job {
            Job::AudioNote {
                name,
                engine,
                generation,
            } => {
                let outcome = run_audio_note(&mut worker, &name, engine);
                publish(generation, outcome);
            }
            Job::RawPcm {
                name,
                engine,
                generation,
            } => {
                let outcome = run_raw_pcm(&mut worker, &name, engine);
                publish(generation, outcome);
            }
            Job::Stream { name, generation } => match run_stream(&mut worker, &name, generation) {
                Ok(Some(text)) => {
                    set_partial(None);
                    publish(generation, Ok(text));
                }
                Ok(None) => {
                    set_partial(None);
                }
                Err(error) => {
                    set_partial(None);
                    publish(generation, Err(error));
                }
            },
        }
    }
}

fn publish(generation: u64, outcome: Result<String, String>) {
    if STATE.load(Ordering::SeqCst) != 1 || GENERATION.load(Ordering::SeqCst) != generation {
        return;
    }
    match outcome {
        Ok(text) => {
            set_text(Some(text));
            set_error(None);
            STATE.store(2, Ordering::SeqCst);
        }
        Err(message) => {
            set_text(None);
            set_error(Some(message));
            STATE.store(3, Ordering::SeqCst);
        }
    }
}

impl Worker {
    fn tiny_models(&mut self) -> Result<&tinyasr::Models, String> {
        if self.tiny.is_some() {
            log::info!("transcribe: tinyASR model cache hit");
            return Ok(self.tiny.as_ref().unwrap());
        }
        let started = Instant::now();
        let dir = crate::bridge::ensure_tinyasr_dir()
            .ok_or_else(|| "Modelli tinyASR non disponibili".to_string())?;
        let dir = PathBuf::from(dir);
        let asr = std::fs::read(dir.join("en-es-it-pt.tzf"))
            .map_err(|error| format!("Modello tinyASR non leggibile: {error}"))?;
        let vad = std::fs::read(dir.join("silero_vad.onnx"))
            .map_err(|error| format!("Silero VAD non leggibile: {error}"))?;
        let mut models = tinyasr::Models::load(tinyasr::Files {
            asr: &asr,
            vad: &vad,
        })
        .map_err(|error| format!("Modelli tinyASR non caricati: {error}"))?;
        drop(asr);
        drop(vad);
        if let Ok(para) = std::fs::read(dir.join("tinypar.tpar")) {
            let _ = models.set_para(Some(&para));
        }
        let threads = clamp_threads(2, 6);
        models.set_threads(threads);
        log::info!(
            "transcribe: tinyASR model cache miss, loaded in {} ms ({} threads)",
            started.elapsed().as_millis(),
            threads
        );
        self.tiny = Some(models);
        Ok(self.tiny.as_ref().unwrap())
    }

    fn whisper_context(&mut self) -> Result<&whisper_rs::WhisperContext, String> {
        let model_path = crate::bridge::ensure_whisper_model().ok_or_else(|| {
            "Whisper: connessione dati necessaria per scaricare il modello (ggml-base-q5_1)"
                .to_string()
        })?;
        let needs_load = self
            .whisper
            .as_ref()
            .map(|(path, _)| path != &model_path)
            .unwrap_or(true);
        if needs_load {
            let started = Instant::now();
            let context = whisper_rs::WhisperContext::new_with_params(
                std::path::Path::new(&model_path),
                whisper_rs::WhisperContextParameters::default(),
            )
            .map_err(|error| format!("Modello Whisper non caricato: {error}"))?;
            log::info!(
                "transcribe: Whisper model cache miss, loaded in {} ms",
                started.elapsed().as_millis()
            );
            self.whisper = Some((model_path, context));
        } else {
            log::info!("transcribe: Whisper model cache hit");
        }
        Ok(&self.whisper.as_ref().unwrap().1)
    }
}

fn run_audio_note(worker: &mut Worker, name: &str, engine: Engine) -> Result<String, String> {
    let bytes = crate::bridge::audio_note_pcm(name)
        .ok_or_else(|| "File audio non valido".to_string())?;
    run_pcm_bytes(worker, bytes, engine)
}

fn run_raw_pcm(worker: &mut Worker, name: &str, engine: Engine) -> Result<String, String> {
    let dir = crate::bridge::files_dir()
        .ok_or_else(|| "Cartella file non disponibile".to_string())?;
    let path = PathBuf::from(dir).join("notes").join(name);
    let bytes = std::fs::read(&path).map_err(|_| "File audio non valido".to_string())?;
    run_pcm_bytes(worker, bytes, engine)
}

fn run_pcm_bytes(worker: &mut Worker, pcm_bytes: Vec<u8>, engine: Engine) -> Result<String, String> {
    if pcm_bytes.len() / 2 > 16_000 * 300 {
        return Err("Audio troppo lungo (max 5 minuti)".to_string());
    }
    let mut samples = Vec::with_capacity(pcm_bytes.len() / 2);
    for pair in pcm_bytes.chunks_exact(2) {
        samples.push(i16::from_le_bytes([pair[0], pair[1]]) as f32 / 32768.0);
    }
    if samples.is_empty() {
        return Err("File audio non valido".to_string());
    }
    match engine {
        Engine::TinyAsr => {
            let models = worker.tiny_models()?;
            run_tinyasr(models, samples)
        }
        Engine::Whisper => {
            let context = worker.whisper_context()?;
            run_whisper(context, samples)
        }
    }
}

fn run_tinyasr(models: &tinyasr::Models, samples: Vec<f32>) -> Result<String, String> {
    let started = Instant::now();
    let transcription =
        tinyasr::Transcription::new(models, &samples, &["it"], tinyasr::DEFAULT_BEAM);
    drop(samples);
    let mut text = String::new();
    for words in transcription {
        for word in words {
            push_word(&mut text, &word);
        }
    }
    let text = text.trim().to_string();
    log::info!(
        "transcribe: tinyASR done in {} ms ({} chars)",
        started.elapsed().as_millis(),
        text.chars().count()
    );
    if text.is_empty() {
        Err("Nessuna parola riconosciuta".to_string())
    } else {
        Ok(text)
    }
}

fn run_whisper(context: &whisper_rs::WhisperContext, samples: Vec<f32>) -> Result<String, String> {
    let started = Instant::now();
    let mut state = context
        .create_state()
        .map_err(|error| format!("Stato Whisper non creato: {error}"))?;
    let mut params = whisper_rs::FullParams::new(whisper_rs::SamplingStrategy::Greedy {
        best_of: 1,
    });
    params.set_language(Some("it"));
    params.set_n_threads(clamp_threads(2, 8) as i32);
    params.set_translate(false);
    params.set_print_special(false);
    params.set_print_progress(false);
    params.set_print_realtime(false);
    params.set_print_timestamps(false);
    params.set_no_context(false);
    state
        .full(params, &samples)
        .map_err(|error| format!("Trascrizione Whisper non riuscita: {error}"))?;
    let mut text = String::new();
    for index in 0..state.full_n_segments() {
        if let Some(segment) = state.get_segment(index) {
            if let Ok(piece) = segment.to_str_lossy() {
                let piece = piece.trim();
                if piece.is_empty() {
                    continue;
                }
                if !text.is_empty() && !text.ends_with(' ') && !piece.starts_with(' ') {
                    text.push(' ');
                }
                text.push_str(piece);
            }
        }
    }
    let text = text.trim().to_string();
    log::info!(
        "transcribe: Whisper done in {} ms ({} chars)",
        started.elapsed().as_millis(),
        text.chars().count()
    );
    drop(state);
    if text.is_empty() {
        Err("Nessuna parola riconosciuta".to_string())
    } else {
        Ok(text)
    }
}

fn push_word(text: &mut String, word: &tinyasr::Word) {
    if !text.is_empty() && !word.join {
        text.push(' ');
    }
    text.push_str(&word.text);
}

fn render_words(
    committed: &[tinyasr::Word],
    open: &[tinyasr::Word],
    tail: &[tinyasr::Word],
) -> String {
    let mut text = String::new();
    for word in committed.iter().chain(open.iter()).chain(tail.iter()) {
        push_word(&mut text, word);
    }
    text.trim().to_string()
}

fn apply_events(
    committed: &mut Vec<tinyasr::Word>,
    open: &mut Vec<tinyasr::Word>,
    tail: &mut Vec<tinyasr::Word>,
    events: Vec<tinyasr::Event>,
) {
    for event in events {
        match event {
            tinyasr::Event::Commit(words) => committed.extend(words),
            tinyasr::Event::Replace(words) => {
                committed.clear();
                open.clear();
                tail.clear();
                committed.extend(words);
            }
            tinyasr::Event::Partial {
                open: next_open,
                tail: next_tail,
            } => {
                *open = next_open;
                *tail = next_tail;
            }
            tinyasr::Event::Language(_) | tinyasr::Event::Eou { .. } => {}
        }
    }
}

fn push_pcm_bytes(
    session: &mut tinyasr::Session<'_>,
    committed: &mut Vec<tinyasr::Word>,
    open: &mut Vec<tinyasr::Word>,
    tail: &mut Vec<tinyasr::Word>,
    bytes: &[u8],
) {
    let complete = bytes.len() / 2 * 2;
    if complete == 0 {
        return;
    }
    let mut samples = Vec::with_capacity(complete / 2);
    for pair in bytes[..complete].chunks_exact(2) {
        samples.push(i16::from_le_bytes([pair[0], pair[1]]) as f32 / 32768.0);
    }
    let events = session.push(&samples);
    apply_events(committed, open, tail, events);
}

fn run_stream(
    worker: &mut Worker,
    name: &str,
    generation: u64,
) -> Result<Option<String>, String> {
    let dir = crate::bridge::files_dir()
        .ok_or_else(|| "Cartella file non disponibile".to_string())?;
    let path = PathBuf::from(dir).join("notes").join(name);
    let mut file = {
        let mut attempts = 0;
        loop {
            match File::open(&path) {
                Ok(file) => break file,
                Err(_) if attempts < 20 => {
                    attempts += 1;
                    std::thread::sleep(Duration::from_millis(25));
                }
                Err(_) => return Err("File audio non valido".to_string()),
            }
        }
    };
    let models = worker.tiny_models()?;
    let mut session = tinyasr::Session::new(models, &["it"], tinyasr::Options::default());
    let mut committed: Vec<tinyasr::Word> = Vec::new();
    let mut open: Vec<tinyasr::Word> = Vec::new();
    let mut tail: Vec<tinyasr::Word> = Vec::new();
    let mut leftover: Option<u8> = None;
    let mut last_log = Instant::now();
    loop {
        if STATE.load(Ordering::SeqCst) != 1 || GENERATION.load(Ordering::SeqCst) != generation {
            set_partial(None);
            return Ok(None);
        }
        let mut new_bytes = Vec::new();
        if file.read_to_end(&mut new_bytes).is_err() {
            set_partial(None);
            return Err("File audio non valido".to_string());
        }
        if let Some(byte) = leftover.take() {
            new_bytes.insert(0, byte);
        }
        if new_bytes.len() % 2 == 1 {
            leftover = new_bytes.pop();
        }
        if !new_bytes.is_empty() {
            push_pcm_bytes(
                &mut session,
                &mut committed,
                &mut open,
                &mut tail,
                &new_bytes,
            );
        }
        let preview = render_words(&committed, &open, &tail);
        let preview_chars = preview.chars().count();
        set_partial(if preview.is_empty() {
            None
        } else {
            Some(preview)
        });
        if STREAM_STOP.load(Ordering::SeqCst) {
            let mut rest = Vec::new();
            let _ = file.read_to_end(&mut rest);
            if let Some(byte) = leftover.take() {
                rest.insert(0, byte);
            }
            if rest.len() % 2 == 1 {
                rest.pop();
            }
            if !rest.is_empty() {
                push_pcm_bytes(
                    &mut session,
                    &mut committed,
                    &mut open,
                    &mut tail,
                    &rest,
                );
            }
            let events = session.finish();
            apply_events(&mut committed, &mut open, &mut tail, events);
            open.clear();
            tail.clear();
            let text = render_words(&committed, &[], &[]);
            log::info!(
                "transcribe: stream finished, {} chars in {} ms",
                text.chars().count(),
                last_log.elapsed().as_millis()
            );
            if text.is_empty() {
                return Err("Nessuna parola riconosciuta".to_string());
            }
            return Ok(Some(text));
        }
        if last_log.elapsed() > Duration::from_secs(5) {
            log::info!("transcribe: stream live, {} chars", preview_chars);
            last_log = Instant::now();
        }
        std::thread::sleep(Duration::from_millis(150));
    }
}
