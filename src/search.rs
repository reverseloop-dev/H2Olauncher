use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};
use std::thread;
use std::time::{Duration, Instant, UNIX_EPOCH};

use eframe::egui;
use fastembed::{
    InitOptionsUserDefined, Pooling, QuantizationMode, TextEmbedding, TokenizerFiles,
    UserDefinedEmbeddingModel,
};
use serde::{Deserialize, Serialize};

const MODEL_FILES: [&str; 5] = [
    "model_quantized.onnx",
    "tokenizer.json",
    "config.json",
    "tokenizer_config.json",
    "special_tokens_map.json",
];
const DOC_EXTENSIONS: [&str; 13] = [
    "pdf", "txt", "md", "eml", "json", "csv", "html", "htm", "log", "jpg", "jpeg", "png", "webp",
];
const MAX_FILE_BYTES: u64 = 10 * 1024 * 1024;
const MAX_CHUNKS_PER_FILE: usize = 40;
const MAX_TOTAL_CHUNKS: usize = 5000;
const MAX_FILES: usize = 800;
const CHUNK_CHARS: usize = 700;
const CHUNK_OVERLAP: usize = 100;
const MAX_HITS: usize = 20;
const AUTO_INDEX_INTERVAL: Duration = Duration::from_secs(20);
const PERMISSION_ERROR: &str = "Per indicizzare le cartelle selezionate abilita 'Accesso a tutti i file' nelle impostazioni ricerca.";

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SearchOpen {
    PostIt(u64),
    AudioNote(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SearchNote {
    pub open: SearchOpen,
    pub kind_label: String,
    pub title: String,
    pub text: String,
}

#[derive(Clone, Debug)]
pub struct SearchHit {
    pub title: String,
    pub score: f32,
    pub path: String,
    pub kind: String,
    pub snippet: String,
    pub preview: String,
    pub note_open: Option<SearchOpen>,
}

#[derive(Clone, Serialize, Deserialize, Default, PartialEq)]
#[serde(default)]
struct SearchSources {
    dcim: bool,
    pictures: bool,
    documents: bool,
    downloads: bool,
    whatsapp: bool,
    telegram: bool,
    custom: Vec<String>,
}

#[derive(Serialize, Deserialize, Default)]
struct SearchIndex {
    items: Vec<IndexItem>,
    chunks: Vec<IndexChunk>,
}

#[derive(Serialize, Deserialize)]
struct IndexItem {
    path: String,
    title: String,
    kind: String,
    mtime: u64,
    size: u64,
}

#[derive(Serialize, Deserialize)]
struct IndexChunk {
    item: usize,
    text: String,
    vector: Vec<f32>,
}

struct NoteChunk {
    item: usize,
    text: String,
    vector: Vec<f32>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum IndexMode {
    Incremental,
    Full,
}

enum Job {
    Index {
        roots: Vec<PathBuf>,
        mode: IndexMode,
    },
    Query(String),
    SetNotes(Vec<SearchNote>),
    Clear,
}

enum SearchMsg {
    Progress {
        current: usize,
        total: usize,
        chunks: usize,
    },
    ModelState {
        ready: bool,
        error: Option<String>,
    },
    IndexDone {
        items: usize,
        chunks: usize,
        elapsed_ms: u64,
        error: Option<String>,
        incremental: bool,
        changed: bool,
    },
    Cleared {
        error: Option<String>,
    },
    Results {
        hits: Vec<SearchHit>,
        elapsed_ms: u64,
        semantic: bool,
        error: Option<String>,
    },
}

pub struct SearchPage {
    query: String,
    docs_dir: PathBuf,
    model_dir: PathBuf,
    worker_tx: Sender<Job>,
    worker_rx: Receiver<SearchMsg>,
    busy: bool,
    status: String,
    error: Option<String>,
    hits: Vec<SearchHit>,
    thumbnails: HashMap<String, Option<egui::TextureHandle>>,
    item_count: usize,
    chunk_count: usize,
    semantic: bool,
    options_open: bool,
    help_open: bool,
    sources: SearchSources,
    sources_path: PathBuf,
    storage_root: PathBuf,
    all_files_access: bool,
    last_access_check: Option<Instant>,
    last_auto_scan: Option<Instant>,
    pending_full_index: bool,
    queued_query: Option<String>,
    auto_status_backup: Option<String>,
    folder_pick_pending: bool,
    options_notice: Option<String>,
    preview_hit: Option<SearchHit>,
    preview_texture: Option<(String, egui::TextureHandle)>,
    preview_error: Option<String>,
    notes: Vec<SearchNote>,
    pending_note_open: Option<SearchOpen>,
    input_focused: bool,
    keyboard_height: f32,
    model_ready: Option<bool>,
    model_error: Option<String>,
    ctx: Option<egui::Context>,
}

impl SearchPage {
    pub fn new(internal_dir: PathBuf, external_dir: Option<PathBuf>) -> Self {
        let external = external_dir
            .filter(|path| !path.as_os_str().is_empty())
            .unwrap_or_else(|| internal_dir.clone());
        let model_dir = external.join("search").join("model");
        let docs_dir = external.join("search").join("docs");
        let index_path = internal_dir.join("search_index.bin");
        let sources_path = internal_dir.join("search_sources.json");
        let _ = fs::create_dir_all(&docs_dir);
        let _ = fs::create_dir_all(&internal_dir);
        let sources = match fs::read(&sources_path) {
            Ok(bytes) => match serde_json::from_slice::<SearchSources>(&bytes) {
                Ok(sources) => sources,
                Err(error) => {
                    log::warn!("search sources non validi: {error}");
                    SearchSources::default()
                }
            },
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => SearchSources::default(),
            Err(error) => {
                log::warn!("search sources non letti: {error}");
                SearchSources::default()
            }
        };
        let storage_root = crate::bridge::storage_root()
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("/storage/emulated/0"));
        let all_files_access = crate::bridge::has_all_files_access();

        let (job_tx, job_rx) = mpsc::channel();
        let (msg_tx, msg_rx) = mpsc::channel();
        let worker = Worker {
            jobs: job_rx,
            tx: msg_tx,
            docs_dir: docs_dir.clone(),
            model_dir: model_dir.clone(),
            index_path: index_path.clone(),
            model: None,
            model_error: None,
            index: None,
            notes: Vec::new(),
            note_chunks: Vec::new(),
            notes_embedded: true,
            embedding_cache: HashMap::new(),
        };
        let mut status = String::new();
        if let Err(error) = thread::Builder::new()
            .name("search-worker".to_string())
            .spawn(move || worker.run())
        {
            log::warn!("search worker non avviato: {error}");
            status = format!("Worker ricerca non attivo: {error}");
        }

        Self {
            query: String::new(),
            docs_dir,
            model_dir,
            worker_tx: job_tx,
            worker_rx: msg_rx,
            busy: false,
            status,
            error: None,
            hits: Vec::new(),
            thumbnails: HashMap::new(),
            item_count: 0,
            chunk_count: 0,
            semantic: false,
            options_open: false,
            help_open: false,
            sources,
            sources_path,
            storage_root,
            all_files_access,
            last_access_check: None,
            last_auto_scan: None,
            pending_full_index: false,
            queued_query: None,
            auto_status_backup: None,
            folder_pick_pending: false,
            options_notice: None,
            preview_hit: None,
            preview_texture: None,
            preview_error: None,
            notes: Vec::new(),
            pending_note_open: None,
            input_focused: false,
            keyboard_height: 0.0,
            model_ready: None,
            model_error: None,
            ctx: None,
        }
    }

    pub fn set_notes(&mut self, notes: Vec<SearchNote>) {
        if notes != self.notes {
            self.notes = notes.clone();
            let _ = self.worker_tx.send(Job::SetNotes(notes));
            self.hits.retain(|hit| hit.note_open.is_none());
            if self
                .preview_hit
                .as_ref()
                .map_or(false, |hit| hit.note_open.is_some())
            {
                self.preview_hit = None;
                self.preview_texture = None;
                self.preview_error = None;
            }
        }
    }

    pub fn take_note_open(&mut self) -> Option<SearchOpen> {
        self.pending_note_open.take()
    }

    pub fn keyboard_active(&self) -> bool {
        self.input_focused
    }

    pub fn logic(&mut self, ctx: &egui::Context) {
        self.ctx = Some(ctx.clone());
        loop {
            match self.worker_rx.try_recv() {
                Ok(message) => self.handle_message(message),
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    if self.busy {
                        self.busy = false;
                        self.status = "Worker ricerca non attivo".to_string();
                        self.auto_status_backup = None;
                    }
                    break;
                }
            }
        }
        if self.folder_pick_pending {
            ctx.request_repaint_after(Duration::from_millis(200));
            if let Some(path) = crate::bridge::take_picked_search_folder() {
                self.folder_pick_pending = false;
                if path.is_empty() {
                    self.options_notice = Some("Nessuna cartella selezionata".to_string());
                } else if self.sources.custom.contains(&path) {
                    self.options_notice = Some("Cartella già presente".to_string());
                } else {
                    self.sources.custom.push(path);
                    self.save_sources();
                    self.pending_full_index = true;
                    let access = crate::bridge::has_all_files_access();
                    self.all_files_access = access;
                    self.options_notice = Some(if access {
                        "Cartelle aggiornate: indicizzazione automatica avviata.".to_string()
                    } else {
                        "Cartelle aggiornate: abilita 'Accesso a tutti i file' per avviare l'indicizzazione."
                            .to_string()
                    });
                }
                ctx.request_repaint();
            }
        }
        if self.options_open {
            let now = Instant::now();
            let refresh = self
                .last_access_check
                .map(|last| now.duration_since(last) >= Duration::from_millis(400))
                .unwrap_or(true);
            if refresh {
                self.all_files_access = crate::bridge::has_all_files_access();
                self.last_access_check = Some(now);
            }
            ctx.request_repaint_after(Duration::from_millis(400));
        }
        self.try_start_pending_index();
        if !self.busy && !self.pending_full_index && self.any_extra_selected() {
            let now = Instant::now();
            let due = self
                .last_auto_scan
                .map(|last| now.duration_since(last) >= AUTO_INDEX_INTERVAL)
                .unwrap_or(true);
            if due {
                self.all_files_access = crate::bridge::has_all_files_access();
                if self.all_files_access {
                    let first_scan = self.last_auto_scan.is_none();
                    let previous_status = self.status.clone();
                    self.auto_status_backup = if first_scan {
                        None
                    } else {
                        Some(previous_status)
                    };
                    if !self.start_index(IndexMode::Incremental) {
                        self.auto_status_backup = None;
                    }
                }
            } else if let Some(last) = self.last_auto_scan {
                ctx.request_repaint_after(
                    AUTO_INDEX_INTERVAL
                        .checked_sub(last.elapsed())
                        .unwrap_or(Duration::ZERO),
                );
            }
        }
        if self.busy {
            ctx.request_repaint();
        }
    }

    fn save_sources(&self) {
        if let Some(parent) = self.sources_path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        let result = serde_json::to_string_pretty(&self.sources)
            .map_err(|error| error.to_string())
            .and_then(|json| {
                fs::write(&self.sources_path, json).map_err(|error| error.to_string())
            });
        if let Err(error) = result {
            log::warn!("search sources non salvati: {error}");
        }
    }

    fn any_extra_selected(&self) -> bool {
        self.sources.dcim
            || self.sources.pictures
            || self.sources.documents
            || self.sources.downloads
            || self.sources.whatsapp
            || self.sources.telegram
            || !self.sources.custom.is_empty()
    }

    fn external_roots(&self) -> Vec<PathBuf> {
        let mut roots = Vec::new();
        let mut seen = HashSet::new();
        let base = &self.storage_root;
        if self.sources.dcim {
            push_configured_root(&mut roots, &mut seen, base.join("DCIM"));
        }
        if self.sources.pictures {
            push_configured_root(&mut roots, &mut seen, base.join("Pictures"));
        }
        if self.sources.documents {
            push_configured_root(&mut roots, &mut seen, base.join("Documents"));
        }
        if self.sources.downloads {
            push_configured_root(&mut roots, &mut seen, base.join("Download"));
            push_configured_root(&mut roots, &mut seen, base.join("Downloads"));
        }
        if self.sources.whatsapp {
            push_configured_root(
                &mut roots,
                &mut seen,
                base.join("Android/media/com.whatsapp/WhatsApp"),
            );
            push_configured_root(&mut roots, &mut seen, base.join("WhatsApp"));
            push_configured_root(
                &mut roots,
                &mut seen,
                base.join("Android/media/com.whatsapp.w4b/WhatsApp"),
            );
        }
        if self.sources.telegram {
            push_configured_root(&mut roots, &mut seen, base.join("Telegram"));
            push_configured_root(
                &mut roots,
                &mut seen,
                base.join("Android/media/org.telegram.messenger/Telegram"),
            );
        }
        for custom in &self.sources.custom {
            if custom.is_empty() {
                continue;
            }
            let path = PathBuf::from(custom);
            push_configured_root(&mut roots, &mut seen, path);
        }
        roots
    }

    pub fn draw_options(&mut self, ctx: &egui::Context) {
        self.ctx = Some(ctx.clone());
        if !self.options_open && !self.help_open && self.preview_hit.is_none() {
            return;
        }
        if ctx.input(|input| input.key_pressed(egui::Key::Escape)) {
            self.options_open = false;
            self.help_open = false;
            self.preview_hit = None;
            self.preview_texture = None;
            self.preview_error = None;
            return;
        }
        if self.options_open && self.help_open {
            self.options_open = false;
        }
        let screen = ctx.content_rect();
        if self.options_open {
            self.draw_options_window(ctx, screen);
        }
        if self.help_open {
            self.draw_help_window(ctx, screen);
        }
        if self.preview_hit.is_some() {
            self.draw_preview_window(ctx, screen);
        }
    }

    fn draw_options_window(&mut self, ctx: &egui::Context, screen: egui::Rect) {
        let docs = self.docs_dir.to_string_lossy().to_string();
        let model_dir = self.model_dir.to_string_lossy().to_string();
        let model_status = self.model_status_text();
        let items = self.item_count;
        let chunks = self.chunk_count;
        let busy = self.busy;
        let all_files_access = self.all_files_access;
        let notice = self.options_notice.clone();
        let error = self.error.clone();
        let status = self.status.clone();
        let mut sources = self.sources.clone();
        let mut do_index = false;
        let mut do_clear = false;
        let mut do_close = false;
        let mut pick_folder = false;
        let mut remove_custom: Option<usize> = None;
        let mut request_access = false;

        egui::Area::new(egui::Id::new("search-options-block"))
            .order(egui::Order::Middle)
            .fixed_pos(egui::Pos2::ZERO)
            .show(ctx, |ui| {
                ui.painter().rect_filled(
                    screen,
                    egui::CornerRadius::ZERO,
                    crate::theme::overlay_alpha(150),
                );
                let _ = ui.interact(
                    screen,
                    egui::Id::new("search-options-block"),
                    egui::Sense::click(),
                );
            });

        egui::Window::new("Ricerca locale")
            .collapsible(false)
            .resizable(false)
            .title_bar(false)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .frame(m3_dialog_frame())
            .default_width((screen.width() * 0.86).min(460.0))
            .show(ctx, |ui| {
                ui.label(
                    egui::RichText::new("Ricerca locale")
                        .size(20.0)
                        .strong()
                        .color(crate::theme::fg()),
                );
                ui.add_space(10.0);
                egui::ScrollArea::vertical()
                    .id_salt("search-options-scroll")
                    .max_height((screen.height() - 110.0).max(200.0))
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        m3_panel(ui, |ui| {
                            ui.label(
                                egui::RichText::new(model_status)
                                    .size(13.0)
                                    .strong()
                                    .color(crate::theme::fg()),
                            );
                            ui.add_space(4.0);
                            ui.label(
                                egui::RichText::new(format!("Documenti: {items} · blocchi: {chunks}"))
                                    .size(12.0)
                                    .color(crate::theme::fg_alpha(200)),
                            );
                            ui.add_space(2.0);
                            ui.label(
                                egui::RichText::new(format!("Cartella documenti: {docs}"))
                                    .size(10.0)
                                    .color(crate::theme::fg_alpha(190)),
                            );
                            ui.label(
                                egui::RichText::new(format!("Modello: {model_dir}"))
                                    .size(10.0)
                                    .color(crate::theme::fg_alpha(190)),
                            );
                            if busy || !status.is_empty() {
                                ui.add_space(4.0);
                                ui.label(
                                    egui::RichText::new(status)
                                        .size(12.0)
                                        .color(crate::theme::fg_alpha(200)),
                                );
                            }
                        });
                        if let Some(message) = &notice {
                            ui.add_space(8.0);
                            m3_banner(ui, message, crate::theme::accent(), 12.0);
                        }
                        if let Some(message) = &error {
                            ui.add_space(8.0);
                            m3_banner(ui, message, crate::theme::danger(), 12.0);
                        }

                        ui.add_space(12.0);
                        ui.label(
                            egui::RichText::new("Cartelle da indicizzare")
                                .size(14.0)
                                .strong()
                                .color(crate::theme::fg()),
                        );
                        ui.add_space(6.0);
                        if all_files_access {
                            m3_banner(ui, "Accesso file: concesso", crate::theme::success(), 12.0);
                        } else {
                            m3_banner(
                                ui,
                                "Per DCIM/Pictures/Documents/Download/WhatsApp/Telegram serve 'Accesso a tutti i file'.",
                                crate::theme::warning(),
                                12.0,
                            );
                            ui.add_space(8.0);
                            if m3_button(ui, "Abilita accesso file", true, M3Button::Tonal).clicked() {
                                request_access = true;
                            }
                        }
                        ui.add_space(8.0);
                        m3_panel(ui, |ui| {
                            ui.horizontal_wrapped(|ui| {
                                ui.spacing_mut().item_spacing.x = 10.0;
                                ui.spacing_mut().item_spacing.y = 8.0;
                                ui.checkbox(&mut sources.dcim, "DCIM (foto)");
                                ui.checkbox(&mut sources.pictures, "Pictures (immagini)");
                                ui.checkbox(&mut sources.documents, "Documents (documenti)");
                                ui.checkbox(&mut sources.downloads, "Download");
                                ui.checkbox(&mut sources.whatsapp, "WhatsApp (foto e documenti)");
                                ui.checkbox(&mut sources.telegram, "Telegram (foto e documenti)");
                            });
                        });

                        ui.add_space(12.0);
                        ui.label(
                            egui::RichText::new("Altra cartella (scelta manuale)")
                                .size(11.0)
                                .color(crate::theme::fg_alpha(190)),
                        );
                        ui.add_space(6.0);
                        if m3_button(ui, "Scegli cartella…", !busy, M3Button::Tonal).clicked() {
                            pick_folder = true;
                        }
                        ui.add_space(8.0);
                        if sources.custom.is_empty() {
                            ui.label(
                                egui::RichText::new("(nessuna)")
                                    .size(11.0)
                                    .color(crate::theme::fg_alpha(190)),
                            );
                        } else {
                            egui::ScrollArea::vertical()
                                .id_salt("search-custom-folders")
                                .max_height(80.0)
                                .show(ui, |ui| {
                                    for (index, path) in sources.custom.iter().enumerate() {
                                        egui::Frame::new()
                                            .fill(crate::theme::card())
                                            .corner_radius(egui::CornerRadius::same(12))
                                            .inner_margin(egui::Margin::symmetric(10, 8))
                                            .show(ui, |ui| {
                                                ui.set_min_width(ui.available_width());
                                                ui.horizontal(|ui| {
                                                    ui.spacing_mut().item_spacing.x = 8.0;
                                                    ui.with_layout(
                                                        egui::Layout::right_to_left(egui::Align::Center),
                                                        |ui| {
                                                            if m3_button_sized(
                                                                ui,
                                                                "Rimuovi",
                                                                true,
                                                                M3Button::Outlined,
                                                                30.0,
                                                                12.0,
                                                                10.0,
                                                            )
                                                            .clicked()
                                                            {
                                                                remove_custom = Some(index);
                                                            }
                                                            ui.with_layout(
                                                                egui::Layout::left_to_right(
                                                                    egui::Align::Min,
                                                                ),
                                                                |ui| {
                                                                    ui.add(
                                                                        egui::Label::new(
                                                                            egui::RichText::new(path)
                                                                                .size(11.0)
                                                                                .color(crate::theme::fg_alpha(195)),
                                                                        )
                                                                        .wrap(),
                                                                    );
                                                                },
                                                            );
                                                        },
                                                    );
                                                });
                                            });
                                        ui.add_space(6.0);
                                    }
                                });
                        }

                        ui.add_space(10.0);
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing = Vec2::new(8.0, 8.0);
                            if m3_button(ui, "Forza indicizzazione ora", !busy, M3Button::Filled)
                                .clicked()
                            {
                                do_index = true;
                            }
                            if m3_button(ui, "Svuota indice", !busy, M3Button::Outlined).clicked() {
                                do_clear = true;
                            }
                            if m3_button(ui, "Chiudi", true, M3Button::Text).clicked() {
                                do_close = true;
                            }
                        });
                        ui.add_space(8.0);
                        ui.vertical_centered(|ui| {
                            ui.label(
                                egui::RichText::new("written by reverseloop-dev")
                                    .italics()
                                    .size(10.0)
                                    .color(crate::theme::fg_alpha(170)),
                            );
                        });
                        ui.add_space(4.0);
                    });
            });

        if request_access {
            crate::bridge::request_all_files_access();
        }
        if pick_folder {
            crate::bridge::pick_search_folder();
            self.folder_pick_pending = true;
            self.options_notice = Some("Seleziona una cartella…".to_string());
        }
        if let Some(index) = remove_custom {
            if index < sources.custom.len() {
                sources.custom.remove(index);
            }
        }
        if sources != self.sources {
            self.sources = sources;
            self.save_sources();
            self.pending_full_index = true;
            let access = crate::bridge::has_all_files_access();
            self.all_files_access = access;
            if self.any_extra_selected() && !access {
                self.options_notice = Some(
                    "Cartelle aggiornate: abilita 'Accesso a tutti i file' per avviare l'indicizzazione."
                        .to_string(),
                );
            } else {
                self.options_notice =
                    Some("Cartelle aggiornate: indicizzazione automatica avviata.".to_string());
            }
        }
        if do_close {
            self.options_open = false;
        }
        if do_index {
            self.pending_full_index = false;
            self.start_index(IndexMode::Full);
        }
        if do_clear {
            self.start_clear();
        }
    }

    fn draw_help_window(&mut self, ctx: &egui::Context, screen: egui::Rect) {
        let mut do_close = false;
        egui::Area::new(egui::Id::new("search-help-block"))
            .order(egui::Order::Middle)
            .fixed_pos(egui::Pos2::ZERO)
            .show(ctx, |ui| {
                ui.painter().rect_filled(
                    screen,
                    egui::CornerRadius::ZERO,
                    crate::theme::overlay_alpha(150),
                );
                let _ = ui.interact(
                    screen,
                    egui::Id::new("search-help-block"),
                    egui::Sense::click(),
                );
            });
        egui::Window::new("Come funziona la ricerca")
            .collapsible(false)
            .resizable(false)
            .title_bar(false)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .frame(m3_dialog_frame())
            .default_width((screen.width() * 0.86).min(460.0))
            .show(ctx, |ui| {
                ui.label(
                    egui::RichText::new("Come funziona la ricerca")
                        .size(20.0)
                        .strong()
                        .color(crate::theme::fg()),
                );
                ui.add_space(10.0);
                let max_height = (screen.height() * 0.56).max(240.0);
                egui::Frame::new()
                    .fill(crate::theme::palette().field)
                    .corner_radius(egui::CornerRadius::same(16))
                    .inner_margin(egui::Margin::same(14))
                    .show(ui, |ui| {
                        ui.set_min_width(ui.available_width());
                        egui::ScrollArea::vertical()
                            .id_salt("search-help-scroll")
                            .max_height(max_height)
                            .auto_shrink([false, true])
                            .show(ui, |ui| {
                                let paragraphs = [
                                    "La ricerca di H2O è locale: foto e documenti restano sul dispositivo e non vengono caricati online. Solo il download iniziale del modello semantico richiede connessione.",
                                    "Foto e immagini — modello visivo locale (ML Kit): riconosce oggetti e scene (es. auto, cane, mare) e legge il testo scritto nella foto (OCR). Esempio foto: cerchi «auto» e compare la foto di un'auto anche se non contiene testo; se nella foto c'è un cartello con «officina», la trovi anche cercando «officina».",
                                    "Documenti e testi — modello semantico multilingue (multilingual-e5-small) combinato con ricerca lessicale: capisce il significato, non solo le parole esatte. Esempio documento: cerchi «bolletta luce» e compare una fattura che parla di «energia elettrica» anche se non usa quelle parole; cerchi «farmacia» e trovi la ricevuta della farmacia.",
                                    "Post-it e note audio — H2O cerca anche nel testo dei post-it e nelle trascrizioni delle note audio. I risultati sono colorati per categoria (giallo post-it, blu nota audio); tocca un risultato per aprire la nota originale. Le note audio non trascritte non hanno testo da cercare.",
                                    "Risultati: ordinati per somiglianza (punteggio); le foto mostrano una miniatura, i documenti un estratto.",
                                    "Cartelle: apri l'ingranaggio in Cerca e scegli DCIM, Pictures, Documents, Download, WhatsApp, Telegram oppure «Scegli cartella…» per una cartella personalizzata: la selezione avvia subito un'indicizzazione completa automatica; le aggiunte successive vengono indicizzate in modo incrementale e automatico. «Forza indicizzazione ora» ricostruisce tutto l'indice. Formati supportati: jpg/jpeg/png/webp, pdf/txt/md/eml/json/csv/html/log.",
                                ];
                                for paragraph in paragraphs {
                                    ui.horizontal_top(|ui| {
                                        ui.spacing_mut().item_spacing.x = 8.0;
                                        let (dot, _) = ui.allocate_exact_size(
                                            Vec2::new(6.0, 18.0),
                                            egui::Sense::hover(),
                                        );
                                        ui.painter().circle_filled(
                                            egui::Pos2::new(dot.center().x, dot.top() + 6.0),
                                            2.5,
                                            crate::theme::accent(),
                                        );
                                        ui.add(
                                            egui::Label::new(
                                                egui::RichText::new(paragraph)
                                                    .size(12.0)
                                                    .color(crate::theme::fg_alpha(215)),
                                            )
                                            .wrap(),
                                        );
                                    });
                                    ui.add_space(8.0);
                                }
                            });
                    });
                ui.add_space(10.0);
                ui.vertical_centered(|ui| {
                    if m3_button(ui, "Chiudi", true, M3Button::Tonal).clicked() {
                        do_close = true;
                    }
                    ui.add_space(6.0);
                    ui.label(
                        egui::RichText::new("written by reverseloop-dev")
                            .italics()
                            .size(10.0)
                            .color(crate::theme::fg_alpha(170)),
                    );
                });
            });
        if do_close {
            self.help_open = false;
        }
    }

    fn draw_preview_window(&mut self, ctx: &egui::Context, screen: egui::Rect) {
        let Some(hit) = self.preview_hit.clone() else {
            return;
        };
        let mut close = false;
        let mut open_folder = false;

        egui::Area::new(egui::Id::new("search-preview-block"))
            .order(egui::Order::Middle)
            .fixed_pos(egui::Pos2::ZERO)
            .show(ctx, |ui| {
                ui.painter().rect_filled(
                    screen,
                    egui::CornerRadius::ZERO,
                    crate::theme::overlay_alpha(150),
                );
                let _ = ui.interact(
                    screen,
                    egui::Id::new("search-preview-block"),
                    egui::Sense::click(),
                );
            });

        egui::Window::new("Anteprima")
            .collapsible(false)
            .resizable(false)
            .title_bar(false)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .frame(m3_dialog_frame())
            .default_width((screen.width() * 0.86).min(460.0))
            .show(ctx, |ui| {
                ui.label(
                    egui::RichText::new("Anteprima")
                        .size(20.0)
                        .strong()
                        .color(crate::theme::fg()),
                );
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        m3_chip(
                            ui,
                            &format!("{:.3}", hit.score),
                            crate::theme::accent_soft(),
                            crate::theme::on_accent(),
                            11.0,
                        );
                        ui.with_layout(egui::Layout::left_to_right(egui::Align::Min), |ui| {
                            ui.add(
                                egui::Label::new(
                                    egui::RichText::new(&hit.title)
                                        .size(16.0)
                                        .strong()
                                        .color(crate::theme::fg()),
                                )
                                .wrap(),
                            );
                        });
                    });
                });
                ui.add_space(4.0);
                ui.label(
                    egui::RichText::new(&hit.kind)
                        .size(11.0)
                        .color(crate::theme::fg_alpha(185)),
                );
                ui.add(
                    egui::Label::new(
                        egui::RichText::new(&hit.path)
                            .size(11.0)
                            .color(crate::theme::fg_alpha(190)),
                    )
                    .wrap(),
                );
                ui.add_space(10.0);
                let preview_text = if hit.preview.is_empty() {
                    hit.snippet.as_str()
                } else {
                    hit.preview.as_str()
                };
                if hit.kind == "image" {
                    let texture = self.preview_large_texture(ctx, &hit.path);
                    if let Some(texture) = &texture {
                        egui::Frame::new()
                            .fill(crate::theme::palette().field)
                            .corner_radius(egui::CornerRadius::same(16))
                            .inner_margin(egui::Margin::same(8))
                            .show(ui, |ui| {
                                ui.set_min_width(ui.available_width());
                                let avail_width = ui.available_width().max(120.0);
                                let size = texture.size_vec2();
                                let scale = (avail_width / size.x.max(1.0))
                                    .min(280.0 / size.y.max(1.0))
                                    .min(1.0);
                                let draw_size = Vec2::new(
                                    (size.x.max(1.0) * scale).max(1.0),
                                    (size.y.max(1.0) * scale).max(1.0),
                                );
                                let (rect, _) = ui.allocate_exact_size(
                                    Vec2::new(avail_width, draw_size.y),
                                    egui::Sense::hover(),
                                );
                                let image_rect =
                                    egui::Rect::from_center_size(rect.center(), draw_size);
                                ui.painter().rect_filled(
                                    image_rect,
                                    egui::CornerRadius::same(12),
                                    crate::theme::surface(),
                                );
                                ui.painter().image(
                                    texture.id(),
                                    image_rect,
                                    egui::Rect::from_min_max(
                                        egui::Pos2::ZERO,
                                        egui::Pos2::new(1.0, 1.0),
                                    ),
                                    Color32::WHITE,
                                );
                                ui.painter().rect_stroke(
                                    image_rect,
                                    egui::CornerRadius::same(12),
                                    egui::Stroke::new(
                                        1.0,
                                        crate::theme::with_alpha(crate::theme::border(), 90),
                                    ),
                                    egui::StrokeKind::Inside,
                                );
                            });
                        ui.add_space(8.0);
                        m3_text_panel(
                            ui,
                            preview_text,
                            140.0,
                            "search-preview-image-text",
                            12.0,
                            crate::theme::fg_alpha(215),
                        );
                    } else {
                        ui.label(
                            egui::RichText::new("Anteprima immagine non disponibile")
                                .size(12.0)
                                .color(crate::theme::fg_alpha(170)),
                        );
                    }
                } else {
                    m3_text_panel(
                        ui,
                        preview_text,
                        280.0,
                        "search-preview-text",
                        12.0,
                        crate::theme::fg_alpha(215),
                    );
                }
                if let Some(error) = &self.preview_error {
                    ui.add_space(8.0);
                    m3_banner(ui, error, crate::theme::danger(), 12.0);
                }
                ui.add_space(10.0);
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = Vec2::new(8.0, 8.0);
                    if m3_button(ui, "Apri cartella", true, M3Button::Filled).clicked() {
                        open_folder = true;
                    }
                    if m3_button(ui, "Chiudi", true, M3Button::Tonal).clicked() {
                        close = true;
                    }
                });
                ui.add_space(8.0);
                ui.vertical_centered(|ui| {
                    ui.label(
                        egui::RichText::new("written by reverseloop-dev")
                            .italics()
                            .size(10.0)
                            .color(crate::theme::fg_alpha(170)),
                    );
                });
            });

        if open_folder {
            if crate::bridge::open_file_folder(&hit.path) {
                self.preview_hit = None;
                self.preview_texture = None;
                self.preview_error = None;
            } else {
                self.preview_error = Some("Impossibile aprire la cartella".to_string());
            }
        }
        if close {
            self.preview_hit = None;
            self.preview_texture = None;
            self.preview_error = None;
        }
    }

    fn preview_large_texture(
        &mut self,
        ctx: &egui::Context,
        path: &str,
    ) -> Option<egui::TextureHandle> {
        if let Some((cached_path, texture)) = &self.preview_texture {
            if cached_path == path {
                return Some(texture.clone());
            }
        }
        let texture = image::open(path).ok().and_then(|image| {
            let max_side = image.width().max(image.height());
            let resized = if max_side > 640 {
                let scale = 640.0 / max_side as f32;
                let width = ((image.width() as f32 * scale).round() as u32).max(1);
                let height = ((image.height() as f32 * scale).round() as u32).max(1);
                image.resize(width, height, image::imageops::FilterType::Triangle)
            } else {
                image
            };
            let rgba = resized.to_rgba8();
            let (width, height) = rgba.dimensions();
            let color = egui::ColorImage::from_rgba_unmultiplied(
                [width as usize, height as usize],
                rgba.as_raw(),
            );
            Some(ctx.load_texture(
                format!("search-preview-{path}"),
                color,
                egui::TextureOptions::LINEAR,
            ))
        });
        if let Some(texture) = &texture {
            self.preview_texture = Some((path.to_string(), texture.clone()));
        } else {
            self.preview_texture = None;
        }
        texture
    }

    pub fn close_options(&mut self) -> bool {
        let was_open = self.options_open || self.help_open || self.preview_hit.is_some();
        self.options_open = false;
        self.help_open = false;
        self.preview_hit = None;
        self.preview_texture = None;
        self.preview_error = None;
        was_open
    }

    pub fn close_input(&mut self) {
        if let Some(ctx) = &self.ctx {
            ctx.memory_mut(|memory| memory.surrender_focus(egui::Id::unique("search-input")));
        }
        self.input_focused = false;
    }

    pub fn draw_page(
        &mut self,
        ui: &mut egui::Ui,
        rect: egui::Rect,
        safe_top: f32,
        safe_bottom: f32,
        keyboard_height: f32,
        interactive: bool,
    ) {
        const PAGE_BOTTOM_RESERVE: f32 = 76.0;
        self.keyboard_height = keyboard_height;
        let content = egui::Rect::from_min_max(
            egui::Pos2::new(rect.left() + 16.0, rect.top() + safe_top + 10.0),
            egui::Pos2::new(
                rect.right() - 16.0,
                rect.bottom() - safe_bottom - self.keyboard_height - PAGE_BOTTOM_RESERVE,
            ),
        );
        if content.width() <= 20.0 || content.height() <= 20.0 {
            return;
        }

        let mut submit = false;
        let mut start_index = false;
        let mut open_options = false;
        let mut open_help = false;
        let busy = self.busy;

        ui.scope_builder(
            egui::UiBuilder::new()
                .max_rect(content)
                .layout(egui::Layout::top_down(egui::Align::Min)),
            |ui| {
                ui.set_clip_rect(content);

                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.label(
                            egui::RichText::new("Cerca")
                                .size(28.0)
                                .strong()
                                .color(crate::theme::fg()),
                        );
                        ui.label(
                            egui::RichText::new("ricerca locale")
                                .size(12.0)
                                .color(crate::theme::fg_alpha(190)),
                        );
                    });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 8.0;
                        let gear_response = m3_icon_button(
                            ui,
                            46.0,
                            interactive,
                            "Impostazioni ricerca",
                            |painter, rect, color| {
                                paint_gear(
                                    painter,
                                    rect.center(),
                                    9.5,
                                    color,
                                    crate::theme::card(),
                                );
                            },
                        );
                        if gear_response.clicked() {
                            open_options = true;
                        }
                        let help_response = m3_icon_button(
                            ui,
                            46.0,
                            interactive,
                            "Come funziona la ricerca",
                            |painter, rect, color| {
                                painter.text(
                                    rect.center(),
                                    egui::Align2::CENTER_CENTER,
                                    "?",
                                    egui::FontId::proportional(20.0),
                                    color,
                                );
                            },
                        );
                        if help_response.clicked() {
                            open_help = true;
                        }
                    });
                });

                ui.add_space(8.0);
                let bar_stroke = if self.input_focused {
                    crate::theme::with_alpha(crate::theme::accent(), 190)
                } else {
                    crate::theme::with_alpha(crate::theme::border(), 70)
                };
                let (bar_rect, _) = ui.allocate_exact_size(
                    Vec2::new(ui.available_width(), 56.0),
                    egui::Sense::hover(),
                );
                ui.painter().rect_filled(
                    bar_rect,
                    egui::CornerRadius::same(28),
                    crate::theme::palette().field,
                );
                ui.painter().rect_stroke(
                    bar_rect,
                    egui::CornerRadius::same(28),
                    egui::Stroke::new(1.0, bar_stroke),
                    egui::StrokeKind::Inside,
                );
                let inner = bar_rect.shrink2(Vec2::new(18.0, 0.0));
                let response = ui
                    .scope_builder(
                        egui::UiBuilder::new()
                            .max_rect(inner)
                            .layout(egui::Layout::left_to_right(egui::Align::Center)),
                        |ui| {
                            ui.set_clip_rect(inner);
                            ui.spacing_mut().item_spacing.x = 10.0;
                            let (icon_rect, _) =
                                ui.allocate_exact_size(Vec2::splat(20.0), egui::Sense::hover());
                            paint_magnifier(
                                ui.painter(),
                                icon_rect.center(),
                                7.0,
                                crate::theme::fg_alpha(180),
                            );
                            let edit = egui::TextEdit::singleline(&mut self.query)
                                .id(egui::Id::unique("search-input"))
                                .hint_text("Cerca in documenti, post-it e note audio…")
                                .font(egui::FontId::proportional(16.0))
                                .margin(egui::Margin::same(0))
                                .frame(egui::Frame::NONE)
                                .align(egui::Align2::LEFT_CENTER)
                                .min_size(Vec2::new(0.0, 26.0))
                                .desired_width(ui.available_width().max(40.0));
                            ui.add_enabled(interactive, edit)
                        },
                    )
                    .inner;
                if response.has_focus() {
                    self.input_focused = true;
                } else if self.input_focused {
                    self.input_focused = false;
                }
                let enter = ui.input(|input| input.key_pressed(egui::Key::Enter))
                    && (response.has_focus() || response.lost_focus());
                if interactive && enter && !busy {
                    submit = true;
                }

                ui.add_space(10.0);
                let can_query = interactive && !busy;
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing.x = 10.0;
                    if m3_button(ui, "Cerca", can_query, M3Button::Filled).clicked() {
                        submit = true;
                    }
                    if m3_button(
                        ui,
                        "Forza indicizzazione ora",
                        interactive && !busy,
                        M3Button::Tonal,
                    )
                    .clicked()
                    {
                        start_index = true;
                    }
                });

                ui.add_space(10.0);
                if !self.status.is_empty() {
                    egui::Frame::new()
                        .fill(crate::theme::palette().field)
                        .corner_radius(egui::CornerRadius::same(14))
                        .inner_margin(egui::Margin::symmetric(12, 7))
                        .show(ui, |ui| {
                            ui.add(
                                egui::Label::new(
                                    egui::RichText::new(&self.status)
                                        .size(12.0)
                                        .color(crate::theme::fg_alpha(205)),
                                )
                                .wrap(),
                            );
                        });
                }
                if self.item_count > 0 || self.chunk_count > 0 {
                    ui.add_space(4.0);
                    ui.label(
                        egui::RichText::new(format!(
                            "{} documenti · {} blocchi · {}",
                            self.item_count,
                            self.chunk_count,
                            if self.semantic {
                                "semantica"
                            } else {
                                "lessicale"
                            }
                        ))
                        .size(11.0)
                        .color(crate::theme::fg_alpha(165)),
                    );
                }
                if let Some(error) = &self.error {
                    ui.add_space(6.0);
                    m3_banner(ui, error, crate::theme::danger(), 12.0);
                }
                if let Some(model_error) = &self.model_error {
                    if self.error.as_deref() != Some(model_error.as_str()) {
                        ui.add_space(6.0);
                        m3_banner(ui, model_error, crate::theme::warning(), 11.0);
                    }
                }

                ui.add_space(8.0);
                if self.hits.is_empty() {
                    if !busy && !self.status.is_empty() && self.error.is_none() {
                        ui.label(
                            egui::RichText::new("Nessun risultato.")
                                .size(13.0)
                                .color(crate::theme::fg_alpha(170)),
                        );
                    }
                } else {
                    ui.label(
                        egui::RichText::new("Tocca un risultato per aprirlo")
                            .size(11.0)
                            .color(crate::theme::fg_alpha(190)),
                    );
                    ui.add_space(6.0);
                    let hits = self.hits.clone();
                    let ctx = ui.ctx().clone();
                    let max_height = ui.available_height().max(0.0);
                    let mut clicked_hit: Option<SearchHit> = None;
                    let draw_hit_text = |ui: &mut egui::Ui,
                                         hit: &SearchHit,
                                         fg: Color32,
                                         soft_fg: Color32| {
                        let note = hit.note_open.is_some();
                        let (chip_bg, chip_fg) = if note {
                            (crate::theme::with_alpha(fg, 36), fg)
                        } else {
                            (crate::theme::accent_soft(), crate::theme::on_accent())
                        };
                        let snippet_color = if note {
                            fg
                        } else {
                            crate::theme::fg_alpha(210)
                        };
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 8.0;
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    m3_chip(
                                        ui,
                                        &format!("{:.3}", hit.score),
                                        chip_bg,
                                        chip_fg,
                                        11.0,
                                    );
                                    ui.with_layout(
                                        egui::Layout::left_to_right(egui::Align::Min),
                                        |ui| {
                                            ui.add(
                                                egui::Label::new(
                                                    egui::RichText::new(&hit.title)
                                                        .size(15.0)
                                                        .strong()
                                                        .color(fg),
                                                )
                                                .truncate(),
                                            );
                                        },
                                    );
                                },
                            );
                        });
                        let meta = if note {
                            hit.kind.clone()
                        } else {
                            format!("{} · {}", hit.kind, hit.path)
                        };
                        ui.add(
                            egui::Label::new(egui::RichText::new(meta).size(11.0).color(soft_fg))
                                .truncate(),
                        );
                        ui.add(
                            egui::Label::new(
                                egui::RichText::new(&hit.snippet)
                                    .size(12.0)
                                    .color(snippet_color),
                            )
                            .wrap(),
                        );
                    };
                    if max_height > 0.0 {
                        egui::ScrollArea::vertical()
                            .auto_shrink([false, false])
                            .max_height(max_height)
                            .show(ui, |ui| {
                                for (index, hit) in hits.iter().enumerate() {
                                    let (bg, fg, soft_fg) = result_colors(hit);
                                    let frame_out = egui::Frame::new()
                                        .fill(bg)
                                        .corner_radius(egui::CornerRadius::same(18))
                                        .inner_margin(egui::Margin::same(12))
                                        .stroke(egui::Stroke::new(
                                            1.0,
                                            crate::theme::with_alpha(crate::theme::border(), 70),
                                        ))
                                        .show(ui, |ui| {
                                            ui.set_min_width(ui.available_width());
                                            if hit.kind == "image" {
                                                let texture = self.thumbnail(&ctx, &hit.path);
                                                ui.horizontal(|ui| {
                                                    ui.spacing_mut().item_spacing.x = 10.0;
                                                    if let Some(texture) = &texture {
                                                        let (cell, _) = ui.allocate_exact_size(
                                                            Vec2::splat(76.0),
                                                            egui::Sense::hover(),
                                                        );
                                                        ui.painter().rect_filled(
                                                            cell,
                                                            egui::CornerRadius::same(14),
                                                            crate::theme::palette().field,
                                                        );
                                                        let size = texture.size_vec2();
                                                        let scale = (72.0 / size.x.max(1.0))
                                                            .min(72.0 / size.y.max(1.0));
                                                        let draw_size = Vec2::new(
                                                            size.x.max(1.0) * scale,
                                                            size.y.max(1.0) * scale,
                                                        );
                                                        let image_rect =
                                                            egui::Rect::from_center_size(
                                                                cell.center(),
                                                                draw_size,
                                                            );
                                                        ui.painter().image(
                                                            texture.id(),
                                                            image_rect,
                                                            egui::Rect::from_min_max(
                                                                egui::Pos2::ZERO,
                                                                egui::Pos2::new(1.0, 1.0),
                                                            ),
                                                            Color32::WHITE,
                                                        );
                                                        ui.painter().rect_stroke(
                                                            cell,
                                                            egui::CornerRadius::same(14),
                                                            egui::Stroke::new(
                                                                1.0,
                                                                crate::theme::with_alpha(
                                                                    crate::theme::border(),
                                                                    110,
                                                                ),
                                                            ),
                                                            egui::StrokeKind::Inside,
                                                        );
                                                    }
                                                    ui.vertical(|ui| {
                                                        ui.set_min_width(ui.available_width());
                                                        draw_hit_text(ui, hit, fg, soft_fg);
                                                    });
                                                });
                                            } else {
                                                draw_hit_text(ui, hit, fg, soft_fg);
                                            }
                                        });
                                    let response = ui
                                        .interact(
                                            frame_out.response.rect,
                                            ui.scope_id().with(("search-hit", index)),
                                            egui::Sense::click(),
                                        )
                                        .on_hover_cursor(egui::CursorIcon::PointingHand);
                                    if response.hovered() {
                                        ui.painter().rect_filled(
                                            frame_out.response.rect,
                                            egui::CornerRadius::same(18),
                                            crate::theme::with_alpha(
                                                crate::theme::fg(),
                                                if response.is_pointer_button_down_on() {
                                                    24
                                                } else {
                                                    12
                                                },
                                            ),
                                        );
                                    }
                                    if response.clicked() {
                                        clicked_hit = Some(hit.clone());
                                    }
                                    ui.add_space(10.0);
                                }
                            });
                    }
                    if let Some(hit) = clicked_hit {
                        if let Some(open) = hit.note_open.clone() {
                            self.pending_note_open = Some(open);
                        } else {
                            self.preview_hit = Some(hit);
                            self.options_open = false;
                            self.help_open = false;
                            self.preview_error = None;
                        }
                    }
                }
            },
        );

        if open_help {
            self.help_open = true;
            self.options_open = false;
        }
        if open_options {
            self.options_open = true;
            self.help_open = false;
        }
        if submit {
            self.start_query();
        }
        if start_index {
            self.pending_full_index = false;
            self.start_index(IndexMode::Full);
        }
    }

    fn thumbnail(&mut self, ctx: &egui::Context, path: &str) -> Option<egui::TextureHandle> {
        if let Some(cached) = self.thumbnails.get(path) {
            return cached.clone();
        }
        if self.thumbnails.len() >= 64 {
            self.thumbnails.clear();
        }
        let texture = image::open(path).ok().map(|image| {
            let thumb = image.thumbnail(128, 128).to_rgba8();
            let (width, height) = thumb.dimensions();
            let color = egui::ColorImage::from_rgba_unmultiplied(
                [width as usize, height as usize],
                thumb.as_raw(),
            );
            ctx.load_texture(
                format!("search-thumb-{path}"),
                color,
                egui::TextureOptions::LINEAR,
            )
        });
        self.thumbnails.insert(path.to_string(), texture.clone());
        texture
    }

    fn start_query(&mut self) {
        if self.busy {
            return;
        }
        let query = self.query.trim().to_string();
        if query.is_empty() {
            self.status = "Scrivi qualcosa da cercare".to_string();
            return;
        }
        let all_files_access = crate::bridge::has_all_files_access();
        self.all_files_access = all_files_access;
        if self.any_extra_selected() && all_files_access {
            self.error = None;
            self.hits.clear();
            self.thumbnails.clear();
            self.preview_hit = None;
            self.preview_texture = None;
            self.preview_error = None;
            self.semantic = false;
            self.queued_query = Some(query);
            if self.start_index(IndexMode::Incremental) {
                return;
            }
            if let Some(query) = self.queued_query.take() {
                self.send_query_job(query);
            }
            return;
        }
        self.send_query_job(query);
    }

    fn send_query_job(&mut self, query: String) {
        if self.worker_tx.send(Job::Query(query)).is_err() {
            self.status = "Worker ricerca non attivo".to_string();
            self.busy = false;
            return;
        }
        self.busy = true;
        self.error = None;
        self.hits.clear();
        self.thumbnails.clear();
        self.preview_hit = None;
        self.preview_texture = None;
        self.preview_error = None;
        self.semantic = false;
        self.status = "Cerco…".to_string();
    }

    fn try_start_pending_index(&mut self) {
        if self.busy || !self.pending_full_index {
            return;
        }
        let all_files_access = crate::bridge::has_all_files_access();
        self.all_files_access = all_files_access;
        if self.any_extra_selected() && !all_files_access {
            if self.error.as_deref() != Some(PERMISSION_ERROR) {
                self.error = Some(PERMISSION_ERROR.to_string());
            }
            return;
        }
        if self.start_index(IndexMode::Full) {
            self.pending_full_index = false;
        }
    }

    fn start_index(&mut self, mode: IndexMode) -> bool {
        if self.busy {
            return false;
        }
        let all_files_access = crate::bridge::has_all_files_access();
        self.all_files_access = all_files_access;
        if self.any_extra_selected() && !all_files_access {
            self.all_files_access = false;
            self.error = Some(PERMISSION_ERROR.to_string());
            self.status = "Indicizzazione non avviata".to_string();
            return false;
        }
        let mut roots = vec![self.docs_dir.clone()];
        roots.extend(self.external_roots());
        if self.worker_tx.send(Job::Index { roots, mode }).is_err() {
            self.error = Some("Worker ricerca non attivo".to_string());
            self.status = "Worker ricerca non attivo".to_string();
            self.busy = false;
            return false;
        }
        self.busy = true;
        self.error = None;
        self.options_notice = None;
        if mode == IndexMode::Full {
            self.preview_hit = None;
            self.preview_texture = None;
            self.preview_error = None;
        }
        self.status = match mode {
            IndexMode::Full => "Forza indicizzazione…".to_string(),
            IndexMode::Incremental => "Aggiorno indice…".to_string(),
        };
        self.last_auto_scan = Some(Instant::now());
        true
    }

    fn start_clear(&mut self) {
        if self.busy {
            return;
        }
        if self.worker_tx.send(Job::Clear).is_err() {
            self.status = "Worker ricerca non attivo".to_string();
            self.busy = false;
            return;
        }
        self.busy = true;
        self.error = None;
        self.preview_hit = None;
        self.preview_texture = None;
        self.preview_error = None;
        self.status = "Svuoto indice…".to_string();
    }

    fn handle_message(&mut self, message: SearchMsg) {
        match message {
            SearchMsg::Progress {
                current,
                total,
                chunks,
            } => {
                if self.auto_status_backup.is_none() {
                    self.status = format!("Indicizzo {current}/{total} · {chunks} blocchi");
                }
            }
            SearchMsg::ModelState { ready, error } => {
                self.model_ready = Some(ready);
                self.model_error = error;
            }
            SearchMsg::IndexDone {
                items,
                chunks,
                elapsed_ms,
                error,
                incremental,
                changed,
            } => {
                self.busy = false;
                self.item_count = items;
                self.chunk_count = chunks;
                if incremental {
                    if error.is_some() {
                        self.error = error;
                    }
                    if let Some(previous_status) = self.auto_status_backup.take() {
                        self.status = previous_status;
                    } else if changed && self.hits.is_empty() {
                        self.status = format!(
                            "Indice aggiornato: {items} documenti, {chunks} blocchi · {elapsed_ms} ms"
                        );
                    }
                } else {
                    self.auto_status_backup = None;
                    self.hits.clear();
                    self.thumbnails.clear();
                    self.error = error;
                    self.status = if items == 0 {
                        format!("Nessun documento indicizzato · {elapsed_ms} ms")
                    } else {
                        format!(
                            "Indice aggiornato: {items} documenti, {chunks} blocchi · {elapsed_ms} ms"
                        )
                    };
                }
                if let Some(query) = self.queued_query.take() {
                    self.send_query_job(query);
                }
            }
            SearchMsg::Cleared { error } => {
                self.busy = false;
                self.item_count = 0;
                self.chunk_count = 0;
                self.hits.clear();
                self.thumbnails.clear();
                self.error = error;
                self.status = "Indice svuotato".to_string();
                self.auto_status_backup = None;
                self.last_auto_scan = Some(Instant::now());
            }
            SearchMsg::Results {
                hits,
                elapsed_ms,
                semantic,
                error,
            } => {
                self.busy = false;
                self.semantic = semantic;
                self.hits = hits;
                self.error = error;
                self.status = if self.hits.is_empty() {
                    format!("Nessun risultato · {elapsed_ms} ms")
                } else {
                    format!(
                        "{} risultati · {elapsed_ms} ms · {}",
                        self.hits.len(),
                        if semantic { "semantica" } else { "lessicale" }
                    )
                };
            }
        }
    }

    fn model_status_text(&self) -> String {
        if let Some(error) = &self.model_error {
            return error.clone();
        }
        if self.model_ready == Some(true) {
            return "Modello pronto (multilingual-e5-small)".to_string();
        }
        if model_files_present(&self.model_dir) {
            "Modello presente (multilingual-e5-small)".to_string()
        } else {
            format!("Modello non trovato in {}", self.model_dir.display())
        }
    }
}

