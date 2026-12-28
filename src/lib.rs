mod bridge;
mod search;
mod theme;
mod transcribe;

use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver, Sender, TryRecvError};
use std::thread;
use std::time::Duration;

use eframe::egui::{
    self, Align2, Color32, FontId, Id, Pos2, Rect, Sense, Stroke, TextureHandle, TextureOptions,
    Ui, Vec2,
};
use image::imageops::FilterType;
use image::RgbaImage;
use serde::{Deserialize, Serialize};

use theme::Theme;

const PAGE_COUNT: usize = 6;
const MAX_STATE_BYTES: u64 = 8 * 1024 * 1024;
const MAX_FAVORITES: usize = 8;
const MAX_FREQUENT: usize = 24;
const PAGE_BOTTOM_RESERVE: f32 = 76.0;
const DEFAULT_WALLPAPER: &str = "mare.jpg";
const BUILTIN_WALLPAPERS: &[(&str, &str, &[u8])] = &[
    (
        "mare.jpg",
        "Mare",
        include_bytes!("../app/src/main/assets/wallpapers/thumb-mare.jpg"),
    ),
    (
        "spiaggia.jpg",
        "Spiaggia",
        include_bytes!("../app/src/main/assets/wallpapers/thumb-spiaggia.jpg"),
    ),
    (
        "tramonto.jpg",
        "Tramonto",
        include_bytes!("../app/src/main/assets/wallpapers/thumb-tramonto.jpg"),
    ),
    (
        "tema_rosso.jpg",
        "Rosso",
        include_bytes!("../app/src/main/assets/wallpapers/thumb-tema_rosso.jpg"),
    ),
    (
        "tema_blu.jpg",
        "Blu",
        include_bytes!("../app/src/main/assets/wallpapers/thumb-tema_blu.jpg"),
    ),
    (
        "tema_verde.jpg",
        "Verde",
        include_bytes!("../app/src/main/assets/wallpapers/thumb-tema_verde.jpg"),
    ),
    (
        "ink_paper_1.jpg",
        "Ink Paper 1",
        include_bytes!("../app/src/main/assets/wallpapers/thumb-ink_paper_1.jpg"),
    ),
    (
        "ink_paper_2.jpg",
        "Ink Paper 2",
        include_bytes!("../app/src/main/assets/wallpapers/thumb-ink_paper_2.jpg"),
    ),
];

#[cfg(target_os = "android")]
static ANDROID_MAIN_CALLED: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

#[cfg(target_os = "android")]
static EGUI_CONTEXT: std::sync::OnceLock<egui::Context> = std::sync::OnceLock::new();

#[cfg(target_os = "android")]
#[no_mangle]
pub extern "system" fn Java_com_h2o_launcher_MainActivity_nativeRequestExit<'local>(
    _env: jni::JNIEnv<'local>,
    _this: jni::objects::JObject<'local>,
) {
    if let Some(ctx) = EGUI_CONTEXT.get() {
        log::info!("onDestroy: chiusura event loop");
        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        ctx.request_repaint();
    }
}

#[cfg(target_os = "android")]
#[no_mangle]
fn android_main(app: android_activity::AndroidApp) {
    android_logger::init_once(
        android_logger::Config::default().with_max_level(log::LevelFilter::Info),
    );
    if ANDROID_MAIN_CALLED.swap(true, std::sync::atomic::Ordering::SeqCst) {
        // winit/eframe can only create one EventLoop per process. When Android
        // recreates the NativeActivity in the same process (screen off/on,
        // config change, low memory), android_main is called again and
        // run_native fails with "EventLoop can't be recreated", leaving a
        // black window and an infinite HOME relaunch loop. Kill the process so
        // Android starts a clean one with a fresh EventLoop and surface.
        log::error!("android_main reinvocato: riavvio del processo");
        std::process::exit(0);
    }
    std::panic::set_hook(Box::new(|info| {
        log::error!("panic: {info}");
    }));
    log::info!("android_main start");
    bridge::init(&app);

    let mut wgpu_options = eframe::egui_wgpu::WgpuConfiguration::default();
    if let eframe::egui_wgpu::WgpuSetup::CreateNew(setup) = &mut wgpu_options.wgpu_setup {
        let previous = setup.device_descriptor.clone();
        setup.device_descriptor = std::sync::Arc::new(move |adapter| {
            let mut descriptor = previous(adapter);
            descriptor.required_limits = adapter.limits();
            descriptor
        });
    }

    let options = eframe::NativeOptions {
        android_app: Some(app),
        renderer: eframe::Renderer::Wgpu,
        wgpu_options,
        ..Default::default()
    };

    if let Err(error) = eframe::run_native(
        "H2O Launcher",
        options,
        Box::new(|cc| Ok(Box::new(LauncherApp::new(cc)))),
    ) {
        log::error!("eframe error: {error}");
    } else {
        log::info!("eframe exited");
    }
}

#[derive(Clone, Deserialize)]
struct JsonApp {
    label: String,
    package: String,
    activity: String,
    letter: String,
}

impl JsonApp {
    fn key(&self) -> String {
        format!("{}/{}", self.package, self.activity)
    }
}

struct AppEntry {
    label: String,
    package: String,
    activity: String,
    letter: char,
    key: String,
}

#[derive(Clone, Serialize, Deserialize)]
struct Folder {
    name: String,
    #[serde(default)]
    apps: Vec<String>,
}

#[derive(Clone, Serialize, Deserialize)]
struct WrittenNote {
    id: u64,
    text: String,
    #[serde(default)]
    date: Option<String>,
    #[serde(default)]
    color: u8,
    #[serde(default)]
    favorite: bool,
    #[serde(default)]
    audio_source: Option<String>,
}

#[derive(Clone)]
struct NoteDraft {
    id: Option<u64>,
    text: String,
    date: Option<String>,
    color: u8,
}

#[derive(Clone, PartialEq, Eq, Deserialize)]
struct AudioNote {
    name: String,
    label: String,
}

#[derive(Clone, Deserialize, Default)]
struct UsageApp {
    #[serde(default)]
    label: String,
    #[serde(default)]
    package: String,
    #[serde(default)]
    ms: u64,
}

#[derive(Clone, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
struct ResourceSnapshot {
    #[serde(default)]
    cpu: f32,
    #[serde(default)]
    up_bps: f64,
    #[serde(default)]
    down_bps: f64,
    #[serde(default)]
    mem_total: u64,
    #[serde(default)]
    mem_avail: u64,
    #[serde(default)]
    own_pss: u64,
    #[serde(default)]
    storage_total: u64,
    #[serde(default)]
    storage_free: u64,
    #[serde(default)]
    cache_size: u64,
    #[serde(default)]
    battery_level: f32,
    #[serde(default)]
    battery_temp: f32,
    #[serde(default)]
    charging: bool,
    #[serde(default)]
    thermal: i32,
    #[serde(default)]
    mic_muted: bool,
    #[serde(default)]
    camera_admin: bool,
    #[serde(default)]
    camera_disabled: bool,
    #[serde(default)]
    camera_controllable: bool,
    #[serde(default)]
    usage_granted: bool,
    #[serde(default)]
    current_app: String,
    #[serde(default)]
    apps: Vec<UsageApp>,
    #[serde(default)]
    low_memory: bool,
}

#[derive(Clone)]
struct ResourcePoint {
    time: String,
    cpu: f32,
    mem_ratio: f32,
    temp: f32,
    app: String,
}

#[derive(Clone)]
enum DeleteTarget {
    Written(u64),
    Audio(String),
}