struct Worker {
    jobs: Receiver<Job>,
    tx: Sender<SearchMsg>,
    docs_dir: PathBuf,
    model_dir: PathBuf,
    index_path: PathBuf,
    model: Option<TextEmbedding>,
    model_error: Option<String>,
    index: Option<SearchIndex>,
    notes: Vec<SearchNote>,
    note_chunks: Vec<NoteChunk>,
    notes_embedded: bool,
    embedding_cache: HashMap<String, Vec<f32>>,
}

impl Worker {
    fn run(mut self) {
        while let Ok(job) = self.jobs.recv() {
            match job {
                Job::Index { roots, mode } => self.index_docs(&roots, mode),
                Job::Query(query) => self.query(&query),
                Job::SetNotes(notes) => self.set_notes(notes),
                Job::Clear => self.clear(),
            }
        }
    }

    fn set_notes(&mut self, notes: Vec<SearchNote>) {
        self.notes = notes;
        self.note_chunks.clear();
        for (item, note) in self.notes.iter().enumerate() {
            for text in chunk_text(&note.text, MAX_CHUNKS_PER_FILE) {
                if text.is_empty() {
                    continue;
                }
                let vector = self.embedding_cache.get(&text).cloned().unwrap_or_default();
                self.note_chunks.push(NoteChunk { item, text, vector });
            }
        }
        self.notes_embedded = self
            .note_chunks
            .iter()
            .all(|chunk| !chunk.vector.is_empty());
    }

    fn ensure_model(&mut self) -> Result<(), String> {
        if self.model.is_some() {
            return Ok(());
        }
        let model_dir = self.model_dir.clone();
        let tx = self.tx.clone();
        let loaded = (|| -> Result<TextEmbedding, String> {
            if !model_files_present(&model_dir) {
                log::info!("search: scarico modello embedding");
                let _ = tx.send(SearchMsg::ModelState {
                    ready: false,
                    error: Some("Scarico modello embedding…".to_string()),
                });
                if !crate::bridge::download_embedding_model() {
                    return Err(format!(
                        "Modello embedding non presente e download non riuscito in {}",
                        model_dir.display()
                    ));
                }
            }
            if !model_files_present(&model_dir) {
                return Err(format!("Modello non trovato in {}", model_dir.display()));
            }
            let read = |name: &str| {
                fs::read(model_dir.join(name))
                    .map_err(|error| format!("Modello non leggibile ({name}): {error}"))
            };
            let onnx_file = read("model_quantized.onnx")?;
            let tokenizer_files = TokenizerFiles {
                tokenizer_file: read("tokenizer.json")?,
                config_file: read("config.json")?,
                special_tokens_map_file: read("special_tokens_map.json")?,
                tokenizer_config_file: read("tokenizer_config.json")?,
            };
            let model = UserDefinedEmbeddingModel::new(onnx_file, tokenizer_files)
                .with_pooling(Pooling::Mean)
                .with_quantization(QuantizationMode::Dynamic);
            let options = InitOptionsUserDefined::default()
                .with_max_length(256)
                .with_intra_threads(4);
            TextEmbedding::try_new_from_user_defined(model, options)
                .map_err(|error| format!("Modello non caricato: {error}"))
        })();

        match loaded {
            Ok(model) => {
                log::info!("search model caricato da {}", model_dir.display());
                self.model = Some(model);
                self.model_error = None;
                let _ = self.tx.send(SearchMsg::ModelState {
                    ready: true,
                    error: None,
                });
                Ok(())
            }
            Err(error) => {
                log::warn!("search model non disponibile: {error}");
                self.model = None;
                self.model_error = Some(error.clone());
                let _ = self.tx.send(SearchMsg::ModelState {
                    ready: false,
                    error: Some(error.clone()),
                });
                Err(error)
            }
        }
    }