enum LoadMsg {
    Apps(Vec<JsonApp>),
    Icon(String, u32, u32, Vec<u8>),
    Wallpaper(u32, u32, Vec<u8>, u64),
    Resources(String),
    BackgroundDone,
    IconsFinished,
    Error(String),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum SettingsScope {
    Home,
    Frequent,
    AllApps,
    Notes,
    Resources,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum TranscriptionEngine {
    TinyAsr,
    Whisper,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum NotesOrder {
    PostItFirst,
    AudioFirst,
}

impl TranscriptionEngine {
    fn as_str(self) -> &'static str {
        match self {
            TranscriptionEngine::TinyAsr => "tinyasr",
            TranscriptionEngine::Whisper => "whisper",
        }
    }
}

enum Action {
    Launch(String),
    OpenSettings(SettingsScope),
    CloseSettings,
    Refresh,
    GoTo(usize),
    OpenFolder(usize),
    CloseFolder,
    StartDrag(String, Pos2, u8),
    ToggleLetter(char),
    AppLongPress(String, u8, Pos2, f64),
    RemoveFromPage(String, u8),
    StartRename(String),
    CloseAppMenu,
    SaveRename,
    NewPostIt,
    EditPostIt(usize),
    AskDeleteNote(bool, usize),
    ConfirmDeleteNote,
    CancelDeleteNote,
    ToggleAudioRecording,
    ToggleNoteDictation,
    PlayAudioNote(String),
    TranscribeAudio(String),
    ToggleFavoritePostIt(u64),
    ToggleFavoriteAudio(String),
    OpenSearchPostIt(u64),
    OpenSearchAudio(String),
    ClosePostItEditor,
    SavePostItEditor,
    RequestCloseNoteEditor,
    DiscardNoteEditor,
    CancelNoteExit,
    RemoveNoteDate,
    OpenAudioColor(String),
    ToggleMicrophone,
    ToggleCamera,
    RequestCameraAdmin,
    OpenUsageAccess,
}

#[derive(Clone, Copy, PartialEq)]
enum Axis {
    Horizontal,
    Vertical,
}

#[derive(Clone, Copy)]
enum IconGlyph {
    Trash,
    Pencil,
    Close,
    Star,
    StarFilled,
}

#[derive(Clone, Copy, PartialEq)]
enum BackgroundMode {
    System,
    Image,
    Color,
}

struct LauncherApp {
    apps: Vec<AppEntry>,
    package_index: HashMap<String, usize>,
    letter_groups: Vec<(char, Vec<String>)>,
    frequent: Vec<String>,

    icons: HashMap<String, TextureHandle>,
    icon_backlog: VecDeque<(String, u32, u32, Vec<u8>)>,
    wallpaper: Option<TextureHandle>,

    tx: Sender<LoadMsg>,
    rx: Receiver<LoadMsg>,
    loading: bool,
    icons_loading: bool,
    refreshing: bool,
    last_refresh: f64,
    state_dirty: bool,
    last_save: f64,

    favorites: Vec<String>,
    favorites_initialized: bool,
    usage: HashMap<String, u32>,

    folders: Vec<Folder>,
    assigned_packages: HashSet<String>,
    new_folder_name: String,
    folder_error: Option<String>,
    folder_confirm_delete: Option<usize>,
    folder_rename: Option<(usize, String)>,

    columns: usize,
    icon_scale: f32,
    letters_open: bool,
    dyslexic_font: bool,
    open_letter: Option<char>,
    letter_opened_at: f64,
    start_page: usize,

    page: f32,
    target_page: usize,
    visual_target: f32,
    drag_start: Option<Pos2>,
    drag_dx: f32,
    drag_dy: f32,
    gesture_axis: Option<Axis>,
    drag_app: Option<String>,
    drag_pos: Pos2,
    drag_edge: Option<(i32, f64)>,
    drag_source: Option<u8>,

    safe_top: f32,
    safe_bottom: f32,
    last_inset_check: f64,
    keyboard_height: f32,
    last_keyboard_check: f64,

    background_mode: BackgroundMode,
    background_color: Color32,
    background_base: Color32,
    background_shade: f32,
    builtin_background: Option<String>,
    builtin_textures: Option<Vec<Option<TextureHandle>>>,
    background_opacity: f32,
    background_blur: u32,
    background_raw: Option<RgbaImage>,
    background_loading: bool,
    background_stamp: u64,
    last_background_check: f64,

    show_settings: bool,
    show_info: bool,
    info_logo: Option<TextureHandle>,
    info_site: Option<TextureHandle>,
    info_showing_site: bool,
    info_flip_start: f64,
    info_site_until: f64,
    settings_tab: u8,
    settings_scope: SettingsScope,
    transcription_engine: TranscriptionEngine,
    notes_order: NotesOrder,
    theme: Theme,
    open_folder: Option<usize>,
    app_menu: Option<(String, u8)>,
    last_menu_package: Option<String>,
    last_menu_time: f64,
    rename_app: Option<(String, String)>,
    rename_error: Option<String>,
    rename_focus: bool,
    custom_labels: HashMap<String, String>,

    written_notes: Vec<WrittenNote>,
    note_editor: Option<NoteDraft>,
    note_editing: bool,
    note_edit_focus: bool,
    note_exit_prompt: bool,
    home_after_note_exit: bool,
    note_confirm: Option<DeleteTarget>,
    audio_notes: Vec<AudioNote>,
    audio_favorites: HashSet<String>,
    audio_scroll_target: Option<String>,
    search_notes_dirty: bool,
    transcribed_audio: HashSet<String>,
    audio_colors: HashMap<String, u32>,
    audio_color_editor: Option<(String, Color32)>,
    audio_recording: Option<String>,
    audio_playing: Option<String>,
    audio_paused: bool,
    audio_message: Option<String>,
    last_audio_refresh: f64,
    last_audio_state_check: f64,
    transcribing: Option<String>,
    transcribing_engine: Option<TranscriptionEngine>,
    transcription_started: f64,
    dictation_to_note: bool,
    dictation_pcm: Option<String>,
    note_dictation_status: Option<String>,
    resource_snapshot: Option<ResourceSnapshot>,
    resource_history: VecDeque<ResourcePoint>,
    last_resource_sample: f64,
    resource_loading: bool,
    resource_message: Option<String>,
    resource_timeline_rect: std::cell::Cell<Rect>,
    traffic_up_smooth: f64,
    traffic_down_smooth: f64,
    last_home_request: u64,
    last_home_check: f64,

    last_error: Option<String>,
    clock: String,
    date: String,
    clock_color: Color32,
    date_color: Color32,
    clock_scale: f32,
    date_size: f32,
    last_clock_update: f64,

    files_dir: Option<PathBuf>,
    search: search::SearchPage,
}

impl LauncherApp {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let (tx, rx) = channel();
        let files_dir = bridge::files_dir().map(PathBuf::from);
        let external_dir = bridge::external_files_dir().map(PathBuf::from);
        let search = search::SearchPage::new(
            files_dir.clone().unwrap_or_else(|| PathBuf::from(".")),
            external_dir,
        );
        let mut app = Self {
            apps: Vec::new(),
            package_index: HashMap::new(),
            letter_groups: Vec::new(),
            frequent: Vec::new(),
            icons: HashMap::new(),
            icon_backlog: VecDeque::new(),
            wallpaper: None,
            tx: tx.clone(),
            rx,
            loading: true,
            icons_loading: false,
            refreshing: false,
            last_refresh: 0.0,
            state_dirty: false,
            last_save: 0.0,
            favorites: Vec::new(),
            favorites_initialized: false,
            usage: HashMap::new(),
            folders: Vec::new(),
            assigned_packages: HashSet::new(),
            new_folder_name: String::new(),
            folder_error: None,
            folder_confirm_delete: None,
            folder_rename: None,
            columns: 4,
            icon_scale: 1.0,
            letters_open: true,
            dyslexic_font: false,
            open_letter: None,
            letter_opened_at: 0.0,
            start_page: 0,
            page: 0.0,
            target_page: 0,
            visual_target: 0.0,
            drag_start: None,
            drag_dx: 0.0,
            drag_dy: 0.0,
            gesture_axis: None,
            drag_app: None,
            drag_pos: Pos2::ZERO,
            drag_edge: None,
            drag_source: None,
            safe_top: 24.0,
            safe_bottom: 24.0,
            last_inset_check: -10.0,
            keyboard_height: 0.0,
            last_keyboard_check: -10.0,
            background_mode: BackgroundMode::System,
            background_color: Color32::from_rgb(12, 22, 30),
            background_base: Color32::from_rgb(12, 22, 30),
            background_shade: 0.0,
            builtin_background: None,
            builtin_textures: None,
            background_opacity: 0.75,
            background_blur: 0,
            background_raw: None,
            background_loading: false,
            background_stamp: 0,
            last_background_check: -10.0,
            show_settings: false,
            show_info: false,
            info_logo: None,
            info_site: None,
            info_showing_site: false,
            info_flip_start: -10.0,
            info_site_until: 0.0,
            settings_tab: 0,
            settings_scope: SettingsScope::Home,
            transcription_engine: TranscriptionEngine::TinyAsr,
            notes_order: NotesOrder::PostItFirst,
            theme: Theme::Default,
            open_folder: None,
            app_menu: None,
            last_menu_package: None,
            last_menu_time: 0.0,
            rename_app: None,
            rename_error: None,
            rename_focus: false,
            custom_labels: HashMap::new(),
            written_notes: Vec::new(),
            note_editor: None,
            note_editing: false,
            note_edit_focus: false,
            note_exit_prompt: false,
            home_after_note_exit: false,
            note_confirm: None,
            audio_notes: Vec::new(),
            audio_favorites: HashSet::new(),
            audio_scroll_target: None,
            search_notes_dirty: true,
            transcribed_audio: HashSet::new(),
            audio_colors: HashMap::new(),
            audio_color_editor: None,
            audio_recording: None,
            audio_playing: None,
            audio_paused: false,
            audio_message: None,
            last_audio_refresh: -10.0,
            last_audio_state_check: -10.0,
            transcribing: None,
            transcribing_engine: None,
            transcription_started: 0.0,
            dictation_to_note: false,
            dictation_pcm: None,
            note_dictation_status: None,
            resource_snapshot: None,
            resource_history: VecDeque::new(),
            last_resource_sample: -10.0,
            resource_loading: false,
            resource_message: None,
            resource_timeline_rect: std::cell::Cell::new(Rect::NOTHING),
            traffic_up_smooth: 0.0,
            traffic_down_smooth: 0.0,
            last_home_request: 0,
            last_home_check: -10.0,
            last_error: None,
            clock: "00:00".to_string(),
            date: String::new(),
            clock_color: theme::fg(),
            date_color: Color32::from_rgb(210, 210, 210),
            clock_scale: 1.0,
            date_size: 18.0,
            last_clock_update: -10.0,
            files_dir,
            search,
        };

        let first_install = app
            .files_dir
            .as_ref()
            .map(|dir| !dir.join("h2o.state").exists())
            .unwrap_or(false);
        app.load_state();
        app.refresh_audio_notes();
        theme::set_current(app.theme);
        theme::apply_theme_visuals(&cc.egui_ctx);
        bridge::set_system_bars_light(theme::is_ink());
        if let Some((width, height, rgba)) = decode_image(include_bytes!(
            "../app/src/main/res/mipmap-xxxhdpi/ic_launcher.png"
        )) {
            let image =
                egui::ColorImage::from_rgba_unmultiplied([width as usize, height as usize], &rgba);
            app.info_logo = Some(cc.egui_ctx.load_texture(
                "h2o-info-logo",
                image,
                TextureOptions::LINEAR,
            ));
        }
        if let Some((width, height, rgba)) = decode_image(include_bytes!("../tuxlab-site.jpeg")) {
            let image =
                egui::ColorImage::from_rgba_unmultiplied([width as usize, height as usize], &rgba);
            app.info_site = Some(cc.egui_ctx.load_texture(
                "h2o-info-site",
                image,
                TextureOptions::LINEAR,
            ));
        }
        app.background_base = app.background_color;
        app.background_color = apply_shade(app.background_base, app.background_shade);
        if first_install {
            app.background_mode = BackgroundMode::Image;
            app.builtin_background = Some(DEFAULT_WALLPAPER.to_string());
            app.state_dirty = true;
            let _ = bridge::apply_builtin_background(DEFAULT_WALLPAPER);
        }
        install_fonts(&cc.egui_ctx, app.dyslexic_font);
        #[cfg(target_os = "android")]
        let _ = EGUI_CONTEXT.set(cc.egui_ctx.clone());
        app.page = app.start_page as f32;
        app.target_page = app.start_page;
        app.visual_target = app.start_page as f32;
        log::info!(
            "LauncherApp init: files_dir={} apps={} favorites={}",
            app.files_dir.is_some(),
            app.apps.len(),
            app.favorites.len()
        );

        app.reload_background();
        app.refresh_apps();
        app
    }

    fn backup_unreadable_state(path: &std::path::Path) {
        let backup = path.with_extension("state.bak");
        let _ = std::fs::remove_file(&backup);
        if let Err(error) = std::fs::rename(path, &backup) {
            log::warn!("backup dello stato fallito: {error}");
        }
    }

    fn load_state(&mut self) {
        let Some(dir) = &self.files_dir else {
            return;
        };
        let path = dir.join("h2o.state");
        let Ok(metadata) = std::fs::metadata(&path) else {
            return;
        };
        if metadata.len() > MAX_STATE_BYTES {
            log::warn!(
                "stato troppo grande ({} byte): spostato in h2o.state.bak",
                metadata.len()
            );
            Self::backup_unreadable_state(&path);
            return;
        }
        let Ok(data) = std::fs::read_to_string(&path) else {
            log::warn!("stato illeggibile: spostato in h2o.state.bak");
            Self::backup_unreadable_state(&path);
            return;
        };

        let mut usage_lines = 0usize;
        let mut bgopacity2_seen = false;
        let mut legacy_bgopacity: Option<f32> = None;

        for line in data.lines().take(20_000) {
            if let Some(value) = line.strip_prefix("columns=") {
                if let Ok(columns) = value.parse::<usize>() {
                    self.columns = columns.clamp(3, 6);
                }
            } else if let Some(value) = line.strip_prefix("scale=") {
                if let Ok(scale) = value.parse::<f32>() {
                    self.icon_scale = scale.clamp(0.8, 1.4);
                }
            } else if let Some(value) = line.strip_prefix("letters=") {
                self.letters_open = value != "closed";
            } else if let Some(value) = line.strip_prefix("dyslexic=") {
                self.dyslexic_font = value == "1";
            } else if let Some(value) = line.strip_prefix("transcription=") {
                self.transcription_engine = match value {
                    "whisper" => TranscriptionEngine::Whisper,
                    _ => TranscriptionEngine::TinyAsr,
                };
            } else if let Some(value) = line.strip_prefix("notesorder=") {
                self.notes_order = match value {
                    "audio" => NotesOrder::AudioFirst,
                    _ => NotesOrder::PostItFirst,
                };
            } else if let Some(value) = line.strip_prefix("theme=") {
                self.theme = Theme::from_str(value);
            } else if let Some(value) = line.strip_prefix("startpage=") {
                if let Ok(page) = value.parse::<usize>() {
                    self.start_page = page.min(PAGE_COUNT - 1);
                }
            } else if let Some(value) = line.strip_prefix("clockscale=") {
                if let Ok(scale) = value.parse::<f32>() {
                    self.clock_scale = scale.clamp(0.5, 1.5);
                }
            } else if let Some(value) = line.strip_prefix("datesize=") {
                if let Ok(size) = value.parse::<f32>() {
                    self.date_size = size.clamp(10.0, 64.0);
                }
            } else if let Some(value) = line.strip_prefix("clockcolor=") {
                if let Some(color) = parse_hex_color(value) {
                    self.clock_color = color;
                }
            } else if let Some(value) = line.strip_prefix("datecolor=") {
                if let Some(color) = parse_hex_color(value) {
                    self.date_color = color;
                }
            } else if let Some(value) = line.strip_prefix("bgmode=") {
                self.background_mode = match value {
                    "image" => BackgroundMode::Image,
                    "color" => BackgroundMode::Color,
                    _ => BackgroundMode::System,
                };
            } else if let Some(value) = line.strip_prefix("bgcolor=") {
                if let Ok(rgb) = u32::from_str_radix(value.trim_start_matches('#'), 16) {
                    self.background_color = Color32::from_rgb(
                        ((rgb >> 16) & 0xFF) as u8,
                        ((rgb >> 8) & 0xFF) as u8,
                        (rgb & 0xFF) as u8,
                    );
                    self.background_base = self.background_color;
                }
            } else if let Some(value) = line.strip_prefix("bgshade=") {
                if let Ok(shade) = value.parse::<f32>() {
                    self.background_shade = shade.clamp(-0.8, 0.8);
                }
            } else if let Some(value) = line.strip_prefix("builtin=") {
                let normalized = match value {
                    "acqua.jpg" | "arcobaleno.jpg" => "mare.jpg",
                    other => other,
                };
                if BUILTIN_WALLPAPERS
                    .iter()
                    .any(|(name, _, _)| *name == normalized)
                {
                    self.builtin_background = Some(normalized.to_string());
                }
            } else if let Some(value) = line.strip_prefix("bgopacity2=") {
                if let Ok(opacity) = value.parse::<f32>() {
                    self.background_opacity = opacity.clamp(0.1, 1.0);
                    bgopacity2_seen = true;
                }
            } else if let Some(value) = line.strip_prefix("bgopacity=") {
                if let Ok(opacity) = value.parse::<f32>() {
                    legacy_bgopacity = Some(opacity);
                }
            } else if let Some(value) = line.strip_prefix("bgblur=") {
                if let Ok(blur) = value.parse::<u32>() {
                    self.background_blur = blur.min(8);
                }
            } else if let Some(value) = line.strip_prefix("favinit=") {
                self.favorites_initialized = value == "1";
            } else if let Some(value) = line.strip_prefix("fav=") {
                if self.favorites.len() < MAX_FAVORITES
                    && valid_package(value)
                    && !self.favorites.iter().any(|item| item == value)
                {
                    self.favorites.push(value.to_string());
                }
            } else if let Some(value) = line.strip_prefix("pin=") {
                if self.frequent.len() < MAX_FREQUENT
                    && valid_package(value)
                    && !self.frequent.iter().any(|item| item == value)
                {
                    self.frequent.push(value.to_string());
                }
            } else if let Some(value) = line.strip_prefix("names=") {
                if let Ok(names) = serde_json::from_str::<HashMap<String, String>>(value) {
                    for (package, name) in names {
                        if valid_package(&package) {
                            if let Some(name) = valid_app_name(&name) {
                                self.custom_labels.insert(package, name);
                            }
                        }
                    }
                }
            } else if let Some(value) = line.strip_prefix("wnotes=") {
                if let Ok(notes) = serde_json::from_str::<Vec<WrittenNote>>(value) {
                    for note in notes.into_iter().take(100) {
                        let text: String = note.text.chars().take(2000).collect();
                        if !text.is_empty() {
                            self.written_notes.push(WrittenNote {
                                id: note.id,
                                text,
                                date: note.date,
                                color: note.color.min(3),
                                favorite: note.favorite,
                                audio_source: note
                                    .audio_source
                                    .filter(|name| valid_audio_name(name)),
                            });
                        }
                    }
                }
            } else if let Some(value) = line.strip_prefix("doneaudio=") {
                if valid_audio_name(value) {
                    self.transcribed_audio.insert(value.to_string());
                }
            } else if let Some(value) = line.strip_prefix("audiofav=") {
                if valid_audio_name(value) {
                    self.audio_favorites.insert(value.to_string());
                }
            } else if let Some(value) = line.strip_prefix("audiocolor=") {
                if let Some((name, rgb)) = value.split_once(':') {
                    if valid_audio_name(name) {
                        if let Ok(rgb) = u32::from_str_radix(rgb, 16) {
                            self.audio_colors
                                .insert(name.to_string(), rgb & 0x00FF_FFFF);
                        }
                    }
                }
            } else if let Some(value) = line.strip_prefix("use=") {
                if usage_lines >= 2_000 {
                    continue;
                }
                if let Some((package, count)) = value.rsplit_once(':') {
                    if valid_package(package) {
                        if let Ok(count) = count.parse::<u32>() {
                            self.usage.insert(package.to_string(), count);
                            usage_lines += 1;
                        }
                    }
                }
            } else if let Some(value) = line.strip_prefix("folder=") {
                if self.folders.len() >= 64 {
                    continue;
                }
                if let Ok(mut folder) = serde_json::from_str::<Folder>(value) {
                    let Some(name) = valid_folder_name(&folder.name) else {
                        continue;
                    };
                    if self
                        .folders
                        .iter()
                        .any(|item| item.name.eq_ignore_ascii_case(&name))
                    {
                        continue;
                    }
                    folder.name = name;
                    folder.apps.retain(|package| valid_package(package));
                    folder.apps.truncate(256);
                    let mut seen: HashSet<String> = HashSet::new();
                    folder.apps.retain(|package| seen.insert(package.clone()));
                    self.folders.push(folder);
                }
            }
        }

        sort_written_notes(&mut self.written_notes);
        sort_audio_notes(&mut self.audio_notes, &self.audio_favorites);
        theme::set_current(self.theme);
        self.rebuild_assigned();
        if !bgopacity2_seen {
            if let Some(old_opacity) = legacy_bgopacity {
                self.background_opacity = (old_opacity * 0.5).clamp(0.1, 1.0);
                self.state_dirty = true;
                self.flush_state();
            }
        }
    }

    fn mark_dirty(&mut self) {
        self.state_dirty = true;
    }

    fn flush_state(&mut self) {
        if !self.state_dirty {
            return;
        }
        let Some(dir) = &self.files_dir else {
            return;
        };

        let mut data = String::new();
        data.push_str(&format!(
            "columns={}\nscale={}\nletters={}\ndyslexic={}\ntranscription={}\nnotesorder={}\ntheme={}\nstartpage={}\nclockscale={}\ndatesize={}\nclockcolor={:06X}\ndatecolor={:06X}\n",
            self.columns,
            self.icon_scale,
            if self.letters_open { "open" } else { "closed" },
            if self.dyslexic_font { 1 } else { 0 },
            self.transcription_engine.as_str(),
            match self.notes_order {
                NotesOrder::PostItFirst => "postit",
                NotesOrder::AudioFirst => "audio",
            },
            self.theme.as_str(),
            self.start_page,
            self.clock_scale,
            self.date_size,
            ((self.clock_color.r() as u32) << 16)
                | ((self.clock_color.g() as u32) << 8)
                | self.clock_color.b() as u32,
            ((self.date_color.r() as u32) << 16)
                | ((self.date_color.g() as u32) << 8)
                | self.date_color.b() as u32,
        ));
        data.push_str(&format!(
            "bgmode={}\nbgcolor={:06X}\nbgshade={}\nbuiltin={}\nbgopacity={}\nbgopacity2={}\nbgblur={}\n",
            match self.background_mode {
                BackgroundMode::System => "system",
                BackgroundMode::Image => "image",
                BackgroundMode::Color => "color",
            },
            ((self.background_base.r() as u32) << 16)
                | ((self.background_base.g() as u32) << 8)
                | self.background_base.b() as u32,
            self.background_shade,
            self.builtin_background.as_deref().unwrap_or(""),
            (self.background_opacity * 2.0).clamp(0.2, 1.0),
            self.background_opacity,
            self.background_blur
        ));
        data.push_str(&format!(
            "favinit={}\n",
            if self.favorites_initialized { 1 } else { 0 }
        ));
        for package in self
            .favorites
            .iter()
            .filter(|package| valid_package(package))
            .take(MAX_FAVORITES)
        {
            data.push_str(&format!("fav={package}\n"));
        }
        for package in self
            .frequent
            .iter()
            .filter(|package| valid_package(package))
            .take(MAX_FREQUENT)
        {
            data.push_str(&format!("pin={package}\n"));
        }
        if !self.custom_labels.is_empty() {
            if let Ok(encoded) = serde_json::to_string(&self.custom_labels) {
                data.push_str(&format!("names={encoded}\n"));
            }
        }
        if !self.written_notes.is_empty() {
            if let Ok(encoded) = serde_json::to_string(&self.written_notes) {
                data.push_str(&format!("wnotes={encoded}\n"));
            }
        }
        for name in &self.transcribed_audio {
            if valid_audio_name(name) {
                data.push_str(&format!("doneaudio={name}\n"));
            }
        }
        for name in &self.audio_favorites {
            if valid_audio_name(name) {
                data.push_str(&format!("audiofav={name}\n"));
            }
        }
        for (name, color) in &self.audio_colors {
            if valid_audio_name(name) {
                data.push_str(&format!("audiocolor={name}:{color:06X}\n"));
            }
        }
        for (package, count) in &self.usage {
            if valid_package(package) {
                data.push_str(&format!("use={package}:{count}\n"));
            }
        }
        for folder in &self.folders {
            if valid_folder_name(&folder.name).is_none() {
                continue;
            }
            if let Ok(encoded) = serde_json::to_string(folder) {
                data.push_str(&format!("folder={encoded}\n"));
            }
        }

        let path = dir.join("h2o.state");
        let temp = dir.join("h2o.state.tmp");
        if let Err(error) = std::fs::write(&temp, data) {
            log::warn!("state write failed: {error}");
            return;
        }
        if let Err(error) = std::fs::rename(&temp, &path) {
            let _ = std::fs::remove_file(&temp);
            log::warn!("state rename failed: {error}");
            return;
        }
        self.state_dirty = false;
    }

    fn refresh_apps(&mut self) {
        if self.refreshing {
            return;
        }
        self.refreshing = true;
        self.loading = true;
        self.icons_loading = true;

        let tx = self.tx.clone();
        let known: HashSet<String> = self.icons.keys().cloned().collect();

        thread::spawn(move || match bridge::apps_json() {
            Ok(json) => match serde_json::from_str::<Vec<JsonApp>>(&json) {
                Ok(apps) => {
                    let _ = tx.send(LoadMsg::Apps(apps.clone()));
                    let missing: Vec<(String, String)> = apps
                        .iter()
                        .filter(|app| !known.contains(&app.key()))
                        .map(|app| (app.package.clone(), app.activity.clone()))
                        .collect();
                    let encoded = bridge::icons_png(&missing);
                    for ((package, activity), png) in missing.into_iter().zip(encoded) {
                        if let Some(png) = png {
                            if let Some((width, height, rgba)) = decode_image(&png) {
                                let key = format!("{package}/{activity}");
                                let _ = tx.send(LoadMsg::Icon(key, width, height, rgba));
                            }
                        }
                    }
                    let _ = tx.send(LoadMsg::IconsFinished);
                }
                Err(error) => {
                    let _ = tx.send(LoadMsg::Error(format!("JSON app non valido: {error}")));
                }
            },
            Err(error) => {
                let _ = tx.send(LoadMsg::Error(error));
            }
        });
    }

    fn poll(&mut self, ctx: &egui::Context) {
        loop {
            match self.rx.try_recv() {
                Ok(LoadMsg::Apps(apps)) => {
                    log::info!("apps loaded: {}", apps.len());
                    if apps.is_empty() {
                        self.last_error =
                            Some("PackageManager non ha restituito app launcher.".to_string());
                    } else {
                        self.last_error = None;
                    }
                    self.apply_apps(apps);
                    self.loading = false;
                }
                Ok(LoadMsg::Icon(key, width, height, rgba)) => {
                    self.icon_backlog.push_back((key, width, height, rgba));
                }
                Ok(LoadMsg::Wallpaper(width, height, rgba, stamp)) => {
                    if let Some(image) = RgbaImage::from_raw(width, height, rgba) {
                        self.background_raw = Some(image);
                        if self.background_mode == BackgroundMode::Image {
                            self.background_stamp = stamp;
                        }
                        self.rebuild_background_texture(ctx);
                    }
                }
                Ok(LoadMsg::Resources(json)) => {
                    self.resource_loading = false;
                    match serde_json::from_str::<ResourceSnapshot>(&json) {
                        Ok(snapshot) => {
                            let seconds = ctx.input(|input| input.time) as u64 % 60;
                            let total = snapshot.mem_total.max(1);
                            let used = total.saturating_sub(snapshot.mem_avail);
                            let ratio = used as f32 / total as f32;
                            let top = if !snapshot.current_app.is_empty() {
                                snapshot.current_app.clone()
                            } else {
                                snapshot
                                    .apps
                                    .first()
                                    .map(|app| app.label.clone())
                                    .unwrap_or_else(|| {
                                        if snapshot.usage_granted {
                                            "—".to_string()
                                        } else {
                                            "accesso utilizzo non concesso".to_string()
                                        }
                                    })
                            };
                            let point = ResourcePoint {
                                time: format!("{}:{:02}", self.clock, seconds),
                                cpu: snapshot.cpu,
                                mem_ratio: ratio,
                                temp: snapshot.battery_temp,
                                app: top.clone(),
                            };
                            self.resource_history.push_back(point);
                            while self.resource_history.len() > 90 {
                                self.resource_history.pop_front();
                            }
                            self.resource_message = None;
                            self.resource_snapshot = Some(snapshot);
                        }
                        Err(error) => {
                            self.resource_message =
                                Some(format!("Dati risorse non validi: {error}"));
                        }
                    }
                }
                Ok(LoadMsg::BackgroundDone) => {
                    self.background_loading = false;
                }
                Ok(LoadMsg::IconsFinished) => {
                    self.icons_loading = false;
                    self.refreshing = false;
                }
                Ok(LoadMsg::Error(error)) => {
                    log::warn!("{error}");
                    self.last_error = Some(error);
                    self.loading = false;
                    self.refreshing = false;
                    self.icons_loading = false;
                }
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => break,
            }
        }

        let mut uploads = 0usize;
        while uploads < 4 {
            let Some((key, width, height, rgba)) = self.icon_backlog.pop_front() else {
                break;
            };
            let color =
                egui::ColorImage::from_rgba_unmultiplied([width as usize, height as usize], &rgba);
            let texture = ctx.load_texture(format!("icon:{key}"), color, TextureOptions::LINEAR);
            self.icons.insert(key, texture);
            uploads += 1;
        }
        if !self.icon_backlog.is_empty() {
            ctx.request_repaint_after(Duration::from_millis(16));
        }
    }

    fn apply_apps(&mut self, apps: Vec<JsonApp>) {
        self.apps = apps
            .into_iter()
            .map(|app| {
                let letter = app.letter.chars().next().unwrap_or('#');
                AppEntry {
                    key: app.key(),
                    label: app.label,
                    package: app.package,
                    activity: app.activity,
                    letter,
                }
            })
            .collect();

        self.package_index.clear();
        for (index, app) in self.apps.iter().enumerate() {
            self.package_index
                .entry(app.package.clone())
                .or_insert(index);
        }

        let valid_icons: HashSet<String> = self.apps.iter().map(|app| app.key.clone()).collect();
        self.icons.retain(|key, _| valid_icons.contains(key));

        // Non rimuovere Preferiti/Spesso/Cartelle quando la lista app è parziale:
        // i pacchetti mancanti vengono solo ignorati a schermo.

        if !self.favorites_initialized && !self.apps.is_empty() {
            self.favorites = self
                .apps
                .iter()
                .take(MAX_FAVORITES)
                .map(|app| app.package.clone())
                .collect();
            self.favorites_initialized = true;
            self.mark_dirty();
        }

        self.rebuild_groups();
        self.rebuild_assigned();

        if let Some(index) = self.open_folder {
            if index >= self.folders.len() {
                self.open_folder = None;
            }
        }
    }

    fn rebuild_groups(&mut self) {
        let mut grouped: BTreeMap<char, Vec<String>> = BTreeMap::new();
        let mut seen: HashSet<String> = HashSet::new();

        for app in &self.apps {
            if seen.insert(app.package.clone()) {
                grouped
                    .entry(app.letter)
                    .or_default()
                    .push(app.package.clone());
            }
        }

        let mut groups: Vec<(char, Vec<String>)> = grouped.into_iter().collect();
        groups.sort_by(|left, right| {
            let left_hash = if left.0 == '#' { 1 } else { 0 };
            let right_hash = if right.0 == '#' { 1 } else { 0 };
            left_hash
                .cmp(&right_hash)
                .then_with(|| left.0.cmp(&right.0))
        });

        self.letter_groups = groups;
    }

    fn app(&self, package: &str) -> Option<&AppEntry> {
        self.package_index
            .get(package)
            .and_then(|index| self.apps.get(*index))
    }

    fn favorite_apps(&self) -> Vec<&AppEntry> {
        self.favorites
            .iter()
            .filter_map(|package| self.app(package))
            .collect()
    }

    fn display_label(&self, app: &AppEntry) -> String {
        self.custom_labels
            .get(&app.package)
            .cloned()
            .unwrap_or_else(|| app.label.clone())
    }

    fn unique_app_labels(&self) -> Vec<(String, String)> {
        let mut seen: HashSet<String> = HashSet::new();
        let mut result = Vec::new();
        for app in &self.apps {
            if seen.insert(app.package.clone()) {
                result.push((app.package.clone(), self.display_label(app)));
            }
        }
        result
    }

    fn open_app(&mut self, package: &str) {
        let Some(app) = self.app(package) else {
            return;
        };
        let package_name = app.package.clone();
        let activity = app.activity.clone();

        *self.usage.entry(package_name.clone()).or_insert(0) += 1;
        self.mark_dirty();

        if !bridge::launch(&package_name, &activity) {
            log::warn!("avvio app fallito");
        }
    }

    fn set_favorite(&mut self, package: &str, add: bool) {
        if add {
            if self.favorites.len() >= MAX_FAVORITES
                || self.favorites.iter().any(|item| item == package)
            {
                return;
            }
            self.favorites.push(package.to_string());
        } else {
            self.favorites.retain(|item| item != package);
        }
        self.mark_dirty();
    }

    fn package_in_folder(&self, package: &str) -> bool {
        self.assigned_packages.contains(package)
    }

    fn add_frequent(&mut self, package: &str) {
        if self.frequent.len() >= MAX_FREQUENT || self.frequent.iter().any(|item| item == package) {
            return;
        }
        self.frequent.push(package.to_string());
        self.mark_dirty();
    }

    fn set_frequent(&mut self, package: &str, add: bool) {
        if add {
            self.add_frequent(package);
        } else {
            self.frequent.retain(|item| item != package);
            self.mark_dirty();
        }
    }

    fn rebuild_assigned(&mut self) {
        self.assigned_packages = self
            .folders
            .iter()
            .flat_map(|folder| folder.apps.iter().cloned())
            .collect();
    }

    fn free_frequent(&self) -> Vec<String> {
        let mut packages: Vec<String> = self
            .frequent
            .iter()
            .filter(|package| !self.package_in_folder(package))
            .cloned()
            .collect();
        packages.sort_by(|left, right| {
            let left_usage = self.usage.get(left).copied().unwrap_or(0);
            let right_usage = self.usage.get(right).copied().unwrap_or(0);
            right_usage.cmp(&left_usage).then_with(|| {
                let left_label = self
                    .app(left)
                    .map(|entry| self.display_label(entry))
                    .unwrap_or_else(|| left.clone());
                let right_label = self
                    .app(right)
                    .map(|entry| self.display_label(entry))
                    .unwrap_or_else(|| right.clone());
                left_label.cmp(&right_label)
            })
        });
        packages
    }

    fn create_folder(&mut self) {
        let Some(name) = valid_folder_name(&self.new_folder_name) else {
            self.folder_error = Some(
                "Il nome è obbligatorio (1–32 caratteri, senza caratteri di controllo)."
                    .to_string(),
            );
            return;
        };
        if self
            .folders
            .iter()
            .any(|folder| folder.name.eq_ignore_ascii_case(&name))
        {
            self.folder_error = Some("Esiste già una cartella con questo nome.".to_string());
            return;
        }

        self.folders.push(Folder {
            name,
            apps: Vec::new(),
        });
        self.new_folder_name.clear();
        self.folder_error = None;
        self.rebuild_assigned();
        self.mark_dirty();
    }

    fn delete_folder(&mut self, index: usize) {
        if index >= self.folders.len() {
            return;
        }
        self.folders.remove(index);
        if let Some(open) = self.open_folder {
            if open == index {
                self.open_folder = None;
            } else if open > index {
                self.open_folder = Some(open - 1);
            }
        }
        self.folder_confirm_delete = None;
        self.folder_rename = None;
        self.rebuild_assigned();
        self.mark_dirty();
    }

    fn rename_folder(&mut self, index: usize, new_name: &str) {
        let Some(name) = valid_folder_name(new_name) else {
            self.folder_error =
                Some("Nome non valido (1–32 caratteri, senza caratteri di controllo).".to_string());
            return;
        };
        if self
            .folders
            .iter()
            .enumerate()
            .any(|(other, folder)| other != index && folder.name.eq_ignore_ascii_case(&name))
        {
            self.folder_error = Some("Esiste già una cartella con questo nome.".to_string());
            return;
        }
        if let Some(folder) = self.folders.get_mut(index) {
            folder.name = name;
            self.folder_error = None;
            self.folder_rename = None;
            self.mark_dirty();
        }
    }

    fn toggle_folder_app(&mut self, index: usize, package: &str, selected: bool) {
        let Some(folder) = self.folders.get_mut(index) else {
            return;
        };
        if selected {
            if !folder.apps.iter().any(|item| item == package) {
                folder.apps.push(package.to_string());
            }
        } else {
            folder.apps.retain(|item| item != package);
        }
        self.rebuild_assigned();
        self.mark_dirty();
    }

    fn handle_action(&mut self, action: Action) {
        match action {
            Action::Launch(package) => self.open_app(&package),
            Action::OpenSettings(scope) => {
                self.show_settings = true;
                self.settings_scope = scope;
                self.settings_tab = 0;
                self.open_folder = None;
            }
            Action::CloseSettings => {
                self.show_settings = false;
                self.flush_state();
            }
            Action::Refresh => self.refresh_apps(),
            Action::GoTo(page) => {
                let page = page.min(PAGE_COUNT - 1);
                if page != 5 {
                    self.search.close_options();
                    self.search.close_input();
                }
                self.target_page = page;
                self.visual_target = page as f32;
            }
            Action::OpenFolder(index) => {
                if index < self.folders.len() {
                    self.open_folder = Some(index);
                    self.show_settings = false;
                }
            }
            Action::CloseFolder => {
                self.open_folder = None;
                self.flush_state();
            }
            Action::StartDrag(package, position, page) => {
                self.drag_app = Some(package);
                self.drag_pos = position;
                self.drag_edge = None;
                self.drag_source = Some(page);
                self.drag_start = None;
                self.drag_dx = 0.0;
                self.drag_dy = 0.0;
                self.gesture_axis = None;
            }
            Action::ToggleLetter(letter) => {
                if self.letters_open {
                    return;
                }
                if self.open_letter == Some(letter) {
                    self.open_letter = None;
                } else {
                    self.open_letter = Some(letter);
                    self.letter_opened_at = 0.0;
                }
            }
            Action::AppLongPress(package, page, position, now) => {
                let repeat = self.last_menu_package.as_deref() == Some(package.as_str())
                    && now - self.last_menu_time < 10.0;
                if repeat {
                    self.app_menu = None;
                    self.rename_app = None;
                    self.last_menu_package = None;
                    self.drag_app = Some(package);
                    self.drag_pos = position;
                    self.drag_source = Some(page);
                    self.drag_edge = None;
                    self.drag_start = None;
                    self.drag_dx = 0.0;
                    self.drag_dy = 0.0;
                    self.gesture_axis = None;
                } else {
                    self.app_menu = Some((package.clone(), page));
                    self.last_menu_package = Some(package);
                    self.last_menu_time = now;
                    self.rename_app = None;
                    self.show_settings = false;
                    self.open_folder = None;
                }
            }
            Action::RemoveFromPage(package, page) => {
                if page == 0 {
                    self.favorites.retain(|item| item != &package);
                } else {
                    self.frequent.retain(|item| item != &package);
                }
                self.app_menu = None;
                self.mark_dirty();
                self.flush_state();
            }
            Action::StartRename(package) => {
                let current = self
                    .app(&package)
                    .map(|app| self.display_label(app))
                    .unwrap_or_else(|| package.clone());
                self.rename_app = Some((package, current));
                self.rename_error = None;
                self.rename_focus = true;
                self.app_menu = None;
            }
            Action::CloseAppMenu => {
                self.app_menu = None;
            }
            Action::SaveRename => {
                let Some((package, draft)) = self.rename_app.clone() else {
                    return;
                };
                let Some(name) = valid_app_name(&draft) else {
                    self.rename_error =
                        Some("Nome non valido: 1–40 caratteri, senza controlli.".to_string());
                    self.rename_focus = true;
                    return;
                };
                self.custom_labels.insert(package, name);
                self.rename_app = None;
                self.rename_error = None;
                self.mark_dirty();
                self.flush_state();
            }
            Action::NewPostIt => {
                self.note_editor = Some(NoteDraft {
                    id: None,
                    text: String::new(),
                    date: today_label(),
                    color: 0,
                });
                self.note_editing = true;
                self.note_edit_focus = true;
                self.note_exit_prompt = false;
                self.app_menu = None;
                self.show_settings = false;
            }
            Action::EditPostIt(index) => {
                if let Some(note) = self.written_notes.get(index) {
                    self.note_editor = Some(NoteDraft {
                        id: Some(note.id),
                        text: note.text.clone(),
                        date: note.date.clone(),
                        color: note.color.min(3),
                    });
                    self.note_editing = false;
                    self.note_edit_focus = false;
                    self.note_exit_prompt = false;
                    self.app_menu = None;
                }
            }
            Action::SavePostItEditor => {
                if self.reject_if_dictation_busy() {
                    return;
                }
                let Some(draft) = self.note_editor.clone() else {
                    return;
                };
                self.reset_note_dictation();
                let text = draft.text.trim().chars().take(2000).collect::<String>();
                if text.is_empty() {
                    self.note_editor_closed();
                    return;
                }
                if let Some(id) = draft.id {
                    if let Some(note) = self.written_notes.iter_mut().find(|note| note.id == id) {
                        note.text = text;
                        note.date = draft.date;
                        note.color = draft.color.min(3);
                    }
                } else {
                    let id = std::time::SystemTime::now()
                        .duration_since(std::time::UNIX_EPOCH)
                        .map(|duration| duration.as_millis() as u64)
                        .unwrap_or(0);
                    self.written_notes.insert(
                        0,
                        WrittenNote {
                            id,
                            text,
                            date: draft.date,
                            color: draft.color.min(3),
                            favorite: false,
                            audio_source: None,
                        },
                    );
                    sort_written_notes(&mut self.written_notes);
                    self.written_notes.truncate(100);
                }
                self.search_notes_dirty = true;
                self.note_editor = None;
                self.note_editing = false;
                self.note_exit_prompt = false;
                self.note_edit_focus = false;
                self.mark_dirty();
                self.flush_state();
                if self.home_after_note_exit {
                    self.home_after_note_exit = false;
                    self.target_page = 0;
                    self.visual_target = 0.0;
                }
            }
            Action::ClosePostItEditor => {
                if self.reject_if_dictation_busy() {
                    return;
                }
                self.note_editor_closed();
            }
            Action::RequestCloseNoteEditor => {
                if self.reject_if_dictation_busy() {
                    return;
                }
                self.note_exit_prompt = true;
            }
            Action::DiscardNoteEditor => {
                if self.reject_if_dictation_busy() {
                    return;
                }
                self.note_editor_closed();
            }
            Action::CancelNoteExit => {
                self.note_exit_prompt = false;
                self.home_after_note_exit = false;
            }
            Action::RemoveNoteDate => {
                if let Some(draft) = &mut self.note_editor {
                    draft.date = None;
                }
            }
            Action::OpenAudioColor(name) => {
                let color = self
                    .audio_colors
                    .get(&name)
                    .copied()
                    .map(color_from_u32)
                    .unwrap_or_else(|| {
                        if self.transcribed_audio.contains(&name) {
                            Color32::from_rgb(38, 68, 98)
                        } else {
                            Color32::from_rgb(28, 36, 48)
                        }
                    });
                self.audio_color_editor = Some((name, color));
            }
            Action::ToggleMicrophone => {
                let muted = self
                    .resource_snapshot
                    .as_ref()
                    .map(|snapshot| snapshot.mic_muted)
                    .unwrap_or(false);
                let target = !muted;
                let success = bridge::set_microphone_mute(target);
                if success {
                    if let Some(snapshot) = &mut self.resource_snapshot {
                        snapshot.mic_muted = target;
                    }
                }
                self.last_resource_sample = -10.0;
            }
            Action::ToggleCamera => {
                let (disabled, controllable) = self
                    .resource_snapshot
                    .as_ref()
                    .map(|snapshot| (snapshot.camera_disabled, snapshot.camera_controllable))
                    .unwrap_or((false, false));
                if !controllable {
                    bridge::open_camera_privacy();
                    return;
                }
                let target = !disabled;
                if bridge::set_camera_disabled(target) {
                    if let Some(snapshot) = &mut self.resource_snapshot {
                        snapshot.camera_disabled = target;
                    }
                }
                self.last_resource_sample = -10.0;
            }
            Action::RequestCameraAdmin => bridge::request_camera_admin(),
            Action::OpenUsageAccess => bridge::open_usage_access(),
            Action::AskDeleteNote(is_audio, index) => {
                self.note_confirm = if is_audio {
                    self.audio_notes
                        .get(index)
                        .map(|note| DeleteTarget::Audio(note.name.clone()))
                } else {
                    self.written_notes
                        .get(index)
                        .map(|note| DeleteTarget::Written(note.id))
                };
            }
            Action::CancelDeleteNote => {
                self.note_confirm = None;
            }
            Action::ConfirmDeleteNote => {
                let Some(target) = self.note_confirm.take() else {
                    return;
                };
                match target {
                    DeleteTarget::Audio(name) => {
                        if !bridge::delete_audio_note(&name) {
                            log::warn!("eliminazione nota audio fallita: {name}");
                            self.refresh_audio_notes();
                            return;
                        }
                        self.transcribed_audio.remove(&name);
                        self.audio_colors.remove(&name);
                        self.audio_favorites.remove(&name);
                        for note in &mut self.written_notes {
                            if note.audio_source.as_deref() == Some(name.as_str()) {
                                note.audio_source = None;
                            }
                        }
                        self.search_notes_dirty = true;
                        self.mark_dirty();
                        self.flush_state();
                        if self.audio_playing.as_deref() == Some(name.as_str()) {
                            self.audio_playing = None;
                            self.audio_paused = false;
                        }
                        self.refresh_audio_notes();
                    }
                    DeleteTarget::Written(id) => {
                        self.written_notes.retain(|note| note.id != id);
                        self.search_notes_dirty = true;
                        self.mark_dirty();
                        self.flush_state();
                    }
                }
            }
            Action::ToggleNoteDictation => {
                let whisper_status = "Trascrizione Whisper in corso… (modello base, cache)";
                if self.dictation_to_note && self.dictation_pcm.is_some() {
                    let current = self.dictation_pcm.take();
                    let stopped = bridge::stop_dictation_pcm();
                    self.dictation_pcm = None;
                    let name = current.or(stopped);
                    if let Some(name) = name {
                        match self.transcription_engine {
                            TranscriptionEngine::TinyAsr => {
                                transcribe::stop_stream();
                                self.transcribing = Some(name);
                                self.transcribing_engine = Some(TranscriptionEngine::TinyAsr);
                                self.transcription_started = 0.0;
                                self.note_dictation_status =
                                    Some("Trascrizione in corso…".to_string());
                            }
                            TranscriptionEngine::Whisper => {
                                log::info!("post-it dictation: stop pcm {}, engine=whisper", name);
                                if transcribe::start_pcm(&name, transcribe::Engine::Whisper) {
                                    self.transcribing = Some(name);
                                    self.transcribing_engine = Some(TranscriptionEngine::Whisper);
                                    self.transcription_started = 0.0;
                                    self.note_dictation_status = Some(whisper_status.to_string());
                                } else {
                                    let _ = bridge::delete_audio_note(&name);
                                    self.refresh_audio_notes();
                                    self.note_dictation_status =
                                        Some("Trascrizione non riuscita".to_string());
                                    self.dictation_to_note = false;
                                }
                            }
                        }
                    } else {
                        self.note_dictation_status =
                            Some("Errore nel salvataggio audio".to_string());
                        self.dictation_to_note = false;
                    }
                } else if !self.dictation_to_note
                    && self.audio_recording.is_none()
                    && self.transcribing.is_none()
                    && self.dictation_pcm.is_none()
                {
                    match bridge::start_dictation_pcm() {
                        Some(name) => {
                            log::info!("post-it dictation: start pcm {name}");
                            self.dictation_pcm = Some(name.clone());
                            self.dictation_to_note = true;
                            match self.transcription_engine {
                                TranscriptionEngine::TinyAsr => {
                                    if transcribe::start_stream(&name) {
                                        self.transcribing = Some(name);
                                        self.transcribing_engine =
                                            Some(TranscriptionEngine::TinyAsr);
                                        self.transcription_started = 0.0;
                                        self.note_dictation_status =
                                            Some("Registrazione in corso…".to_string());
                                    } else {
                                        let _ = bridge::stop_dictation_pcm();
                                        let _ = bridge::delete_audio_note(&name);
                                        self.refresh_audio_notes();
                                        self.dictation_pcm = None;
                                        self.dictation_to_note = false;
                                        self.note_dictation_status =
                                            Some("Trascrizione non riuscita".to_string());
                                    }
                                }
                                TranscriptionEngine::Whisper => {
                                    self.transcribing = None;
                                    self.transcribing_engine = None;
                                    self.note_dictation_status =
                                        Some("Registrazione in corso…".to_string());
                                }
                            }
                        }
                        None => {
                            self.note_dictation_status = Some(
                                "Permesso microfono necessario o registrazione non disponibile"
                                    .to_string(),
                            );
                        }
                    }
                }
            }
            Action::ToggleAudioRecording => {
                self.dictation_to_note = false;
                self.dictation_pcm = None;
                self.note_dictation_status = None;
                if let Some(name) = self.audio_recording.take() {
                    let stopped = bridge::stop_audio_recording();
                    self.audio_message = Some(if stopped.is_some() {
                        "Nota audio salvata".to_string()
                    } else {
                        "Errore nel salvataggio audio".to_string()
                    });
                    self.refresh_audio_notes();
                } else {
                    match bridge::start_audio_recording() {
                        Some(name) => {
                            self.audio_recording = Some(name);
                            self.audio_message = Some("Registrazione in corso…".to_string());
                        }
                        None => {
                            self.audio_message = Some(
                                "Permesso microfono necessario: concedilo e riprova.".to_string(),
                            );
                        }
                    }
                }
            }
            Action::PlayAudioNote(name) => match bridge::toggle_audio_note(&name) {
                Some(1) => {
                    self.audio_playing = Some(name);
                    self.audio_paused = false;
                    self.audio_message = Some("Riproduzione audio…".to_string());
                }
                Some(2) => {
                    self.audio_playing = Some(name);
                    self.audio_paused = true;
                    self.audio_message = Some("Audio in pausa".to_string());
                }
                _ => {
                    self.audio_playing = None;
                    self.audio_paused = false;
                    self.audio_message = Some("Impossibile riprodurre la nota audio".to_string());
                }
            },
            Action::ToggleFavoritePostIt(id) => {
                if let Some(note) = self.written_notes.iter_mut().find(|note| note.id == id) {
                    note.favorite = !note.favorite;
                }
                sort_written_notes(&mut self.written_notes);
                self.mark_dirty();
                self.flush_state();
            }
            Action::ToggleFavoriteAudio(name) => {
                if valid_audio_name(&name) {
                    if !self.audio_favorites.remove(&name) {
                        self.audio_favorites.insert(name);
                    }
                    let favorites = self.audio_favorites.clone();
                    sort_audio_notes(&mut self.audio_notes, &favorites);
                    self.mark_dirty();
                    self.flush_state();
                }
            }
            Action::OpenSearchPostIt(id) => {
                let Some(note) = self.written_notes.iter().find(|note| note.id == id) else {
                    return;
                };
                let draft = NoteDraft {
                    id: Some(note.id),
                    text: note.text.clone(),
                    date: note.date.clone(),
                    color: note.color.min(3),
                };
                self.note_editor = Some(draft);
                self.note_editing = false;
                self.note_edit_focus = false;
                self.note_exit_prompt = false;
                self.app_menu = None;
                self.target_page = 3;
                self.visual_target = 3.0;
                self.search.close_options();
                self.search.close_input();
            }
            Action::OpenSearchAudio(name) => {
                if !valid_audio_name(&name) {
                    return;
                }
                self.refresh_audio_notes();
                if !self.audio_notes.iter().any(|note| note.name == name) {
                    return;
                }
                self.target_page = 3;
                self.visual_target = 3.0;
                self.search.close_options();
                self.search.close_input();
                self.audio_scroll_target = Some(name.clone());
                match bridge::toggle_audio_note(&name) {
                    Some(1) => {
                        self.audio_playing = Some(name);
                        self.audio_paused = false;
                        self.audio_message = Some("Riproduzione audio…".to_string());
                    }
                    Some(2) => {
                        self.audio_playing = Some(name);
                        self.audio_paused = true;
                        self.audio_message = Some("Audio in pausa".to_string());
                    }
                    _ => {
                        self.audio_playing = None;
                        self.audio_paused = false;
                        self.audio_message =
                            Some("Impossibile riprodurre la nota audio".to_string());
                    }
                }
            }
            Action::TranscribeAudio(name) => {
                if self.transcribing.is_some() {
                    return;
                }
                let engine = match self.transcription_engine {
                    TranscriptionEngine::TinyAsr => transcribe::Engine::TinyAsr,
                    TranscriptionEngine::Whisper => transcribe::Engine::Whisper,
                };
                if transcribe::start(&name, engine) {
                    self.transcribing = Some(name);
                    self.transcribing_engine = Some(self.transcription_engine);
                    self.transcription_started = 0.0;
                    self.audio_message = Some(
                        if self.transcription_engine == TranscriptionEngine::Whisper {
                            "Trascrizione Whisper in corso… (modello base, cache)".to_string()
                        } else {
                            "Trascrizione in corso…".to_string()
                        },
                    );
                } else {
                    self.audio_message = Some("Trascrizione non riuscita".to_string());
                }
            }
        }
    }

    fn refresh_audio_notes(&mut self) {
        if let Some(json) = bridge::list_audio_notes() {
            if let Ok(mut notes) = serde_json::from_str::<Vec<AudioNote>>(&json) {
                sort_audio_notes(&mut notes, &self.audio_favorites);
                if notes != self.audio_notes {
                    self.audio_notes = notes;
                    self.search_notes_dirty = true;
                }
            }
        }
    }

    fn build_search_notes(&self) -> Vec<search::SearchNote> {
        let mut result = Vec::new();
        let mut seen_audio = HashSet::new();
        for note in &self.written_notes {
            if note.text.trim().is_empty() {
                continue;
            }
            if let Some(audio_name) = note.audio_source.as_deref() {
                if valid_audio_name(audio_name) {
                    if let Some(audio) = self
                        .audio_notes
                        .iter()
                        .find(|audio| audio.name == audio_name)
                    {
                        if seen_audio.insert(audio_name.to_string()) {
                            result.push(search::SearchNote {
                                open: search::SearchOpen::AudioNote(audio_name.to_string()),
                                kind_label: "nota audio".to_string(),
                                title: format!("Nota audio · {}", audio.label),
                                text: note.text.clone(),
                            });
                        }
                        continue;
                    }
                }
            }
            result.push(search::SearchNote {
                open: search::SearchOpen::PostIt(note.id),
                kind_label: "post-it".to_string(),
                title: note
                    .date
                    .as_deref()
                    .map_or_else(|| "Post-it".to_string(), |date| format!("Post-it · {date}")),
                text: note.text.clone(),
            });
        }
        result
    }

    fn sync_search_notes(&mut self) {
        if self.search_notes_dirty {
            self.search.set_notes(self.build_search_notes());
            self.search_notes_dirty = false;
        }
    }

    fn dictation_busy(&self) -> bool {
        self.dictation_to_note
            && (self.dictation_pcm.is_some()
                || self.audio_recording.is_some()
                || self.transcribing.is_some())
    }

    fn reject_if_dictation_busy(&mut self) -> bool {
        if !self.dictation_busy() {
            return false;
        }
        self.note_dictation_status = Some(
            if self.dictation_pcm.is_some() || self.audio_recording.is_some() {
                "Ferma prima la dettatura…".to_string()
            } else {
                "Attendi la fine della dettatura…".to_string()
            },
        );
        true
    }

    fn reset_note_dictation(&mut self) {
        if self.dictation_to_note {
            let pcm = self.dictation_pcm.take();
            let stopped_pcm = if pcm.is_some() {
                bridge::stop_dictation_pcm()
            } else {
                None
            };
            let recording = self.audio_recording.take();
            let stopped = if recording.is_some() {
                bridge::stop_audio_recording()
            } else {
                None
            };
            let transcribing_name = self.transcribing.clone();
            let mut removed = false;
            if let Some(name) = pcm.or(stopped_pcm) {
                removed = bridge::delete_audio_note(&name);
            }
            if let Some(name) = recording.or(stopped).or(transcribing_name) {
                removed = bridge::delete_audio_note(&name) || removed;
            }
            if self.transcribing.is_some() {
                transcribe::clear();
            }
            self.transcribing = None;
            self.transcribing_engine = None;
            self.transcription_started = 0.0;
            self.dictation_pcm = None;
            self.dictation_to_note = false;
            if removed {
                self.refresh_audio_notes();
            }
        }
        self.note_dictation_status = None;
    }

    fn note_editor_closed(&mut self) {
        self.reset_note_dictation();
        self.note_editor = None;
        self.note_editing = false;
        self.note_exit_prompt = false;
        self.note_edit_focus = false;
        if self.home_after_note_exit {
            self.home_after_note_exit = false;
            self.target_page = 0;
            self.visual_target = 0.0;
        }
    }

    fn reload_background(&mut self) {
        if self.background_loading {
            return;
        }
        if self.background_mode == BackgroundMode::Color {
            self.background_raw = None;
            self.wallpaper = None;
            self.background_loading = false;
            return;
        }

        self.background_loading = true;
        let tx = self.tx.clone();
        let mode = self.background_mode;

        thread::spawn(move || {
            let stamp = if mode == BackgroundMode::Image {
                bridge::background_stamp().unwrap_or(0)
            } else {
                0
            };

            let bytes = if mode == BackgroundMode::Image {
                bridge::custom_background().or_else(bridge::wallpaper_png)
            } else {
                bridge::wallpaper_png()
            };

            if let Some(bytes) = bytes {
                if let Some((width, height, rgba)) = decode_image(&bytes) {
                    let _ = tx.send(LoadMsg::Wallpaper(width, height, rgba, stamp));
                }
            }
            let _ = tx.send(LoadMsg::BackgroundDone);
        });
    }

    fn rebuild_background_texture(&mut self, ctx: &egui::Context) {
        let Some(raw) = &self.background_raw else {
            self.wallpaper = None;
            return;
        };

        let factor = 1 + self.background_blur * 2;
        let resized = if factor > 1 {
            Some(image::imageops::resize(
                raw,
                (raw.width() / factor).max(8),
                (raw.height() / factor).max(8),
                FilterType::Triangle,
            ))
        } else {
            None
        };

        let (width, height, pixels) = match &resized {
            Some(image) => (image.width(), image.height(), image.as_raw().as_slice()),
            None => (raw.width(), raw.height(), raw.as_raw().as_slice()),
        };

        let color =
            egui::ColorImage::from_rgba_unmultiplied([width as usize, height as usize], pixels);
        self.wallpaper =
            Some(ctx.load_texture(format!("h2o-bg-{factor}"), color, TextureOptions::LINEAR));
    }

    fn set_background_shade(&mut self, shade: f32) {
        self.background_shade = shade.clamp(-0.8, 0.8);
        self.background_color = apply_shade(self.background_base, self.background_shade);
        self.mark_dirty();
    }

    fn set_background_mode(&mut self, mode: BackgroundMode) {
        if self.background_mode == mode {
            return;
        }
        self.background_mode = mode;
        self.background_raw = None;
        self.wallpaper = None;
        self.background_loading = false;
        self.reload_background();
        self.mark_dirty();
    }

    fn paint_ink_paper(&self, painter: &egui::Painter, screen: Rect) {
        let palette = theme::palette();
        paint_gradient(painter, screen, theme::paper_bg(), palette.bg_bottom);
        for index in 0..520u32 {
            let hash = paper_hash(index.wrapping_mul(2_654_435_761) ^ 0x9E37_79B9);
            let fx = (hash & 0xFFFF) as f32 / 65_535.0;
            let fy = ((hash >> 16) & 0xFFFF) as f32 / 65_535.0;
            let x = screen.left() + fx * screen.width();
            let y = screen.top() + fy * screen.height();
            let length = 2.4 + ((hash >> 8) % 10) as f32 * 0.9;
            let alpha = 12 + ((hash >> 4) % 16) as u8;
            let tilt = (((hash >> 12) & 7) as f32 - 3.0) * 0.35;
            painter.line_segment(
                [
                    Pos2::new(x, y),
                    Pos2::new(
                        (x + length).min(screen.right()),
                        (y + tilt).clamp(screen.top(), screen.bottom()),
                    ),
                ],
                Stroke::new(0.7, Color32::from_rgba_unmultiplied(92, 82, 64, alpha)),
            );
        }
        for index in 0..240u32 {
            let hash = paper_hash(index.wrapping_mul(2_246_822_519) ^ 0x7F4A_7C15);
            let fx = (hash & 0xFFFF) as f32 / 65_535.0;
            let fy = ((hash >> 16) & 0xFFFF) as f32 / 65_535.0;
            let radius = 0.5 + ((hash >> 8) % 8) as f32 * 0.1;
            let alpha = 10 + ((hash >> 4) % 13) as u8;
            painter.circle_filled(
                Pos2::new(
                    screen.left() + fx * screen.width(),
                    screen.top() + fy * screen.height(),
                ),
                radius,
                Color32::from_rgba_unmultiplied(80, 70, 55, alpha),
            );
        }
        let vignette = Color32::from_rgba_unmultiplied(122, 106, 80, 52);
        paint_gradient(
            painter,
            Rect::from_min_max(
                screen.left_top(),
                Pos2::new(screen.right(), screen.top() + screen.height() * 0.18),
            ),
            vignette,
            Color32::TRANSPARENT,
        );
        paint_gradient(
            painter,
            Rect::from_min_max(
                Pos2::new(screen.left(), screen.bottom() - screen.height() * 0.22),
                screen.right_bottom(),
            ),
            Color32::TRANSPARENT,
            vignette,
        );
        painter.rect_stroke(
            screen.shrink(12.0),
            egui::CornerRadius::same(3),
            Stroke::new(1.4, Color32::from_rgba_unmultiplied(110, 101, 84, 95)),
            egui::StrokeKind::Inside,
        );
    }

    fn paint_background(&self, ui: &mut Ui, screen: Rect) {
        let painter = ui.painter();
        let palette = theme::palette();
        painter.rect_filled(screen, 0.0, palette.bg_bottom);

        if theme::is_ink() && self.background_mode == BackgroundMode::System {
            self.paint_ink_paper(painter, screen);
            return;
        }

        match self.background_mode {
            BackgroundMode::Color => {
                let base = self.background_color;
                let dark = Color32::from_rgb(
                    (base.r() as f32 * 0.75) as u8,
                    (base.g() as f32 * 0.75) as u8,
                    (base.b() as f32 * 0.75) as u8,
                );
                paint_gradient(painter, screen, base, dark);
            }
            BackgroundMode::System | BackgroundMode::Image => {
                if let Some(wallpaper) = &self.wallpaper {
                    let size = wallpaper.size_vec2();
                    if size.x > 0.0 && size.y > 0.0 {
                        let scale = (screen.width() / size.x).max(screen.height() / size.y);
                        let uv_width = (screen.width() / (size.x * scale)).clamp(0.0, 1.0);
                        let uv_height = (screen.height() / (size.y * scale)).clamp(0.0, 1.0);
                        let uv = Rect::from_center_size(
                            Pos2::new(0.5, 0.5),
                            Vec2::new(uv_width, uv_height),
                        );
                        let alpha = (self.background_opacity.clamp(0.0, 1.0) * 255.0) as u8;
                        painter.image(wallpaper.id(), screen, uv, Color32::from_white_alpha(alpha));
                    }
                } else if theme::is_ink() {
                    self.paint_ink_paper(painter, screen);
                    return;
                } else {
                    paint_gradient(painter, screen, palette.bg_top, palette.bg_bottom);
                }
            }
        }

        if self.background_mode != BackgroundMode::Color {
            let vignette_scale =
                (1.0 - self.background_opacity.clamp(0.0, 1.0) * 0.6).clamp(0.0, 1.0);
            if theme::is_ink() {
                paint_gradient(
                    painter,
                    Rect::from_min_max(
                        screen.left_top(),
                        Pos2::new(screen.right(), screen.top() + screen.height() * 0.35),
                    ),
                    theme::overlay_alpha((70.0 * vignette_scale) as u8),
                    Color32::TRANSPARENT,
                );
                paint_gradient(
                    painter,
                    Rect::from_min_max(
                        Pos2::new(screen.left(), screen.bottom() - screen.height() * 0.3),
                        screen.right_bottom(),
                    ),
                    Color32::TRANSPARENT,
                    theme::overlay_alpha((100.0 * vignette_scale) as u8),
                );
            } else {
                paint_gradient(
                    painter,
                    Rect::from_min_max(
                        screen.left_top(),
                        Pos2::new(screen.right(), screen.top() + screen.height() * 0.35),
                    ),
                    theme::overlay_alpha((110.0 * vignette_scale) as u8),
                    Color32::TRANSPARENT,
                );
                paint_gradient(
                    painter,
                    Rect::from_min_max(
                        Pos2::new(screen.left(), screen.bottom() - screen.height() * 0.3),
                        screen.right_bottom(),
                    ),
                    Color32::TRANSPARENT,
                    theme::overlay_alpha((150.0 * vignette_scale) as u8),
                );
            }
        }
    }

    fn update_swipe(&mut self, ctx: &egui::Context, width: f32) {
        if self.drag_app.is_some() {
            return;
        }
        if self.show_settings
            || self.note_editor.is_some()
            || self.open_folder.is_some()
            || self.audio_color_editor.is_some()
            || self.app_menu.is_some()
            || self.rename_app.is_some()
            || self.note_confirm.is_some()
            || self.folder_rename.is_some()
            || self.folder_confirm_delete.is_some()
        {
            self.drag_start = None;
            self.drag_dx = 0.0;
            self.drag_dy = 0.0;
            self.gesture_axis = None;
            return;
        }
        let (pressed, down, released, position) = ctx.input(|input| {
            (
                input.pointer.primary_pressed(),
                input.pointer.primary_down(),
                input.pointer.primary_released(),
                input.pointer.interact_pos(),
            )
        });

        if self.target_page == 4 {
            if let Some(position) = position {
                if self.resource_timeline_rect.get().contains(position) {
                    self.drag_start = None;
                    self.drag_dx = 0.0;
                    self.drag_dy = 0.0;
                    self.gesture_axis = None;
                    return;
                }
            }
        }

        if pressed {
            if let Some(position) = position {
                self.drag_start = Some(position);
                self.drag_dx = 0.0;
                self.drag_dy = 0.0;
                self.gesture_axis = None;
            }
        }

        if down {
            if let (Some(start), Some(current)) = (self.drag_start, position) {
                self.drag_dx = current.x - start.x;
                self.drag_dy = current.y - start.y;

                if self.gesture_axis.is_none()
                    && (self.drag_dx.abs() > 12.0 || self.drag_dy.abs() > 12.0)
                {
                    self.gesture_axis = if self.drag_dx.abs() > self.drag_dy.abs() * 1.2 {
                        Some(Axis::Horizontal)
                    } else {
                        Some(Axis::Vertical)
                    };
                }

                if self.gesture_axis == Some(Axis::Horizontal) {
                    let base = self.target_page as f32;
                    self.page =
                        (base - self.drag_dx / width.max(1.0)).clamp(0.0, (PAGE_COUNT - 1) as f32);
                }
            }
        }

        if released {
            if self.gesture_axis == Some(Axis::Horizontal)
                && self.drag_dx.abs() > 70.0
                && self.drag_dx.abs() > self.drag_dy.abs() * 1.2
            {
                let direction = if self.drag_dx < 0.0 { 1 } else { -1 };
                let mut target = self.target_page as isize + direction;
                if target < 0 {
                    target = (PAGE_COUNT - 1) as isize;
                    self.visual_target = -1.0;
                } else if target >= PAGE_COUNT as isize {
                    target = 0;
                    self.visual_target = PAGE_COUNT as f32;
                } else {
                    self.visual_target = target as f32;
                }
                self.target_page = target as usize;
            }
            self.drag_start = None;
            self.drag_dx = 0.0;
            self.drag_dy = 0.0;
            self.gesture_axis = None;
        }

        let difference = self.visual_target - self.page;
        if difference.abs() <= 0.001 {
            if self.visual_target < 0.0 {
                self.page = (PAGE_COUNT - 1) as f32;
                self.visual_target = self.page;
                self.target_page = PAGE_COUNT - 1;
            } else if self.visual_target >= PAGE_COUNT as f32 {
                self.page = 0.0;
                self.visual_target = 0.0;
                self.target_page = 0;
            } else {
                self.page = self.visual_target;
                self.target_page = self.visual_target.round() as usize;
            }
        } else if self.drag_start.is_none() {
            let delta = ctx.input(|input| input.stable_dt).min(0.05);
            self.page += difference * (delta * 14.0).min(1.0);
            ctx.request_repaint();
        }
    }

    fn update_drag(&mut self, ctx: &egui::Context, screen: Rect) {
        let Some(package) = self.drag_app.clone() else {
            self.drag_edge = None;
            return;
        };

        let position = ctx.input(|input| input.pointer.interact_pos());
        if let Some(position) = position {
            self.drag_pos = position;
        }

        let difference = self.target_page as f32 - self.page;
        if difference.abs() > 0.001 {
            let delta = ctx.input(|input| input.stable_dt).min(0.05);
            self.page += difference * (delta * 14.0).min(1.0);
            ctx.request_repaint();
        }

        let now = ctx.input(|input| input.time);
        if let Some(position) = position {
            let direction = if position.x < 34.0 {
                -1
            } else if position.x > screen.width() - 34.0 {
                1
            } else {
                0
            };

            if direction != 0 {
                match self.drag_edge {
                    Some((edge, since)) if edge == direction => {
                        if now - since > 2.0 {
                            let mut target = self.target_page as i32 + direction;
                            if target < 0 {
                                target = (PAGE_COUNT - 1) as i32;
                                self.visual_target = -1.0;
                            } else if target >= PAGE_COUNT as i32 {
                                target = 0;
                                self.visual_target = PAGE_COUNT as f32;
                            } else {
                                self.visual_target = target as f32;
                            }
                            self.target_page = target as usize;
                            self.drag_edge = Some((direction, now));
                        }
                    }
                    _ => self.drag_edge = Some((direction, now)),
                }
            } else {
                self.drag_edge = None;
            }
        }

        if ctx.input(|input| input.pointer.primary_released()) {
            let source = self.drag_source.unwrap_or(2);
            match self.target_page {
                0 => {
                    let already = self.favorites.iter().any(|item| item == &package);
                    if already || self.favorites.len() < MAX_FAVORITES {
                        if source == 1 {
                            self.frequent.retain(|item| item != &package);
                        }
                        self.favorites.retain(|item| item != &package);
                        self.favorites.push(package.clone());
                        self.mark_dirty();
                    }
                }
                1 => {
                    let already = self.frequent.iter().any(|item| item == &package);
                    if already || self.frequent.len() < MAX_FREQUENT {
                        if source == 0 {
                            self.favorites.retain(|item| item != &package);
                        }
                        self.frequent.retain(|item| item != &package);
                        self.frequent.push(package.clone());
                        self.mark_dirty();
                    }
                }
                _ => {}
            }
            self.drag_app = None;
            self.drag_edge = None;
            self.drag_source = None;
            self.flush_state();
        }
    }

    fn draw_drag_ghost(&self, ui: &mut Ui) {
        let Some(package) = &self.drag_app else {
            return;
        };
        let Some(app) = self.app(package) else {
            return;
        };

        let rect = Rect::from_center_size(
            Pos2::new(self.drag_pos.x, self.drag_pos.y - 48.0),
            Vec2::new(84.0, 98.0),
        );
        ui.painter().rect_filled(
            rect,
            egui::CornerRadius::same(18),
            theme::overlay_alpha(155),
        );
        self.paint_tile(ui, rect, app, 62.0);

        let hint = match self.target_page {
            0 => "Rilascia in Preferiti",
            1 => "Rilascia in Spesso",
            _ => "Trascina ai bordi per cambiare pagina",
        };
        let screen = ui.ctx().content_rect();
        ui.painter().text(
            Pos2::new(screen.center().x, self.safe_top + 24.0),
            Align2::CENTER_TOP,
            hint,
            FontId::proportional(13.0),
            theme::fg_alpha(220),
        );
    }

    fn draw_pages(&mut self, ui: &mut Ui, screen: Rect, actions: &mut Vec<Action>) {
        let mut entries: Vec<(usize, f32)> =
            (0..PAGE_COUNT).map(|index| (index, index as f32)).collect();

        if self.page < -0.001 {
            entries.push((PAGE_COUNT - 1, -1.0));
        }
        if self.page > (PAGE_COUNT - 1) as f32 + 0.001 {
            entries.push((0, PAGE_COUNT as f32));
        }

        for (index, virtual_index) in entries {
            let offset = (virtual_index - self.page) * screen.width();
            if offset.abs() > screen.width() * 0.75 {
                continue;
            }
            let page_rect = screen.translate(Vec2::new(offset, 0.0));
            let interactive =
                index == self.target_page && (self.page - self.target_page as f32).abs() < 0.01;

            ui.scope_builder(
                egui::UiBuilder::new()
                    .id_salt(index)
                    .max_rect(page_rect)
                    .layout(egui::Layout::top_down(egui::Align::Min)),
                |page_ui| {
                    page_ui.set_clip_rect(page_rect);
                    match index {
                        0 => self.draw_home(page_ui, page_rect, interactive, actions),
                        1 => self.draw_frequent(page_ui, page_rect, interactive, actions),
                        2 => self.draw_all_apps(page_ui, page_rect, interactive, actions),
                        3 => self.draw_notes(page_ui, page_rect, interactive, actions),
                        4 => self.draw_resources(page_ui, page_rect, interactive, actions),
                        5 => self.search.draw_page(
                            page_ui,
                            page_rect,
                            self.safe_top,
                            self.safe_bottom,
                            self.keyboard_height,
                            interactive,
                        ),
                        _ => {}
                    }
                },
            );
        }
    }

    fn draw_home(&self, ui: &mut Ui, rect: Rect, interactive: bool, actions: &mut Vec<Action>) {
        let base_size = (rect.width() * 0.24)
            .min(rect.height() * 0.20)
            .clamp(48.0, 104.0);
        let mut time_size = (base_size * self.clock_scale).clamp(32.0, 160.0);
        let max_text_width = (rect.width() - 24.0).max(40.0);
        time_size = fitted_font_size(
            ui,
            &self.clock,
            max_text_width,
            time_size,
            22.0,
            egui::FontFamily::Proportional,
        );
        let date_size = fitted_font_size(
            ui,
            &self.date,
            max_text_width,
            self.date_size,
            10.0,
            egui::FontFamily::Proportional,
        );
        let clock_top = rect.top() + self.safe_top + rect.height() * 0.10;
        let clock_shadow = Pos2::new(rect.center().x, clock_top + 1.8);
        let date_pos = Pos2::new(rect.center().x, clock_top + time_size * 1.28 + 6.0);
        let date_shadow = date_pos + Vec2::new(0.0, 1.8);
        let shadow_color = theme::overlay_alpha(140);

        ui.painter().text(
            clock_shadow,
            Align2::CENTER_TOP,
            &self.clock,
            FontId::proportional(time_size),
            shadow_color,
        );
        ui.painter().text(
            Pos2::new(rect.center().x, clock_top),
            Align2::CENTER_TOP,
            &self.clock,
            FontId::proportional(time_size),
            theme::adapt_readable(self.clock_color),
        );
        ui.painter().text(
            date_shadow,
            Align2::CENTER_TOP,
            &self.date,
            FontId::proportional(date_size),
            shadow_color,
        );
        ui.painter().text(
            date_pos,
            Align2::CENTER_TOP,
            &self.date,
            FontId::proportional(date_size),
            theme::adapt_readable(theme::accent()),
        );

        self.settings_button(
            ui,
            Pos2::new(rect.right() - 56.0, rect.top() + self.safe_top + 10.0),
            "home",
            SettingsScope::Home,
            actions,
        );

        let favorites = self.favorite_apps();
        let section_top = rect.top() + rect.height() * 0.52;
        ui.painter().text(
            Pos2::new(rect.left() + 20.0, section_top),
            Align2::LEFT_TOP,
            "PREFERITI",
            FontId::proportional(12.5),
            theme::on_surface_variant(),
        );

        if favorites.is_empty() {
            ui.painter().text(
                Pos2::new(rect.center().x, section_top + 52.0),
                Align2::CENTER_CENTER,
                "Apri ⋯ per scegliere fino a 8 preferiti.",
                FontId::proportional(13.0),
                theme::fg_alpha(170),
            );
            return;
        }

        let grid_top = section_top + 26.0;
        let grid_bottom = rect.bottom() - self.safe_bottom - PAGE_BOTTOM_RESERVE;
        let grid_left = rect.left() + 14.0;
        let grid_right = rect.right() - 14.0;
        if grid_bottom <= grid_top {
            return;
        }

        let cell_width = (grid_right - grid_left) / 4.0;
        let cell_height = (grid_bottom - grid_top) / 2.0;
        let icon_size = (cell_width.min(cell_height) - 28.0).clamp(26.0, 72.0);

        for (index, app) in favorites.iter().take(MAX_FAVORITES).enumerate() {
            let column = index % 4;
            let row = index / 4;
            let tile = Rect::from_min_size(
                Pos2::new(
                    grid_left + column as f32 * cell_width,
                    grid_top + row as f32 * cell_height,
                ),
                Vec2::new(cell_width, cell_height),
            );

            if interactive {
                let response = ui.interact(
                    tile,
                    Id::new(("home-app", app.package.as_str())),
                    Sense::click(),
                );
                response.widget_info(|| {
                    egui::WidgetInfo::labeled(egui::Role::Button, true, self.display_label(app))
                });
                let mut started_action = false;
                if response.long_touched() {
                    if let Some(position) = response.interact_pointer_pos() {
                        let now = ui.input(|input| input.time);
                        actions.push(Action::AppLongPress(app.package.clone(), 0, position, now));
                        started_action = true;
                    }
                }
                if !started_action
                    && self.drag_app.is_none()
                    && self.app_menu.is_none()
                    && self.rename_app.is_none()
                    && response.clicked()
                {
                    actions.push(Action::Launch(app.package.clone()));
                }
            }

            self.paint_tile(ui, tile, app, icon_size);
        }
    }

    fn draw_frequent(&self, ui: &mut Ui, rect: Rect, interactive: bool, actions: &mut Vec<Action>) {
        let header_top = rect.top() + self.safe_top + 16.0;
        ui.painter().text(
            Pos2::new(rect.left() + 20.0, header_top),
            Align2::LEFT_TOP,
            "Usate spesso",
            FontId::proportional(30.0),
            theme::fg(),
        );
        ui.painter().text(
            Pos2::new(rect.left() + 20.0, header_top + 40.0),
            Align2::LEFT_TOP,
            "app frequenti · cartelle personalizzate",
            FontId::proportional(12.0),
            theme::fg_alpha(170),
        );
        self.settings_button(
            ui,
            Pos2::new(rect.right() - 56.0, header_top - 6.0),
            "frequent",
            SettingsScope::Frequent,
            actions,
        );

        let content = Rect::from_min_max(
            Pos2::new(rect.left() + 8.0, header_top + 64.0),
            Pos2::new(
                rect.right() - 8.0,
                rect.bottom() - self.safe_bottom - PAGE_BOTTOM_RESERVE,
            ),
        );
        if content.height() <= 10.0 {
            return;
        }

        if self.apps.is_empty() {
            ui.painter().text(
                content.center(),
                Align2::CENTER_CENTER,
                self.last_error.clone().unwrap_or_else(|| {
                    "Nessuna app visibile. Verifica i permessi app su Android.".to_string()
                }),
                FontId::proportional(14.0),
                theme::fg_alpha(180),
            );
            return;
        }

        let mut free = self.free_frequent();
        free.sort_by(|left, right| {
            let left_label = self
                .app(left)
                .map(|app| self.display_label(app).to_lowercase())
                .unwrap_or_default();
            let right_label = self
                .app(right)
                .map(|app| self.display_label(app).to_lowercase())
                .unwrap_or_default();
            left_label.cmp(&right_label)
        });

        ui.scope_builder(egui::UiBuilder::new().max_rect(content), |ui| {
            ui.set_clip_rect(content);
            egui::ScrollArea::vertical()
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    if !self.folders.is_empty() {
                        section_label(ui, "CARTELLE");
                        self.draw_folder_rows(ui, interactive, actions);
                        ui.add_space(14.0);
                    }

                    section_label(ui, "APP");
                    if free.is_empty() {
                        ui.add_space(6.0);
                        ui.label(
                            egui::RichText::new(
                                "Nessuna app in Spesso. Trascina qui le app da Tutte le app.",
                            )
                            .size(13.0)
                            .color(theme::fg_alpha(190)),
                        );
                    } else {
                        self.draw_app_rows(
                            ui,
                            &free,
                            interactive,
                            actions,
                            "frequent",
                            false,
                            Some(1),
                        );
                    }
                    ui.add_space(12.0);
                });
        });
    }

    fn draw_all_apps(&self, ui: &mut Ui, rect: Rect, interactive: bool, actions: &mut Vec<Action>) {
        let header_top = rect.top() + self.safe_top + 16.0;
        ui.painter().text(
            Pos2::new(rect.left() + 20.0, header_top),
            Align2::LEFT_TOP,
            if self.letters_open {
                "Tutte le app"
            } else {
                "Cartelle"
            },
            FontId::proportional(30.0),
            theme::fg(),
        );
        ui.painter().text(
            Pos2::new(rect.left() + 20.0, header_top + 40.0),
            Align2::LEFT_TOP,
            if self.letters_open {
                format!("{} app · cartelle A–Z", self.apps.len())
            } else {
                format!(
                    "{} app · {} cartelle",
                    self.apps.len(),
                    self.letter_groups.len()
                )
            },
            FontId::proportional(12.0),
            theme::fg_alpha(170),
        );
        self.settings_button(
            ui,
            Pos2::new(rect.right() - 56.0, header_top - 6.0),
            "all",
            SettingsScope::AllApps,
            actions,
        );

        let content = Rect::from_min_max(
            Pos2::new(rect.left() + 8.0, header_top + 64.0),
            Pos2::new(
                rect.right() - 8.0,
                rect.bottom() - self.safe_bottom - PAGE_BOTTOM_RESERVE,
            ),
        );
        if content.height() <= 10.0 {
            return;
        }

        if self.apps.is_empty() {
            ui.painter().text(
                content.center(),
                Align2::CENTER_CENTER,
                self.last_error.clone().unwrap_or_else(|| {
                    "Nessuna app visibile. Verifica i permessi app su Android.".to_string()
                }),
                FontId::proportional(14.0),
                theme::fg_alpha(180),
            );
            return;
        }

        if !self.letters_open {
            self.draw_closed_letters(ui, content, interactive, actions);
            return;
        }

        let icon = (54.0 * self.icon_scale).clamp(34.0, 76.0);
        let row_height = icon + 30.0 + 4.0;
        let columns = self.columns;

        ui.scope_builder(egui::UiBuilder::new().max_rect(content), |ui| {
            ui.set_clip_rect(content);
            egui::ScrollArea::vertical()
                .auto_shrink([false, false])
                .show_viewport(ui, |ui, viewport| {
                    let width = ui.available_width();
                    let mut cursor_y = 0.0f32;

                    for (letter, packages) in &self.letter_groups {
                        let rows = (packages.len() + columns - 1) / columns;
                        let section_height = 10.0 + 62.0 + rows as f32 * row_height + 4.0;

                        if cursor_y + section_height < viewport.min.y - 60.0
                            || cursor_y > viewport.max.y + 60.0
                        {
                            ui.allocate_exact_size(
                                Vec2::new(width, section_height),
                                Sense::hover(),
                            );
                            cursor_y += section_height;
                            continue;
                        }

                        ui.add_space(10.0);
                        let (header_rect, _) =
                            ui.allocate_exact_size(Vec2::new(width, 62.0), Sense::hover());
                        ui.painter().text(
                            Pos2::new(header_rect.left() + 6.0, header_rect.top()),
                            Align2::LEFT_TOP,
                            letter.to_string(),
                            FontId::proportional(52.0),
                            theme::accent(),
                        );
                        ui.painter().line_segment(
                            [
                                Pos2::new(header_rect.left(), header_rect.bottom() - 6.0),
                                Pos2::new(header_rect.right(), header_rect.bottom() - 6.0),
                            ],
                            Stroke::new(1.0, theme::fg_alpha(38)),
                        );

                        self.draw_app_rows(ui, packages, interactive, actions, "all", true, None);
                        ui.add_space(4.0);
                        cursor_y += section_height;
                    }
                    ui.add_space(12.0);
                });
        });
    }

    fn draw_closed_letters(
        &self,
        ui: &mut Ui,
        content: Rect,
        interactive: bool,
        actions: &mut Vec<Action>,
    ) {
        ui.scope_builder(egui::UiBuilder::new().max_rect(content), |ui| {
            ui.set_clip_rect(content);

            if let Some(letter) = self.open_letter {
                let packages = self
                    .letter_groups
                    .iter()
                    .find(|(item, _)| *item == letter)
                    .map(|(_, packages)| packages.as_slice())
                    .unwrap_or(&[]);

                let (header, response) = ui.allocate_exact_size(
                    Vec2::new(ui.available_width(), 76.0),
                    if interactive {
                        Sense::click()
                    } else {
                        Sense::hover()
                    },
                );
                response.widget_info(|| {
                    egui::WidgetInfo::labeled(
                        egui::Role::Button,
                        true,
                        format!("Cartella {letter}"),
                    )
                });
                if interactive && response.clicked() {
                    actions.push(Action::ToggleLetter(letter));
                }

                ui.painter().rect_filled(
                    header,
                    egui::CornerRadius::same(24),
                    theme::primary_container(),
                );
                ui.painter().rect_stroke(
                    header,
                    egui::CornerRadius::same(24),
                    Stroke::new(1.0, theme::outline_variant()),
                    egui::StrokeKind::Inside,
                );
                ui.painter().text(
                    Pos2::new(header.left() + 22.0, header.center().y),
                    Align2::LEFT_CENTER,
                    letter.to_string(),
                    FontId::proportional(42.0),
                    theme::on_primary_container(),
                );
                ui.painter().text(
                    Pos2::new(header.left() + 82.0, header.top() + 15.0),
                    Align2::LEFT_TOP,
                    format!("Cartella {letter}"),
                    FontId::proportional(20.0),
                    theme::on_primary_container(),
                );

                let now = ui.input(|input| input.time);
                let remaining = (10.0 - (now - self.letter_opened_at).max(0.0))
                    .ceil()
                    .max(0.0) as i32;
                ui.painter().text(
                    Pos2::new(header.left() + 82.0, header.top() + 45.0),
                    Align2::LEFT_TOP,
                    format!(
                        "{} app · si chiude tra {}s · tocca la lettera per chiudere",
                        packages.len(),
                        remaining
                    ),
                    FontId::proportional(11.0),
                    theme::with_alpha(theme::on_primary_container(), 190),
                );

                let list_rect = Rect::from_min_max(
                    Pos2::new(content.left(), header.bottom() + 8.0),
                    Pos2::new(content.right(), content.bottom()),
                );
                if list_rect.height() > 10.0 {
                    ui.scope_builder(egui::UiBuilder::new().max_rect(list_rect), |ui| {
                        ui.set_clip_rect(list_rect);
                        egui::ScrollArea::vertical()
                            .auto_shrink([false, false])
                            .show(ui, |ui| {
                                self.draw_app_rows(
                                    ui,
                                    packages,
                                    interactive,
                                    actions,
                                    "letter-open",
                                    true,
                                    None,
                                );
                            });
                    });
                }
                return;
            }

            let columns = 4usize;
            let cell_width = ui.available_width() / columns as f32;
            let cell_height = 96.0;

            egui::ScrollArea::vertical()
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    let rows = (self.letter_groups.len() + columns - 1) / columns;
                    for row in 0..rows {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing = Vec2::ZERO;
                            for column in 0..columns {
                                let index = row * columns + column;
                                if index >= self.letter_groups.len() {
                                    ui.allocate_exact_size(
                                        Vec2::new(cell_width, cell_height),
                                        Sense::hover(),
                                    );
                                    continue;
                                }

                                let (letter, packages) = &self.letter_groups[index];
                                let (tile, response) = ui.allocate_exact_size(
                                    Vec2::new(cell_width, cell_height),
                                    if interactive {
                                        Sense::click()
                                    } else {
                                        Sense::hover()
                                    },
                                );
                                response.widget_info(|| {
                                    egui::WidgetInfo::labeled(
                                        egui::Role::Button,
                                        true,
                                        format!("Cartella {letter}"),
                                    )
                                });
                                if interactive && response.clicked() {
                                    actions.push(Action::ToggleLetter(*letter));
                                }

                                let icon_rect = Rect::from_center_size(
                                    Pos2::new(tile.center().x, tile.top() + 36.0),
                                    Vec2::splat(66.0),
                                );
                                ui.painter().rect_filled(
                                    icon_rect,
                                    egui::CornerRadius::same(20),
                                    theme::surface_container_high(),
                                );
                                ui.painter().rect_stroke(
                                    icon_rect,
                                    egui::CornerRadius::same(20),
                                    Stroke::new(1.0, theme::outline_variant()),
                                    egui::StrokeKind::Inside,
                                );
                                ui.painter().text(
                                    icon_rect.center(),
                                    Align2::CENTER_CENTER,
                                    letter.to_string(),
                                    FontId::proportional(34.0),
                                    theme::primary(),
                                );
                                ui.painter().text(
                                    Pos2::new(tile.center().x, tile.top() + 76.0),
                                    Align2::CENTER_TOP,
                                    format!("{} app", packages.len()),
                                    FontId::proportional(11.0),
                                    theme::on_surface_variant(),
                                );
                            }
                        });
                        ui.add_space(4.0);
                    }
                });
        });
    }

    fn draw_notes(
        &mut self,
        ui: &mut Ui,
        rect: Rect,
        interactive: bool,
        actions: &mut Vec<Action>,
    ) {
        let audio_reveal = self.audio_scroll_target.take();
        let header_top = rect.top() + self.safe_top + 16.0;
        ui.painter().text(
            Pos2::new(rect.left() + 20.0, header_top),
            Align2::LEFT_TOP,
            "Note",
            FontId::proportional(30.0),
            theme::fg(),
        );
        ui.painter().text(
            Pos2::new(rect.left() + 20.0, header_top + 40.0),
            Align2::LEFT_TOP,
            "post-it e note audio",
            FontId::proportional(12.0),
            theme::fg_alpha(170),
        );
        self.settings_button(
            ui,
            Pos2::new(rect.right() - 56.0, header_top - 6.0),
            "notes",
            SettingsScope::Notes,
            actions,
        );

        let content = Rect::from_min_max(
            Pos2::new(rect.left() + 12.0, header_top + 64.0),
            Pos2::new(
                rect.right() - 12.0,
                rect.bottom() - self.safe_bottom - PAGE_BOTTOM_RESERVE,
            ),
        );
        if content.height() <= 10.0 {
            return;
        }

        ui.scope_builder(egui::UiBuilder::new().max_rect(content), |ui| {
            ui.set_clip_rect(content);

            let gap = 8.0;
            let button_width = (ui.available_width() - gap) / 2.0;
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing = Vec2::new(gap, 0.0);

                let (note_rect, note_response) = ui.allocate_exact_size(
                    Vec2::new(button_width, 72.0),
                    if interactive {
                        Sense::click()
                    } else {
                        Sense::hover()
                    },
                );
                paint_add_button(
                    ui.painter(),
                    note_rect,
                    theme::primary_container(),
                    theme::on_primary_container(),
                    "Post-it",
                );
                if interactive && note_response.clicked() {
                    actions.push(Action::NewPostIt);
                }

                let (audio_rect, audio_response) = ui.allocate_exact_size(
                    Vec2::new(button_width, 72.0),
                    if interactive {
                        Sense::click()
                    } else {
                        Sense::hover()
                    },
                );
                let recording = self.audio_recording.is_some();
                paint_add_button(
                    ui.painter(),
                    audio_rect,
                    if recording {
                        theme::error_container()
                    } else {
                        theme::secondary_container()
                    },
                    if recording {
                        theme::on_error_container()
                    } else {
                        theme::on_secondary_container()
                    },
                    if recording { "Ferma audio" } else { "Audio" },
                );
                if interactive && audio_response.clicked() {
                    actions.push(Action::ToggleAudioRecording);
                }
            });

            if let Some(message) = &self.audio_message {
                ui.add_space(4.0);
                let label = egui::Label::new(
                    egui::RichText::new(message)
                        .size(11.0)
                        .color(theme::fg_alpha(170)),
                )
                .wrap();
                if self.transcribing.is_some() {
                    ui.horizontal(|ui| {
                        ui.add(egui::Spinner::new().size(13.0).color(theme::accent()));
                        ui.add(label);
                    });
                } else {
                    ui.add(label);
                }
            }

            ui.add_space(8.0);

            egui::ScrollArea::vertical()
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    let draw_post_it_section = |ui: &mut Ui, actions: &mut Vec<Action>| {
                        section_label(ui, "POST-IT");
                        if self.written_notes.is_empty() {
                            ui.label(
                                egui::RichText::new("Nessun post-it. Tocca + Post-it.")
                                    .size(13.0)
                                    .color(theme::fg_alpha(190)),
                            );
                        } else {
                            for (index, note) in self.written_notes.iter().enumerate() {
                                self.draw_post_it(ui, note, index, interactive, actions);
                                ui.add_space(6.0);
                            }
                        }
                        ui.add_space(10.0);
                    };
                    let draw_audio_section = |ui: &mut Ui, actions: &mut Vec<Action>| {
                        section_label(ui, "NOTE AUDIO");
                        if self.audio_notes.is_empty() {
                            ui.label(
                                egui::RichText::new("Nessuna nota audio. Tocca + Audio.")
                                    .size(13.0)
                                    .color(theme::fg_alpha(190)),
                            );
                        } else {
                            for (index, note) in self.audio_notes.iter().enumerate() {
                                self.draw_audio_note(
                                    ui,
                                    note,
                                    index,
                                    interactive,
                                    actions,
                                    audio_reveal.as_deref(),
                                );
                                ui.add_space(6.0);
                            }
                        }
                        ui.add_space(12.0);
                    };
                    match self.notes_order {
                        NotesOrder::PostItFirst => {
                            draw_post_it_section(ui, actions);
                            draw_audio_section(ui, actions);
                        }
                        NotesOrder::AudioFirst => {
                            draw_audio_section(ui, actions);
                            draw_post_it_section(ui, actions);
                        }
                    }
                });
        });
    }

    fn draw_post_it(
        &self,
        ui: &mut Ui,
        note: &WrittenNote,
        index: usize,
        interactive: bool,
        actions: &mut Vec<Action>,
    ) {
        let width = ui.available_width();
        let (card_bg, ink, line) = postit_palette(note.color);
        let date_color = Color32::from_rgba_unmultiplied(ink.r(), ink.g(), ink.b(), 170);
        let mut text_job = egui::text::LayoutJob::single_section(
            note.text.clone(),
            egui::TextFormat {
                font_id: FontId::proportional(14.0),
                color: ink,
                ..Default::default()
            },
        );
        text_job.wrap.max_width = (width - 78.0).max(80.0);
        text_job.wrap.max_rows = 2;
        text_job.wrap.break_anywhere = false;
        text_job.wrap.overflow_character = Some('…');
        let galley = ui.painter().layout_job(text_job);
        let date_height = if note.date.is_some() { 18.0 } else { 0.0 };
        let height = (galley.size().y + 26.0 + date_height).max(78.0);
        let (rect, response) = ui.allocate_exact_size(
            Vec2::new(width, height),
            if interactive {
                Sense::click()
            } else {
                Sense::hover()
            },
        );

        ui.painter()
            .rect_filled(rect, egui::CornerRadius::same(16), card_bg);
        ui.painter().rect_stroke(
            rect,
            egui::CornerRadius::same(16),
            Stroke::new(1.0, theme::outline_variant()),
            egui::StrokeKind::Inside,
        );

        let mut line_y = rect.top() + 30.0;
        while line_y < rect.bottom() - 8.0 {
            ui.painter().line_segment(
                [
                    Pos2::new(rect.left() + 8.0, line_y),
                    Pos2::new(rect.right() - 8.0, line_y),
                ],
                Stroke::new(1.0, line),
            );
            line_y += 20.0;
        }

        if let Some(date) = &note.date {
            let chip = Rect::from_center_size(
                Pos2::new(rect.center().x, rect.top() + 12.0),
                Vec2::new(64.0, 16.0),
            );
            ui.painter().rect_filled(
                chip,
                egui::CornerRadius::same(8),
                theme::with_alpha(ink, 22),
            );
            ui.painter().text(
                chip.center(),
                Align2::CENTER_CENTER,
                date,
                FontId::proportional(10.0),
                date_color,
            );
        }

        ui.painter().galley(
            Pos2::new(rect.left() + 12.0, rect.top() + 10.0 + date_height),
            galley,
            ink,
        );

        let star_rect = Rect::from_min_size(
            Pos2::new(rect.right() - 66.0, rect.top() + 8.0),
            Vec2::splat(26.0),
        );
        ui.painter()
            .circle_filled(star_rect.center(), 13.0, theme::with_alpha(ink, 24));
        let star_response = ui.interact(
            star_rect,
            Id::new(("written-note-favorite", note.id)),
            Sense::click(),
        );
        paint_icon(
            ui.painter(),
            if note.favorite {
                IconGlyph::StarFilled
            } else {
                IconGlyph::Star
            },
            star_rect.center(),
            15.0,
            if note.favorite {
                ink
            } else {
                theme::with_alpha(ink, 120)
            },
        );

        let trash_rect = Rect::from_min_size(
            Pos2::new(rect.right() - 36.0, rect.top() + 8.0),
            Vec2::splat(26.0),
        );
        ui.painter()
            .circle_filled(trash_rect.center(), 13.0, theme::with_alpha(ink, 24));
        let trash_response = ui.interact(
            trash_rect,
            Id::new(("written-note-delete", note.id)),
            Sense::click(),
        );
        paint_icon(
            ui.painter(),
            IconGlyph::Trash,
            trash_rect.center(),
            13.0,
            ink,
        );

        if interactive && star_response.clicked() {
            actions.push(Action::ToggleFavoritePostIt(note.id));
        } else if interactive && trash_response.clicked() {
            actions.push(Action::AskDeleteNote(false, index));
        } else if interactive && response.clicked() {
            actions.push(Action::EditPostIt(index));
        }
    }

    fn draw_audio_note(
        &self,
        ui: &mut Ui,
        note: &AudioNote,
        index: usize,
        interactive: bool,
        actions: &mut Vec<Action>,
        reveal: Option<&str>,
    ) {
        let width = ui.available_width();
        let transcribed = self.transcribed_audio.contains(&note.name);
        let custom_color = self
            .audio_colors
            .get(&note.name)
            .copied()
            .map(color_from_u32);
        let (rect, _) = ui.allocate_exact_size(
            Vec2::new(width, 62.0),
            if interactive {
                Sense::hover()
            } else {
                Sense::hover()
            },
        );
        if reveal == Some(note.name.as_str()) {
            ui.scroll_to_rect(rect, Some(egui::Align::Center));
        }
        let row_color = custom_color.map(theme::adapt_note_bg).unwrap_or_else(|| {
            if theme::is_ink() {
                if transcribed {
                    Color32::from_rgb(214, 210, 201)
                } else {
                    Color32::from_rgb(233, 229, 220)
                }
            } else if transcribed {
                Color32::from_rgb(38, 68, 98)
            } else {
                Color32::from_rgb(28, 36, 48)
            }
        });
        ui.painter()
            .rect_filled(rect, egui::CornerRadius::same(20), row_color);
        ui.painter().rect_stroke(
            rect,
            egui::CornerRadius::same(20),
            Stroke::new(1.0, theme::outline_variant()),
            egui::StrokeKind::Inside,
        );

        let play_rect = Rect::from_center_size(
            Pos2::new(rect.left() + 28.0, rect.center().y),
            Vec2::splat(34.0),
        );
        ui.painter()
            .circle_filled(play_rect.center(), 16.0, theme::primary());
        let is_playing = self.audio_playing.as_deref() == Some(note.name.as_str());
        if is_playing && !self.audio_paused {
            ui.painter().rect_filled(
                Rect::from_center_size(
                    play_rect.center() + Vec2::new(-3.5, 0.0),
                    Vec2::new(3.0, 14.0),
                ),
                egui::CornerRadius::same(1),
                theme::on_primary(),
            );
            ui.painter().rect_filled(
                Rect::from_center_size(
                    play_rect.center() + Vec2::new(3.5, 0.0),
                    Vec2::new(3.0, 14.0),
                ),
                egui::CornerRadius::same(1),
                theme::on_primary(),
            );
        } else {
            ui.painter().add(egui::Shape::convex_polygon(
                vec![
                    play_rect.center() + Vec2::new(-4.0, -7.0),
                    play_rect.center() + Vec2::new(-4.0, 7.0),
                    play_rect.center() + Vec2::new(7.0, 0.0),
                ],
                theme::on_primary(),
                Stroke::new(0.0, Color32::TRANSPARENT),
            ));
        }

        let color_rect = Rect::from_center_size(
            Pos2::new(rect.right() - 160.0, rect.center().y),
            Vec2::splat(34.0),
        );
        let color_bg = theme::surface_container_highest();
        ui.painter()
            .rect_filled(color_rect, egui::CornerRadius::same(12), color_bg);
        ui.painter().rect_stroke(
            color_rect,
            egui::CornerRadius::same(12),
            Stroke::new(1.0, theme::outline_variant()),
            egui::StrokeKind::Inside,
        );
        let palette = audio_palette();
        let palette_center = color_rect.center() + Vec2::new(-0.5, 0.5);
        let mut palette_points = Vec::with_capacity(28);
        for step in 0..28 {
            let angle = step as f32 / 28.0 * std::f32::consts::TAU;
            palette_points.push(palette_center + Vec2::new(angle.cos() * 13.0, angle.sin() * 11.0));
        }
        let wood = theme::adapt(Color32::from_rgb(205, 165, 105));
        let outline = theme::adapt(Color32::from_rgb(55, 38, 22));
        ui.painter().add(egui::Shape::convex_polygon(
            palette_points,
            wood,
            Stroke::new(1.2, theme::border()),
        ));
        let thumb_hole = palette_center + Vec2::new(7.0, 4.6);
        ui.painter().circle_filled(thumb_hole, 3.2, color_bg);
        ui.painter()
            .circle_stroke(thumb_hole, 3.2, Stroke::new(1.0, theme::border()));
        let dab_offsets = [
            Vec2::new(-5.6, -5.8),
            Vec2::new(-0.2, -6.9),
            Vec2::new(5.0, -5.8),
            Vec2::new(-8.6, -1.0),
            Vec2::new(-8.0, 3.8),
            Vec2::new(-3.4, 6.6),
        ];
        for (palette_color, offset) in palette.iter().zip(dab_offsets) {
            let center = palette_center + offset;
            ui.painter().circle_filled(center, 2.1, *palette_color);
            ui.painter()
                .circle_stroke(center, 2.1, Stroke::new(0.8, outline));
            if *palette_color == row_color {
                ui.painter()
                    .circle_stroke(center, 3.0, Stroke::new(1.8, theme::accent()));
            }
        }
        let color_response = ui.interact(
            color_rect,
            Id::new(("audio-color", note.name.as_str())),
            Sense::click(),
        );
        if interactive && color_response.clicked() {
            actions.push(Action::OpenAudioColor(note.name.clone()));
        }

        let txt_rect = Rect::from_min_size(
            Pos2::new(rect.right() - 126.0, rect.center().y - 14.0),
            Vec2::new(54.0, 28.0),
        );
        let label = note.label.clone();
        ui.painter()
            .with_clip_rect(Rect::from_min_max(
                Pos2::new(rect.left() + 54.0, rect.top()),
                Pos2::new(color_rect.left() - 4.0, rect.bottom()),
            ))
            .text(
                Pos2::new(rect.left() + 54.0, rect.center().y),
                Align2::LEFT_CENTER,
                &label,
                FontId::proportional(13.0),
                theme::fg_alpha(230),
            );
        ui.painter().rect_filled(
            txt_rect,
            egui::CornerRadius::same(12),
            theme::secondary_container(),
        );
        ui.painter().rect_stroke(
            txt_rect,
            egui::CornerRadius::same(12),
            Stroke::new(1.0, theme::outline_variant()),
            egui::StrokeKind::Inside,
        );
        let transcribing = self.transcribing.as_deref() == Some(note.name.as_str());
        if transcribing {
            egui::Spinner::new()
                .size(16.0)
                .color(theme::on_secondary_container())
                .paint_at(ui, txt_rect.shrink(6.0));
        } else {
            ui.painter().text(
                txt_rect.center(),
                Align2::CENTER_CENTER,
                "TXT",
                FontId::proportional(10.0),
                theme::on_secondary_container(),
            );
        }
        let txt_response = ui.interact(
            txt_rect,
            Id::new(("audio-transcribe", note.name.as_str())),
            Sense::click(),
        );
        if interactive && !transcribing && txt_response.clicked() {
            actions.push(Action::TranscribeAudio(note.name.clone()));
        }

        let play_response = ui.interact(
            play_rect,
            Id::new(("audio-play", note.name.as_str())),
            Sense::click(),
        );
        if interactive && play_response.clicked() {
            actions.push(Action::PlayAudioNote(note.name.clone()));
        }

        let star_rect = Rect::from_min_size(
            Pos2::new(rect.right() - 68.0, rect.center().y - 14.0),
            Vec2::splat(28.0),
        );
        let favorite = self.audio_favorites.contains(&note.name);
        ui.painter()
            .circle_filled(star_rect.center(), 14.0, theme::surface_container_highest());
        let star_response = ui.interact(
            star_rect,
            Id::new(("audio-favorite", note.name.as_str())),
            Sense::click(),
        );
        paint_icon(
            ui.painter(),
            if favorite {
                IconGlyph::StarFilled
            } else {
                IconGlyph::Star
            },
            star_rect.center(),
            15.0,
            if favorite {
                theme::accent()
            } else {
                theme::fg_alpha(160)
            },
        );
        if interactive && star_response.clicked() {
            actions.push(Action::ToggleFavoriteAudio(note.name.clone()));
        }

        let trash_rect = Rect::from_min_size(
            Pos2::new(rect.right() - 38.0, rect.center().y - 14.0),
            Vec2::splat(28.0),
        );
        ui.painter().circle_filled(
            trash_rect.center(),
            14.0,
            theme::surface_container_highest(),
        );
        let trash_response = ui.interact(
            trash_rect,
            Id::new(("audio-delete", note.name.as_str())),
            Sense::click(),
        );
        paint_icon(
            ui.painter(),
            IconGlyph::Trash,
            trash_rect.center(),
            14.0,
            theme::danger(),
        );
        if interactive && trash_response.clicked() {
            actions.push(Action::AskDeleteNote(true, index));
        }
    }

    fn draw_folder_rows(&self, ui: &mut Ui, interactive: bool, actions: &mut Vec<Action>) {
        let columns = self.columns;
        let cell_width = ui.available_width() / columns as f32;
        let cell_height = (78.0 * self.icon_scale).max(88.0);
        let rows = (self.folders.len() + columns - 1) / columns;

        for row in 0..rows {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing = Vec2::ZERO;
                for column in 0..columns {
                    let index = row * columns + column;
                    if index >= self.folders.len() {
                        ui.allocate_exact_size(Vec2::new(cell_width, cell_height), Sense::hover());
                        continue;
                    }

                    let (cell, response) = ui.allocate_exact_size(
                        Vec2::new(cell_width, cell_height),
                        if interactive {
                            Sense::click()
                        } else {
                            Sense::hover()
                        },
                    );
                    response.widget_info(|| {
                        egui::WidgetInfo::labeled(
                            egui::Role::Button,
                            true,
                            &self.folders[index].name,
                        )
                    });
                    if interactive && response.clicked() {
                        actions.push(Action::OpenFolder(index));
                    }
                    self.paint_folder_tile(ui, cell, &self.folders[index]);
                }
            });
            ui.add_space(4.0);
        }
    }

    fn draw_app_rows(
        &self,
        ui: &mut Ui,
        packages: &[String],
        interactive: bool,
        actions: &mut Vec<Action>,
        salt: &str,
        draggable: bool,
        menu_page: Option<u8>,
    ) {
        let columns = self.columns;
        let cell_width = ui.available_width() / columns as f32;
        let icon = (54.0 * self.icon_scale).clamp(34.0, 76.0);
        let cell_height = icon + 30.0;
        let rows = (packages.len() + columns - 1) / columns;

        for row in 0..rows {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing = Vec2::ZERO;
                for column in 0..columns {
                    let index = row * columns + column;
                    if index >= packages.len() {
                        ui.allocate_exact_size(Vec2::new(cell_width, cell_height), Sense::hover());
                        continue;
                    }

                    let Some(app) = self.app(&packages[index]) else {
                        ui.allocate_exact_size(Vec2::new(cell_width, cell_height), Sense::hover());
                        continue;
                    };

                    let (cell, response) = ui.allocate_exact_size(
                        Vec2::new(cell_width, cell_height),
                        if interactive {
                            Sense::click()
                        } else {
                            Sense::hover()
                        },
                    );
                    response.widget_info(|| {
                        egui::WidgetInfo::labeled(egui::Role::Button, true, &app.label)
                    });

                    let mut started_action = false;
                    if interactive && response.long_touched() {
                        if let Some(position) = response.interact_pointer_pos() {
                            if let Some(page) = menu_page {
                                let now = ui.input(|input| input.time);
                                actions.push(Action::AppLongPress(
                                    app.package.clone(),
                                    page,
                                    position,
                                    now,
                                ));
                                started_action = true;
                            } else if draggable {
                                actions.push(Action::StartDrag(app.package.clone(), position, 2));
                                started_action = true;
                            }
                        }
                    }
                    if interactive
                        && !started_action
                        && self.drag_app.is_none()
                        && self.app_menu.is_none()
                        && self.rename_app.is_none()
                        && response.clicked()
                    {
                        actions.push(Action::Launch(app.package.clone()));
                    }
                    self.paint_tile(ui, cell, app, icon);
                }
            });
            ui.add_space(4.0);
        }

        let _ = salt;
    }

    fn paint_tile(&self, ui: &Ui, rect: Rect, app: &AppEntry, icon_size: f32) {
        let card = rect.shrink2(Vec2::new(2.0, 2.0));
        ui.painter().rect_filled(
            card,
            egui::CornerRadius::same(22),
            theme::surface_container(),
        );
        ui.painter().rect_stroke(
            card,
            egui::CornerRadius::same(22),
            Stroke::new(1.0, theme::outline_variant()),
            egui::StrokeKind::Inside,
        );
        let label_height = 22.0;
        let top_offset = ((rect.height() - label_height - icon_size) / 2.0).max(0.0);
        let icon_rect = Rect::from_min_size(
            Pos2::new(rect.center().x - icon_size / 2.0, rect.top() + top_offset),
            Vec2::splat(icon_size),
        );

        if let Some(texture) = self.icons.get(&app.key) {
            ui.painter().image(
                texture.id(),
                icon_rect,
                Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                theme::image_tint(255),
            );
        } else {
            ui.painter().rect_filled(
                icon_rect,
                egui::CornerRadius::same((icon_size * 0.24) as u8),
                theme::secondary_container(),
            );
            ui.painter().text(
                icon_rect.center(),
                Align2::CENTER_CENTER,
                app.letter.to_string(),
                FontId::proportional(icon_size * 0.38),
                theme::on_secondary_container(),
            );
        }

        let label_top = icon_rect.bottom() + 4.0;
        let label_rect = Rect::from_min_max(
            Pos2::new(rect.left() + 2.0, label_top),
            Pos2::new(rect.right() - 2.0, rect.bottom()),
        );
        let mut label = self.display_label(app);
        let label_color = theme::on_surface();
        let max_width = (rect.width() - 6.0).max(24.0);
        let chars: Vec<char> = label.chars().collect();
        let mut end = chars.len();
        loop {
            let candidate = if end < chars.len() {
                chars[..end].iter().collect::<String>() + "…"
            } else {
                chars[..end].iter().collect::<String>()
            };
            let width = ui
                .painter()
                .layout_no_wrap(candidate.clone(), FontId::proportional(12.0), label_color)
                .size()
                .x;
            if width <= max_width || end <= 1 {
                label = candidate;
                break;
            }
            end -= 1;
        }
        ui.painter().with_clip_rect(label_rect).text(
            Pos2::new(rect.center().x, label_top),
            Align2::CENTER_TOP,
            &label,
            FontId::proportional(12.0),
            label_color,
        );
    }

    fn paint_folder_tile(&self, ui: &Ui, rect: Rect, folder: &Folder) {
        let label_height = 24.0;
        let icon_size = 54.0_f32.min(rect.width() - 8.0);
        let icon_rect = Rect::from_center_size(
            Pos2::new(
                rect.center().x,
                rect.top() + (rect.height() - label_height - icon_size) / 2.0 + icon_size / 2.0,
            ),
            Vec2::splat(icon_size),
        );

        ui.painter().rect_filled(
            icon_rect,
            egui::CornerRadius::same(20),
            theme::surface_container_high(),
        );
        ui.painter().rect_stroke(
            icon_rect,
            egui::CornerRadius::same(20),
            Stroke::new(1.0, theme::outline_variant()),
            egui::StrokeKind::Inside,
        );
        let tab = Rect::from_min_size(
            Pos2::new(icon_rect.left() + 9.0, icon_rect.top() + 9.0),
            Vec2::new(icon_size * 0.34, 9.0),
        );
        ui.painter()
            .rect_filled(tab, egui::CornerRadius::same(5), theme::primary_container());
        ui.painter().text(
            Pos2::new(icon_rect.center().x, icon_rect.top() + icon_size * 0.58),
            Align2::CENTER_CENTER,
            folder
                .name
                .chars()
                .next()
                .map(|character| character.to_uppercase().to_string())
                .unwrap_or_default(),
            FontId::proportional(icon_size * 0.36),
            theme::on_primary_container(),
        );

        let label_top = icon_rect.bottom() + 4.0;
        let label_rect = Rect::from_min_max(
            Pos2::new(rect.left() + 2.0, label_top),
            Pos2::new(rect.right() - 2.0, rect.bottom()),
        );
        ui.painter().with_clip_rect(label_rect).text(
            Pos2::new(rect.center().x, label_top),
            Align2::CENTER_TOP,
            &folder.name,
            FontId::proportional(12.0),
            theme::on_surface(),
        );
        ui.painter().with_clip_rect(label_rect).text(
            Pos2::new(rect.center().x, label_top + 15.0),
            Align2::CENTER_TOP,
            format!("{} app", folder.apps.len()),
            FontId::proportional(10.0),
            theme::on_surface_variant(),
        );
    }

    fn settings_button(
        &self,
        ui: &mut Ui,
        top_right: Pos2,
        salt: &str,
        scope: SettingsScope,
        actions: &mut Vec<Action>,
    ) {
        let button = Rect::from_min_size(
            Pos2::new(top_right.x - 44.0, top_right.y),
            Vec2::splat(44.0),
        );
        ui.painter().rect_filled(
            button,
            egui::CornerRadius::same(22),
            theme::secondary_container(),
        );
        paint_gear(ui.painter(), button.center(), 9.5, theme::primary());
        let scope_tag = match scope {
            SettingsScope::Home => 0,
            SettingsScope::Frequent => 1,
            SettingsScope::AllApps => 2,
            SettingsScope::Notes => 3,
            SettingsScope::Resources => 4,
        };
        let response = ui.interact(
            button,
            Id::new(("settings", salt, scope_tag)),
            Sense::click(),
        );
        response
            .widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Impostazioni"));
        if response.clicked() {
            actions.push(Action::OpenSettings(scope));
        }
    }

    fn draw_indicator(&self, ui: &mut Ui, screen: Rect, actions: &mut Vec<Action>) {
        let center = Pos2::new(screen.center().x, screen.bottom() - self.safe_bottom - 22.0);
        let radius = 17.0;
        let face_radius = radius - 3.0;
        let palette = theme::palette();
        let painter = ui.painter().clone();

        painter.circle_filled(
            center + Vec2::new(0.0, 1.0),
            radius,
            theme::overlay_alpha(80),
        );

        painter.circle_filled(center, radius, theme::secondary_container());
        painter.circle_stroke(center, radius, Stroke::new(1.3, theme::outline()));
        painter.circle_stroke(
            center,
            radius - 1.2,
            Stroke::new(0.8, theme::outline_variant()),
        );

        painter.circle_filled(center, face_radius, palette.surface_container_high);
        painter.circle_stroke(
            center,
            face_radius,
            Stroke::new(1.0, theme::outline_variant()),
        );

        for index in 0..PAGE_COUNT {
            let angle = -std::f32::consts::FRAC_PI_2
                + index as f32 * std::f32::consts::TAU / PAGE_COUNT as f32;
            let dir = Vec2::new(angle.cos(), angle.sin());
            let marker_pos = center + dir * 12.5;
            let response = ui.interact(
                Rect::from_center_size(marker_pos, Vec2::splat(12.0)),
                Id::new(("dial-page", index)),
                Sense::click(),
            );
            response.widget_info(|| {
                egui::WidgetInfo::labeled(egui::Role::Button, true, format!("Pagina {}", index + 1))
            });
            if response.clicked() {
                actions.push(Action::GoTo(index));
            }
        }

        let p = self.page;
        let base = p.floor() as i32;
        let frac = (p - base as f32).clamp(0.0, 1.0);
        let cur = base.rem_euclid(PAGE_COUNT as i32) as usize;
        let next = (base + 1).rem_euclid(PAGE_COUNT as i32) as usize;

        let hand_angle =
            -std::f32::consts::FRAC_PI_2 + p * std::f32::consts::TAU / PAGE_COUNT as f32;
        let hand_dir = Vec2::new(hand_angle.cos(), hand_angle.sin());
        let hand_perp = Vec2::new(-hand_dir.y, hand_dir.x);
        let pointer_tip = center + hand_dir * (face_radius + 0.2);
        let pointer_base = center + hand_dir * (radius - 0.8);
        painter.add(egui::Shape::convex_polygon(
            vec![
                pointer_tip,
                pointer_base - hand_perp * 2.4,
                pointer_base + hand_perp * 2.4,
            ],
            theme::primary(),
            Stroke::new(0.8, theme::outline()),
        ));

        let clip = Rect::from_center_size(center, Vec2::new(24.0, 20.0));
        let number_painter = painter.with_clip_rect(clip);
        let number_color = theme::on_surface();
        let font = FontId::proportional(17.0);
        number_painter.text(
            center + Vec2::new(-frac * 19.0, 0.0),
            Align2::CENTER_CENTER,
            (cur + 1).to_string(),
            font.clone(),
            number_color,
        );
        number_painter.text(
            center + Vec2::new((1.0 - frac) * 19.0, 0.0),
            Align2::CENTER_CENTER,
            (next + 1).to_string(),
            font,
            number_color,
        );

        if (self.page - self.visual_target).abs() > 0.001 {
            ui.ctx().request_repaint();
        }
    }

    fn draw_resources(
        &self,
        ui: &mut Ui,
        rect: Rect,
        interactive: bool,
        actions: &mut Vec<Action>,
    ) {
        let content = Rect::from_min_max(
            Pos2::new(rect.left() + 18.0, rect.top() + self.safe_top + 12.0),
            Pos2::new(
                rect.right() - 18.0,
                rect.bottom() - self.safe_bottom - PAGE_BOTTOM_RESERVE,
            ),
        );
        let snapshot = self.resource_snapshot.clone().unwrap_or_default();
        let history: Vec<ResourcePoint> = self.resource_history.iter().cloned().collect();
        let mem_used = snapshot.mem_total.saturating_sub(snapshot.mem_avail);
        let mem_total_gb = snapshot.mem_total as f64 / 1_073_741_824.0;
        let mem_used_gb = mem_used as f64 / 1_073_741_824.0;
        let storage_used = snapshot.storage_total.saturating_sub(snapshot.storage_free);
        let storage_total_gb = snapshot.storage_total as f64 / 1_073_741_824.0;
        let storage_used_gb = storage_used as f64 / 1_073_741_824.0;

        self.settings_button(
            ui,
            Pos2::new(rect.right() - 56.0, rect.top() + self.safe_top + 10.0),
            "resources",
            SettingsScope::Resources,
            actions,
        );

        ui.scope_builder(egui::UiBuilder::new().max_rect(content), |ui| {
            ui.set_clip_rect(content);
            ui.label(
                egui::RichText::new("Risorse")
                    .size(30.0)
                    .strong()
                    .color(theme::fg()),
            );
            ui.label(
                egui::RichText::new("monitoraggio in tempo reale")
                    .size(12.0)
                    .color(theme::fg_alpha(190)),
            );
            if let Some(message) = &self.resource_message {
                ui.colored_label(theme::warning(), message);
            }

            let top = ui.cursor().top() + 4.0;
            let bar = Rect::from_min_max(
                Pos2::new(content.left(), top),
                Pos2::new(content.right(), top + 56.0),
            );
            let scroll_rect = Rect::from_min_max(
                Pos2::new(content.left(), top + 64.0),
                Pos2::new(content.right(), content.bottom()),
            );
            ui.scope_builder(egui::UiBuilder::new().max_rect(scroll_rect), |ui| {
                ui.set_clip_rect(scroll_rect);
                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        let card_width = (ui.available_width() - 10.0) / 2.0;
                        ui.horizontal(|ui| {
                            resource_card(
                                ui,
                                card_width,
                                "CPU",
                                &format!("{:.0}%", snapshot.cpu),
                                theme::primary(),
                            );
                            resource_card(
                                ui,
                                card_width,
                                "RAM",
                                &format!("{mem_used_gb:.1} / {mem_total_gb:.1} GB"),
                                theme::tertiary(),
                            );
                        });
                        ui.add_space(9.0);
                        ui.horizontal(|ui| {
                            resource_card(
                                ui,
                                card_width,
                                "SPAZIO",
                                &format!("{storage_used_gb:.1} / {storage_total_gb:.1} GB"),
                                theme::secondary(),
                            );
                            resource_card(
                                ui,
                                card_width,
                                "BATTERIA",
                                &format!(
                                    "{:.0}% · {:.1}°C",
                                    snapshot.battery_level, snapshot.battery_temp
                                ),
                                theme::primary(),
                            );
                        });

                        ui.add_space(12.0);
                        ui.label(
                            egui::RichText::new("ANDAMENTO")
                                .size(11.0)
                                .strong()
                                .color(theme::fg_alpha(170)),
                        );
                        draw_resource_chart(
                            ui,
                            &history,
                            |point| point.cpu,
                            100.0,
                            theme::primary(),
                            "CPU %",
                            |value| format!("{value:.0}%"),
                            snapshot.cpu,
                        );
                        ui.add_space(6.0);
                        draw_resource_chart(
                            ui,
                            &history,
                            |point| point.mem_ratio * 100.0,
                            100.0,
                            theme::tertiary(),
                            "RAM %",
                            |value| format!("{value:.0}%"),
                            (mem_used as f32 / snapshot.mem_total.max(1) as f32) * 100.0,
                        );

                        ui.add_space(10.0);
                        ui.label(
                            egui::RichText::new("TRAFFICO RETE")
                                .size(11.0)
                                .strong()
                                .color(theme::fg_alpha(170)),
                        );
                        ui.horizontal(|ui| {
                            let gauge_width = (ui.available_width() - 10.0) / 2.0;
                            draw_network_gauge(
                                ui,
                                gauge_width,
                                "UP",
                                self.traffic_up_smooth,
                                theme::primary(),
                            );
                            draw_network_gauge(
                                ui,
                                gauge_width,
                                "DOWN",
                                self.traffic_down_smooth,
                                theme::tertiary(),
                            );
                        });

                        ui.add_space(10.0);
                        ui.label(
                            egui::RichText::new("SPAZIO E MEMORIA")
                                .size(11.0)
                                .strong()
                                .color(theme::fg_alpha(170)),
                        );
                        let storage_ratio = if snapshot.storage_total > 0 {
                            storage_used as f32 / snapshot.storage_total as f32
                        } else {
                            0.0
                        };
                        ui.add(
                            egui::ProgressBar::new(storage_ratio)
                                .text(format!(
                                    "Disco: {:.1} GB usati · {:.1} GB liberi",
                                    storage_used_gb,
                                    snapshot.storage_free as f64 / 1_073_741_824.0
                                ))
                                .fill(theme::primary())
                                .corner_radius(egui::CornerRadius::same(8)),
                        );
                        ui.add_space(4.0);
                        ui.label(
                            egui::RichText::new(format!(
                                "Cache app: {} · Memoria H2O: {} · Termica: {}",
                                format_bytes(snapshot.cache_size),
                                format_bytes(snapshot.own_pss),
                                thermal_label(snapshot.thermal),
                            ))
                            .size(11.0)
                            .color(theme::fg_alpha(170)),
                        );

                        ui.add_space(12.0);
                        ui.label(
                            egui::RichText::new("APP PIÙ USATE (24 ORE)")
                                .size(11.0)
                                .strong()
                                .color(theme::fg_alpha(170)),
                        );
                        if snapshot.usage_granted && !snapshot.apps.is_empty() {
                            let max_ms = snapshot
                                .apps
                                .iter()
                                .map(|app| app.ms)
                                .max()
                                .unwrap_or(1)
                                .max(1);
                            for app in &snapshot.apps {
                                let (row, _) = ui.allocate_exact_size(
                                    Vec2::new(ui.available_width(), 28.0),
                                    Sense::hover(),
                                );
                                ui.painter().rect_filled(
                                    row,
                                    egui::CornerRadius::same(5),
                                    theme::surface(),
                                );
                                let ratio = app.ms as f32 / max_ms as f32;
                                ui.painter().rect_filled(
                                    Rect::from_min_size(
                                        row.min,
                                        Vec2::new(row.width() * ratio, row.height()),
                                    ),
                                    egui::CornerRadius::same(5),
                                    theme::accent_soft(),
                                );
                                ui.painter().text(
                                    Pos2::new(row.left() + 8.0, row.center().y),
                                    Align2::LEFT_CENTER,
                                    &app.label,
                                    FontId::proportional(12.0),
                                    theme::fg(),
                                );
                                ui.painter().text(
                                    Pos2::new(row.right() - 8.0, row.center().y),
                                    Align2::RIGHT_CENTER,
                                    format_duration(app.ms),
                                    FontId::monospace(11.0),
                                    theme::fg_alpha(220),
                                );
                                ui.add_space(3.0);
                            }
                        } else {
                            ui.label(
                                egui::RichText::new(
                                    "Serve l'accesso utilizzo per vedere le app in primo piano.",
                                )
                                .size(11.0)
                                .color(theme::fg_alpha(190)),
                            );
                            if ui.button("Abilita accesso utilizzo").clicked() && interactive {
                                actions.push(Action::OpenUsageAccess);
                            }
                        }

                        ui.add_space(12.0);
                        ui.label(
                            egui::RichText::new("TIMELINE")
                                .size(11.0)
                                .strong()
                                .color(theme::fg_alpha(170)),
                        );
                        let timeline_rect = Rect::from_min_size(
                            Pos2::new(scroll_rect.left(), ui.cursor().top()),
                            Vec2::new(scroll_rect.width(), 150.0),
                        );
                        self.resource_timeline_rect.set(timeline_rect);

                        let samples: Vec<ResourcePoint> = self
                            .resource_history
                            .iter()
                            .rev()
                            .take(40)
                            .cloned()
                            .collect();
                        let (histogram, _) = ui.allocate_exact_size(
                            Vec2::new(ui.available_width(), 52.0),
                            Sense::hover(),
                        );
                        ui.painter().rect_filled(
                            histogram,
                            egui::CornerRadius::same(12),
                            theme::surface_container_low(),
                        );
                        if !samples.is_empty() {
                            let bar_width = histogram.width() / samples.len().max(1) as f32;
                            for (index, point) in samples.iter().rev().enumerate() {
                                let level = (point.cpu / 100.0).clamp(0.0, 1.0);
                                let color = if point.cpu >= 70.0 {
                                    theme::danger()
                                } else if point.cpu >= 30.0 {
                                    theme::tertiary()
                                } else {
                                    theme::primary()
                                };
                                let height = (level * (histogram.height() - 8.0)).max(2.0);
                                let bar = Rect::from_min_size(
                                    Pos2::new(
                                        histogram.left() + index as f32 * bar_width + 1.0,
                                        histogram.bottom() - height - 2.0,
                                    ),
                                    Vec2::new((bar_width - 2.0).max(1.0), height),
                                );
                                ui.painter()
                                    .rect_filled(bar, egui::CornerRadius::same(1), color);
                            }
                            if let Some(first) = samples.last() {
                                ui.painter().text(
                                    Pos2::new(histogram.left() + 3.0, histogram.top() + 3.0),
                                    Align2::LEFT_TOP,
                                    &first.time,
                                    FontId::monospace(8.0),
                                    theme::fg_alpha(170),
                                );
                            }
                            if let Some(last) = samples.first() {
                                ui.painter().text(
                                    Pos2::new(histogram.right() - 3.0, histogram.top() + 3.0),
                                    Align2::RIGHT_TOP,
                                    &last.time,
                                    FontId::monospace(8.0),
                                    theme::fg_alpha(170),
                                );
                            }
                        }

                        let timeline_viewport = ui.available_width();
                        let app_x = timeline_viewport + 4.0;
                        let table_width = timeline_viewport + 284.0;
                        egui::ScrollArea::horizontal()
                            .id_salt("resource-timeline")
                            .max_width(timeline_viewport)
                            .auto_shrink([false, true])
                            .show(ui, |ui| {
                                let (header, _) = ui.allocate_exact_size(
                                    Vec2::new(table_width, 18.0),
                                    Sense::hover(),
                                );
                                let columns = [
                                    ("ORA", 0.0),
                                    ("CPU", 52.0),
                                    ("RAM", 104.0),
                                    ("TEMP", 160.0),
                                    ("TOP APP 24H", app_x),
                                ];
                                for (label, x) in columns {
                                    ui.painter().text(
                                        Pos2::new(header.left() + x + 4.0, header.center().y),
                                        Align2::LEFT_CENTER,
                                        label,
                                        FontId::monospace(9.0),
                                        theme::fg_alpha(180),
                                    );
                                }

                                for (index, point) in
                                    self.resource_history.iter().rev().take(1).enumerate()
                                {
                                    let (row, _) = ui.allocate_exact_size(
                                        Vec2::new(table_width, 26.0),
                                        Sense::hover(),
                                    );
                                    if index % 2 == 0 {
                                        ui.painter().rect_filled(
                                            row,
                                            egui::CornerRadius::same(8),
                                            theme::surface_container_low(),
                                        );
                                    }
                                    let cpu_color = if point.cpu >= 70.0 {
                                        theme::danger()
                                    } else if point.cpu >= 30.0 {
                                        theme::tertiary()
                                    } else {
                                        theme::primary()
                                    };
                                    ui.painter().rect_filled(
                                        Rect::from_min_size(row.min, Vec2::new(3.0, row.height())),
                                        egui::CornerRadius::ZERO,
                                        cpu_color,
                                    );
                                    ui.painter().text(
                                        Pos2::new(row.left() + 10.0, row.center().y),
                                        Align2::LEFT_CENTER,
                                        &point.time,
                                        FontId::monospace(9.0),
                                        theme::fg_alpha(190),
                                    );
                                    let cpu_badge = Rect::from_min_size(
                                        Pos2::new(row.left() + 52.0, row.top() + 4.0),
                                        Vec2::new(48.0, 18.0),
                                    );
                                    ui.painter().rect_filled(
                                        cpu_badge,
                                        egui::CornerRadius::same(4),
                                        Color32::from_rgba_unmultiplied(
                                            cpu_color.r(),
                                            cpu_color.g(),
                                            cpu_color.b(),
                                            70,
                                        ),
                                    );
                                    ui.painter().text(
                                        cpu_badge.center(),
                                        Align2::CENTER_CENTER,
                                        format!("{:.0}%", point.cpu),
                                        FontId::monospace(9.0),
                                        cpu_color,
                                    );
                                    ui.painter().text(
                                        Pos2::new(row.left() + 104.0, row.center().y),
                                        Align2::LEFT_CENTER,
                                        format!("{:.0}%", point.mem_ratio * 100.0),
                                        FontId::monospace(9.0),
                                        theme::success(),
                                    );
                                    ui.painter().text(
                                        Pos2::new(row.left() + 160.0, row.center().y),
                                        Align2::LEFT_CENTER,
                                        format!("{:.1}°", point.temp),
                                        FontId::monospace(9.0),
                                        theme::secondary(),
                                    );
                                    let app_width = (point.app.chars().count() as f32 * 6.0 + 14.0)
                                        .clamp(90.0, 260.0);
                                    let app_chip = Rect::from_min_size(
                                        Pos2::new(row.left() + app_x, row.top() + 4.0),
                                        Vec2::new(app_width, 18.0),
                                    );
                                    ui.painter().rect_filled(
                                        app_chip,
                                        egui::CornerRadius::same(9),
                                        theme::secondary_container(),
                                    );
                                    ui.painter().with_clip_rect(app_chip).text(
                                        Pos2::new(app_chip.left() + 7.0, app_chip.center().y),
                                        Align2::LEFT_CENTER,
                                        &point.app,
                                        FontId::proportional(9.0),
                                        theme::on_secondary_container(),
                                    );
                                }
                            });
                        ui.label(
                            egui::RichText::new(
                                "Scorri a destra: la colonna TOP APP 24H mostra l'app più usata.",
                            )
                            .size(10.0)
                            .color(theme::fg_alpha(190)),
                        );
                        if !snapshot.usage_granted {
                            if ui
                                .button("Abilita accesso utilizzo per i nomi app")
                                .clicked()
                                && interactive
                            {
                                actions.push(Action::OpenUsageAccess);
                            }
                        }
                        if self.resource_history.is_empty() {
                            ui.label(
                                egui::RichText::new("In attesa del primo campione…")
                                    .size(11.0)
                                    .color(theme::fg_alpha(190)),
                            );
                        }
                        ui.add_space(10.0);
                    });
            });
            ui.scope_builder(egui::UiBuilder::new().max_rect(bar), |ui| {
                ui.horizontal(|ui| {
                    let button_width = (ui.available_width() - 10.0) / 2.0;
                    let (mic_color, mic_ink) = if snapshot.mic_muted {
                        (theme::error_container(), theme::on_error_container())
                    } else {
                        (theme::primary_container(), theme::on_primary_container())
                    };
                    let mic_text = if snapshot.mic_muted {
                        "MICROFONO\nMUTO"
                    } else {
                        "MICROFONO\nATTIVO"
                    };
                    if ui
                        .add_sized(
                            [button_width, 56.0],
                            egui::Button::new(
                                egui::RichText::new(mic_text)
                                    .size(13.0)
                                    .strong()
                                    .color(mic_ink),
                            )
                            .fill(mic_color)
                            .corner_radius(egui::CornerRadius::same(28)),
                        )
                        .clicked()
                        && interactive
                    {
                        actions.push(Action::ToggleMicrophone);
                    }

                    let (camera_text, camera_color, camera_ink) = if snapshot.camera_disabled {
                        (
                            "FOTOCAMERA\nBLOCCATA",
                            theme::error_container(),
                            theme::on_error_container(),
                        )
                    } else {
                        (
                            "FOTOCAMERA\nATTIVA",
                            theme::secondary_container(),
                            theme::on_secondary_container(),
                        )
                    };
                    if ui
                        .add_sized(
                            [button_width, 56.0],
                            egui::Button::new(
                                egui::RichText::new(camera_text)
                                    .size(13.0)
                                    .strong()
                                    .color(camera_ink),
                            )
                            .fill(camera_color)
                            .corner_radius(egui::CornerRadius::same(28)),
                        )
                        .clicked()
                        && interactive
                    {
                        actions.push(Action::ToggleCamera);
                    }
                });
            });
        });
    }

    fn draw_folder_overlay(&self, ctx: &egui::Context, actions: &mut Vec<Action>) {
        let Some(index) = self.open_folder else {
            return;
        };
        let Some(folder) = self.folders.get(index) else {
            return;
        };

        let screen = ctx.content_rect();
        egui::Area::new(Id::new("folder-dim"))
            .order(egui::Order::Middle)
            .fixed_pos(Pos2::ZERO)
            .show(ctx, |ui| {
                ui.painter().rect_filled(
                    screen,
                    egui::CornerRadius::ZERO,
                    theme::overlay_alpha(150),
                );
                let _ = ui.interact(screen, Id::new("folder-block"), Sense::click());
            });

        let mut open = true;
        egui::Window::new(folder.name.clone())
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .default_width((screen.width() * 0.86).min(460.0))
            .show(ctx, |ui| {
                ui.label(format!("{} app", folder.apps.len()));
                egui::ScrollArea::vertical()
                    .max_height((screen.height() * 0.55).max(180.0))
                    .show(ui, |ui| {
                        if folder.apps.is_empty() {
                            ui.label(
                                egui::RichText::new(
                                    "Cartella vuota. Aggiungi app da ⋯ → Cartelle.",
                                )
                                .size(13.0)
                                .color(theme::fg_alpha(170)),
                            );
                        } else {
                            self.draw_app_rows(
                                ui,
                                &folder.apps,
                                true,
                                actions,
                                "folder-overlay",
                                false,
                                None,
                            );
                        }
                    });
            });

        if !open {
            actions.push(Action::CloseFolder);
        }
    }

    fn draw_app_overlays(&mut self, ctx: &egui::Context, actions: &mut Vec<Action>) {
        if let Some((package, page)) = self.app_menu.clone() {
            let title = self
                .app(&package)
                .map(|app| self.display_label(app))
                .unwrap_or_else(|| package.clone());
            let mut open = true;
            egui::Window::new(title)
                .open(&mut open)
                .collapsible(false)
                .resizable(false)
                .anchor(Align2::CENTER_TOP, Vec2::new(0.0, self.safe_top + 16.0))
                .default_width((ctx.content_rect().width() * 0.82).min(360.0))
                .show(ctx, |ui| {
                    ui.label(&package);
                    ui.separator();
                    let remove_label = if page == 0 {
                        "Elimina da Preferiti"
                    } else {
                        "Elimina da Spesso"
                    };
                    if icon_button(ui, IconGlyph::Trash, remove_label, true) {
                        actions.push(Action::RemoveFromPage(package.clone(), page));
                    }
                    if icon_button(ui, IconGlyph::Pencil, "Rinomina", false) {
                        actions.push(Action::StartRename(package.clone()));
                    }
                    ui.separator();
                    ui.label(
                        egui::RichText::new("Tieni premuto di nuovo sull'icona per spostarla.")
                            .size(11.0)
                            .color(theme::fg_alpha(190)),
                    );
                    if icon_button(ui, IconGlyph::Close, "Chiudi", false) {
                        actions.push(Action::CloseAppMenu);
                    }
                });
            if !open {
                actions.push(Action::CloseAppMenu);
            }
        }

        if let Some((package, mut draft)) = self.rename_app.clone() {
            let mut open = true;
            let mut save = false;
            let mut cancel = false;

            egui::Window::new("Rinomina app")
                .open(&mut open)
                .collapsible(false)
                .resizable(false)
                .anchor(Align2::CENTER_TOP, Vec2::new(0.0, self.safe_top + 16.0))
                .default_width((ctx.content_rect().width() * 0.82).min(360.0))
                .show(ctx, |ui| {
                    ui.label(&package);
                    ui.add_space(4.0);
                    let response = ui.add(
                        egui::TextEdit::singleline(&mut draft)
                            .hint_text("Nome visualizzato")
                            .desired_width(250.0),
                    );
                    if self.rename_focus {
                        response.request_focus();
                        self.rename_focus = false;
                    }
                    if let Some(error) = &self.rename_error {
                        ui.colored_label(theme::danger(), error);
                    }
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        if m3_primary_button(ui, "Salva") {
                            save = true;
                        }
                        if m3_tonal_button(ui, "Annulla") {
                            cancel = true;
                        }
                    });
                });

            if save {
                if let Some(name) = valid_app_name(&draft) {
                    self.custom_labels.insert(package, name);
                    self.rename_app = None;
                    self.rename_error = None;
                    self.mark_dirty();
                    self.flush_state();
                } else {
                    self.rename_error = Some("Nome non valido: 1–40 caratteri.".to_string());
                    self.rename_focus = true;
                    if let Some((_, current)) = &mut self.rename_app {
                        *current = draft;
                    }
                }
            } else if cancel || !open {
                self.rename_app = None;
            } else if let Some((_, current)) = &mut self.rename_app {
                *current = draft;
            }
        }
    }

    fn draw_note_overlays(&mut self, ctx: &egui::Context, actions: &mut Vec<Action>) {
        if let Some(mut draft) = self.note_editor.clone() {
            let screen = ctx.content_rect();
            let mut save = false;
            let mut request_close = false;
            let mut discard = false;
            let mut close_view = false;
            let mut edit_requested = false;
            let mut toggle_dictation = false;
            let mut color_choice: Option<u8> = None;

            egui::Area::new(Id::new("post-it-editor"))
                .order(egui::Order::Foreground)
                .fixed_pos(Pos2::ZERO)
                .show(ctx, |ui| {
                    ui.painter().rect_filled(
                        screen,
                        egui::CornerRadius::ZERO,
                        theme::surface_container_low(),
                    );
                    let _ = ui.interact(screen, Id::new("post-it-editor-block"), Sense::click());

                    let content = Rect::from_min_max(
                        Pos2::new(screen.left() + 18.0, screen.top() + self.safe_top + 10.0),
                        Pos2::new(
                            screen.right() - 18.0,
                            screen.bottom() - self.safe_bottom - self.keyboard_height - 10.0,
                        ),
                    );
                    ui.scope_builder(egui::UiBuilder::new().max_rect(content), |ui| {
                        ui.set_clip_rect(content);

                        let editing = self.note_editing;
                        ui.horizontal(|ui| {
                            ui.label(
                                egui::RichText::new(if editing {
                                    if draft.id.is_some() {
                                        "Modifica post-it"
                                    } else {
                                        "Nuovo post-it"
                                    }
                                } else {
                                    "Post-it"
                                })
                                .size(20.0)
                                .strong()
                                .color(theme::on_surface()),
                            );
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    let (close_rect, close_response) =
                                        ui.allocate_exact_size(Vec2::splat(36.0), Sense::click());
                                    let close_fill = if close_response.is_pointer_button_down_on() {
                                        theme::primary_container()
                                    } else if close_response.hovered() {
                                        theme::surface_container_highest()
                                    } else {
                                        theme::secondary_container()
                                    };
                                    ui.painter().rect_filled(
                                        close_rect,
                                        egui::CornerRadius::same(18),
                                        close_fill,
                                    );
                                    paint_icon(
                                        ui.painter(),
                                        IconGlyph::Close,
                                        close_rect.center(),
                                        16.0,
                                        theme::on_surface_variant(),
                                    );
                                    close_response.widget_info(|| {
                                        egui::WidgetInfo::labeled(
                                            egui::Role::Button,
                                            true,
                                            "Chiudi",
                                        )
                                    });
                                    if close_response.clicked() {
                                        if editing {
                                            request_close = true;
                                        } else {
                                            close_view = true;
                                        }
                                    }
                                },
                            );
                        });

                        ui.add_space(6.0);
                        if editing {
                            ui.horizontal(|ui| {
                                if let Some(date) = &draft.date {
                                    ui.label(egui::RichText::new(date).size(12.0).color(
                                        theme::adapt_readable(Color32::from_rgb(220, 200, 110)),
                                    ));
                                    if ui.button("Rimuovi data").clicked() {
                                        draft.date = None;
                                    }
                                } else if ui.button("Aggiungi data").clicked() {
                                    draft.date = today_label();
                                }
                            });
                            ui.add_space(6.0);
                            if let Some(color) = postit_color_picker(ui, draft.color) {
                                color_choice = Some(color);
                            }
                            ui.add_space(6.0);

                            let line_h = ui.text_style_height(&egui::TextStyle::Body) + 2.0;
                            let remaining =
                                (content.bottom() - ui.cursor().top() - 90.0).max(line_h * 3.0);
                            let max_h = (line_h * 20.0).min(remaining);
                            let (editor_rect, _) = ui.allocate_exact_size(
                                Vec2::new(ui.available_width(), max_h),
                                Sense::hover(),
                            );
                            ui.painter().rect_filled(
                                editor_rect,
                                egui::CornerRadius::same(14),
                                theme::surface_container_low(),
                            );
                            ui.painter().rect_stroke(
                                editor_rect,
                                egui::CornerRadius::same(14),
                                Stroke::new(1.2, theme::outline_variant()),
                                egui::StrokeKind::Inside,
                            );
                            let inner_rect = editor_rect.shrink(8.0);
                            let editor = ui
                                .scope_builder(
                                    egui::UiBuilder::new()
                                        .max_rect(inner_rect)
                                        .layout(egui::Layout::top_down(egui::Align::Min)),
                                    |ui| {
                                        ui.set_clip_rect(inner_rect);
                                        egui::ScrollArea::vertical()
                                            .id_salt("postit-edit-scroll")
                                            .max_height(inner_rect.height())
                                            .auto_shrink([false, false])
                                            .show(ui, |ui| {
                                                ui.add_space(2.0);
                                                let response = ui.add(
                                                    egui::TextEdit::multiline(&mut draft.text)
                                                        .frame(egui::Frame::NONE)
                                                        .desired_rows(20)
                                                        .desired_width(f32::INFINITY)
                                                        .hint_text("Scrivi la nota…"),
                                                );
                                                ui.add_space(4.0);
                                                response
                                            })
                                            .inner
                                    },
                                )
                                .inner;
                            if self.note_edit_focus {
                                editor.request_focus();
                                self.note_edit_focus = false;
                            }

                            ui.add_space(8.0);
                            let dictation_busy = self.dictation_to_note
                                && (self.dictation_pcm.is_some()
                                    || self.audio_recording.is_some()
                                    || self.transcribing.is_some());
                            ui.horizontal_wrapped(|ui| {
                                let recording_dictation = self.dictation_to_note
                                    && (self.dictation_pcm.is_some()
                                        || self.audio_recording.is_some());
                                let can_toggle = !self.dictation_to_note || recording_dictation;
                                if ui
                                    .add_enabled(
                                        can_toggle,
                                        egui::Button::new(
                                            egui::RichText::new(if recording_dictation {
                                                "Ferma dettatura"
                                            } else {
                                                "Dettatura"
                                            })
                                            .color(theme::on_secondary_container()),
                                        )
                                        .fill(theme::secondary_container())
                                        .corner_radius(egui::CornerRadius::same(20)),
                                    )
                                    .clicked()
                                {
                                    toggle_dictation = true;
                                }
                                if ui
                                    .add_enabled(
                                        !dictation_busy,
                                        egui::Button::new(
                                            egui::RichText::new("Salva")
                                                .strong()
                                                .color(theme::on_primary()),
                                        )
                                        .fill(theme::primary())
                                        .corner_radius(egui::CornerRadius::same(20)),
                                    )
                                    .clicked()
                                {
                                    save = true;
                                }
                                if ui
                                    .add_enabled(
                                        !dictation_busy,
                                        egui::Button::new(
                                            egui::RichText::new("Esci senza salvare")
                                                .color(theme::on_secondary_container()),
                                        )
                                        .fill(theme::surface_container_highest())
                                        .corner_radius(egui::CornerRadius::same(20)),
                                    )
                                    .clicked()
                                {
                                    discard = true;
                                }
                            });
                            if let Some(status) = &self.note_dictation_status {
                                ui.add_space(4.0);
                                let label = egui::Label::new(
                                    egui::RichText::new(status)
                                        .size(12.0)
                                        .color(theme::fg_alpha(190)),
                                )
                                .wrap();
                                if dictation_busy {
                                    ui.horizontal(|ui| {
                                        ui.add(
                                            egui::Spinner::new().size(15.0).color(theme::accent()),
                                        );
                                        ui.add(label);
                                    });
                                } else {
                                    ui.add(label);
                                }
                            }
                        } else {
                            let view_top = ui.cursor().top();
                            let view_rect = Rect::from_min_max(
                                Pos2::new(content.left(), view_top),
                                Pos2::new(content.right(), content.bottom()),
                            );
                            ui.scope_builder(egui::UiBuilder::new().max_rect(view_rect), |ui| {
                                ui.set_clip_rect(view_rect);
                                if let Some(color) = postit_color_picker(ui, draft.color) {
                                    color_choice = Some(color);
                                }
                                ui.add_space(6.0);
                                let date_height = if draft.date.is_some() { 20.0 } else { 0.0 };
                                let max_card_h = 22.0 * 20.0 + 44.0 + date_height;
                                egui::ScrollArea::vertical()
                                    .id_salt("postit-view-scroll")
                                    .max_height(max_card_h)
                                    .auto_shrink([false, false])
                                    .show(ui, |ui| {
                                        let width = ui.available_width();
                                        let (card_bg, ink, line) = postit_palette(draft.color);
                                        let date_color = Color32::from_rgba_unmultiplied(
                                            ink.r(),
                                            ink.g(),
                                            ink.b(),
                                            180,
                                        );
                                        let mut text_job = egui::text::LayoutJob::single_section(
                                            draft.text.clone(),
                                            egui::TextFormat {
                                                font_id: FontId::proportional(15.0),
                                                color: ink,
                                                ..Default::default()
                                            },
                                        );
                                        text_job.wrap.max_width = (width - 30.0).max(80.0);
                                        let galley = ui.painter().layout_job(text_job);
                                        let height =
                                            (galley.size().y + 28.0 + date_height).max(220.0);
                                        let (rect, response) = ui.allocate_exact_size(
                                            Vec2::new(width, height),
                                            Sense::click(),
                                        );
                                        ui.painter().rect_filled(
                                            rect,
                                            egui::CornerRadius::same(16),
                                            card_bg,
                                        );
                                        ui.painter().rect_stroke(
                                            rect,
                                            egui::CornerRadius::same(16),
                                            Stroke::new(1.0, theme::outline_variant()),
                                            egui::StrokeKind::Inside,
                                        );
                                        let mut line_y = rect.top() + 32.0;
                                        while line_y < rect.bottom() - 8.0 {
                                            ui.painter().line_segment(
                                                [
                                                    Pos2::new(rect.left() + 8.0, line_y),
                                                    Pos2::new(rect.right() - 8.0, line_y),
                                                ],
                                                Stroke::new(1.0, line),
                                            );
                                            line_y += 22.0;
                                        }
                                        if let Some(date) = &draft.date {
                                            ui.painter().text(
                                                Pos2::new(rect.center().x, rect.top() + 6.0),
                                                Align2::CENTER_TOP,
                                                date,
                                                FontId::proportional(11.0),
                                                date_color,
                                            );
                                        }
                                        ui.painter().galley(
                                            Pos2::new(
                                                rect.left() + 14.0,
                                                rect.top() + 14.0 + date_height,
                                            ),
                                            galley,
                                            ink,
                                        );
                                        if response.clicked() {
                                            edit_requested = true;
                                        }
                                    });
                                ui.add_space(6.0);
                                ui.label(
                                    egui::RichText::new("Tocca il post-it per modificare")
                                        .size(11.0)
                                        .color(theme::fg_alpha(190)),
                                );
                            });
                        }
                    });
                });

            if let Some(color) = color_choice {
                draft.color = color.min(3);
                if let Some(id) = draft.id {
                    if let Some(note) = self.written_notes.iter_mut().find(|note| note.id == id) {
                        note.color = draft.color;
                    }
                    self.mark_dirty();
                    self.flush_state();
                }
            }
            if toggle_dictation {
                self.note_editor = Some(draft);
                actions.push(Action::ToggleNoteDictation);
            } else if close_view {
                actions.push(Action::ClosePostItEditor);
            } else if edit_requested {
                self.note_editor = Some(draft);
                self.note_editing = true;
                self.note_edit_focus = true;
            } else if save {
                self.note_editor = Some(draft);
                actions.push(Action::SavePostItEditor);
            } else if discard {
                actions.push(Action::DiscardNoteEditor);
            } else if request_close {
                self.note_editor = Some(draft);
                actions.push(Action::RequestCloseNoteEditor);
            } else {
                self.note_editor = Some(draft);
            }
        }

        if self.note_exit_prompt {
            let mut open = true;
            let mut save = false;
            let mut discard = false;
            let mut cancel = false;

            let screen = ctx.content_rect();
            egui::Area::new(Id::new("note-exit-block"))
                .order(egui::Order::Foreground)
                .fixed_pos(Pos2::ZERO)
                .show(ctx, |ui| {
                    let _ = ui.interact(screen, Id::new("note-exit-block"), Sense::click());
                });

            egui::Window::new("Salvare la nota?")
                .order(egui::Order::Foreground)
                .open(&mut open)
                .collapsible(false)
                .resizable(false)
                .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
                .default_width((ctx.content_rect().width() * 0.8).min(360.0))
                .show(ctx, |ui| {
                    ui.label("Vuoi salvare le modifiche prima di uscire?");
                    ui.add_space(8.0);
                    ui.horizontal_wrapped(|ui| {
                        if m3_primary_button(ui, "Salva ed esci") {
                            save = true;
                        }
                        if m3_danger_button(ui, "Esci senza salvare") {
                            discard = true;
                        }
                        if m3_tonal_button(ui, "Annulla") {
                            cancel = true;
                        }
                    });
                });

            if save {
                actions.push(Action::SavePostItEditor);
            } else if discard {
                actions.push(Action::DiscardNoteEditor);
            } else if cancel || !open {
                actions.push(Action::CancelNoteExit);
            }
        }

        if self.note_confirm.is_some() {
            let is_audio = matches!(self.note_confirm, Some(DeleteTarget::Audio(_)));
            let mut open = true;
            let mut confirm = false;
            let mut cancel = false;
            let screen = ctx.content_rect();
            egui::Area::new(Id::new("delete-confirm-block"))
                .order(egui::Order::Middle)
                .fixed_pos(Pos2::ZERO)
                .show(ctx, |ui| {
                    let _ = ui.interact(screen, Id::new("delete-confirm-block"), Sense::click());
                });
            egui::Window::new(if is_audio {
                "Elimina nota audio"
            } else {
                "Elimina post-it"
            })
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .default_width((ctx.content_rect().width() * 0.8).min(360.0))
            .show(ctx, |ui| {
                ui.label("Sei sicuro di eliminare questa nota?");
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if m3_danger_button(ui, "Elimina") {
                        confirm = true;
                    }
                    if m3_tonal_button(ui, "Annulla") {
                        cancel = true;
                    }
                });
            });

            if confirm {
                actions.push(Action::ConfirmDeleteNote);
            } else if cancel || !open {
                actions.push(Action::CancelDeleteNote);
            }
        }

        if let Some((name, mut color)) = self.audio_color_editor.clone() {
            let screen = ctx.content_rect();
            let mut save = false;
            let mut cancel = false;
            let mut reset = false;
            egui::Area::new(Id::new("audio-color-editor"))
                .order(egui::Order::Foreground)
                .fixed_pos(Pos2::ZERO)
                .show(ctx, |ui| {
                    ui.painter().rect_filled(
                        screen,
                        egui::CornerRadius::ZERO,
                        theme::overlay_alpha(190),
                    );
                    let _ = ui.interact(screen, Id::new("audio-color-block"), Sense::click());
                    let panel = Rect::from_center_size(
                        screen.center(),
                        Vec2::new((screen.width() - 36.0).clamp(260.0, 430.0), 340.0),
                    );
                    ui.painter().rect_filled(
                        panel,
                        egui::CornerRadius::same(28),
                        theme::surface_container_high(),
                    );
                    ui.painter().rect_stroke(
                        panel,
                        egui::CornerRadius::same(28),
                        Stroke::new(1.0, theme::outline_variant()),
                        egui::StrokeKind::Inside,
                    );
                    ui.scope_builder(egui::UiBuilder::new().max_rect(panel.shrink(18.0)), |ui| {
                        ui.label(
                            egui::RichText::new("Colore nota audio")
                                .size(22.0)
                                .strong()
                                .color(theme::on_surface()),
                        );
                        ui.label(
                            egui::RichText::new(&name)
                                .size(11.0)
                                .color(theme::fg_alpha(170)),
                        );
                        ui.add_space(8.0);
                        ui.label(
                            egui::RichText::new("Colori")
                                .size(11.0)
                                .color(theme::fg_alpha(170)),
                        );
                        let palette = audio_palette();
                        ui.horizontal_wrapped(|ui| {
                            for swatch in palette {
                                let (rect, response) =
                                    ui.allocate_exact_size(Vec2::splat(28.0), Sense::click());
                                ui.painter().rect_filled(
                                    rect,
                                    egui::CornerRadius::same(12),
                                    swatch,
                                );
                                let selected = color == swatch;
                                ui.painter().rect_stroke(
                                    rect,
                                    egui::CornerRadius::same(12),
                                    Stroke::new(
                                        if selected { 3.0 } else { 1.0 },
                                        if selected {
                                            theme::primary()
                                        } else {
                                            theme::outline_variant()
                                        },
                                    ),
                                    egui::StrokeKind::Inside,
                                );
                                if response.clicked() {
                                    color = swatch;
                                }
                            }
                        });
                        ui.add_space(10.0);
                        ui.horizontal_wrapped(|ui| {
                            if m3_primary_button(ui, "Salva") {
                                save = true;
                            }
                            if m3_tonal_button(ui, "Ripristina") {
                                reset = true;
                            }
                            if m3_tonal_button(ui, "Annulla") {
                                cancel = true;
                            }
                        });
                    });
                });

            if save {
                self.audio_colors.insert(name, rgb_from_color(color));
                self.audio_color_editor = None;
                self.mark_dirty();
                self.flush_state();
            } else if reset {
                self.audio_colors.remove(&name);
                self.audio_color_editor = None;
                self.mark_dirty();
                self.flush_state();
            } else if cancel {
                self.audio_color_editor = None;
            } else {
                self.audio_color_editor = Some((name, color));
            }
        }
    }

    fn draw_settings(&mut self, ctx: &egui::Context, actions: &mut Vec<Action>) {
        if !self.show_settings {
            return;
        }

        let screen = ctx.content_rect();
        egui::Area::new(Id::new("settings-dim"))
            .order(egui::Order::Middle)
            .fixed_pos(Pos2::ZERO)
            .show(ctx, |ui| {
                ui.painter().rect_filled(
                    screen,
                    egui::CornerRadius::ZERO,
                    theme::overlay_alpha(150),
                );
                let _ = ui.interact(screen, Id::new("settings-block"), Sense::click());
            });

        let mut close_requested = false;
        let keyboard = self.keyboard_height.min(screen.height() * 0.55);
        let anchor = Align2::CENTER_TOP;
        let anchor_offset = Vec2::new(0.0, self.safe_top + 8.0);
        let list_max_height = ((screen.height() * 0.55).max(200.0)).min(
            (screen.height() - keyboard - self.safe_top - self.safe_bottom - 150.0).max(140.0),
        );

        let window_width = ((screen.width() * 0.86).min(440.0)).max(220.0);

        egui::Window::new("H2O Launcher")
            .title_bar(false)
            .collapsible(false)
            .resizable(false)
            .anchor(anchor, anchor_offset)
            .default_width(window_width)
            .max_width(window_width)
            .show(ctx, |ui| {
                ui.set_max_width(window_width - 16.0);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    let (info_rect, info_response) =
                        ui.allocate_exact_size(Vec2::splat(36.0), Sense::click());
                    let info_fill = if info_response.is_pointer_button_down_on() {
                        theme::primary_container()
                    } else if info_response.hovered() {
                        theme::surface_container_highest()
                    } else {
                        theme::secondary_container()
                    };
                    ui.painter()
                        .rect_filled(info_rect, egui::CornerRadius::same(18), info_fill);
                    ui.painter().text(
                        info_rect.center(),
                        Align2::CENTER_CENTER,
                        "?",
                        FontId::proportional(20.0),
                        theme::primary(),
                    );
                    info_response.widget_info(|| {
                        egui::WidgetInfo::labeled(egui::Role::Button, true, "Informazioni su H2O")
                    });
                    if info_response.clicked() {
                        self.show_info = true;
                    }
                    ui.label(
                        egui::RichText::new("H2O Launcher")
                            .size(20.0)
                            .strong()
                            .color(theme::on_surface()),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let (close_rect, close_response) =
                            ui.allocate_exact_size(Vec2::splat(36.0), Sense::click());
                        let close_fill = if close_response.is_pointer_button_down_on() {
                            theme::primary_container()
                        } else if close_response.hovered() {
                            theme::surface_container_highest()
                        } else {
                            theme::secondary_container()
                        };
                        ui.painter().rect_filled(
                            close_rect,
                            egui::CornerRadius::same(18),
                            close_fill,
                        );
                        paint_icon(
                            ui.painter(),
                            IconGlyph::Close,
                            close_rect.center(),
                            16.0,
                            theme::on_surface_variant(),
                        );
                        close_response.widget_info(|| {
                            egui::WidgetInfo::labeled(egui::Role::Button, true, "Chiudi")
                        });
                        if close_response.clicked() {
                            close_requested = true;
                        }
                    });
                });
                ui.add_space(2.0);
                let tabs: &[&str] = match self.settings_scope {
                    SettingsScope::Home => &[
                        "Generali",
                        "Tema",
                        "Preferiti",
                        "Orologio",
                        "Sfondo",
                        "Accessibilità",
                    ],
                    SettingsScope::Frequent => &["Spesso"],
                    SettingsScope::AllApps => &["Tutte le app"],
                    SettingsScope::Notes | SettingsScope::Resources => &[],
                };
                if !tabs.is_empty() && self.settings_tab as usize >= tabs.len() {
                    self.settings_tab = 0;
                }
                if !tabs.is_empty() {
                    ui.horizontal_wrapped(|ui| {
                        for (index, label) in tabs.iter().enumerate() {
                            if m3_filter_chip(ui, label, self.settings_tab as usize == index) {
                                self.settings_tab = index as u8;
                            }
                        }
                    });
                    ui.separator();
                }

                let settings_tab = self.settings_tab as usize;
                egui::ScrollArea::vertical()
                    .max_height(list_max_height)
                    .show(ui, |ui| match self.settings_scope {
                        SettingsScope::Home => match settings_tab {
                            0 => self.settings_generali(ui),
                            1 => self.settings_theme(ui, ctx),
                            2 => self.settings_favorites(ui),
                            3 => self.settings_clock(ui),
                            4 => self.settings_background(ui),
                            _ => self.settings_accessibility(ui, ctx),
                        },
                        SettingsScope::Frequent => self.settings_frequent_page(ui),
                        SettingsScope::AllApps => self.settings_grid(ui),
                        SettingsScope::Notes => self.settings_notes(ui),
                        SettingsScope::Resources => {
                            ui.add_space(6.0);
                            ui.label("Nessuna impostazione per la pagina Risorse.");
                        }
                    });

                ui.separator();
                ui.horizontal(|ui| {
                    if self.settings_scope == SettingsScope::Home
                        && m3_tonal_button(ui, "Aggiorna app")
                    {
                        actions.push(Action::Refresh);
                    }
                    if m3_primary_button(ui, "Chiudi") {
                        actions.push(Action::CloseSettings);
                    }
                });
                ui.add_space(6.0);
                ui.vertical_centered(|ui| {
                    ui.label(
                        egui::RichText::new("written by reverseloop-dev")
                            .italics()
                            .size(10.0)
                            .color(theme::fg_alpha(170)),
                    );
                });
            });

        if close_requested {
            actions.push(Action::CloseSettings);
        }
    }

    fn draw_info_overlay(&mut self, ctx: &egui::Context) {
        if !self.show_info {
            return;
        }
        let now = ctx.input(|input| input.time);
        if self.info_showing_site && now >= self.info_site_until {
            self.info_showing_site = false;
            self.info_flip_start = now;
        }
        ctx.request_repaint();

        let screen = ctx.content_rect();
        egui::Area::new(Id::new("info-dim"))
            .order(egui::Order::Middle)
            .fixed_pos(Pos2::ZERO)
            .show(ctx, |ui| {
                ui.painter().rect_filled(
                    screen,
                    egui::CornerRadius::ZERO,
                    theme::overlay_alpha(180),
                );
                let _ = ui.interact(screen, Id::new("info-block"), Sense::click());
            });

        let mut close_requested = false;
        let width = ((screen.width() * 0.9).min(440.0)).max(240.0);
        egui::Window::new("Informazioni su H2O")
            .title_bar(false)
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .default_width(width)
            .max_width(width)
            .show(ctx, |ui| {
                ui.set_max_width(width - 16.0);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    ui.label(
                        egui::RichText::new("Informazioni su H2O")
                            .size(20.0)
                            .strong()
                            .color(theme::on_surface()),
                    );
                    ui.with_layout(
                        egui::Layout::right_to_left(egui::Align::Center),
                        |ui| {
                            let (close_rect, close_response) =
                                ui.allocate_exact_size(Vec2::splat(36.0), Sense::click());
                            let close_fill = if close_response.is_pointer_button_down_on() {
                                theme::primary_container()
                            } else if close_response.hovered() {
                                theme::surface_container_highest()
                            } else {
                                theme::secondary_container()
                            };
                            ui.painter().rect_filled(
                                close_rect,
                                egui::CornerRadius::same(18),
                                close_fill,
                            );
                            paint_icon(
                                ui.painter(),
                                IconGlyph::Close,
                                close_rect.center(),
                                16.0,
                                theme::on_surface_variant(),
                            );
                            close_response.widget_info(|| {
                                egui::WidgetInfo::labeled(
                                    egui::Role::Button,
                                    true,
                                    "Chiudi",
                                )
                            });
                            if close_response.clicked() {
                                close_requested = true;
                            }
                        },
                    );
                });
                ui.add_space(2.0);
                let flip = ((now - self.info_flip_start) / 0.45).clamp(0.0, 1.0) as f32;
                let flip_scale = (std::f32::consts::PI * flip).cos().abs().max(0.08);
                let (texture, uv) = if self.info_showing_site {
                    (
                        self.info_site.clone(),
                        Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                    )
                } else {
                    (
                        self.info_logo.clone(),
                        Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                    )
                };
                let base_size = 66.0_f32;
                ui.vertical_centered(|ui| {
                    let display_width = (base_size * flip_scale).max(8.0);
                    let (rect, response) = ui.allocate_exact_size(
                        Vec2::new(display_width, base_size),
                        Sense::click(),
                    );
                    if let Some(texture) = &texture {
                        ui.painter().image(
                            texture.id(),
                            rect,
                            uv,
                            theme::image_tint(255),
                        );
                    }
                    if response.clicked() {
                        if self.info_showing_site {
                            self.info_showing_site = false;
                        } else {
                            self.info_showing_site = true;
                            self.info_site_until = now + 7.0;
                        }
                        self.info_flip_start = now;
                    }
                    ui.add_space(4.0);
                    ui.label(
                        egui::RichText::new("H2O Launcher")
                            .size(22.0)
                            .strong()
                            .color(theme::fg()),
                    );
                    ui.label(
                        egui::RichText::new("by tuxlab.site")
                            .size(12.0)
                            .color(theme::accent()),
                    );
                });
                ui.separator();
                ui.add(
                    egui::Label::new(
                        egui::RichText::new(
                            "H2O Launcher è un launcher Android minimalista, scritto in Rust con egui/eframe e wgpu. Kotlin viene usato solo per le API Android.",
                        )
                        .size(12.0)
                        .color(theme::fg_alpha(210)),
                    )
                    .wrap(),
                );
                ui.add_space(6.0);
                ui.label(
                    egui::RichText::new("Privacy first")
                        .size(14.0)
                        .strong()
                        .color(theme::success()),
                );
                ui.add(
                    egui::Label::new(
                        egui::RichText::new(
                            "Nessun account, nessun tracciamento, nessuna pubblicità. Dati, note, preferenze e trascrizioni restano sul dispositivo.",
                        )
                        .size(12.0)
                        .color(theme::fg_alpha(200)),
                    )
                    .wrap(),
                );
                ui.add_space(6.0);
                ui.label(
                    egui::RichText::new("Funzioni principali")
                        .size(14.0)
                        .strong()
                        .color(theme::accent()),
                );
                for line in [
                    "Home con orologio, data e fino a 8 preferiti riordinabili.",
                    "Spesso con app frequenti, cartelle, rinomina ed eliminazione.",
                    "Tutte le app in ordine alfabetico, cartelle A–Z apribili.",
                    "Note: post-it colorati e note audio con trascrizione offline tinyASR (default); Whisper locale scarica il modello al primo uso (Internet).",
                    "Risorse: CPU, RAM, disco, rete, batteria e timeline in stile Kibana.",
                    "Sfondi H2O inclusi, immagine personale e colore con tonalità.",
                    "Accessibilità: font OpenDyslexic per tutta l'interfaccia.",
                    "Microfono: mute software di sistema dal pannello Risorse.",
                ] {
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new(format!("• {line}"))
                                .size(11.5)
                                .color(theme::fg_alpha(205)),
                        )
                        .wrap(),
                    );
                }
                ui.add_space(6.0);
            });
        if close_requested {
            self.show_info = false;
        }
    }

    fn settings_accessibility(&mut self, ui: &mut Ui, ctx: &egui::Context) {
        ui.add_space(6.0);
        ui.label("Lettura e testo");
        ui.add_space(4.0);
        let mut dyslexic = self.dyslexic_font;
        if ui.checkbox(&mut dyslexic, "Font OpenDyslexic").changed() {
            self.dyslexic_font = dyslexic;
            install_fonts(ctx, dyslexic);
            self.mark_dirty();
        }
        ui.add_space(4.0);
        ui.label(
            egui::RichText::new(
                "Testo più leggibile per chi ha dislessia. Si applica a tutta l'interfaccia.",
            )
            .size(12.0)
            .color(theme::fg_alpha(190)),
        );
    }

    fn settings_grid(&mut self, ui: &mut Ui) {
        ui.add_space(6.0);
        ui.label(format!("Colonne: {}", self.columns));
        let mut columns = self.columns as u32;
        if ui
            .add(egui::Slider::new(&mut columns, 3..=6).show_value(false))
            .changed()
        {
            self.columns = columns as usize;
            self.mark_dirty();
        }

        ui.add_space(10.0);
        ui.label(format!("Dimensione icone: {:.0}%", self.icon_scale * 100.0));
        let mut scale = self.icon_scale;
        if ui
            .add(egui::Slider::new(&mut scale, 0.8..=1.4).show_value(false))
            .changed()
        {
            self.icon_scale = scale;
            self.mark_dirty();
        }

        ui.add_space(8.0);
        if m3_tonal_button(ui, "Ripristina") {
            self.columns = 4;
            self.icon_scale = 1.0;
            self.mark_dirty();
        }
        ui.label(
            egui::RichText::new("Colonne 4 · icone 100%")
                .size(11.0)
                .color(theme::fg_alpha(190)),
        );

        ui.add_space(10.0);
        ui.label("Terza schermata");
        let mut letters_open = self.letters_open;
        ui.radio_value(&mut letters_open, true, "Sempre aperta (A–Z continuo)");
        ui.radio_value(
            &mut letters_open,
            false,
            "Lettere chiuse (tap per aprire, auto 10s)",
        );
        if letters_open != self.letters_open {
            self.letters_open = letters_open;
            self.open_letter = None;
            self.mark_dirty();
        }
    }

    fn settings_clock(&mut self, ui: &mut Ui) {
        ui.add_space(6.0);
        ui.label(
            egui::RichText::new("Orologio e data")
                .strong()
                .color(theme::fg()),
        );

        ui.horizontal(|ui| {
            ui.label("Colore ora");
            let mut color = self.clock_color;
            if ui.color_edit_button_srgba(&mut color).changed() {
                self.clock_color = Color32::from_rgb(color.r(), color.g(), color.b());
                self.mark_dirty();
            }
            ui.add_space(8.0);
            ui.label("Colore data");
            let (swatch, _) = ui.allocate_exact_size(Vec2::splat(18.0), Sense::hover());
            ui.painter()
                .rect_filled(swatch, egui::CornerRadius::same(4), theme::accent());
            ui.painter().rect_stroke(
                swatch,
                egui::CornerRadius::same(4),
                Stroke::new(1.0, theme::border()),
                egui::StrokeKind::Inside,
            );
            ui.label(
                egui::RichText::new("segue il tema")
                    .size(11.0)
                    .color(theme::fg_alpha(190)),
            );
        });

        ui.add_space(6.0);
        ui.label(format!("Dimensione ora: {:.0}%", self.clock_scale * 100.0));
        let mut clock_scale = self.clock_scale;
        if ui
            .add(egui::Slider::new(&mut clock_scale, 0.5..=1.5).show_value(false))
            .changed()
        {
            self.clock_scale = clock_scale;
            self.mark_dirty();
        }

        ui.add_space(6.0);
        ui.label(format!("Dimensione data: {:.0}", self.date_size));
        let mut date_size = self.date_size;
        if ui
            .add(egui::Slider::new(&mut date_size, 10.0..=64.0).show_value(false))
            .changed()
        {
            self.date_size = date_size;
            self.mark_dirty();
        }

        ui.add_space(8.0);
        ui.label(
            egui::RichText::new("Anteprima 50%")
                .size(11.0)
                .color(theme::fg_alpha(190)),
        );
        ui.horizontal(|ui| {
            ui.label(
                egui::RichText::new("07 NOV 26")
                    .size((self.date_size * 0.5).clamp(10.0, 32.0))
                    .color(theme::adapt_readable(theme::accent())),
            );
            ui.label(
                egui::RichText::new("20:30")
                    .size((30.0 * self.clock_scale * 0.5).clamp(10.0, 32.0))
                    .color(theme::adapt_readable(self.clock_color)),
            );
        });
    }

    fn settings_generali(&mut self, ui: &mut Ui) {
        ui.add_space(6.0);
        ui.label("Pagina iniziale all'avvio");
        ui.label(
            egui::RichText::new("Impostazione globale: si applica a tutte le schermate.")
                .size(12.0)
                .color(theme::fg_alpha(190)),
        );
        ui.add_space(4.0);
        let mut start_page = self.start_page;
        for (index, label) in ["Home", "Spesso", "Tutte le app", "Note", "Risorse", "Cerca"]
            .iter()
            .enumerate()
        {
            ui.radio_value(&mut start_page, index, *label);
        }
        if start_page != self.start_page {
            self.start_page = start_page;
            self.target_page = start_page;
            self.visual_target = start_page as f32;
            self.page = start_page as f32;
            self.mark_dirty();
        }
    }

    fn settings_theme(&mut self, ui: &mut Ui, ctx: &egui::Context) {
        ui.add_space(6.0);
        ui.label(
            egui::RichText::new("Tema globale")
                .strong()
                .color(theme::fg()),
        );
        ui.add_space(4.0);
        let mut chosen = self.theme;
        for theme in [
            Theme::Default,
            Theme::Red,
            Theme::Blue,
            Theme::Green,
            Theme::Ink,
        ] {
            let palette = theme.palette();
            ui.horizontal(|ui| {
                let (rect, _) = ui.allocate_exact_size(Vec2::splat(22.0), Sense::hover());
                ui.painter()
                    .rect_filled(rect, egui::CornerRadius::same(6), palette.bg_top);
                ui.painter().rect_filled(
                    Rect::from_min_size(rect.min + Vec2::new(4.0, 4.0), Vec2::new(14.0, 6.0)),
                    egui::CornerRadius::same(2),
                    palette.accent,
                );
                ui.painter().rect_stroke(
                    rect,
                    egui::CornerRadius::same(6),
                    Stroke::new(1.0, palette.border),
                    egui::StrokeKind::Inside,
                );
                ui.radio_value(&mut chosen, theme, theme.label());
            });
            let description = match theme {
                Theme::Default => "Aspetto attuale blu scuro.",
                Theme::Red => "Scuro rosso nero, accenti corallo.",
                Theme::Blue => "Blu profondo con accenti azzurri.",
                Theme::Green => "Verde bosco con accenti menta.",
                Theme::Ink => "Carta elettronica: sfondo carta con grana, inchiostro scuro, icone in scala di grigi.",
            };
            ui.label(
                egui::RichText::new(description)
                    .size(12.0)
                    .color(theme::fg_alpha(190)),
            );
            ui.add_space(6.0);
        }
        if chosen != self.theme {
            self.theme = chosen;
            theme::set_current(self.theme);
            theme::apply_theme_visuals(ctx);
            bridge::set_system_bars_light(theme::is_ink());
            ctx.request_repaint();
            self.icons.clear();
            self.icon_backlog.clear();
            self.refreshing = false;
            self.refresh_apps();
            self.background_loading = false;
            self.background_raw = None;
            self.wallpaper = None;
            self.background_stamp = 0;
            self.last_background_check = -10.0;
            match self.theme {
                Theme::Default => {
                    self.builtin_background = Some("mare.jpg".to_string());
                    self.background_mode = BackgroundMode::Image;
                    let _ = bridge::apply_builtin_background("mare.jpg");
                    self.reload_background();
                }
                Theme::Red => {
                    self.builtin_background = Some("tema_rosso.jpg".to_string());
                    self.background_mode = BackgroundMode::Image;
                    let _ = bridge::apply_builtin_background("tema_rosso.jpg");
                    self.reload_background();
                }
                Theme::Blue => {
                    self.builtin_background = Some("tema_blu.jpg".to_string());
                    self.background_mode = BackgroundMode::Image;
                    let _ = bridge::apply_builtin_background("tema_blu.jpg");
                    self.reload_background();
                }
                Theme::Green => {
                    self.builtin_background = Some("tema_verde.jpg".to_string());
                    self.background_mode = BackgroundMode::Image;
                    let _ = bridge::apply_builtin_background("tema_verde.jpg");
                    self.reload_background();
                }
                Theme::Ink => {
                    self.builtin_background = None;
                    self.background_mode = BackgroundMode::System;
                }
            }
            self.reload_info_textures(ctx);
            self.mark_dirty();
            self.flush_state();
        }
    }

    fn reload_info_textures(&mut self, ctx: &egui::Context) {
        if let Some((width, height, rgba)) = decode_image(include_bytes!(
            "../app/src/main/res/mipmap-xxxhdpi/ic_launcher.png"
        )) {
            let image =
                egui::ColorImage::from_rgba_unmultiplied([width as usize, height as usize], &rgba);
            self.info_logo = Some(ctx.load_texture("h2o-info-logo", image, TextureOptions::LINEAR));
        }
        if let Some((width, height, rgba)) = decode_image(include_bytes!("../tuxlab-site.jpeg")) {
            let image =
                egui::ColorImage::from_rgba_unmultiplied([width as usize, height as usize], &rgba);
            self.info_site = Some(ctx.load_texture("h2o-info-site", image, TextureOptions::LINEAR));
        }
    }

    fn settings_notes(&mut self, ui: &mut Ui) {
        ui.add_space(6.0);
        ui.label(
            egui::RichText::new("Trascrizione note audio")
                .strong()
                .color(theme::fg()),
        );
        ui.add_space(6.0);
        let mut engine = self.transcription_engine;
        ui.radio_value(
            &mut engine,
            TranscriptionEngine::TinyAsr,
            "tinyASR — offline, leggero (consigliato)",
        );
        ui.label(
            egui::RichText::new(
                "Modello Telegram; trascrizione sul dispositivo, nessuna connessione dati.",
            )
            .size(12.0)
            .color(theme::fg_alpha(190)),
        );
        ui.add_space(8.0);
        ui.radio_value(
            &mut engine,
            TranscriptionEngine::Whisper,
            "Whisper — richiede connessione dati",
        );
        ui.label(
            egui::RichText::new(
                "Scarica il modello Whisper base (~60 MB, MIT) al primo uso (serve Internet); indicato per termini medici, tecnici, astronomici e vocabolario specialistico; più lento di tinyASR.",
            )
            .size(12.0)
            .color(theme::fg_alpha(190)),
        );
        if engine != self.transcription_engine {
            self.transcription_engine = engine;
            self.mark_dirty();
        }

        ui.add_space(14.0);
        ui.separator();
        ui.label(
            egui::RichText::new("Ordine sezioni")
                .strong()
                .color(theme::fg()),
        );
        let mut order = self.notes_order;
        ui.radio_value(
            &mut order,
            NotesOrder::PostItFirst,
            "Post-it prima, poi note audio",
        );
        ui.radio_value(
            &mut order,
            NotesOrder::AudioFirst,
            "Note audio prima, poi post-it",
        );
        if order != self.notes_order {
            self.notes_order = order;
            self.mark_dirty();
        }
    }

    fn settings_favorites(&mut self, ui: &mut Ui) {
        ui.add_space(6.0);
        ui.label(format!(
            "Selezionati {}/{}",
            self.favorites.len(),
            MAX_FAVORITES
        ));

        let all_apps = self.unique_app_labels();
        let mut toggles: Vec<(String, bool)> = Vec::new();

        for (package, label) in all_apps {
            let selected = self.favorites.iter().any(|item| item == &package);
            let mut checked = selected;
            let enabled = selected || self.favorites.len() < MAX_FAVORITES;
            let response = ui.add_enabled(enabled, egui::Checkbox::new(&mut checked, label));
            if response.changed() {
                toggles.push((package, checked));
            }
        }

        for (package, checked) in toggles {
            self.set_favorite(&package, checked);
        }

        if self.favorites.len() >= MAX_FAVORITES {
            ui.add_space(6.0);
            ui.colored_label(
                theme::warning(),
                "Massimo 8 preferiti: rimuovine uno per aggiungerne un altro.",
            );
        }
    }

    fn settings_frequent(&mut self, ui: &mut Ui) {
        ui.add_space(6.0);
        ui.label(format!(
            "Selezionate {}/{} · ordine di inserimento",
            self.frequent.len(),
            MAX_FREQUENT
        ));

        let all_apps = self.unique_app_labels();
        let mut toggles: Vec<(String, bool)> = Vec::new();

        for (package, label) in all_apps {
            let selected = self.frequent.iter().any(|item| item == &package);
            let mut checked = selected;
            let enabled = selected || self.frequent.len() < MAX_FREQUENT;
            let response = ui.add_enabled(enabled, egui::Checkbox::new(&mut checked, label));
            if response.changed() {
                toggles.push((package, checked));
            }
        }

        for (package, checked) in toggles {
            self.set_frequent(&package, checked);
        }

        if self.frequent.len() >= MAX_FREQUENT {
            ui.add_space(6.0);
            ui.colored_label(
                theme::warning(),
                "Limite raggiunto: rimuovi un'app da Spesso.",
            );
        }
    }

    fn settings_frequent_page(&mut self, ui: &mut Ui) {
        ui.add_space(6.0);
        self.settings_frequent(ui);
        ui.add_space(18.0);
        ui.separator();
        ui.add_space(2.0);
        let (divider_rect, _) =
            ui.allocate_exact_size(Vec2::new(ui.available_width(), 3.0), Sense::hover());
        ui.painter().rect_filled(
            divider_rect,
            egui::CornerRadius::same(2),
            theme::accent_soft(),
        );
        ui.add_space(14.0);
        ui.vertical_centered(|ui| {
            ui.label(
                egui::RichText::new("Cartelle")
                    .size(22.0)
                    .strong()
                    .color(theme::fg()),
            );
        });
        ui.add_space(6.0);
        self.settings_folders(ui);
    }

    fn ensure_builtin_textures(&mut self, ctx: &egui::Context) {
        if self.builtin_textures.is_some() {
            return;
        }
        let mut textures = Vec::new();
        for (_, _, bytes) in BUILTIN_WALLPAPERS {
            let texture = decode_image(bytes).map(|(width, height, rgba)| {
                let color = egui::ColorImage::from_rgba_unmultiplied(
                    [width as usize, height as usize],
                    &rgba,
                );
                ctx.load_texture(
                    format!("h2o-builtin-{width}x{height}-{}", textures.len()),
                    color,
                    TextureOptions::LINEAR,
                )
            });
            textures.push(texture);
        }
        self.builtin_textures = Some(textures);
    }

    fn settings_background(&mut self, ui: &mut Ui) {
        ui.add_space(6.0);
        ui.label("Sfondo delle schermate");

        ui.horizontal_wrapped(|ui| {
            if m3_filter_chip(
                ui,
                "Sistema",
                self.background_mode == BackgroundMode::System,
            ) {
                self.set_background_mode(BackgroundMode::System);
            }
            if m3_filter_chip(
                ui,
                "Immagine",
                self.background_mode == BackgroundMode::Image,
            ) {
                self.set_background_mode(BackgroundMode::Image);
            }
            if m3_filter_chip(ui, "Colore", self.background_mode == BackgroundMode::Color) {
                self.set_background_mode(BackgroundMode::Color);
            }
        });

        if self.background_mode == BackgroundMode::Image {
            ui.add_space(8.0);
            ui.label("Immagini H2O");
            self.ensure_builtin_textures(ui.ctx());
            let mut chosen: Option<&'static str> = None;
            if let Some(textures) = self.builtin_textures.clone() {
                let gallery_width = ui.available_width();
                egui::ScrollArea::horizontal()
                    .id_salt("h2o-builtin-wallpapers")
                    .max_width(gallery_width)
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            for (index, (name, label, _)) in BUILTIN_WALLPAPERS.iter().enumerate() {
                                let selected = self.builtin_background.as_deref() == Some(*name);
                                ui.vertical(|ui| {
                                    let (rect, response) = ui.allocate_exact_size(
                                        Vec2::new(108.0, 74.0),
                                        Sense::click(),
                                    );
                                    if let Some(Some(texture)) = textures.get(index) {
                                        ui.painter().image(
                                            texture.id(),
                                            rect,
                                            Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                                            theme::image_tint(255),
                                        );
                                    }
                                    ui.painter().rect_stroke(
                                        rect,
                                        egui::CornerRadius::same(16),
                                        Stroke::new(
                                            if selected { 3.0 } else { 1.0 },
                                            if selected {
                                                theme::primary()
                                            } else {
                                                theme::outline_variant()
                                            },
                                        ),
                                        egui::StrokeKind::Inside,
                                    );
                                    ui.label(egui::RichText::new(*label).size(11.0).color(
                                        if selected {
                                            theme::on_surface()
                                        } else {
                                            theme::on_surface_variant()
                                        },
                                    ));
                                    if response.clicked() {
                                        chosen = Some(*name);
                                    }
                                });
                            }
                        });
                    });
            }
            if let Some(name) = chosen {
                self.builtin_background = Some(name.to_string());
                self.background_mode = BackgroundMode::Image;
                self.background_loading = false;
                self.background_raw = None;
                self.wallpaper = None;
                self.background_stamp = 0;
                self.last_background_check = -10.0;
                let _ = bridge::apply_builtin_background(name);
                self.reload_background();
                self.mark_dirty();
            }

            ui.add_space(8.0);
            if m3_tonal_button(ui, "Scegli immagine dal telefono...") {
                self.builtin_background = None;
                self.background_loading = false;
                self.background_stamp = 0;
                self.last_background_check = -10.0;
                self.mark_dirty();
                bridge::pick_background();
            }
            ui.label(
                egui::RichText::new(
                    "Le immagini H2O sono incluse nell'app e si applicano a tutte le schermate.",
                )
                .size(11.0)
                .color(theme::fg_alpha(190)),
            );
        }

        if self.background_mode == BackgroundMode::Color {
            ui.add_space(6.0);
            ui.label("Colore di base");
            let colors = [
                Color32::from_rgb(10, 15, 24),
                Color32::from_rgb(16, 30, 48),
                Color32::from_rgb(20, 40, 32),
                Color32::from_rgb(48, 24, 32),
                Color32::from_rgb(44, 38, 22),
                Color32::from_rgb(24, 24, 28),
                Color32::from_rgb(52, 36, 64),
                Color32::from_rgb(20, 52, 56),
                Color32::from_rgb(60, 32, 20),
                Color32::from_rgb(30, 34, 72),
                Color32::from_rgb(18, 46, 24),
                Color32::from_rgb(42, 20, 52),
            ];
            ui.horizontal_wrapped(|ui| {
                for color in colors {
                    let (rect, response) =
                        ui.allocate_exact_size(Vec2::splat(32.0), Sense::click());
                    ui.painter()
                        .rect_filled(rect, egui::CornerRadius::same(12), color);
                    if self.background_base == color {
                        ui.painter().rect_stroke(
                            rect,
                            egui::CornerRadius::same(12),
                            Stroke::new(3.0, theme::primary()),
                            egui::StrokeKind::Inside,
                        );
                    }
                    if response.clicked() {
                        self.background_base = color;
                        self.background_shade = 0.0;
                        self.background_color = color;
                        self.mark_dirty();
                    }
                }
            });

            ui.add_space(8.0);
            ui.label("Colore personalizzato");
            let mut color = self.background_base;
            if ui.color_edit_button_srgba(&mut color).changed() {
                self.background_base = Color32::from_rgb(color.r(), color.g(), color.b());
                self.background_shade = 0.0;
                self.background_color = self.background_base;
                self.mark_dirty();
            }

            ui.add_space(8.0);
            ui.label(format!(
                "Chiaro / scuro: {:+.0}%",
                self.background_shade * 100.0
            ));
            let mut shade = self.background_shade;
            if ui
                .add(egui::Slider::new(&mut shade, -0.8..=0.8).show_value(false))
                .changed()
            {
                self.set_background_shade(shade);
            }
            ui.horizontal_wrapped(|ui| {
                if m3_tonal_button(ui, "Più scuro") {
                    let shade = self.background_shade - 0.1;
                    self.set_background_shade(shade);
                }
                if m3_tonal_button(ui, "Reset") {
                    self.set_background_shade(0.0);
                }
                if m3_tonal_button(ui, "Più chiaro") {
                    let shade = self.background_shade + 0.1;
                    self.set_background_shade(shade);
                }
            });
            let (preview, _) =
                ui.allocate_exact_size(Vec2::new(ui.available_width(), 26.0), Sense::hover());
            ui.painter()
                .rect_filled(preview, egui::CornerRadius::same(6), self.background_color);
            ui.label(
                egui::RichText::new(
                    "Trascina o usa i pulsanti: il riquadro mostra il colore finale.",
                )
                .size(11.0)
                .color(theme::fg_alpha(190)),
            );
        }

        ui.add_space(10.0);
        if self.background_mode != BackgroundMode::Color {
            ui.label(format!(
                "Opacità sfondo: {:.0}%",
                self.background_opacity * 100.0
            ));
            let mut opacity = self.background_opacity;
            if ui
                .add(egui::Slider::new(&mut opacity, 0.1..=1.0).show_value(false))
                .changed()
            {
                self.background_opacity = opacity;
                self.mark_dirty();
            }

            ui.add_space(8.0);
            ui.label(format!("Sfocatura: {}", self.background_blur));
            let mut blur = self.background_blur;
            if ui
                .add(egui::Slider::new(&mut blur, 0..=8).show_value(false))
                .changed()
            {
                self.background_blur = blur;
                self.rebuild_background_texture(ui.ctx());
                self.mark_dirty();
            }
        }
    }

    fn settings_folders(&mut self, ui: &mut Ui) {
        ui.add_space(6.0);
        ui.label("Nuova cartella in Spesso (nome obbligatorio)");
        ui.horizontal(|ui| {
            let response = ui.add(
                egui::TextEdit::singleline(&mut self.new_folder_name)
                    .hint_text("Nome cartella")
                    .desired_width(210.0),
            );
            if response.clicked() {
                response.request_focus();
            }
            let can_create = !self.new_folder_name.trim().is_empty();
            let create = ui
                .add_enabled(can_create, egui::Button::new("Crea"))
                .clicked()
                || (response.lost_focus()
                    && can_create
                    && ui.input(|input| input.key_pressed(egui::Key::Enter)));
            if create {
                self.create_folder();
            }
        });

        if let Some(error) = &self.folder_error {
            ui.colored_label(theme::danger(), error);
        }

        if let Some(index) = self.folder_confirm_delete {
            if index < self.folders.len() {
                let name = self.folders[index].name.clone();
                ui.add_space(8.0);
                ui.colored_label(
                    theme::warning(),
                    format!("Eliminare la cartella \"{name}\"? Le app torneranno in Spesso."),
                );
                ui.horizontal(|ui| {
                    if m3_danger_button(ui, "Elimina") {
                        self.delete_folder(index);
                    }
                    if m3_tonal_button(ui, "Annulla") {
                        self.folder_confirm_delete = None;
                    }
                });
            } else {
                self.folder_confirm_delete = None;
            }
        }

        if let Some((index, mut draft)) = self.folder_rename.clone() {
            if index < self.folders.len() {
                let name = self.folders[index].name.clone();
                ui.add_space(8.0);
                ui.label(format!("Rinomina \"{name}\""));
                ui.horizontal(|ui| {
                    ui.add(
                        egui::TextEdit::singleline(&mut draft)
                            .hint_text("Nuovo nome")
                            .desired_width(190.0),
                    );
                    if m3_primary_button(ui, "Salva nome") {
                        self.rename_folder(index, &draft);
                        return;
                    }
                    if m3_tonal_button(ui, "Annulla") {
                        self.folder_rename = None;
                        self.folder_error = None;
                        return;
                    }
                });
                if self.folder_rename.is_some() {
                    self.folder_rename = Some((index, draft));
                }
            } else {
                self.folder_rename = None;
            }
        }

        ui.add_space(8.0);
        ui.separator();

        if self.folders.is_empty() {
            ui.label(
                egui::RichText::new("Nessuna cartella creata.")
                    .size(13.0)
                    .color(theme::fg_alpha(190)),
            );
            return;
        }

        let frequent: HashSet<String> = self.frequent.iter().cloned().collect();
        let all_apps = self.unique_app_labels();
        let mut delete_request: Option<usize> = None;
        let mut rename_request: Option<usize> = None;
        let mut toggles: Vec<(usize, String, bool)> = Vec::new();

        for index in 0..self.folders.len() {
            let name = self.folders[index].name.clone();
            let count = self.folders[index].apps.len();
            let selected_apps: HashSet<String> = self.folders[index].apps.iter().cloned().collect();
            let header = format!("{name} ({count} app)");
            let selected_snapshot = selected_apps.clone();
            let frequent_ref = &frequent;
            egui::CollapsingHeader::new(header)
                .default_open(false)
                .show(ui, |ui| {
                    for (package, label) in &all_apps {
                        if !frequent_ref.contains(package) && !selected_snapshot.contains(package) {
                            continue;
                        }
                        let mut checked = selected_snapshot.contains(package);
                        if ui.checkbox(&mut checked, label).changed() {
                            toggles.push((index, package.clone(), checked));
                        }
                    }
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        if m3_tonal_button(ui, "Rinomina") {
                            rename_request = Some(index);
                        }
                        if m3_danger_button(ui, "Elimina cartella") {
                            delete_request = Some(index);
                        }
                    });
                });
        }

        for (index, package, checked) in toggles {
            self.toggle_folder_app(index, &package, checked);
        }
        if let Some(index) = delete_request {
            self.folder_confirm_delete = Some(index);
            self.folder_rename = None;
        }
        if let Some(index) = rename_request {
            if index < self.folders.len() {
                self.folder_rename = Some((index, self.folders[index].name.clone()));
                self.folder_confirm_delete = None;
                self.folder_error = None;
            }
        }
    }
}