    fn embed(&mut self, text: &str) -> Option<Vec<f32>> {
        let result = {
            let model = self.model.as_mut()?;
            model.embed([text], None)
        };
        match result {
            Ok(mut vectors) => {
                let mut vector = vectors.pop().unwrap_or_default();
                normalize_vector(&mut vector);
                if vector.is_empty() {
                    None
                } else {
                    Some(vector)
                }
            }
            Err(error) => {
                let message = format!("Errore embedding: {error}");
                log::warn!("{message}");
                self.model = None;
                self.model_error = Some(message.clone());
                let _ = self.tx.send(SearchMsg::ModelState {
                    ready: false,
                    error: Some(message),
                });
                None
            }
        }
    }

    fn index_docs(&mut self, roots: &[PathBuf], mode: IndexMode) {
        let started = Instant::now();
        if let Err(error) = fs::create_dir_all(&self.docs_dir) {
            let error = format!(
                "Cartella documenti non accessibile ({}): {error}",
                self.docs_dir.display()
            );
            log::warn!("{error}");
            let _ = self.tx.send(SearchMsg::IndexDone {
                items: 0,
                chunks: 0,
                elapsed_ms: started.elapsed().as_millis() as u64,
                error: Some(error),
                incremental: mode == IndexMode::Incremental,
                changed: false,
            });
            return;
        }

        let old_index = if mode == IndexMode::Incremental {
            match self.index.take() {
                Some(index) => Some(index),
                None => match load_index(&self.index_path) {
                    Ok(index) => index,
                    Err(error) => {
                        log::warn!("search index non leggibile: {error}");
                        None
                    }
                },
            }
        } else {
            None
        };

        let mut previous: HashMap<String, (IndexItem, Vec<IndexChunk>)> = HashMap::new();
        if let Some(old) = old_index {
            let SearchIndex {
                items: old_items,
                chunks: old_chunks,
            } = old;
            let mut chunks_by_item: Vec<Vec<IndexChunk>> =
                old_items.iter().map(|_| Vec::new()).collect();
            for chunk in old_chunks {
                if let Some(bucket) = chunks_by_item.get_mut(chunk.item) {
                    bucket.push(chunk);
                }
            }
            for (index, item) in old_items.into_iter().enumerate() {
                let chunks = std::mem::take(&mut chunks_by_item[index]);
                previous.insert(item.path.clone(), (item, chunks));
            }
        }

        let mut failed_roots: Vec<PathBuf> = Vec::new();
        let mut all_paths = Vec::new();
        for root in roots {
            if !root.is_dir() {
                failed_roots.push(root.clone());
                continue;
            }
            if !collect_docs(root, &mut all_paths) {
                failed_roots.push(root.clone());
            }
        }
        for root in &failed_roots {
            let root_path = root.as_path();
            if previous
                .keys()
                .any(|path| Path::new(path).starts_with(root_path))
            {
                log::warn!(
                    "search: cartella non accessibile, mantengo le voci esistenti: {}",
                    root.display()
                );
            }
        }
        let mut seen_paths = HashSet::new();
        let candidate_paths: Vec<PathBuf> = all_paths
            .into_iter()
            .filter(|path| {
                path.extension()
                    .and_then(|ext| ext.to_str())
                    .map(|ext| DOC_EXTENSIONS.contains(&ext.to_ascii_lowercase().as_str()))
                    .unwrap_or(false)
            })
            .filter(|path| seen_paths.insert(path.clone()))
            .collect();

        let mut skipped = 0usize;
        let mut unreadable_paths: HashSet<String> = HashSet::new();
        let mut candidates: Vec<(PathBuf, u64, u64)> = Vec::new();
        for path in candidate_paths {
            let metadata = match fs::metadata(&path) {
                Ok(metadata) => metadata,
                Err(error) => {
                    log::warn!("search: metadati non letti per {}: {error}", path.display());
                    unreadable_paths.insert(path.to_string_lossy().to_string());
                    skipped += 1;
                    continue;
                }
            };
            if metadata.len() > MAX_FILE_BYTES {
                skipped += 1;
                continue;
            }
            let mtime = metadata
                .modified()
                .ok()
                .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
                .map(|duration| duration.as_millis() as u64)
                .unwrap_or(0);
            candidates.push((path, mtime, metadata.len()));
        }
        let file_limit_exceeded = candidates.len() > MAX_FILES;
        candidates.sort_by(|left, right| right.1.cmp(&left.1).then_with(|| left.0.cmp(&right.0)));
        if file_limit_exceeded {
            candidates.truncate(MAX_FILES);
        }
        let total = candidates.len();
        let mut model_files_ready = model_files_present(&self.model_dir);

        let mut index = SearchIndex::default();
        let mut chunk_total = 0usize;
        let mut truncated = false;
        let mut added = 0usize;
        let mut reused = 0usize;
        let mut removed = 0usize;
        let mut model_checked = false;
        let mut embed_enabled = false;
        let mut model_error: Option<String> = None;

        for (position, (path, mtime, size)) in candidates.iter().enumerate() {
            if chunk_total >= MAX_TOTAL_CHUNKS {
                truncated = true;
                break;
            }
            let path_string = path.to_string_lossy().to_string();
            let mut backup = previous.remove(&path_string);
            let reusable = mode == IndexMode::Incremental
                && backup.as_ref().map_or(false, |(old_item, old_chunks)| {
                    old_item.mtime == *mtime
                        && old_item.size == *size
                        && !old_chunks.is_empty()
                        && !(model_files_ready
                            && old_chunks.iter().any(|chunk| chunk.vector.is_empty()))
                });
            if reusable {
                let entry = backup.take().expect("reusable entry");
                append_previous_entry(&mut index, &mut chunk_total, &mut truncated, entry);
                reused += 1;
                let _ = self.tx.send(SearchMsg::Progress {
                    current: position + 1,
                    total,
                    chunks: chunk_total,
                });
                continue;
            }
            if !model_checked {
                model_checked = true;
                let model_result = self.ensure_model();
                embed_enabled = model_result.is_ok();
                if embed_enabled {
                    model_files_ready = true;
                }
                model_error = self.model_error.clone();
                if let Err(error) = model_result {
                    if model_error.is_none() {
                        model_error = Some(error);
                    }
                }
            }

            let extension = path
                .extension()
                .and_then(|ext| ext.to_str())
                .unwrap_or("")
                .to_ascii_lowercase();
            let is_image = matches!(extension.as_str(), "jpg" | "jpeg" | "png" | "webp");
            let (text, item_kind) = if is_image {
                let path_string = path.to_string_lossy();
                let analysis = crate::bridge::analyze_image(&path_string)
                    .and_then(|json| serde_json::from_str::<serde_json::Value>(&json).ok());
                let labels = analysis
                    .as_ref()
                    .and_then(|value| value.get("labels"))
                    .and_then(|value| value.as_str())
                    .unwrap_or("")
                    .trim()
                    .to_string();
                let ocr = analysis
                    .as_ref()
                    .and_then(|value| value.get("ocr"))
                    .and_then(|value| value.as_str())
                    .unwrap_or("")
                    .trim()
                    .to_string();
                let mut combined = labels.clone();
                if !ocr.is_empty() {
                    if !combined.is_empty() {
                        combined.push_str(". ");
                    }
                    combined.push_str(&ocr);
                }
                let combined = augment_image_text(&labels, &combined);
                (combined, "image".to_string())
            } else {
                match read_document(path, &extension) {
                    Ok(text) => (text, extension.clone()),
                    Err(error) => {
                        log::warn!("search: {} non letto: {error}", path.display());
                        if let Some(entry) = backup.take() {
                            append_previous_entry(
                                &mut index,
                                &mut chunk_total,
                                &mut truncated,
                                entry,
                            );
                        } else {
                            skipped += 1;
                        }
                        let _ = self.tx.send(SearchMsg::Progress {
                            current: position + 1,
                            total,
                            chunks: chunk_total,
                        });
                        continue;
                    }
                }
            };
            if text.trim().is_empty() {
                log::warn!("search: {} senza testo riconosciuto", path.display());
                if let Some(entry) = backup.take() {
                    append_previous_entry(&mut index, &mut chunk_total, &mut truncated, entry);
                } else {
                    skipped += 1;
                }
                let _ = self.tx.send(SearchMsg::Progress {
                    current: position + 1,
                    total,
                    chunks: chunk_total,
                });
                continue;
            }
            let pieces = chunk_text(&text, MAX_CHUNKS_PER_FILE);
            let mut pushed = false;
            if !pieces.is_empty() {
                let item_index = index.items.len();
                let mut file_chunks = Vec::new();
                for piece in pieces {
                    if chunk_total + file_chunks.len() >= MAX_TOTAL_CHUNKS {
                        truncated = true;
                        break;
                    }
                    let vector = if embed_enabled {
                        match self.embed(&format!("passage: {piece}")) {
                            Some(vector) => Some(vector),
                            None => {
                                embed_enabled = false;
                                model_error = self.model_error.clone();
                                None
                            }
                        }
                    } else {
                        None
                    };
                    file_chunks.push(IndexChunk {
                        item: item_index,
                        text: piece,
                        vector: vector.unwrap_or_default(),
                    });
                }
                if !file_chunks.is_empty() {
                    let title = path
                        .file_stem()
                        .and_then(|stem| stem.to_str())
                        .filter(|stem| !stem.is_empty())
                        .map(|stem| stem.to_string())
                        .unwrap_or_else(|| {
                            path.file_name()
                                .map(|name| name.to_string_lossy().to_string())
                                .unwrap_or_else(|| path.to_string_lossy().to_string())
                        });
                    index.items.push(IndexItem {
                        path: path_string,
                        title,
                        kind: item_kind,
                        mtime: *mtime,
                        size: *size,
                    });
                    chunk_total += file_chunks.len();
                    index.chunks.extend(file_chunks);
                    if backup.take().is_some() {
                        removed += 1;
                    }
                    added += 1;
                    pushed = true;
                }
            }
            if !pushed {
                if let Some(entry) = backup.take() {
                    append_previous_entry(&mut index, &mut chunk_total, &mut truncated, entry);
                } else {
                    skipped += 1;
                }
            }
            let _ = self.tx.send(SearchMsg::Progress {
                current: position + 1,
                total,
                chunks: chunk_total,
            });
        }

        let mut remaining_entries: Vec<(String, (IndexItem, Vec<IndexChunk>))> =
            previous.into_iter().collect();
        remaining_entries.sort_by(|left, right| left.0.cmp(&right.0));
        for (path_string, entry) in remaining_entries {
            let failed_root = failed_roots
                .iter()
                .any(|root| Path::new(&path_string).starts_with(root.as_path()));
            if unreadable_paths.contains(&path_string) || failed_root {
                append_previous_entry(&mut index, &mut chunk_total, &mut truncated, entry);
            } else {
                removed += 1;
            }
        }
        let changed = mode == IndexMode::Full || added > 0 || removed > 0;
        let items = index.items.len();
        let chunks = index.chunks.len();
        let save_error = if changed {
            let error = save_index(&self.index_path, &index).err();
            if let Some(error) = &error {
                log::warn!("search index non salvato: {error}");
            }
            error
        } else {
            None
        };
        self.index = Some(index);

        let mut final_error = match (model_error, save_error, skipped) {
            (Some(model), Some(save), _) => Some(format!("{model}; indice non salvato: {save}")),
            (Some(model), None, 0) => Some(model),
            (Some(model), None, n) => Some(format!("{model}; {n} file ignorati")),
            (None, Some(save), _) => Some(format!("indice non salvato: {save}")),
            (None, None, 0) => None,
            (None, None, n) => Some(format!("{n} file non letti")),
        };
        if truncated {
            log::warn!(
                "search: limite di {MAX_TOTAL_CHUNKS} blocchi raggiunto, alcuni documenti non indicizzati"
            );
            if final_error.is_none() {
                final_error = Some(format!(
                    "Limite di {MAX_TOTAL_CHUNKS} blocchi raggiunto: alcuni documenti non sono stati indicizzati"
                ));
            }
        }
        if file_limit_exceeded {
            let message = format!(
                "Limite di {MAX_FILES} file raggiunto: alcuni file non sono stati indicizzati"
            );
            log::warn!("search: {message}");
            final_error = Some(match final_error {
                Some(existing) => format!("{existing}; {message}"),
                None => message,
            });
        }
        let elapsed_ms = started.elapsed().as_millis() as u64;
        let mode_label = match mode {
            IndexMode::Incremental => "incremental",
            IndexMode::Full => "full",
        };
        log::info!(
            "search index: mode={mode_label}, added={added}, reused={reused}, removed={removed}, {items} documenti, {chunks} blocchi, {elapsed_ms} ms, roots={}, docs={}",
            roots.len(),
            self.docs_dir.display()
        );
        let _ = self.tx.send(SearchMsg::IndexDone {
            items,
            chunks,
            elapsed_ms,
            error: final_error,
            incremental: mode == IndexMode::Incremental,
            changed,
        });
    }