impl eframe::App for LauncherApp {
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        theme::set_current(self.theme);
        self.poll(ctx);
        self.sync_search_notes();
        self.search.logic(ctx);

        if ctx.input(|input| input.key_pressed(egui::Key::Escape)) {
            if self.show_settings {
                self.show_settings = false;
            } else if self.search.close_options() {
            } else if self.search.keyboard_active() {
                self.search.close_input();
            } else if self.open_folder.is_some() {
                self.open_folder = None;
            } else if self.note_editor.is_some() {
                if !self.reject_if_dictation_busy() {
                    self.note_editor = None;
                    self.note_editing = false;
                }
            } else if self.rename_app.is_some() {
                self.rename_app = None;
            } else if self.folder_rename.is_some() {
                self.folder_rename = None;
            } else if self.target_page != self.start_page {
                self.target_page = self.start_page;
                self.visual_target = self.start_page as f32;
            }
        }

        let now = ctx.input(|input| input.time);

        let dt = ctx.input(|input| input.stable_dt).clamp(0.001, 0.1);
        let (target_up, target_down) = self
            .resource_snapshot
            .as_ref()
            .map(|snapshot| (snapshot.up_bps, snapshot.down_bps))
            .unwrap_or((0.0, 0.0));
        let smoothing = 1.0 - (-(dt as f64) * 7.0).exp();
        self.traffic_up_smooth += (target_up - self.traffic_up_smooth) * smoothing;
        self.traffic_down_smooth += (target_down - self.traffic_down_smooth) * smoothing;
        if self.target_page == 4 {
            ctx.request_repaint();
        }

        if self.target_page == 4 && now - self.last_resource_sample > 1.0 && !self.resource_loading
        {
            self.last_resource_sample = now;
            self.resource_loading = true;
            let tx = self.tx.clone();
            thread::spawn(move || {
                let json = bridge::resource_snapshot().unwrap_or_else(|| "{}".to_string());
                let _ = tx.send(LoadMsg::Resources(json));
            });
        }

        if now - self.last_inset_check > 5.0 {
            self.last_inset_check = now;
            if let Some(value) = bridge::insets() {
                if let Some((top, bottom)) = parse_insets(&value) {
                    let density = ctx.pixels_per_point().max(1.0);
                    self.safe_top = (top / density).max(16.0);
                    self.safe_bottom = (bottom / density).max(16.0);
                }
            }
        }

        if self.show_settings || self.note_editor.is_some() || self.search.keyboard_active() {
            if now - self.last_keyboard_check > 0.25 {
                self.last_keyboard_check = now;
                if let Some(inset) = bridge::keyboard_inset() {
                    let density = ctx.pixels_per_point().max(1.0);
                    self.keyboard_height = (inset as f32 / density).max(0.0);
                }
            }
        } else {
            self.keyboard_height = 0.0;
        }

        if self.background_mode == BackgroundMode::Image && now - self.last_background_check > 1.0 {
            self.last_background_check = now;
            if !self.background_loading {
                if let Some(stamp) = bridge::background_stamp() {
                    if stamp != 0 && stamp != self.background_stamp {
                        self.background_stamp = stamp;
                        self.reload_background();
                    }
                }
            }
        }