    fn query(&mut self, query: &str) {
        let started = Instant::now();
        if self.index.is_none() {
            match load_index(&self.index_path) {
                Ok(Some(index)) => self.index = Some(index),
                Ok(None) => self.index = Some(SearchIndex::default()),
                Err(error) => {
                    log::warn!("search index non leggibile: {error}");
                    self.index = Some(SearchIndex::default());
                    let _ = self.tx.send(SearchMsg::Results {
                        hits: Vec::new(),
                        elapsed_ms: started.elapsed().as_millis() as u64,
                        semantic: false,
                        error: Some(
                            "Indice non leggibile. Premi Forza indicizzazione ora.".to_string(),
                        ),
                    });
                    return;
                }
            }
        }
        let is_empty = self
            .index
            .as_ref()
            .map(|index| index.chunks.is_empty())
            .unwrap_or(true)
            && self.note_chunks.is_empty();
        if is_empty {
            let _ = self.tx.send(SearchMsg::Results {
                hits: Vec::new(),
                elapsed_ms: started.elapsed().as_millis() as u64,
                semantic: false,
                error: Some("Indice vuoto. Premi Forza indicizzazione ora.".to_string()),
            });
            return;
        }

        let mut semantic_ready = self.ensure_model().is_ok();
        if semantic_ready && !self.notes_embedded && !self.note_chunks.is_empty() {
            let mut note_chunks = std::mem::take(&mut self.note_chunks);
            let mut failed = false;
            for chunk in &mut note_chunks {
                if !chunk.vector.is_empty() {
                    continue;
                }
                let text = chunk.text.clone();
                match self.embed(&format!("passage: {text}")) {
                    Some(vector) => {
                        chunk.vector = vector;
                        self.embedding_cache.insert(text, chunk.vector.clone());
                    }
                    None => {
                        failed = true;
                        break;
                    }
                }
            }
            self.note_chunks = note_chunks;
            if failed {
                self.notes_embedded = false;
                semantic_ready = false;
            } else {
                self.notes_embedded = true;
            }
        }
        let mut error = if semantic_ready {
            None
        } else {
            self.model_error.clone()
        };
        let mut query_vector: Option<Vec<f32>> = None;
        if semantic_ready {
            let prefixed = format!("query: {query}");
            if let Some(mut vector) = self.embed(&prefixed) {
                if vector.is_empty() {
                    error = Some("Embedding vuoto".to_string());
                } else {
                    vector.shrink_to_fit();
                    query_vector = Some(vector);
                }
            } else {
                error = self
                    .model_error
                    .clone()
                    .or_else(|| Some("Embedding non riuscito".to_string()));
            }
        }
        let query_lower = query.to_lowercase();
        let tokens = query_tokens(&query_lower);
        let index = match self.index.as_ref() {
            Some(index) => index,
            None => {
                let _ = self.tx.send(SearchMsg::Results {
                    hits: Vec::new(),
                    elapsed_ms: started.elapsed().as_millis() as u64,
                    semantic: false,
                    error: Some("Indice vuoto. Premi Forza indicizzazione ora.".to_string()),
                });
                return;
            }
        };

        let note_chunks = &self.note_chunks;
        let centroid = compute_centroid(&index.chunks, note_chunks);
        let query_centered = match (&query_vector, &centroid) {
            (Some(query_vector), Some(centroid))
                if query_vector.len() == centroid.len() && !centroid.is_empty() =>
            {
                let mut centered: Vec<f32> = query_vector
                    .iter()
                    .zip(centroid.iter())
                    .map(|(value, mean)| value - mean)
                    .collect();
                let norm = centered
                    .iter()
                    .map(|value| value * value)
                    .sum::<f32>()
                    .sqrt();
                if norm <= 1e-12 || !norm.is_finite() {
                    None
                } else {
                    normalize_vector(&mut centered);
                    Some(centered)
                }
            }
            _ => None,
        };
        let semantic = query_vector.is_some();
        let mut chunk_sem = vec![0.0f32; index.chunks.len()];
        let mut note_sem = vec![0.0f32; note_chunks.len()];
        let mut top_sem = 0.0f32;
        if let Some(query_vector) = &query_vector {
            if let (Some(query_centered), Some(centroid)) = (&query_centered, &centroid) {
                for (chunk_index, chunk) in index.chunks.iter().enumerate() {
                    let sem = cosine_centered(query_centered, &chunk.vector, centroid)
                        .unwrap_or_else(|| cosine(query_vector, &chunk.vector));
                    if sem.is_finite() {
                        chunk_sem[chunk_index] = sem;
                        if sem > top_sem {
                            top_sem = sem;
                        }
                    }
                }
                for (chunk_index, chunk) in note_chunks.iter().enumerate() {
                    let sem = cosine_centered(query_centered, &chunk.vector, centroid)
                        .unwrap_or_else(|| cosine(query_vector, &chunk.vector));
                    if sem.is_finite() {
                        note_sem[chunk_index] = sem;
                        if sem > top_sem {
                            top_sem = sem;
                        }
                    }
                }
            } else {
                for (chunk_index, chunk) in index.chunks.iter().enumerate() {
                    if chunk.vector.len() != query_vector.len() {
                        continue;
                    }
                    let sem = cosine(query_vector, &chunk.vector);
                    if sem.is_finite() {
                        chunk_sem[chunk_index] = sem;
                        if sem > top_sem {
                            top_sem = sem;
                        }
                    }
                }
                for (chunk_index, chunk) in note_chunks.iter().enumerate() {
                    if chunk.vector.len() != query_vector.len() {
                        continue;
                    }
                    let sem = cosine(query_vector, &chunk.vector);
                    if sem.is_finite() {
                        note_sem[chunk_index] = sem;
                        if sem > top_sem {
                            top_sem = sem;
                        }
                    }
                }
            }
        }
        let threshold = 0.30_f32.max(top_sem * 0.35);

        let mut best: HashMap<usize, (f32, usize, f32, usize)> = HashMap::new();
        let mut lexical_items: HashSet<usize> = HashSet::new();
        for (chunk_index, chunk) in index.chunks.iter().enumerate() {
            let chunk_words = word_set(&chunk.text);
            let matched = tokens
                .iter()
                .filter(|token| chunk_words.contains(token.as_str()))
                .count();
            if matched > 0 {
                lexical_items.insert(chunk.item);
            }
            let lexical = if tokens.is_empty() {
                0.0
            } else {
                matched as f32 / tokens.len() as f32
            };
            let sem_c = chunk_sem[chunk_index];
            let rank = if semantic {
                sem_c.max(0.0) + lexical * 0.35 + if matched > 0 { 0.05 } else { 0.0 }
            } else {
                lexical
            };
            let entry = best
                .entry(chunk.item)
                .or_insert((rank, chunk_index, sem_c, matched));
            if rank > entry.0 {
                *entry = (rank, chunk_index, sem_c, matched);
            }
        }

        let mut best_notes: HashMap<usize, (f32, usize, f32, usize)> = HashMap::new();
        let mut lexical_note_items: HashSet<usize> = HashSet::new();
        for (chunk_index, chunk) in note_chunks.iter().enumerate() {
            let chunk_words = word_set(&chunk.text);
            let matched = tokens
                .iter()
                .filter(|token| chunk_words.contains(token.as_str()))
                .count();
            if matched > 0 {
                lexical_note_items.insert(chunk.item);
            }
            let lexical = if tokens.is_empty() {
                0.0
            } else {
                matched as f32 / tokens.len() as f32
            };
            let sem_c = note_sem[chunk_index];
            let rank = if semantic {
                sem_c.max(0.0) + lexical * 0.35 + if matched > 0 { 0.05 } else { 0.0 }
            } else {
                lexical
            };
            let entry = best_notes
                .entry(chunk.item)
                .or_insert((rank, chunk_index, sem_c, matched));
            if rank > entry.0 {
                *entry = (rank, chunk_index, sem_c, matched);
            }
        }

        let ranked_files: Vec<(usize, f32, usize, f32, usize)> = best
            .into_iter()
            .filter(|(item, _)| *item < index.items.len())
            .filter(|(item, (_, _, sem_c, _))| {
                lexical_items.contains(item) || (semantic && *sem_c >= threshold)
            })
            .map(|(item, (rank, chunk_index, sem_c, matched))| {
                (item, rank, chunk_index, sem_c, matched)
            })
            .collect();
        let ranked_notes: Vec<(usize, f32, usize, f32, usize)> = best_notes
            .into_iter()
            .filter(|(item, _)| *item < self.notes.len())
            .filter(|(item, (_, _, sem_c, _))| {
                lexical_note_items.contains(item) || (semantic && *sem_c >= threshold)
            })
            .map(|(item, (rank, chunk_index, sem_c, matched))| {
                (item, rank, chunk_index, sem_c, matched)
            })
            .collect();
        let mut combined: Vec<(f32, bool, usize, usize)> = Vec::new();
        combined.extend(
            ranked_files
                .into_iter()
                .map(|(item, rank, chunk_index, _, _)| (rank, false, item, chunk_index)),
        );
        combined.extend(
            ranked_notes
                .into_iter()
                .map(|(item, rank, chunk_index, _, _)| (rank, true, item, chunk_index)),
        );
        combined.sort_by(|left, right| {
            right
                .0
                .partial_cmp(&left.0)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then_with(|| left.1.cmp(&right.1))
                .then_with(|| left.2.cmp(&right.2))
        });
        combined.truncate(MAX_HITS);

        let hits: Vec<SearchHit> = combined
            .into_iter()
            .map(|(rank, is_note, item_index, chunk_index)| {
                if is_note {
                    let note = &self.notes[item_index];
                    let chunk = &note_chunks[chunk_index];
                    SearchHit {
                        title: note.title.clone(),
                        score: rank.clamp(0.0, 1.0),
                        path: String::new(),
                        kind: note.kind_label.clone(),
                        snippet: make_snippet(&chunk.text, &tokens, &query_lower),
                        preview: make_preview(&chunk.text),
                        note_open: Some(note.open.clone()),
                    }
                } else {
                    let item = &index.items[item_index];
                    let chunk = &index.chunks[chunk_index];
                    SearchHit {
                        title: item.title.clone(),
                        score: rank.clamp(0.0, 1.0),
                        path: item.path.clone(),
                        kind: item.kind.clone(),
                        snippet: make_snippet(&chunk.text, &tokens, &query_lower),
                        preview: make_preview(&chunk.text),
                        note_open: None,
                    }
                }
            })
            .collect();

        let elapsed_ms = started.elapsed().as_millis() as u64;
        log::info!(
            "search query: {} risultati, {elapsed_ms} ms, semantic={semantic}",
            hits.len()
        );
        let _ = self.tx.send(SearchMsg::Results {
            hits,
            elapsed_ms,
            semantic,
            error,
        });
    }