        if self.target_page != 2 {
            self.open_letter = None;
        } else if self.letters_open {
            self.open_letter = None;
        } else if self.open_letter.is_some() {
            if self.letter_opened_at <= 0.0 {
                self.letter_opened_at = now;
            }
            if now - self.letter_opened_at >= 10.0 {
                self.open_letter = None;
            } else {
                ctx.request_repaint_after(Duration::from_millis(250));
            }
        }

        if self.target_page == 3 && now - self.last_audio_refresh > 2.0 {
            self.last_audio_refresh = now;
            self.refresh_audio_notes();
        }

        if self.transcribing.is_some() || self.dictation_pcm.is_some() {
            ctx.request_repaint_after(Duration::from_millis(100));
        }
        let audio_poll = if self.dictation_to_note || self.transcribing.is_some() {
            0.15
        } else {
            0.5
        };
        if now - self.last_audio_state_check > audio_poll {
            self.last_audio_state_check = now;
            if let Some(name) = self.audio_playing.clone() {
                if let Some(state) = bridge::audio_playback_state(&name) {
                    if state == 0 {
                        self.audio_playing = None;
                        self.audio_paused = false;
                    } else {
                        self.audio_paused = state == 2;
                    }
                }
            }
            if self.audio_recording.is_some() && bridge::is_audio_recording() == Some(false) {
                let interrupted = self.audio_recording.take();
                if self.dictation_to_note {
                    if let Some(name) = interrupted {
                        let _ = bridge::delete_audio_note(&name);
                    }
                    self.note_dictation_status = Some("Registrazione interrotta".to_string());
                    self.dictation_to_note = false;
                    self.refresh_audio_notes();
                } else {
                    self.audio_message = Some("Registrazione interrotta".to_string());
                    self.refresh_audio_notes();
                }
            }

            if self.dictation_to_note
                && self.dictation_pcm.is_some()
                && self.transcribing_engine == Some(TranscriptionEngine::TinyAsr)
            {
                let partial = transcribe::partial().unwrap_or_default();
                let trimmed = partial.trim();
                self.note_dictation_status = Some(if trimmed.is_empty() {
                    "Registrazione in corso…".to_string()
                } else {
                    format!("Dettatura: {trimmed}")
                });
            }
            if let Some(name) = self.transcribing.clone() {
                if self.transcription_started <= 0.0 {
                    self.transcription_started = now;
                }
                let dictation = self.dictation_to_note;
                match transcribe::state() {
                    2 => {
                        let result = transcribe::result();
                        if dictation {
                            let mut appended = false;
                            if let Some(text) = result {
                                let text = text.trim().chars().take(2000).collect::<String>();
                                if !text.is_empty() {
                                    if let Some(draft) = &mut self.note_editor {
                                        if !draft.text.is_empty()
                                            && !draft
                                                .text
                                                .chars()
                                                .last()
                                                .is_some_and(|c| c.is_whitespace())
                                        {
                                            draft.text.push(' ');
                                        }
                                        draft.text.push_str(&text);
                                        appended = true;
                                    }
                                }
                            }
                            self.note_dictation_status = Some(if appended {
                                "Dettatura completata".to_string()
                            } else {
                                "Nessuna parola riconosciuta".to_string()
                            });
                            let _ = bridge::delete_audio_note(&name);
                            self.refresh_audio_notes();
                            self.dictation_pcm = None;
                            self.dictation_to_note = false;
                        } else if let Some(text) = result {
                            let text = text.trim().chars().take(2000).collect::<String>();
                            if !text.is_empty() {
                                let id = std::time::SystemTime::now()
                                    .duration_since(std::time::UNIX_EPOCH)
                                    .map(|duration| duration.as_millis() as u64)
                                    .unwrap_or(0);
                                self.written_notes.insert(
                                    0,
                                    WrittenNote {
                                        id,
                                        text,
                                        date: today_label(),
                                        color: 0,
                                        favorite: false,
                                        audio_source: Some(name.clone()),
                                    },
                                );
                                sort_written_notes(&mut self.written_notes);
                                self.written_notes.truncate(100);
                                self.search_notes_dirty = true;
                                self.transcribed_audio.insert(name.clone());
                                if self.audio_playing.as_deref() == Some(name.as_str()) {
                                    self.audio_playing = None;
                                    self.audio_paused = false;
                                }
                                self.refresh_audio_notes();
                                self.audio_message =
                                    Some("Trascrizione salvata; audio conservato".to_string());
                                self.mark_dirty();
                                self.flush_state();
                            }
                        }
                        self.transcribing = None;
                        self.transcribing_engine = None;
                        self.transcription_started = 0.0;
                        transcribe::clear();
                    }
                    3 => {
                        let error = transcribe::error()
                            .unwrap_or_else(|| "Trascrizione non riuscita".to_string());
                        if dictation {
                            if self.dictation_pcm.take().is_some() {
                                let _ = bridge::stop_dictation_pcm();
                            }
                            self.note_dictation_status = Some(error);
                            let _ = bridge::delete_audio_note(&name);
                            self.refresh_audio_notes();
                            self.dictation_to_note = false;
                        } else {
                            self.audio_message = Some(error);
                        }
                        self.transcribing = None;
                        self.transcribing_engine = None;
                        self.transcription_started = 0.0;
                        transcribe::clear();
                    }
                    _ => {
                        let timeout = if self.dictation_to_note && self.dictation_pcm.is_some() {
                            900.0
                        } else if self.transcribing_engine == Some(TranscriptionEngine::Whisper) {
                            600.0
                        } else {
                            180.0
                        };
                        if now - self.transcription_started > timeout {
                            if dictation {
                                if self.dictation_pcm.take().is_some() {
                                    let _ = bridge::stop_dictation_pcm();
                                }
                                self.note_dictation_status =
                                    Some("Trascrizione scaduta".to_string());
                                let _ = bridge::delete_audio_note(&name);
                                self.refresh_audio_notes();
                                self.dictation_to_note = false;
                            } else {
                                self.audio_message = Some("Trascrizione scaduta".to_string());
                            }
                            self.transcribing = None;
                            self.transcribing_engine = None;
                            self.transcription_started = 0.0;
                            transcribe::clear();
                        }
                    }
                }
            }
        }

        if now - self.last_home_check > 0.25 {
            self.last_home_check = now;
            if let Some(count) = bridge::home_request_count() {
                if count != self.last_home_request {
                    self.last_home_request = count;
                    if self.note_editing {
                        if !self.reject_if_dictation_busy() {
                            self.note_exit_prompt = true;
                            self.home_after_note_exit = true;
                        }
                    } else {
                        self.note_editor = None;
                        self.note_editing = false;
                        self.note_exit_prompt = false;
                        self.note_edit_focus = false;
                        self.target_page = 0;
                        self.visual_target = 0.0;
                        self.show_settings = false;
                        self.search.close_options();
                        self.search.close_input();
                        self.app_menu = None;
                        self.rename_app = None;
                        self.open_folder = None;
                        self.open_letter = None;
                    }
                }
            }
        }

        if now - self.last_clock_update >= 1.0 {
            self.last_clock_update = now;
            if let Some(value) = bridge::time_string() {
                if let Some((time, date)) = value.split_once('|') {
                    self.clock = time.to_string();
                    self.date = date.to_string();
                }
            }
        }

        if self.state_dirty && now - self.last_save >= 1.0 {
            self.last_save = now;
            self.flush_state();
        }

        if now - self.last_refresh >= 60.0 && !self.loading {
            self.last_refresh = now;
            self.refresh_apps();
        }