    fn clear(&mut self) {
        let mut error = None;
        match fs::remove_file(&self.index_path) {
            Ok(()) => {}
            Err(failure) if failure.kind() == std::io::ErrorKind::NotFound => {}
            Err(failure) => {
                error = Some(format!("Indice non svuotato: {failure}"));
            }
        }
        if let Some(error) = &error {
            log::warn!("{error}");
        }
        self.index = Some(SearchIndex::default());
        log::info!("search index svuotato");
        let _ = self.tx.send(SearchMsg::Cleared { error });
    }
}

fn model_files_present(model_dir: &Path) -> bool {
    MODEL_FILES
        .iter()
        .all(|name| model_dir.join(name).is_file())
}

fn push_configured_root(roots: &mut Vec<PathBuf>, seen: &mut HashSet<PathBuf>, path: PathBuf) {
    if seen.insert(path.clone()) {
        roots.push(path);
    }
}

fn collect_docs(dir: &Path, out: &mut Vec<PathBuf>) -> bool {
    let Ok(dir_entries) = fs::read_dir(dir) else {
        return false;
    };
    let mut all_readable = true;
    let mut entries = Vec::new();
    for entry in dir_entries {
        match entry {
            Ok(entry) => entries.push(entry),
            Err(_) => all_readable = false,
        }
    }
    entries.sort_by_key(|entry| entry.file_name());
    for entry in entries {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if name.starts_with('.') {
            continue;
        }
        let path = entry.path();
        let Ok(file_type) = entry.file_type() else {
            continue;
        };
        if file_type.is_dir() {
            if !collect_docs(&path, out) {
                all_readable = false;
            }
        } else if file_type.is_file() {
            out.push(path);
        }
    }
    all_readable
}