        if self.icons_loading || self.loading {
            ctx.request_repaint_after(Duration::from_millis(80));
        } else {
            ctx.request_repaint_after(Duration::from_secs(1));
        }
    }

    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let screen = ctx.content_rect();
        let mut actions: Vec<Action> = Vec::new();

        ui.set_clip_rect(screen);
        self.paint_background(ui, screen);
        self.update_swipe(&ctx, screen.width());
        self.draw_pages(ui, screen, &mut actions);
        if let Some(open) = self.search.take_note_open() {
            match open {
                search::SearchOpen::PostIt(id) => actions.push(Action::OpenSearchPostIt(id)),
                search::SearchOpen::AudioNote(name) => actions.push(Action::OpenSearchAudio(name)),
            }
        }
        self.update_drag(&ctx, screen);
        self.draw_drag_ghost(ui);
        self.draw_indicator(ui, screen, &mut actions);

        if self.loading && self.apps.is_empty() {
            ui.painter().text(
                screen.center(),
                Align2::CENTER_CENTER,
                "Caricamento app…",
                FontId::proportional(16.0),
                theme::fg_alpha(200),
            );
        }

        self.draw_folder_overlay(&ctx, &mut actions);
        self.draw_app_overlays(&ctx, &mut actions);
        self.draw_note_overlays(&ctx, &mut actions);
        self.draw_settings(&ctx, &mut actions);
        self.draw_info_overlay(&ctx);
        self.search.draw_options(&ctx);

        for action in actions {
            self.handle_action(action);
        }
    }
}