fn read_document(path: &Path, extension: &str) -> Result<String, String> {
    match extension {
        "pdf" => pdf_extract::extract_text(path).map_err(|error| error.to_string()),
        "html" | "htm" => {
            let bytes = fs::read(path).map_err(|error| error.to_string())?;
            Ok(strip_html(&String::from_utf8_lossy(&bytes)))
        }
        _ => {
            let bytes = fs::read(path).map_err(|error| error.to_string())?;
            Ok(String::from_utf8_lossy(&bytes).into_owned())
        }
    }
}

fn strip_html(input: &str) -> String {
    let mut output = String::with_capacity(input.len());
    let mut chars = input.chars().peekable();
    let mut in_tag = false;
    while let Some(character) = chars.next() {
        if in_tag {
            if character == '>' {
                in_tag = false;
                output.push(' ');
            }
            continue;
        }
        if character == '<' {
            in_tag = true;
            continue;
        }
        if character == '&' {
            let mut entity = String::new();
            while let Some(&next) = chars.peek() {
                if next == ';' || entity.len() >= 10 || next.is_whitespace() {
                    break;
                }
                entity.push(next);
                chars.next();
            }
            if chars.peek() == Some(&';') {
                chars.next();
                if let Some(decoded) = decode_entity(&entity) {
                    output.push_str(decoded);
                    continue;
                }
                output.push('&');
                output.push_str(&entity);
                output.push(';');
                continue;
            }
            output.push('&');
            output.push_str(&entity);
            continue;
        }
        output.push(character);
    }
    collapse_whitespace(&output)
}

fn decode_entity(entity: &str) -> Option<&'static str> {
    match entity {
        "amp" => Some("&"),
        "lt" => Some("<"),
        "gt" => Some(">"),
        "quot" => Some("\""),
        "apos" => Some("'"),
        "#39" => Some("'"),
        "nbsp" => Some(" "),
        _ => None,
    }
}

fn collapse_whitespace(input: &str) -> String {
    input.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn chunk_text(text: &str, max_chunks: usize) -> Vec<String> {
    let chars: Vec<char> = text.chars().collect();
    if chars.is_empty() || max_chunks == 0 {
        return Vec::new();
    }
    let mut chunks = Vec::new();
    let mut start = 0usize;
    while start < chars.len() && chunks.len() < max_chunks {
        let mut end = (start + CHUNK_CHARS).min(chars.len());
        if end < chars.len() {
            let floor = start + CHUNK_CHARS / 2;
            let mut split = end;
            while split > floor && !chars[split - 1].is_whitespace() {
                split -= 1;
            }
            if split > floor {
                end = split;
            }
        }
        let mut chunk_start = start;
        while chunk_start < end && chars[chunk_start].is_whitespace() {
            chunk_start += 1;
        }
        let mut chunk_end = end;
        while chunk_end > chunk_start && chars[chunk_end - 1].is_whitespace() {
            chunk_end -= 1;
        }
        if chunk_end > chunk_start {
            chunks.push(chars[chunk_start..chunk_end].iter().collect());
        }
        if end >= chars.len() {
            break;
        }
        start = end.saturating_sub(CHUNK_OVERLAP).max(start + 1);
    }
    chunks
}

fn normalize_vector(vector: &mut [f32]) {
    let norm = vector.iter().map(|value| value * value).sum::<f32>().sqrt();
    if norm > 1e-12 && norm.is_finite() {
        for value in vector.iter_mut() {
            *value /= norm;
        }
    }
}

fn cosine(left: &[f32], right: &[f32]) -> f32 {
    if left.is_empty() || left.len() != right.len() {
        return 0.0;
    }
    let mut dot = 0.0f32;
    let mut left_norm = 0.0f32;
    let mut right_norm = 0.0f32;
    for (a, b) in left.iter().zip(right.iter()) {
        dot += a * b;
        left_norm += a * a;
        right_norm += b * b;
    }
    let denominator = (left_norm.sqrt() * right_norm.sqrt()).max(1e-12);
    dot / denominator
}

fn append_previous_entry(
    index: &mut SearchIndex,
    chunk_total: &mut usize,
    truncated: &mut bool,
    entry: (IndexItem, Vec<IndexChunk>),
) {
    let (item, chunks) = entry;
    let remaining = MAX_TOTAL_CHUNKS.saturating_sub(*chunk_total);
    let kept = chunks.len().min(remaining);
    if kept < chunks.len() {
        *truncated = true;
    }
    let item_index = index.items.len();
    for mut chunk in chunks.into_iter().take(kept) {
        chunk.item = item_index;
        index.chunks.push(chunk);
    }
    *chunk_total += kept;
    index.items.push(item);
}

fn cosine_centered(query_centered: &[f32], vector: &[f32], centroid: &[f32]) -> Option<f32> {
    if query_centered.is_empty()
        || vector.is_empty()
        || vector.len() != centroid.len()
        || query_centered.len() != vector.len()
    {
        return None;
    }
    let mut dot = 0.0f32;
    let mut norm = 0.0f32;
    let mut query_norm = 0.0f32;
    for (query, (value, mean)) in query_centered
        .iter()
        .zip(vector.iter().zip(centroid.iter()))
    {
        let centered = *value - *mean;
        dot += *query * centered;
        norm += centered * centered;
        query_norm += *query * *query;
    }
    if norm <= 1e-12
        || query_norm <= 1e-12
        || !norm.is_finite()
        || !query_norm.is_finite()
        || !dot.is_finite()
    {
        return None;
    }
    Some(dot / norm.sqrt())
}

fn compute_centroid(chunks: &[IndexChunk], note_chunks: &[NoteChunk]) -> Option<Vec<f32>> {
    let dimension = chunks
        .iter()
        .map(|chunk| &chunk.vector)
        .chain(note_chunks.iter().map(|chunk| &chunk.vector))
        .find(|vector| !vector.is_empty())
        .map(|vector| vector.len())?;
    let mut sum = vec![0.0f32; dimension];
    let mut count = 0usize;
    for vector in chunks
        .iter()
        .map(|chunk| &chunk.vector)
        .chain(note_chunks.iter().map(|chunk| &chunk.vector))
    {
        if vector.len() != dimension {
            continue;
        }
        for (total, value) in sum.iter_mut().zip(vector.iter()) {
            *total += *value;
        }
        count += 1;
    }
    if count < 2 {
        return None;
    }
    let scale = 1.0 / count as f32;
    for value in &mut sum {
        *value *= scale;
    }
    Some(sum)
}

fn word_set(text: &str) -> HashSet<String> {
    text.to_lowercase()
        .split(|character: char| !character.is_alphanumeric())
        .filter(|token| !token.is_empty())
        .map(|token| token.to_string())
        .collect()
}

fn is_stopword(token: &str) -> bool {
    matches!(
        token,
        "che"
            | "chi"
            | "cui"
            | "non"
            | "per"
            | "con"
            | "una"
            | "uno"
            | "un"
            | "il"
            | "lo"
            | "la"
            | "i"
            | "gli"
            | "le"
            | "di"
            | "da"
            | "in"
            | "su"
            | "tra"
            | "fra"
            | "e"
            | "o"
            | "a"
            | "al"
            | "alla"
            | "allo"
            | "ai"
            | "agli"
            | "alle"
            | "del"
            | "della"
            | "dello"
            | "dei"
            | "degli"
            | "delle"
            | "nel"
            | "nella"
            | "nello"
            | "nei"
            | "negli"
            | "nelle"
            | "sul"
            | "sulla"
            | "sullo"
            | "sui"
            | "sugli"
            | "sulle"
            | "come"
            | "dove"
            | "quando"
            | "cosa"
            | "quale"
            | "quali"
            | "sono"
            | "essere"
            | "avere"
            | "ha"
            | "ho"
            | "hanno"
            | "mi"
            | "ti"
            | "si"
            | "ci"
            | "vi"
            | "ne"
            | "me"
            | "te"
            | "se"
            | "mio"
            | "mia"
            | "tuo"
            | "tua"
            | "suo"
            | "sua"
            | "questo"
            | "questa"
            | "questi"
            | "queste"
            | "quello"
            | "quella"
            | "quelli"
            | "quelle"
            | "molto"
            | "poco"
            | "piu"
            | "più"
            | "anche"
            | "ma"
            | "poi"
            | "ora"
            | "dopo"
            | "prima"
            | "dentro"
            | "fuori"
            | "sopra"
            | "sotto"
            | "the"
            | "an"
            | "of"
            | "to"
            | "on"
            | "for"
            | "with"
            | "and"
            | "or"
            | "is"
            | "are"
            | "was"
            | "were"
            | "be"
            | "been"
            | "being"
            | "that"
            | "this"
            | "these"
            | "those"
            | "it"
            | "its"
            | "at"
            | "by"
            | "from"
            | "as"
            | "but"
            | "not"
            | "no"
            | "yes"
            | "do"
            | "does"
            | "did"
            | "have"
            | "has"
            | "had"
            | "can"
            | "could"
            | "should"
            | "would"
            | "will"
            | "want"
            | "find"
            | "show"
            | "my"
            | "your"
            | "our"
            | "their"
            | "about"
            | "into"
            | "over"
            | "under"
    )
}

fn query_tokens(query_lower: &str) -> Vec<String> {
    query_lower
        .split(|character: char| !character.is_alphanumeric())
        .filter(|token| token.chars().count() >= 2 && !is_stopword(token))
        .map(|token| token.to_string())
        .collect()
}

fn make_preview(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    if chars.len() <= 1500 {
        text.to_string()
    } else {
        let mut preview: String = chars[..1500].iter().collect();
        preview.push('…');
        preview
    }
}

const IMAGE_LABEL_AUGMENT: &[(&[&str], &str)] = &[
    (
        &["car", "vehicle", "automobile"],
        " auto automobile macchina veicolo auto sportiva auto da corsa",
    ),
    (&["dog"], " cane cucciolo"),
    (&["cat"], " gatto gatta"),
    (&["pharmacy"], " farmacia medicinale"),
    (
        &["receipt", "invoice", "bill"],
        " ricevuta fattura bolletta scontrino",
    ),
    (&["bicycle"], " bicicletta bici"),
    (&["motorcycle"], " moto motocicletta"),
    (&["food", "meal"], " cibo pasto"),
    (&["building", "house"], " edificio palazzo casa"),
    (&["person"], " persona"),
    (&["tree"], " albero"),
    (&["flower"], " fiore"),
    (&["beach", "sea", "ocean"], " spiaggia mare"),
    (&["mountain"], " montagna"),
    (&["street", "road"], " strada"),
    (&["sign"], " cartello insegna"),
    (&["text", "document", "paper"], " testo documento carta"),
    (&["animal"], " animale"),
];

fn augment_image_text(labels: &str, combined: &str) -> String {
    let words = word_set(labels);
    let mut output = combined.to_string();
    for (triggers, terms) in IMAGE_LABEL_AUGMENT {
        if words.iter().any(|word| {
            let word = word.as_str();
            triggers.iter().any(|trigger| {
                let trigger = *trigger;
                word == trigger || word.strip_suffix('s') == Some(trigger)
            })
        }) {
            output.push_str(terms);
        }
    }
    output
}

fn make_snippet(text: &str, tokens: &[String], query_lower: &str) -> String {
    let lower = text.to_lowercase();
    let mut found: Option<usize> = None;
    if !query_lower.is_empty() {
        if let Some(position) = lower.find(query_lower) {
            found = Some(position);
        }
    }
    for token in tokens {
        if let Some(position) = lower.find(token.as_str()) {
            found = Some(match found {
                Some(current) => current.min(position),
                None => position,
            });
        }
    }
    let chars: Vec<char> = text.chars().collect();
    if chars.is_empty() {
        return String::new();
    }
    let char_position = found
        .map(|byte_position| lower[..byte_position].chars().count())
        .unwrap_or(0)
        .min(chars.len());
    let start = char_position.saturating_sub(60);
    let end = (start + 220).min(chars.len());
    let mut snippet = String::new();
    if start > 0 {
        snippet.push('…');
    }
    snippet.extend(chars[start..end].iter());
    if end < chars.len() {
        snippet.push('…');
    }
    collapse_whitespace(&snippet)
}

fn save_index(path: &Path, index: &SearchIndex) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let bytes = bincode::serialize(index).map_err(|error| error.to_string())?;
    let temporary = path.with_extension("bin.tmp");
    fs::write(&temporary, bytes).map_err(|error| error.to_string())?;
    fs::rename(&temporary, path).map_err(|error| error.to_string())?;
    Ok(())
}