fn m3_primary_button(ui: &mut Ui, label: &str) -> bool {
    ui.add(
        egui::Button::new(
            egui::RichText::new(label)
                .strong()
                .color(theme::on_primary()),
        )
        .fill(theme::primary())
        .corner_radius(egui::CornerRadius::same(20)),
    )
    .clicked()
}

fn m3_tonal_button(ui: &mut Ui, label: &str) -> bool {
    ui.add(
        egui::Button::new(egui::RichText::new(label).color(theme::on_secondary_container()))
            .fill(theme::secondary_container())
            .corner_radius(egui::CornerRadius::same(20)),
    )
    .clicked()
}

fn m3_danger_button(ui: &mut Ui, label: &str) -> bool {
    ui.add(
        egui::Button::new(
            egui::RichText::new(label)
                .strong()
                .color(theme::on_error_container()),
        )
        .fill(theme::error_container())
        .corner_radius(egui::CornerRadius::same(20)),
    )
    .clicked()
}

fn m3_filter_chip(ui: &mut Ui, label: &str, selected: bool) -> bool {
    let text_color = if selected {
        theme::on_secondary_container()
    } else {
        theme::on_surface_variant()
    };
    let galley =
        ui.painter()
            .layout_no_wrap(label.to_string(), FontId::proportional(13.0), text_color);
    let width = galley.size().x + 26.0;
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, 34.0), Sense::click());
    let fill = if selected {
        theme::secondary_container()
    } else if response.hovered() {
        theme::surface_container_highest()
    } else {
        theme::surface_container_low()
    };
    let radius = egui::CornerRadius::same(17);
    ui.painter().rect_filled(rect, radius, fill);
    ui.painter().rect_stroke(
        rect,
        radius,
        Stroke::new(
            1.0,
            if selected {
                theme::secondary_container()
            } else {
                theme::with_alpha(theme::outline(), 210)
            },
        ),
        egui::StrokeKind::Inside,
    );
    ui.painter().galley(
        Pos2::new(
            rect.center().x - galley.size().x / 2.0,
            rect.center().y - galley.size().y / 2.0,
        ),
        galley,
        text_color,
    );
    response.clicked()
}

fn paint_add_button(
    painter: &egui::Painter,
    rect: Rect,
    background: Color32,
    foreground: Color32,
    label: &str,
) {
    let radius = egui::CornerRadius::same(24);
    painter.rect_filled(rect, radius, background);
    painter.rect_stroke(
        rect,
        radius,
        Stroke::new(1.0, theme::outline_variant()),
        egui::StrokeKind::Inside,
    );
    let icon_center = Pos2::new(rect.left() + 30.0, rect.center().y);
    if label.starts_with("Ferma") {
        painter.rect_filled(
            Rect::from_center_size(icon_center, Vec2::splat(14.0)),
            egui::CornerRadius::same(3),
            foreground,
        );
    } else {
        painter.line_segment(
            [
                icon_center + Vec2::new(-7.0, 0.0),
                icon_center + Vec2::new(7.0, 0.0),
            ],
            Stroke::new(2.2, foreground),
        );
        painter.line_segment(
            [
                icon_center + Vec2::new(0.0, -7.0),
                icon_center + Vec2::new(0.0, 7.0),
            ],
            Stroke::new(2.2, foreground),
        );
    }
    painter.text(
        Pos2::new(rect.left() + 52.0, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        FontId::proportional(15.0),
        foreground,
    );
}

fn icon_button(ui: &mut Ui, glyph: IconGlyph, label: &str, destructive: bool) -> bool {
    let width = ui.available_width().clamp(140.0, 300.0);
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, 42.0), Sense::click());
    let fill = if destructive {
        if response.hovered() {
            theme::error_container()
        } else {
            theme::surface_container_low()
        }
    } else if response.hovered() {
        theme::secondary_container()
    } else {
        theme::surface_container_low()
    };
    ui.painter()
        .rect_filled(rect, egui::CornerRadius::same(16), fill);
    let color = if destructive {
        if response.hovered() {
            theme::on_error_container()
        } else {
            theme::danger()
        }
    } else if response.hovered() {
        theme::on_secondary_container()
    } else {
        theme::on_surface()
    };
    paint_icon(
        ui.painter(),
        glyph,
        Pos2::new(rect.left() + 20.0, rect.center().y),
        16.0,
        color,
    );
    ui.painter().text(
        Pos2::new(rect.left() + 42.0, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        FontId::proportional(14.0),
        color,
    );
    response.clicked()
}

fn paint_icon(painter: &egui::Painter, glyph: IconGlyph, center: Pos2, size: f32, color: Color32) {
    let stroke = Stroke::new(1.8, color);
    let radius = size * 0.5;

    match glyph {
        IconGlyph::Trash => {
            let left = center.x - radius * 0.62;
            let right = center.x + radius * 0.62;
            let top = center.y - radius * 0.45;
            let bottom = center.y + radius * 0.72;
            painter.line_segment(
                [
                    Pos2::new(left - 2.0, top - 2.0),
                    Pos2::new(right + 2.0, top - 2.0),
                ],
                stroke,
            );
            painter.line_segment(
                [
                    Pos2::new(center.x - 3.0, top - 5.0),
                    Pos2::new(center.x + 3.0, top - 5.0),
                ],
                stroke,
            );
            painter.rect_stroke(
                Rect::from_min_max(Pos2::new(left, top), Pos2::new(right, bottom)),
                egui::CornerRadius::same(2),
                stroke,
                egui::StrokeKind::Inside,
            );
            painter.line_segment(
                [
                    Pos2::new(center.x - 2.0, top + 4.0),
                    Pos2::new(center.x - 2.0, bottom - 3.0),
                ],
                stroke,
            );
            painter.line_segment(
                [
                    Pos2::new(center.x + 2.0, top + 4.0),
                    Pos2::new(center.x + 2.0, bottom - 3.0),
                ],
                stroke,
            );
        }
        IconGlyph::Pencil => {
            painter.line_segment(
                [
                    Pos2::new(center.x - radius * 0.6, center.y + radius * 0.6),
                    Pos2::new(center.x + radius * 0.35, center.y - radius * 0.35),
                ],
                Stroke::new(2.0, color),
            );
            painter.line_segment(
                [
                    Pos2::new(center.x + radius * 0.15, center.y - radius * 0.55),
                    Pos2::new(center.x + radius * 0.55, center.y - radius * 0.15),
                ],
                stroke,
            );
        }
        IconGlyph::Close => {
            painter.line_segment(
                [
                    center + Vec2::new(-radius * 0.65, -radius * 0.65),
                    center + Vec2::new(radius * 0.65, radius * 0.65),
                ],
                stroke,
            );
            painter.line_segment(
                [
                    center + Vec2::new(radius * 0.65, -radius * 0.65),
                    center + Vec2::new(-radius * 0.65, radius * 0.65),
                ],
                stroke,
            );
        }
        IconGlyph::Star | IconGlyph::StarFilled => {
            let outer = radius * 0.95;
            let inner = outer * 0.42;
            let mut points = Vec::with_capacity(10);
            for step in 0..10 {
                let angle = -std::f32::consts::FRAC_PI_2 + step as f32 * std::f32::consts::PI / 5.0;
                let point_radius = if step % 2 == 0 { outer } else { inner };
                points.push(
                    center + Vec2::new(angle.cos() * point_radius, angle.sin() * point_radius),
                );
            }
            if matches!(glyph, IconGlyph::StarFilled) {
                for step in 0..10 {
                    painter.add(egui::Shape::convex_polygon(
                        vec![center, points[step], points[(step + 1) % 10]],
                        color,
                        Stroke::new(0.0, Color32::TRANSPARENT),
                    ));
                }
            } else {
                painter.add(egui::Shape::closed_line(points, Stroke::new(1.6, color)));
            }
        }
    }
}

fn section_label(ui: &mut Ui, text: &str) {
    ui.add_space(4.0);
    ui.label(
        egui::RichText::new(text)
            .size(13.0)
            .strong()
            .color(theme::on_surface_variant()),
    );
    ui.add_space(8.0);
}

fn install_fonts(ctx: &egui::Context, dyslexic: bool) {
    let mut fonts = egui::FontDefinitions::default();
    fonts.font_data.insert(
        "opendyslexic".to_owned(),
        std::sync::Arc::new(egui::FontData::from_static(include_bytes!(
            "../app/src/main/assets/fonts/OpenDyslexic-Regular.otf"
        ))),
    );
    if dyslexic {
        if let Some(family) = fonts.families.get_mut(&egui::FontFamily::Proportional) {
            family.insert(0, "opendyslexic".to_owned());
        }
    }
    ctx.set_fonts(fonts);
}

fn draw_network_gauge(ui: &mut Ui, width: f32, label: &str, bytes_per_second: f64, color: Color32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, 132.0), Sense::hover());
    ui.painter().rect_filled(
        rect,
        egui::CornerRadius::same(20),
        theme::surface_container(),
    );
    ui.painter().rect_stroke(
        rect,
        egui::CornerRadius::same(20),
        Stroke::new(1.0, theme::outline_variant()),
        egui::StrokeKind::Inside,
    );
    let center = Pos2::new(rect.center().x, rect.center().y + 5.0);
    let radius = (width.min(132.0) * 0.30).clamp(30.0, 47.0);
    for index in 0..12 {
        let angle = -std::f32::consts::FRAC_PI_2 + index as f32 * std::f32::consts::PI / 6.0;
        let direction = Vec2::new(angle.cos(), angle.sin());
        ui.painter().line_segment(
            [
                center + direction * (radius - 6.0),
                center + direction * radius,
            ],
            Stroke::new(1.0, theme::with_alpha(theme::outline(), 90)),
        );
    }
    ui.painter().circle_stroke(
        center,
        radius,
        Stroke::new(3.0, theme::surface_container_highest()),
    );

    let ratio = traffic_ratio(bytes_per_second);
    let sweep = std::f32::consts::TAU * ratio;
    let segments = (48.0 * ratio).ceil() as usize;
    for index in 0..segments {
        let first = -std::f32::consts::FRAC_PI_2 + sweep * index as f32 / (48.0 * ratio).max(1.0);
        let second =
            -std::f32::consts::FRAC_PI_2 + sweep * (index + 1) as f32 / (48.0 * ratio).max(1.0);
        ui.painter().line_segment(
            [
                center + Vec2::new(first.cos(), first.sin()) * radius,
                center + Vec2::new(second.cos(), second.sin()) * radius,
            ],
            Stroke::new(3.0, color),
        );
    }
    let needle_angle = -std::f32::consts::FRAC_PI_2 + sweep;
    let needle = center + Vec2::new(needle_angle.cos(), needle_angle.sin()) * (radius - 8.0);
    ui.painter()
        .line_segment([center, needle], Stroke::new(2.5, color));
    ui.painter().circle_filled(center, 3.0, color);

    ui.painter().text(
        Pos2::new(rect.left() + 12.0, rect.top() + 9.0),
        Align2::LEFT_TOP,
        label,
        FontId::proportional(10.5),
        theme::on_surface_variant(),
    );
    ui.painter().text(
        Pos2::new(rect.center().x, rect.bottom() - 8.0),
        Align2::CENTER_BOTTOM,
        format_rate(bytes_per_second),
        FontId::monospace(11.0),
        color,
    );
}

fn traffic_ratio(bytes_per_second: f64) -> f32 {
    if bytes_per_second <= 0.0 {
        return 0.0;
    }
    (((bytes_per_second + 1.0).log10()) / 10_000_000.0_f64.log10()).clamp(0.0, 1.0) as f32
}

fn format_rate(bytes_per_second: f64) -> String {
    if bytes_per_second >= 1_048_576.0 {
        format!("{:.1} MB/s", bytes_per_second / 1_048_576.0)
    } else if bytes_per_second >= 1024.0 {
        format!("{:.0} KB/s", bytes_per_second / 1024.0)
    } else {
        format!("{:.0} B/s", bytes_per_second)
    }
}

fn fitted_font_size(
    ui: &Ui,
    text: &str,
    max_width: f32,
    start_size: f32,
    min_size: f32,
    family: egui::FontFamily,
) -> f32 {
    let mut size = start_size;
    loop {
        let galley = ui.painter().layout_no_wrap(
            text.to_string(),
            FontId::new(size, family.clone()),
            theme::fg(),
        );
        if galley.size().x <= max_width || size <= min_size {
            return size;
        }
        size -= 1.0;
    }
}

fn catmull_rom(p0: f32, p1: f32, p2: f32, p3: f32, t: f32) -> f32 {
    let t2 = t * t;
    let t3 = t2 * t;
    0.5 * ((2.0 * p1)
        + (-p0 + p2) * t
        + (2.0 * p0 - 5.0 * p1 + 4.0 * p2 - p3) * t2
        + (-p0 + 3.0 * p1 - 3.0 * p2 + p3) * t3)
}

fn resource_card(ui: &mut Ui, width: f32, title: &str, value: &str, color: Color32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, 68.0), Sense::hover());
    ui.painter().rect_filled(
        rect,
        egui::CornerRadius::same(20),
        theme::surface_container(),
    );
    ui.painter().rect_stroke(
        rect,
        egui::CornerRadius::same(20),
        Stroke::new(1.0, theme::outline_variant()),
        egui::StrokeKind::Inside,
    );
    ui.painter().text(
        Pos2::new(rect.left() + 12.0, rect.top() + 9.0),
        Align2::LEFT_TOP,
        title,
        FontId::proportional(11.0),
        theme::on_surface_variant(),
    );
    let available = (width - 20.0).max(24.0);
    let mut value_size = 19.0;
    let galley = loop {
        let galley =
            ui.painter()
                .layout_no_wrap(value.to_string(), FontId::proportional(value_size), color);
        if galley.size().x <= available || value_size <= 11.0 {
            break galley;
        }
        value_size -= 1.0;
    };
    ui.painter().galley(
        Pos2::new(rect.left() + 10.0, rect.bottom() - 10.0 - galley.size().y),
        galley,
        color,
    );
}

fn draw_resource_chart(
    ui: &mut Ui,
    history: &[ResourcePoint],
    get: impl Fn(&ResourcePoint) -> f32,
    max: f32,
    color: Color32,
    label: &str,
    format_value: impl Fn(f32) -> String,
    current: f32,
) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 92.0), Sense::hover());
    ui.painter().rect_filled(
        rect,
        egui::CornerRadius::same(16),
        theme::surface_container_low(),
    );
    ui.painter().rect_stroke(
        rect,
        egui::CornerRadius::same(16),
        Stroke::new(1.0, theme::outline_variant()),
        egui::StrokeKind::Inside,
    );
    let plot = rect.shrink2(Vec2::new(10.0, 12.0));
    for line in 0..=4 {
        let y = plot.top() + plot.height() * line as f32 / 4.0;
        ui.painter().line_segment(
            [Pos2::new(plot.left(), y), Pos2::new(plot.right(), y)],
            Stroke::new(1.0, theme::with_alpha(theme::outline_variant(), 110)),
        );
    }
    if history.len() >= 2 {
        let values: Vec<f32> = history.iter().map(|point| get(point)).collect();
        let count = values.len();
        let mut points = Vec::with_capacity(count * 4);
        for index in 0..count - 1 {
            let p0 = values[index.saturating_sub(1)];
            let p1 = values[index];
            let p2 = values[index + 1];
            let p3 = values[(index + 2).min(count - 1)];
            for step in 0..4 {
                let t = step as f32 / 4.0;
                let value = catmull_rom(p0, p1, p2, p3, t);
                let x = plot.left() + (index as f32 + t) / (count - 1) as f32 * plot.width();
                let ratio = (value / max.max(0.0001)).clamp(0.0, 1.0);
                points.push(Pos2::new(x, plot.bottom() - ratio * plot.height()));
            }
        }
        let last = values[count - 1];
        let ratio = (last / max.max(0.0001)).clamp(0.0, 1.0);
        points.push(Pos2::new(
            plot.right(),
            plot.bottom() - ratio * plot.height(),
        ));
        ui.painter()
            .add(egui::Shape::line(points, Stroke::new(2.0, color)));
    }
    ui.painter().text(
        Pos2::new(plot.left(), plot.top() - 1.0),
        Align2::LEFT_BOTTOM,
        label,
        FontId::proportional(10.5),
        theme::on_surface_variant(),
    );
    ui.painter().text(
        Pos2::new(plot.right(), plot.top() - 1.0),
        Align2::RIGHT_BOTTOM,
        format_value(current),
        FontId::monospace(11.0),
        color,
    );
}

fn format_bytes(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = KB * 1024.0;
    const GB: f64 = MB * 1024.0;
    let value = bytes as f64;
    if value >= GB {
        format!("{:.1} GB", value / GB)
    } else if value >= MB {
        format!("{:.0} MB", value / MB)
    } else if value >= KB {
        format!("{:.0} KB", value / KB)
    } else {
        format!("{bytes} B")
    }
}

fn format_duration(ms: u64) -> String {
    let seconds = ms / 1000;
    let minutes = seconds / 60;
    let hours = minutes / 60;
    if hours > 0 {
        format!("{}h {}m", hours, minutes % 60)
    } else if minutes > 0 {
        format!("{}m", minutes)
    } else {
        format!("{}s", seconds)
    }
}

fn thermal_label(status: i32) -> &'static str {
    match status {
        0 => "nessuna",
        1 => "lieve",
        2 => "moderata",
        3 => "grave",
        4 => "critica",
        5 => "emergenza",
        6 => "spegnimento",
        _ => "n/d",
    }
}

fn audio_palette() -> [Color32; 6] {
    if theme::is_ink() {
        [
            Color32::from_rgb(244, 241, 233),
            Color32::from_rgb(229, 225, 216),
            Color32::from_rgb(214, 210, 201),
            Color32::from_rgb(199, 195, 186),
            Color32::from_rgb(184, 180, 171),
            Color32::from_rgb(169, 165, 156),
        ]
    } else {
        [
            Color32::from_rgb(38, 68, 98),
            Color32::from_rgb(30, 80, 60),
            Color32::from_rgb(96, 58, 30),
            Color32::from_rgb(88, 36, 52),
            Color32::from_rgb(58, 44, 96),
            Color32::from_rgb(40, 74, 78),
        ]
    }
}

fn postit_palette(index: u8) -> (Color32, Color32, Color32) {
    let palette_index = index.min(3);
    if theme::is_ink() {
        let backgrounds = [
            Color32::from_rgb(245, 242, 233),
            Color32::from_rgb(224, 220, 210),
            Color32::from_rgb(205, 202, 194),
            Color32::from_rgb(186, 184, 177),
        ];
        let lines = [
            Color32::from_rgba_unmultiplied(150, 145, 132, 140),
            Color32::from_rgba_unmultiplied(132, 127, 114, 140),
            Color32::from_rgba_unmultiplied(112, 108, 98, 145),
            Color32::from_rgba_unmultiplied(92, 89, 81, 150),
        ];
        return (
            backgrounds[palette_index as usize],
            Color32::from_rgb(32, 31, 27),
            lines[palette_index as usize],
        );
    }
    let (bg, ink, line) = match palette_index {
        0 => (
            Color32::from_rgb(247, 227, 120),
            Color32::from_rgb(50, 44, 16),
            Color32::from_rgba_unmultiplied(168, 146, 52, 70),
        ),
        1 => (
            Color32::from_rgb(190, 224, 170),
            Color32::from_rgb(28, 54, 30),
            Color32::from_rgba_unmultiplied(90, 140, 80, 70),
        ),
        2 => (
            Color32::from_rgb(176, 212, 238),
            Color32::from_rgb(24, 46, 68),
            Color32::from_rgba_unmultiplied(80, 130, 170, 70),
        ),
        _ => (
            Color32::from_rgb(240, 196, 206),
            Color32::from_rgb(64, 28, 40),
            Color32::from_rgba_unmultiplied(170, 100, 120, 70),
        ),
    };
    (bg, ink, line)
}

fn postit_color_picker(ui: &mut Ui, current: u8) -> Option<u8> {
    let mut chosen = None;
    ui.horizontal(|ui| {
        ui.label("Colore");
        for index in 0..4u8 {
            let (background, _, _) = postit_palette(index);
            let (rect, response) = ui.allocate_exact_size(Vec2::splat(28.0), Sense::click());
            ui.painter()
                .rect_filled(rect, egui::CornerRadius::same(12), background);
            let selected = current.min(3) == index;
            ui.painter().rect_stroke(
                rect,
                egui::CornerRadius::same(12),
                Stroke::new(
                    if selected { 3.0 } else { 1.0 },
                    if selected {
                        theme::primary()
                    } else {
                        theme::outline_variant()
                    },
                ),
                egui::StrokeKind::Inside,
            );
            if response.clicked() {
                chosen = Some(index);
            }
        }
    });
    chosen
}

fn color_from_u32(rgb: u32) -> Color32 {
    Color32::from_rgb(
        ((rgb >> 16) & 0xFF) as u8,
        ((rgb >> 8) & 0xFF) as u8,
        (rgb & 0xFF) as u8,
    )
}

fn rgb_from_color(color: Color32) -> u32 {
    ((color.r() as u32) << 16) | ((color.g() as u32) << 8) | color.b() as u32
}

fn apply_shade(color: Color32, shade: f32) -> Color32 {
    let amount = shade.clamp(-0.8, 0.8);
    let adjust = |channel: u8| -> u8 {
        let value = channel as f32 / 255.0;
        let result = if amount >= 0.0 {
            value + (1.0 - value) * amount
        } else {
            value * (1.0 + amount)
        };
        (result * 255.0).round().clamp(0.0, 255.0) as u8
    };
    Color32::from_rgb(adjust(color.r()), adjust(color.g()), adjust(color.b()))
}

fn valid_audio_name(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 128
        && value.ends_with(".m4a")
        && !value.contains('/')
        && !value.contains('\\')
        && !value.chars().any(|character| character.is_control())
}

fn sort_written_notes(notes: &mut Vec<WrittenNote>) {
    notes.sort_by(|a, b| b.favorite.cmp(&a.favorite).then_with(|| b.id.cmp(&a.id)));
}

fn audio_note_created_ms(name: &str) -> u64 {
    name.strip_prefix("audio_")
        .and_then(|rest| rest.strip_suffix(".m4a"))
        .and_then(|digits| digits.parse::<u64>().ok())
        .unwrap_or(0)
}

fn sort_audio_notes(notes: &mut Vec<AudioNote>, favorites: &HashSet<String>) {
    notes.sort_by(|a, b| {
        let a_favorite = favorites.contains(&a.name);
        let b_favorite = favorites.contains(&b.name);
        b_favorite
            .cmp(&a_favorite)
            .then_with(|| audio_note_created_ms(&b.name).cmp(&audio_note_created_ms(&a.name)))
    });
}

fn valid_package(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 255
        && !value
            .chars()
            .any(|character| character.is_control() || character.is_whitespace())
}

fn today_label() -> Option<String> {
    bridge::time_string().and_then(|value| {
        value
            .split_once('|')
            .map(|(_, date)| date.replace(' ', "-"))
    })
}

fn parse_hex_color(value: &str) -> Option<Color32> {
    let rgb = u32::from_str_radix(value.trim_start_matches('#'), 16).ok()?;
    Some(Color32::from_rgb(
        ((rgb >> 16) & 0xFF) as u8,
        ((rgb >> 8) & 0xFF) as u8,
        (rgb & 0xFF) as u8,
    ))
}

fn valid_app_name(value: &str) -> Option<String> {
    let name = value.trim();
    let length = name.chars().count();
    if !(1..=40).contains(&length) {
        return None;
    }
    if name
        .chars()
        .any(|character| character.is_control() || is_bidi_control(character))
    {
        return None;
    }
    Some(name.to_string())
}

fn valid_folder_name(value: &str) -> Option<String> {
    let name = value.trim();
    let length = name.chars().count();
    if !(1..=32).contains(&length) {
        return None;
    }
    if name
        .chars()
        .any(|character| character.is_control() || is_bidi_control(character))
    {
        return None;
    }
    Some(name.to_string())
}

fn is_bidi_control(character: char) -> bool {
    matches!(
        character as u32,
        0x200E | 0x200F | 0x202A..=0x202E | 0x2066..=0x2069
    )
}

fn parse_insets(value: &str) -> Option<(f32, f32)> {
    let values: Vec<f32> = value
        .split(',')
        .filter_map(|part| part.trim().parse::<f32>().ok())
        .collect();
    if values.len() == 4 {
        Some((values[1], values[3]))
    } else {
        None
    }
}

fn decode_image(bytes: &[u8]) -> Option<(u32, u32, Vec<u8>)> {
    let image = image::load_from_memory(bytes).ok()?;
    let rgba = image.to_rgba8();
    let (width, height) = rgba.dimensions();
    let mut pixels = rgba.into_raw();
    if theme::is_ink() {
        for pixel in pixels.chunks_exact_mut(4) {
            let luminance =
                (0.299 * pixel[0] as f32 + 0.587 * pixel[1] as f32 + 0.114 * pixel[2] as f32)
                    / 255.0;
            let dark = (40.0_f32, 38.0_f32, 33.0_f32);
            let light = (232.0_f32, 227.0_f32, 214.0_f32);
            pixel[0] = (dark.0 + (light.0 - dark.0) * luminance) as u8;
            pixel[1] = (dark.1 + (light.1 - dark.1) * luminance) as u8;
            pixel[2] = (dark.2 + (light.2 - dark.2) * luminance) as u8;
        }
    }
    Some((width, height, pixels))
}

fn paper_hash(mut value: u32) -> u32 {
    value ^= value >> 16;
    value = value.wrapping_mul(0x7FEB_352D);
    value ^= value >> 15;
    value = value.wrapping_mul(0x846C_A68B);
    value ^= value >> 16;
    value
}

fn paint_gear(painter: &egui::Painter, center: Pos2, radius: f32, color: Color32) {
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
            Stroke::new(0.0, Color32::TRANSPARENT),
        ));
    }

    painter.circle_filled(center, radius * 0.62, color);
    painter.circle_filled(center, radius * 0.28, theme::secondary_container());
}

fn paint_gradient(painter: &egui::Painter, rect: Rect, top: Color32, bottom: Color32) {
    let mut mesh = egui::Mesh::default();
    mesh.colored_vertex(rect.left_top(), top);
    mesh.colored_vertex(rect.right_top(), top);
    mesh.colored_vertex(rect.left_bottom(), bottom);
    mesh.colored_vertex(rect.right_bottom(), bottom);
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(1, 3, 2);
    painter.add(egui::Shape::mesh(mesh));
}