fn load_index(path: &Path) -> Result<Option<SearchIndex>, String> {
    match fs::read(path) {
        Ok(bytes) => bincode::deserialize(&bytes)
            .map(Some)
            .map_err(|error| error.to_string()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error.to_string()),
    }
}

#[derive(Clone, Copy, PartialEq)]
enum M3Button {
    Filled,
    Tonal,
    Outlined,
    Text,
}

fn m3_button(ui: &mut egui::Ui, label: &str, enabled: bool, kind: M3Button) -> egui::Response {
    m3_button_sized(ui, label, enabled, kind, 40.0, 14.0, 18.0)
}

fn m3_button_sized(
    ui: &mut egui::Ui,
    label: &str,
    enabled: bool,
    kind: M3Button,
    height: f32,
    font_size: f32,
    pad_x: f32,
) -> egui::Response {
    let text_color = match kind {
        M3Button::Filled if enabled => crate::theme::on_accent(),
        M3Button::Filled => crate::theme::with_alpha(crate::theme::on_accent(), 120),
        _ if enabled => crate::theme::fg(),
        _ => crate::theme::fg_alpha(110),
    };
    let galley = ui.painter().layout_no_wrap(
        label.to_owned(),
        egui::FontId::proportional(font_size),
        text_color,
    );
    let desired = Vec2::new(galley.size().x + pad_x * 2.0, height);
    let sense = if enabled {
        egui::Sense::click()
    } else {
        egui::Sense::hover()
    };
    let (rect, response) = ui.allocate_exact_size(desired, sense);
    let response = if enabled {
        response.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        response
    };
    if ui.is_rect_visible(rect) {
        let radius = egui::CornerRadius::same((height / 2.0).min(24.0) as u8);
        let fill = match kind {
            M3Button::Filled => {
                if enabled {
                    crate::theme::accent_soft()
                } else {
                    crate::theme::with_alpha(crate::theme::accent_soft(), 90)
                }
            }
            M3Button::Tonal => {
                crate::theme::with_alpha(crate::theme::accent(), if enabled { 34 } else { 14 })
            }
            M3Button::Outlined | M3Button::Text => Color32::TRANSPARENT,
        };
        if fill != Color32::TRANSPARENT {
            ui.painter().rect_filled(rect, radius, fill);
        }
        if kind == M3Button::Outlined {
            ui.painter().rect_stroke(
                rect,
                radius,
                egui::Stroke::new(
                    1.0,
                    crate::theme::with_alpha(
                        crate::theme::border(),
                        if enabled { 140 } else { 70 },
                    ),
                ),
                egui::StrokeKind::Inside,
            );
        }
        if enabled && response.hovered() {
            let alpha = if response.is_pointer_button_down_on() {
                42
            } else {
                20
            };
            let overlay = match kind {
                M3Button::Filled => crate::theme::with_alpha(crate::theme::on_accent(), alpha),
                _ => crate::theme::with_alpha(crate::theme::fg(), alpha),
            };
            ui.painter().rect_filled(rect, radius, overlay);
        }
        let pos = rect.center() - galley.size() / 2.0;
        ui.painter().galley(pos, galley, text_color);
    }
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, label));
    response
}

fn m3_icon_button(
    ui: &mut egui::Ui,
    size: f32,
    interactive: bool,
    label: &str,
    paint: impl FnOnce(&egui::Painter, egui::Rect, Color32),
) -> egui::Response {
    let sense = if interactive {
        egui::Sense::click()
    } else {
        egui::Sense::hover()
    };
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(size), sense);
    let response = if interactive {
        response.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        response
    };
    let radius = egui::CornerRadius::same((size / 2.0) as u8);
    if ui.is_rect_visible(rect) {
        ui.painter().rect_filled(rect, radius, crate::theme::card());
        if interactive && response.hovered() {
            let alpha = if response.is_pointer_button_down_on() {
                56
            } else {
                28
            };
            ui.painter().rect_filled(
                rect,
                radius,
                crate::theme::with_alpha(crate::theme::accent(), alpha),
            );
        }
        paint(ui.painter(), rect, crate::theme::fg());
    }
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, interactive, label));
    response
}

fn result_colors(hit: &SearchHit) -> (Color32, Color32, Color32) {
    let ink = crate::theme::is_ink();
    match &hit.note_open {
        Some(SearchOpen::PostIt(_)) => {
            let (bg, fg) = if ink {
                (
                    Color32::from_rgb(245, 242, 233),
                    Color32::from_rgb(32, 31, 27),
                )
            } else {
                (
                    Color32::from_rgb(247, 227, 120),
                    Color32::from_rgb(50, 44, 16),
                )
            };
            (bg, fg, crate::theme::with_alpha(fg, 165))
        }
        Some(SearchOpen::AudioNote(_)) => {
            let (bg, fg) = if ink {
                (
                    Color32::from_rgb(214, 210, 201),
                    Color32::from_rgb(32, 31, 27),
                )
            } else {
                (
                    Color32::from_rgb(38, 68, 98),
                    Color32::from_rgb(238, 244, 250),
                )
            };
            (bg, fg, crate::theme::with_alpha(fg, 165))
        }
        None => (
            crate::theme::card(),
            crate::theme::fg(),
            crate::theme::fg_alpha(165),
        ),
    }
}

fn m3_chip(ui: &mut egui::Ui, text: &str, fill: Color32, text_color: Color32, size: f32) {
    egui::Frame::new()
        .fill(fill)
        .corner_radius(egui::CornerRadius::same(10))
        .inner_margin(egui::Margin::symmetric(8, 3))
        .show(ui, |ui| {
            ui.label(
                egui::RichText::new(text)
                    .size(size)
                    .strong()
                    .color(text_color),
            );
        });
}

fn m3_panel(ui: &mut egui::Ui, add_contents: impl FnOnce(&mut egui::Ui)) {
    egui::Frame::new()
        .fill(crate::theme::palette().field)
        .corner_radius(egui::CornerRadius::same(16))
        .inner_margin(egui::Margin::same(12))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            add_contents(ui);
        });
}

fn m3_banner(ui: &mut egui::Ui, text: &str, color: Color32, size: f32) {
    egui::Frame::new()
        .fill(crate::theme::with_alpha(color, 30))
        .corner_radius(egui::CornerRadius::same(14))
        .inner_margin(egui::Margin::symmetric(12, 8))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.add(egui::Label::new(egui::RichText::new(text).size(size).color(color)).wrap());
        });
}

fn m3_text_panel(
    ui: &mut egui::Ui,
    text: &str,
    max_height: f32,
    id_salt: &str,
    size: f32,
    color: Color32,
) {
    egui::Frame::new()
        .fill(crate::theme::palette().field)
        .corner_radius(egui::CornerRadius::same(16))
        .inner_margin(egui::Margin::same(12))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            egui::ScrollArea::vertical()
                .id_salt(id_salt)
                .max_height(max_height)
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    ui.add(
                        egui::Label::new(egui::RichText::new(text).size(size).color(color)).wrap(),
                    );
                });
        });
}

fn m3_dialog_frame() -> egui::Frame {
    egui::Frame::new()
        .fill(crate::theme::palette().surface_alt)
        .corner_radius(egui::CornerRadius::same(28))
        .inner_margin(egui::Margin::same(16))
        .stroke(egui::Stroke::new(
            1.0,
            crate::theme::with_alpha(crate::theme::border(), 80),
        ))
}

fn paint_magnifier(painter: &egui::Painter, center: Pos2, radius: f32, color: Color32) {
    let lens_center = center + Vec2::new(-1.0, -1.0);
    painter.circle_stroke(lens_center, radius * 0.62, egui::Stroke::new(2.0, color));
    let handle_start = lens_center + Vec2::new(radius * 0.44, radius * 0.44);
    let handle_end = lens_center + Vec2::new(radius * 0.95, radius * 0.95);
    painter.line_segment([handle_start, handle_end], egui::Stroke::new(2.0, color));
}

fn paint_gear(painter: &egui::Painter, center: Pos2, radius: f32, color: Color32, hole: Color32) {
    use std::f32::consts::TAU;

    let teeth = 8;
    for index in 0..teeth {
        let angle = index as f32 / teeth as f32 * TAU;
        let direction = Vec2::new(angle.cos(), angle.sin());
        let tangent = Vec2::new(-direction.y, direction.x);
        let points = vec![
            center + direction * (radius * 0.62) + tangent * (radius * 0.22),
            center + direction * radius + tangent * (radius * 0.16),
            center + direction * radius - tangent * (radius * 0.16),
            center + direction * (radius * 0.62) - tangent * (radius * 0.22),
        ];
        painter.add(egui::Shape::convex_polygon(
            points,
            color,
            egui::Stroke::new(0.0, Color32::TRANSPARENT),
        ));
    }
    painter.circle_filled(center, radius * 0.62, color);
    painter.circle_filled(center, radius * 0.28, hole);
}

use egui::{Color32, Pos2, Vec2};
