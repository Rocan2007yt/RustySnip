//! Aplicación principal: máquina de estados, bandeja/atajo, ajustes y
//! overlay de selección (un viewport eframe por monitor).
//!
//! Flujo crítico (spec §3.2): **se congela la pantalla ANTES de mostrar el
//! overlay**. `freeze()` captura todos los monitores con xcap y solo después
//! `ui()` crea los viewports de selección, así el overlay nunca sale en la
//! imagen y los menús desplegables quedan en la foto.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use egui::{Align2, Color32, CornerRadius, CursorIcon, FontId, Key, Pos2, Rect, Stroke, Ui, Vec2};
use global_hotkey::{GlobalHotKeyEvent, HotKeyState};
use image::RgbaImage;
use tray_icon::{MouseButton, TrayIconEvent, menu::MenuEvent};

use crate::annotations::{Annotation, ShapeKind, rasterize};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};

use crate::capture::{
    MonitorCapture, RecordingSettings, RegionRecorder, RegionRequest, WindowInfo,
    capture_all_monitors, gif::export_gif, list_windows, window_at,
};
use crate::clipboard;
use crate::config::Config;
use crate::editor::{ActiveDraw, EMOJI_PRESETS, EditorState, Tool};
use crate::geometry::{LogicalPoint, PhysicalPoint, PhysicalRect};
use crate::hotkeys::{CaptureHotkey, format_hotkey, parse_hotkey};
use crate::i18n::{Language, Strings, strings};
use crate::image_ops::{compose_virtual, crop_freeform, crop_virtual, polygon_bounding_box};
use crate::ocr::{OcrError, OcrResultData};
use crate::overlay::{
    CaptureMode, ConfirmedSelection, SelectionSession, is_usable_rect, physical_polygon_from_local,
    physical_rect_from_local, rgb_to_hsl, square_end,
};
use crate::platform;
use crate::storage::{
    DateTimeParts, RecentEntry, RecentHistoryFile, resolve_image_dir, resolve_video_dir, save_png,
    unique_media_path,
};
use crate::tray::{
    MENU_CAPTURE, MENU_OCR, MENU_QUIT, MENU_RECENT, MENU_RECORD, MENU_SETTINGS, Tray, build_tray,
};

const ACCENT: Color32 = Color32::from_rgb(255, 138, 0);
const SETTINGS_SIZE: Vec2 = Vec2::new(470.0, 440.0);
const COUNTDOWN_SIZE: Vec2 = Vec2::new(300.0, 120.0);

#[derive(Clone, Copy, Debug, PartialEq)]
enum AppState {
    /// Solo bandeja del sistema.
    Idle,
    /// Retraso de 0-5 s antes de congelar (ventana raíz visible con la cuenta).
    Countdown { until: Instant },
    /// La ventana raíz se está ocultando: se espera un instante para que
    /// Windows la retire antes de capturar la foto.
    HideThenCapture { until: Instant },
    /// Overlay visible sobre la pantalla congelada.
    Selecting,
    /// Editor abierto sobre la captura ya copiada/guardada (Hito 2).
    Editing,
    /// El overlay de vídeo se cerró: se espera a que desaparezca antes de
    /// arrancar la captura de la región (Hito 4).
    HideThenRecord { until: Instant },
    /// Grabando una región: solo se ve la barra de control (excluida de la captura).
    Recording,
    /// Vista previa del MP4 recién grabado.
    PreviewVideo,
}

/// Región elegida en el overlay, a la espera de grabar.
struct PendingVideo {
    rect: PhysicalRect,
    monitor: crate::geometry::MonitorInfo,
    monitor_index: usize,
}

/// Sesión de grabación en curso con su estado de control.
struct RecordingSession {
    recorder: RegionRecorder,
    stop_requested_at: Option<Instant>,
    discard_on_finish: bool,
    note: Option<String>,
}

/// Acción que pide la UI del editor y se ejecuta fuera del préstamo del editor.
#[derive(Clone, Copy, PartialEq)]
enum EditorAction {
    None,
    NewCapture,
    Copy,
    Save,
    SaveAs,
    Close,
    OcrToggle,
    OcrCopyAll,
    OcrCopyTable,
    OcrCopySelection,
    OcrRedact,
}

/// Resultado que el overlay deja para procesar al terminar el pase de UI.
enum OverlayOutcome {
    Cancel,
    Confirm(ConfirmedSelection),
    /// Copiar texto (pipeta de color).
    CopyText(String),
}

/// Pantalla congelada + texturas del overlay.
struct FrozenDesktop {
    monitors: Vec<MonitorCapture>,
    virtual_image: RgbaImage,
    virtual_origin: PhysicalPoint,
    windows: Vec<WindowInfo>,
    textures: Vec<egui::TextureHandle>,
}

impl FrozenDesktop {
    fn virtual_bounds(&self) -> PhysicalRect {
        PhysicalRect::new(
            self.virtual_origin.x,
            self.virtual_origin.y,
            self.virtual_image.width(),
            self.virtual_image.height(),
        )
    }
}

struct Session {
    frozen: FrozenDesktop,
    selection: SelectionSession,
}

pub struct RustySnipApp {
    config: Config,
    hotkey: Option<CaptureHotkey>,
    /// Se mantiene vivo sin leerlo: si se suelta, el icono desaparece.
    #[allow(dead_code)]
    tray: Option<Tray>,
    state: AppState,
    settings_open: bool,
    quit_requested: bool,
    /// No esconder una app cuya bandeja no está disponible.
    keep_settings_visible: bool,
    status: String,
    notice: Option<String>,
    hotkey_edit: String,
    ocr_edit: String,
    folder_edit: String,
    session: Option<Session>,
    editor: Option<EditorState>,
    pending_outcome: Option<OverlayOutcome>,
    texture_counter: u64,
    /// El atajo/menú de OCR pidió capturar una zona y reconocerla al confirmar.
    pending_ocr_after_capture: bool,
    ocr_rx: Option<mpsc::Receiver<Result<OcrResultData, OcrError>>>,
    ocr_result: Option<OcrResultData>,
    ocr_revision: Option<u64>,
    ocr_panel_open: bool,
    ocr_selected: HashSet<(usize, usize)>,
    recent_history: RecentHistoryFile,
    recent_thumbs: HashMap<PathBuf, egui::TextureHandle>,
    video_edit: String,
    video_folder_edit: String,
    next_capture_is_video: bool,
    pending_video: Option<PendingVideo>,
    recording: Option<RecordingSession>,
    preview_path: Option<PathBuf>,
    preview_thumb: Option<egui::TextureHandle>,
    preview_gif_rx: Option<mpsc::Receiver<Result<PathBuf, String>>>,
    preview_gif_path: Option<PathBuf>,
    preview_status: String,
    affinity_applied: bool,
}

impl RustySnipApp {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        cc.egui_ctx.set_visuals(egui::Visuals::dark());

        let mut config = Config::load();
        // El registro de Windows manda sobre el interruptor guardado.
        config.capture.auto_start = platform::auto_start_enabled();
        let language = Language::from_code(&config.ui.language);
        let texts = strings(language);

        let mut notice: Option<String> = None;
        let hotkey = match CaptureHotkey::new() {
            Ok(mut manager) => {
                // Atajo de captura y atajo OCR directo (Hito 3).
                match parse_hotkey(&config.hotkeys.capture_image) {
                    Ok(parsed) => {
                        if let Err(e) = manager.register(parsed) {
                            notice = Some(format!("{e}"));
                        }
                    }
                    Err(e) => notice = Some(format!("{e}")),
                }
                match parse_hotkey(&config.hotkeys.ocr_region) {
                    Ok(parsed) => {
                        if let Err(e) = manager.register_ocr(parsed) {
                            let msg = format!("{e}");
                            match &mut notice {
                                Some(existing) => existing.push_str(&format!("\n{msg}")),
                                None => notice = Some(msg),
                            }
                        }
                    }
                    Err(e) => {
                        let msg = format!("{e}");
                        match &mut notice {
                            Some(existing) => existing.push_str(&format!("\n{msg}")),
                            None => notice = Some(msg),
                        }
                    }
                }
                match parse_hotkey(&config.hotkeys.record_video) {
                    Ok(parsed) => {
                        if let Err(e) = manager.register_video(parsed) {
                            let msg = format!("{e}");
                            match &mut notice {
                                Some(existing) => existing.push_str(&format!("\n{msg}")),
                                None => notice = Some(msg),
                            }
                        }
                    }
                    Err(e) => {
                        let msg = format!("{e}");
                        match &mut notice {
                            Some(existing) => existing.push_str(&format!("\n{msg}")),
                            None => notice = Some(msg),
                        }
                    }
                }
                Some(manager)
            }
            Err(e) => {
                notice = Some(format!("{e}"));
                None
            }
        };

        let light_theme = platform::windows_uses_light_theme().unwrap_or(true);
        let tooltip = format!(
            "RustySnip — {}",
            hotkey
                .as_ref()
                .map(|h| h.current_label().to_string())
                .unwrap_or_else(|| config.hotkeys.capture_image.clone())
        );
        let tray = match build_tray(texts, &tooltip, light_theme) {
            Ok(tray) => Some(tray),
            Err(e) => {
                tracing::error!("no se pudo crear la bandeja: {e}");
                notice.get_or_insert_with(|| format!("No se pudo crear el icono de bandeja: {e}"));
                None
            }
        };
        let keep_settings_visible = tray.is_none()
            || (cfg!(target_os = "linux")
                && std::env::var("XDG_SESSION_TYPE")
                    .is_ok_and(|v| v.eq_ignore_ascii_case("wayland")));
        let settings_open = keep_settings_visible || cfg!(target_os = "linux");
        if settings_open {
            cc.egui_ctx
                .send_viewport_cmd(egui::ViewportCommand::Visible(true));
        }
        Self {
            folder_edit: config.storage.image_dir.clone().unwrap_or_default(),
            hotkey_edit: config.hotkeys.capture_image.clone(),
            ocr_edit: config.hotkeys.ocr_region.clone(),
            video_edit: config.hotkeys.record_video.clone(),
            video_folder_edit: config.storage.video_dir.clone().unwrap_or_default(),
            config,
            hotkey,
            tray,
            state: AppState::Idle,
            settings_open,
            quit_requested: false,
            keep_settings_visible,
            status: texts.ready.to_string(),
            notice,
            session: None,
            editor: None,
            pending_outcome: None,
            texture_counter: 0,
            pending_ocr_after_capture: false,
            ocr_rx: None,
            ocr_result: None,
            ocr_revision: None,
            ocr_panel_open: false,
            ocr_selected: HashSet::new(),
            recent_history: RecentHistoryFile::load(),
            recent_thumbs: HashMap::new(),
            next_capture_is_video: false,
            pending_video: None,
            recording: None,
            preview_path: None,
            preview_thumb: None,
            preview_gif_rx: None,
            preview_gif_path: None,
            preview_status: String::new(),
            affinity_applied: false,
        }
    }

    fn texts(&self) -> &'static Strings {
        strings(Language::from_code(&self.config.ui.language))
    }

    // -- Arranque de captura -------------------------------------------------

    /// Se llama desde `logic()` (atajo/bandeja) y vale igual en ambos casos.
    /// Si hay retraso, primero cuenta atrás; la foto se toma siempre después
    /// de ocultar cualquier ventana propia.
    fn begin_capture(&mut self, ctx: &egui::Context) {
        if self.state != AppState::Idle {
            return; // con una selección en curso se ignora (spec §4.4)
        }
        self.settings_open = false;
        ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));

        let delay = u64::from(self.config.capture.delay_seconds.min(5));
        if delay > 0 {
            ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
            ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(COUNTDOWN_SIZE));
            ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
            self.state = AppState::Countdown {
                until: Instant::now() + Duration::from_secs(delay),
            };
        } else {
            self.state = AppState::HideThenCapture {
                until: Instant::now() + Duration::from_millis(70),
            };
        }
    }

    fn open_settings(&mut self, ctx: &egui::Context) {
        self.settings_open = true;
        ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
        ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(SETTINGS_SIZE));
        ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
    }

    fn hide_root(&mut self, ctx: &egui::Context) {
        if self.keep_settings_visible && self.state == AppState::Idle && !self.quit_requested {
            self.open_settings(ctx);
            return;
        }
        self.settings_open = false;
        ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
    }

    /// Congela todos los monitores y pasa a `Selecting`.
    /// OJO: se invoca ANTES de crear los viewports del overlay.
    fn freeze(&mut self, ctx: &egui::Context) {
        let started = Instant::now();
        let monitors = match capture_all_monitors() {
            Ok(monitors) => monitors,
            Err(e) => {
                tracing::error!("falló la captura: {e}");
                self.state = AppState::Idle;
                self.pending_ocr_after_capture = false;
                self.next_capture_is_video = false;
                self.notice = Some(format!("No se pudo capturar la pantalla: {e}"));
                self.open_settings(ctx);
                return;
            }
        };
        let windows = match std::panic::catch_unwind(list_windows) {
            Ok(Ok(windows)) => windows,
            Ok(Err(e)) => {
                tracing::warn!("no se pudieron enumerar las ventanas: {e}");
                Vec::new()
            }
            Err(_) => {
                tracing::warn!(
                    "la enumeración de ventanas falló; siguen disponibles los otros modos"
                );
                Vec::new()
            }
        };
        let (virtual_image, virtual_origin) = compose_virtual(&monitors);

        let mut textures = Vec::with_capacity(monitors.len());
        for (index, monitor) in monitors.iter().enumerate() {
            let color_image = egui::ColorImage::from_rgba_unmultiplied(
                [
                    monitor.image.width() as usize,
                    monitor.image.height() as usize,
                ],
                monitor.image.as_raw(),
            );
            textures.push(ctx.load_texture(
                format!("rustysnip-frozen-{index}-{}", self.texture_counter),
                color_image,
                egui::TextureOptions::LINEAR,
            ));
        }
        self.texture_counter = self.texture_counter.saturating_add(1);

        self.session = Some(Session {
            frozen: FrozenDesktop {
                monitors,
                virtual_image,
                virtual_origin,
                windows,
                textures,
            },
            selection: SelectionSession::new(CaptureMode::from_config(&self.config)),
        });
        self.state = AppState::Selecting;
        tracing::info!(
            "pantalla congelada en {:?} ({} monitores)",
            started.elapsed(),
            self.session.as_ref().map_or(0, |s| s.frozen.monitors.len())
        );
    }

    // -- Eventos externos (bandeja / atajo global) --------------------------

    fn poll_events(&mut self, ctx: &egui::Context) {
        // Atajos globales de captura y de OCR directo.
        let active_id = self.hotkey.as_ref().and_then(CaptureHotkey::active_id);
        let ocr_id = self.hotkey.as_ref().and_then(CaptureHotkey::ocr_id);
        let video_id = self.hotkey.as_ref().and_then(CaptureHotkey::video_id);
        while let Ok(event) = GlobalHotKeyEvent::receiver().try_recv() {
            if event.state != HotKeyState::Pressed {
                continue;
            }
            if Some(event.id) == active_id {
                self.begin_capture(ctx);
            } else if Some(event.id) == ocr_id && self.state == AppState::Idle {
                self.pending_ocr_after_capture = true;
                self.begin_capture(ctx);
            } else if Some(event.id) == video_id && self.state == AppState::Idle {
                self.next_capture_is_video = true;
                self.begin_capture(ctx);
            }
        }

        // Menú de la bandeja.
        while let Ok(event) = MenuEvent::receiver().try_recv() {
            match event.id.0.as_str() {
                MENU_CAPTURE => self.begin_capture(ctx),
                MENU_RECORD => {
                    if self.state == AppState::Idle {
                        self.next_capture_is_video = true;
                        self.begin_capture(ctx);
                    }
                }
                MENU_OCR => {
                    if self.state == AppState::Idle {
                        self.pending_ocr_after_capture = true;
                        self.begin_capture(ctx);
                    }
                }
                MENU_RECENT => {
                    if self.state == AppState::Idle {
                        self.open_settings(ctx);
                    }
                }
                MENU_SETTINGS => {
                    if self.state == AppState::Idle {
                        self.open_settings(ctx);
                    }
                }
                MENU_QUIT => self.quit_requested = true,
                _ => {}
            }
        }

        // Clic en el icono: captura; doble clic: ajustes.
        while let Ok(event) = TrayIconEvent::receiver().try_recv() {
            match event {
                TrayIconEvent::Click {
                    button: MouseButton::Left,
                    ..
                } => self.begin_capture(ctx),
                TrayIconEvent::DoubleClick { .. } if self.state == AppState::Idle => {
                    self.open_settings(ctx);
                }
                _ => {}
            }
        }
    }

    /// Lanza el reconocimiento en un hilo trabajador (el resultado llega
    /// por `ocr_rx` y lo recoge `poll_ocr` en `logic()`).
    fn invalidate_stale_ocr(&mut self) {
        if self.ocr_revision.is_some()
            && self.ocr_revision != self.editor.as_ref().map(EditorState::revision)
        {
            self.ocr_result = None;
            self.ocr_rx = None;
            self.ocr_selected.clear();
            self.ocr_revision = None;
            self.ocr_panel_open = false;
        }
    }

    fn start_ocr_job(&mut self, image: RgbaImage) {
        self.ocr_revision = self.editor.as_ref().map(EditorState::revision);
        let (tx, rx) = mpsc::channel();
        self.ocr_rx = Some(rx);
        let spawned = std::thread::Builder::new()
            .name("rustysnip-ocr".to_string())
            .spawn(move || {
                let _ = tx.send(crate::ocr::recognize(&image));
            });
        if let Err(error) = spawned {
            self.ocr_rx = None;
            self.notice = Some(format!("No se pudo iniciar el OCR: {error}"));
        }
    }

    fn poll_ocr(&mut self) {
        self.invalidate_stale_ocr();
        let Some(rx) = &self.ocr_rx else {
            return;
        };
        match rx.try_recv() {
            Ok(Ok(data)) => {
                self.ocr_result = Some(data);
                self.ocr_selected.clear();
                self.ocr_rx = None;
            }
            Ok(Err(error)) => {
                self.ocr_rx = None;
                let message = match error {
                    OcrError::NoLanguagePack => self.texts().ocr_no_language.to_string(),
                    OcrError::Backend(detail) => format!("OCR: {detail}"),
                };
                self.notice = Some(message.clone());
                if let Some(editor) = &mut self.editor {
                    editor.status = message;
                }
            }
            Err(mpsc::TryRecvError::Disconnected) => self.ocr_rx = None,
            Err(mpsc::TryRecvError::Empty) => {}
        }
    }

    /// Arranca la grabación de la región elegida en el overlay.
    fn start_recording(&mut self, ctx: &egui::Context) {
        let Some(pending) = self.pending_video.take() else {
            self.state = AppState::Idle;
            return;
        };
        let dir = resolve_video_dir(&self.config);
        let path = unique_media_path(&dir, local_now(), "mp4");
        let request = RegionRequest {
            rect: pending.rect,
            monitor: pending.monitor,
            monitor_index: pending.monitor_index,
            settings: RecordingSettings {
                fps: self.config.video.fps,
                microphone: self.config.video.microphone,
                system_audio: self.config.video.system_audio,
                include_cursor: self.config.capture.include_cursor,
            },
            output_path: path,
        };
        match RegionRecorder::start(request) {
            Ok(recorder) => {
                self.recording = Some(RecordingSession {
                    recorder,
                    stop_requested_at: None,
                    discard_on_finish: false,
                    note: None,
                });
                self.state = AppState::Recording;
                ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
                ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(Vec2::new(560.0, 170.0)));
                ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
                tracing::info!("grabación iniciada");
            }
            Err(e) => {
                self.state = AppState::Idle;
                self.notice = Some(format!("No se pudo iniciar la grabación: {e}"));
                self.open_settings(ctx);
            }
        }
    }

    fn poll_recording(&mut self, ctx: &egui::Context) {
        // Avisos de audio (dispositivos no disponibles, etc.).
        let mut audio_notes: Vec<String> = Vec::new();
        if let Some(rec) = &self.recording {
            while let Ok(msg) = rec.recorder.audio_status_rx.try_recv() {
                audio_notes.push(msg);
            }
        }
        if !audio_notes.is_empty()
            && let Some(rec) = &mut self.recording
        {
            rec.note = Some(audio_notes.join(" · "));
        }

        let finished = self
            .recording
            .as_ref()
            .is_some_and(|rec| rec.recorder.is_finished());
        let force = self.recording.as_ref().is_some_and(|rec| {
            rec.stop_requested_at
                .is_some_and(|at| at.elapsed() > Duration::from_millis(1500))
                && !rec.recorder.is_finished()
        });
        if force && let Some(rec) = &self.recording {
            // Sin frames nuevos no hay forma de procesar el Stop en el
            // handler: se finaliza el encoder desde aquí como último recurso.
            rec.recorder.force_finish();
        }
        // Windows WGC force_finish closes its encoder but capture_control.stop
        // is performed by wait(). Unix signals a worker that reports completion
        // itself; do not join the worker while it is still stopping.
        if !finished && !(cfg!(windows) && force) {
            return;
        }

        let Some(rec) = self.recording.take() else {
            return;
        };
        let discard = rec.discard_on_finish;
        let path = rec.recorder.path.clone();
        match rec.recorder.wait() {
            Ok(()) if discard => {
                let _ = std::fs::remove_file(&path);
                let _ = std::fs::remove_file(path.with_extension("thumb.png"));
                self.state = AppState::Idle;
                self.hide_root(ctx);
                self.status = self.texts().cancelled.to_string();
            }
            Ok(()) => self.open_preview(ctx, path),
            Err(e) => {
                self.state = AppState::Idle;
                self.notice = Some(format!("La grabación terminó con error: {e}"));
                self.open_settings(ctx);
            }
        }
    }

    fn open_preview(&mut self, ctx: &egui::Context, path: PathBuf) {
        self.preview_path = Some(path.clone());
        self.preview_thumb = None;
        self.preview_gif_rx = None;
        self.preview_gif_path = None;
        self.preview_status = String::new();
        self.state = AppState::PreviewVideo;
        // Miniatura: la guarda el handler con el primer frame.
        let thumb_path = path.with_extension("thumb.png");
        if thumb_path.exists()
            && let Ok(dynamic) = image::open(&thumb_path)
        {
            let rgba = dynamic.thumbnail(640, 360).to_rgba8();
            let name = format!("rustysnip-preview-{}", self.texture_counter);
            self.texture_counter = self.texture_counter.saturating_add(1);
            self.preview_thumb = Some(ctx.load_texture(
                name,
                egui::ColorImage::from_rgba_unmultiplied(
                    [rgba.width() as usize, rgba.height() as usize],
                    rgba.as_raw(),
                ),
                egui::TextureOptions::LINEAR,
            ));
        }
        ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
        ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(Vec2::new(720.0, 580.0)));
        ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
    }

    fn close_preview(&mut self, ctx: &egui::Context) {
        self.preview_path = None;
        self.preview_thumb = None;
        self.preview_gif_rx = None;
        self.preview_gif_path = None;
        self.preview_status = String::new();
        self.state = AppState::Idle;
        self.hide_root(ctx);
        self.status = self.texts().ready.to_string();
    }

    fn poll_gif(&mut self) {
        let Some(rx) = &self.preview_gif_rx else {
            return;
        };
        match rx.try_recv() {
            Ok(Ok(path)) => {
                self.preview_status = format!("GIF: {}", path.display());
                self.preview_gif_path = Some(path);
                self.preview_gif_rx = None;
            }
            Ok(Err(e)) => {
                self.preview_status = format!("GIF: {e}");
                self.preview_gif_rx = None;
            }
            Err(mpsc::TryRecvError::Disconnected) => self.preview_gif_rx = None,
            Err(mpsc::TryRecvError::Empty) => {}
        }
    }

    fn update_timers(&mut self, ctx: &egui::Context) {
        match self.state {
            AppState::Countdown { until } if Instant::now() >= until => {
                self.hide_root(ctx);
                self.state = AppState::HideThenCapture {
                    until: Instant::now() + Duration::from_millis(70),
                };
            }
            AppState::HideThenCapture { until } if Instant::now() >= until => {
                self.freeze(ctx);
            }
            AppState::HideThenRecord { until } if Instant::now() >= until => {
                self.start_recording(ctx);
            }
            _ => {}
        }
    }

    // -- Confirmar / cancelar ------------------------------------------------

    fn handle_outcome(&mut self, ctx: &egui::Context, outcome: OverlayOutcome) {
        let Some(session) = self.session.take() else {
            self.pending_ocr_after_capture = false;
            self.next_capture_is_video = false;
            self.state = AppState::Idle;
            return;
        };
        self.state = AppState::Idle;
        let is_video = self.next_capture_is_video;
        self.next_capture_is_video = false;
        match outcome {
            OverlayOutcome::Cancel => {
                self.pending_ocr_after_capture = false;
                // Sin archivos ni portapapeles: la única salida que escribe
                // está tras confirmar, más abajo.
                self.status = self.texts().cancelled.to_string();
            }
            OverlayOutcome::CopyText(text) => {
                self.pending_ocr_after_capture = false;
                let english = Language::from_code(&self.config.ui.language) == Language::En;
                match clipboard::copy_text(&text) {
                    Ok(()) => {
                        self.status = if english {
                            format!("Copied: {text}")
                        } else {
                            format!("Copiado: {text}")
                        };
                    }
                    Err(e) => {
                        self.notice = Some(format!("{e}"));
                        self.open_settings(ctx);
                    }
                }
            }
            OverlayOutcome::Confirm(selection) => {
                if is_video {
                    self.pending_ocr_after_capture = false;
                    // Grabación de región (Hito 4): se espera a que el overlay
                    // desaparezca antes de arrancar la captura.
                    let target = match &selection {
                        ConfirmedSelection::Rect(rect) => *rect,
                        ConfirmedSelection::Polygon(points) => {
                            polygon_bounding_box(points).unwrap_or(PhysicalRect::new(0, 0, 2, 2))
                        }
                        ConfirmedSelection::Marked { rect, .. } => *rect,
                    };
                    let mut best: Option<(usize, &MonitorCapture, u64)> = None;
                    for (i, monitor) in session.frozen.monitors.iter().enumerate() {
                        let area = target
                            .intersection(&monitor.info.bounds)
                            .map_or(0, |r| u64::from(r.width) * u64::from(r.height));
                        if best
                            .as_ref()
                            .is_none_or(|(_, _, best_area)| area > *best_area)
                        {
                            best = Some((i, monitor, area));
                        }
                    }
                    match best {
                        Some((index, monitor, _)) => {
                            self.pending_video = Some(PendingVideo {
                                rect: target,
                                monitor: monitor.info.clone(),
                                monitor_index: index,
                            });
                            self.state = AppState::HideThenRecord {
                                until: Instant::now() + Duration::from_millis(180),
                            };
                        }
                        None => {
                            self.pending_ocr_after_capture = false;
                            self.notice = Some(self.texts().cancelled.to_string());
                            self.open_settings(ctx);
                        }
                    }
                } else {
                    let image = match &selection {
                        ConfirmedSelection::Rect(rect) => Some(crop_virtual(
                            &session.frozen.virtual_image,
                            session.frozen.virtual_origin,
                            *rect,
                        )),
                        ConfirmedSelection::Polygon(points) => crop_freeform(
                            &session.frozen.virtual_image,
                            session.frozen.virtual_origin,
                            points,
                        ),
                        ConfirmedSelection::Marked { rect, strokes } => {
                            // Marcado rápido: se queman los trazos sobre el recorte.
                            let cropped = crop_virtual(
                                &session.frozen.virtual_image,
                                session.frozen.virtual_origin,
                                *rect,
                            );
                            let annotations: Vec<Annotation> = strokes
                                .iter()
                                .map(|stroke| Annotation::Stroke {
                                    points: stroke
                                        .iter()
                                        .map(|p| PhysicalPoint::new(p.x - rect.x, p.y - rect.y))
                                        .collect(),
                                    color: [255, 120, 0, 255],
                                    width: 5.0,
                                })
                                .collect();
                            Some(rasterize(&cropped, &annotations))
                        }
                    };
                    match image {
                        Some(image) => self.finish_capture(ctx, image),
                        None => {
                            self.pending_ocr_after_capture = false;
                            self.notice = Some(self.texts().cancelled.to_string());
                            self.open_settings(ctx);
                        }
                    }
                }
            }
        }
        if self.keep_settings_visible && self.state == AppState::Idle {
            self.open_settings(ctx);
        }
    }

    fn finish_capture(&mut self, ctx: &egui::Context, image: RgbaImage) {
        let english = Language::from_code(&self.config.ui.language) == Language::En;
        let dynamic = image::DynamicImage::ImageRgba8(image);
        // Si hay editor (o vino de OCR directo), la captura original se
        // conserva para anotarla/reconocerla; copiar/guardar usan la misma foto.
        let want_editor = self.config.capture.open_editor || self.pending_ocr_after_capture;
        let editor_image: Option<RgbaImage> = if want_editor {
            dynamic.as_rgba8().cloned()
        } else {
            None
        };
        let mut saved_path: Option<std::path::PathBuf> = None;
        let mut notes: Vec<String> = Vec::new();
        let mut errors: Vec<String> = Vec::new();

        if self.config.capture.copy_to_clipboard {
            match dynamic.as_rgba8() {
                Some(rgba) => match clipboard::copy_image(rgba) {
                    Ok(()) => notes.push(if english {
                        "Copied to clipboard".to_string()
                    } else {
                        "Copiado al portapapeles".to_string()
                    }),
                    Err(e) => errors.push(format!("{e}")),
                },
                None => errors.push(
                    if english {
                        "The image is not in RGBA format"
                    } else {
                        "La imagen no está en formato RGBA"
                    }
                    .to_string(),
                ),
            }
        }

        if self.config.capture.auto_save {
            let dir = resolve_image_dir(&self.config);
            match save_png(&dynamic, &dir, local_now()) {
                Ok(path) => {
                    notes.push(format!(
                        "{}: {}",
                        if english { "Saved" } else { "Guardado" },
                        path.display()
                    ));
                    saved_path = Some(path);
                }
                Err(e) => errors.push(format!("{e}")),
            }
        }

        // Historial opcional de recientes (Hito 3).
        if self.config.capture.recent_history {
            let entry_path = saved_path.clone().or_else(|| {
                let dir = RecentHistoryFile::history_dir();
                save_png(&dynamic, &dir, local_now()).ok()
            });
            if let Some(path) = entry_path {
                let now = local_now();
                self.recent_history.push(RecentEntry {
                    timestamp: format!(
                        "{:04}-{:02}-{:02} {:02}:{:02}:{:02}",
                        now.year, now.month, now.day, now.hour, now.minute, now.second
                    ),
                    path: path.to_string_lossy().into_owned(),
                    width: dynamic.width(),
                    height: dynamic.height(),
                });
                if let Err(e) = self.recent_history.save() {
                    tracing::warn!("no se pudo guardar el historial: {e}");
                }
            }
        }

        self.status = if notes.is_empty() {
            self.texts().ready.to_string()
        } else {
            notes.join(" · ")
        };
        if errors.is_empty() {
            self.notice = None;
        } else {
            self.notice = Some(errors.join("\n"));
            tracing::warn!(
                "errores al terminar la captura: {}",
                self.notice.as_deref().unwrap_or_default()
            );
        }

        if let Some(editor_image) = editor_image {
            // Abrir el editor (Hito 2) con la foto ya copiada/guardada.
            // "Guardar" desde el editor sobrescribirá el archivo automático.
            let ocr_image = editor_image.clone();
            let mut editor = EditorState::new(editor_image);
            editor.last_saved_path = saved_path;
            editor.status = self.status.clone();
            self.editor = Some(editor);
            self.state = AppState::Editing;
            self.settings_open = false;
            self.ocr_result = None;
            self.ocr_selected.clear();
            self.ocr_rx = None;
            self.ocr_panel_open = false;
            ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
            ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(Vec2::new(1180.0, 800.0)));
            ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
            if self.pending_ocr_after_capture {
                // OCR directo de una zona: reconocer al abrir el editor.
                self.pending_ocr_after_capture = false;
                self.ocr_panel_open = true;
                self.start_ocr_job(ocr_image);
            }
        } else if !errors.is_empty() {
            self.open_settings(ctx);
        }
    }
}

fn local_now() -> DateTimeParts {
    platform::local_now_parts()
}

impl eframe::App for RustySnipApp {
    /// Trabajo en segundo plano: con la raíz oculta eframe no hace pases de
    /// UI, pero sí llama a `logic()` cuando pedimos repintados (abajo).
    /// Aquí se polleaan bandeja/atajo y avanzan los temporizadores.
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        crate::tray::poll_events();
        self.poll_events(ctx);
        self.poll_ocr();
        self.poll_recording(ctx);
        self.poll_gif();
        self.update_timers(ctx);
        if self.quit_requested {
            if let Some(rec) = &mut self.recording {
                rec.recorder.request_stop();
                rec.stop_requested_at.get_or_insert_with(Instant::now);
            } else {
                clipboard::release();
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
        }
        // Cadencia de sondeo: en reposo son ~10 despertares/s sin apenas CPU;
        // seleccionando, más fluido para que el overlay responda.
        let interval = if self.state == AppState::Selecting {
            Duration::from_millis(16)
        } else {
            Duration::from_millis(100)
        };
        ctx.request_repaint_after(interval);
    }

    fn ui(&mut self, ui: &mut Ui, frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        // Sin esto, eframe 0.38 no pintaría los viewports hijos del overlay
        // mientras la raíz está oculta en la bandeja.
        ctx.send_viewport_cmd(egui::ViewportCommand::RequestPaintWhileHidden);
        ctx.request_repaint_after(Duration::from_millis(16));

        // La barra de grabación no debe salir en el vídeo: se excluye la
        // ventana raíz de la captura mientras dura la grabación/preview.
        if self.state == AppState::Recording
            && !self.affinity_applied
            && let Some(hwnd) = root_hwnd(frame)
        {
            platform::set_exclude_from_capture(hwnd, true);
            self.affinity_applied = true;
        }
        if self.affinity_applied
            && !matches!(self.state, AppState::Recording | AppState::PreviewVideo)
            && let Some(hwnd) = root_hwnd(frame)
        {
            platform::set_exclude_from_capture(hwnd, false);
            self.affinity_applied = false;
        }

        // El cierre explícito debe pasar incluso desde Ajustes o el editor.
        if self.quit_requested && self.recording.is_none() {
            return;
        }
        if self.keep_settings_visible
            && self.state == AppState::Idle
            && ctx.input(|i| i.viewport().close_requested())
        {
            clipboard::release();
            self.quit_requested = true;
            return;
        }
        // Cerrar ajustes/editor/preview = volver a la bandeja, no salir.
        // Cerrar durante una grabación = detenerla conservando el archivo.
        if (self.settings_open
            || self.state == AppState::Editing
            || self.state == AppState::Recording
            || self.state == AppState::PreviewVideo
            || matches!(self.state, AppState::Countdown { .. }))
            && ctx.input(|i| i.viewport().close_requested())
        {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            match self.state {
                AppState::Editing => self.close_editor(&ctx),
                AppState::Recording => {
                    if let Some(rec) = &mut self.recording {
                        rec.recorder.request_stop();
                        rec.stop_requested_at.get_or_insert_with(Instant::now);
                    }
                }
                AppState::PreviewVideo => {
                    if self.preview_gif_rx.is_none() {
                        self.close_preview(&ctx);
                    }
                }
                _ => {
                    if matches!(self.state, AppState::Countdown { .. }) {
                        self.pending_ocr_after_capture = false;
                        self.next_capture_is_video = false;
                        self.state = AppState::Idle;
                    }
                    self.hide_root(&ctx);
                }
            }
        }

        // OJO: viewport().visible() puede devolver None en este backend
        // incluso con la ventana visible; manda el estado de la app.
        if self.settings_open
            || self.state == AppState::Editing
            || self.state == AppState::Recording
            || self.state == AppState::PreviewVideo
            || matches!(self.state, AppState::Countdown { .. })
        {
            self.root_ui(ui);
        }

        if self.state == AppState::Selecting {
            self.spawn_overlays(&ctx);
            if let Some(outcome) = self.pending_outcome.take() {
                self.handle_outcome(&ctx, outcome);
            }
        }
    }

    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        // Transparente total: los overlays pintan la foto congelada y el
        // ajuste fino lo hace el CentralPanel cuando existe.
        [0.0, 0.0, 0.0, 0.0]
    }
}

impl RustySnipApp {
    // -- Raíz: cuenta atrás y ajustes ---------------------------------------

    fn root_ui(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        egui::CentralPanel::default().show(ui, |ui| {
            if let AppState::Countdown { until } = self.state {
                if ctx.input(|i| i.key_pressed(Key::Escape)) {
                    self.state = AppState::Idle;
                    self.pending_ocr_after_capture = false;
                    self.next_capture_is_video = false;
                    self.hide_root(&ctx);
                    self.status = self.texts().cancelled.to_string();
                    return;
                }
                let remaining = until.saturating_duration_since(Instant::now());
                let secs = remaining.as_secs_f32().ceil() as u64;
                ui.vertical_centered(|ui| {
                    ui.add_space(28.0);
                    ui.label(
                        egui::RichText::new(format!("{} {}…", self.texts().countdown, secs))
                            .size(28.0),
                    );
                    ui.label("Esc");
                });
                return;
            }
            if self.state == AppState::Editing {
                let action = self.editor_ui(ui);
                self.handle_editor_action(&ctx, action);
                return;
            }
            if self.state == AppState::Recording {
                self.recording_ui(ui);
                return;
            }
            if self.state == AppState::PreviewVideo {
                self.preview_ui(ui);
                return;
            }
            if self.settings_open {
                self.settings_ui(ui);
            }
        });
    }

    /// Barra de control durante la grabación (excluida de la captura).
    fn recording_ui(&mut self, ui: &mut Ui) {
        let texts = self.texts();
        let ctx = ui.ctx().clone();
        if ctx.input(|i| i.key_pressed(Key::Escape))
            && let Some(rec) = &mut self.recording
        {
            // Esc durante la grabación: detener y descartar.
            rec.discard_on_finish = true;
            rec.recorder.request_stop();
            rec.stop_requested_at.get_or_insert_with(Instant::now);
            return;
        }
        let Some(rec) = &mut self.recording else {
            return;
        };
        let stats = rec.recorder.stats();
        ui.vertical_centered(|ui| {
            ui.horizontal(|ui| {
                ui.label(
                    egui::RichText::new("\u{25CF}")
                        .color(Color32::RED)
                        .size(20.0),
                );
                ui.label(egui::RichText::new(format_mmss(stats.media_elapsed)).size(22.0));
                if stats.paused {
                    ui.label(egui::RichText::new(texts.rec_paused).weak());
                }
            });
            ui.horizontal(|ui| {
                let mut mic = rec
                    .recorder
                    .mic_enabled
                    .load(std::sync::atomic::Ordering::Relaxed);
                if ui.checkbox(&mut mic, texts.rec_mic).changed() {
                    rec.recorder
                        .mic_enabled
                        .store(mic, std::sync::atomic::Ordering::Relaxed);
                }
                let mut system = rec
                    .recorder
                    .system_enabled
                    .load(std::sync::atomic::Ordering::Relaxed);
                if ui.checkbox(&mut system, texts.rec_system_audio).changed() {
                    rec.recorder
                        .system_enabled
                        .store(system, std::sync::atomic::Ordering::Relaxed);
                }
            });
            ui.horizontal(|ui| {
                let pause_label = if stats.paused {
                    texts.rec_resume
                } else {
                    texts.rec_pause
                };
                if ui.button(pause_label).clicked() {
                    if stats.paused {
                        rec.recorder.resume();
                    } else {
                        rec.recorder.pause();
                    }
                }
                if ui.button(texts.rec_stop).clicked() {
                    rec.recorder.request_stop();
                    rec.stop_requested_at.get_or_insert_with(Instant::now);
                }
                if ui.button(texts.rec_discard).clicked() {
                    rec.discard_on_finish = true;
                    rec.recorder.request_stop();
                    rec.stop_requested_at.get_or_insert_with(Instant::now);
                }
            });
            ui.label(format!("{} frames", stats.frames));
            if let Some(note) = &rec.note {
                ui.label(egui::RichText::new(note.clone()).color(Color32::LIGHT_RED));
            }
        });
    }

    /// Vista previa tras detener la grabación (Hito 4, spec §3.6).
    fn preview_ui(&mut self, ui: &mut Ui) {
        let texts = self.texts();
        let english = Language::from_code(&self.config.ui.language) == Language::En;
        let ctx = ui.ctx().clone();
        let Some(path) = self.preview_path.clone() else {
            return;
        };
        ui.vertical(|ui| {
            ui.heading(texts.preview_title);
            if let Some(texture) = &self.preview_thumb {
                let size = texture.resolution_vec2();
                let scale = (640.0 / size.x.max(1.0)).min(1.0);
                let display_size = size * scale;
                let (rect, _) = ui.allocate_exact_size(display_size, egui::Sense::click());
                ui.painter().image(
                    texture.id(),
                    rect,
                    Rect::from_min_size(Pos2::ZERO, Vec2::new(1.0, 1.0)),
                    Color32::WHITE,
                );
            }
            ui.label(path.display().to_string());
            ui.horizontal_wrapped(|ui| {
                if ui.button(texts.preview_play).clicked() {
                    platform::open_with_default_app(&path);
                }
                if ui.button(texts.preview_save_as).clicked() {
                    let default_name = path
                        .file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_else(|| "RustySnip.mp4".to_string());
                    if let Some(dest) = rfd::FileDialog::new()
                        .set_title(texts.preview_save_as)
                        .set_file_name(default_name)
                        .add_filter("MP4", &["mp4"])
                        .save_file()
                    {
                        match crate::storage::copy_media_as(&path, &dest) {
                            Ok(_) => {
                                self.preview_status = format!(
                                    "{}: {}",
                                    if english { "Saved" } else { "Guardado" },
                                    dest.display()
                                );
                            }
                            Err(e) => self.preview_status = format!("{e}"),
                        }
                    }
                }
                if ui.button(texts.preview_copy_path).clicked() {
                    self.preview_status = match clipboard::copy_text(&path.to_string_lossy()) {
                        Ok(()) => {
                            if english {
                                "Path copied".to_string()
                            } else {
                                "Ruta copiada".to_string()
                            }
                        }
                        Err(e) => format!("{e}"),
                    };
                }
                if ui.button(texts.preview_open_folder).clicked() {
                    platform::open_containing_folder(&path);
                }
                if self.preview_gif_rx.is_some() {
                    ui.label(texts.gif_running);
                } else if ui.button(texts.preview_export_gif).clicked() {
                    let dir = path.parent().map(|p| p.to_path_buf()).unwrap_or_default();
                    let gif_path = unique_media_path(&dir, local_now(), "gif");
                    let (tx, rx) = mpsc::channel();
                    self.preview_gif_rx = Some(rx);
                    self.preview_status = String::new();
                    let mp4 = path.clone();
                    std::thread::spawn(move || {
                        let result = export_gif(&mp4, &gif_path).map(|()| gif_path.clone());
                        let _ = tx.send(result);
                    });
                }
                if self.preview_gif_path.is_some()
                    && ui.button(texts.preview_open_gif).clicked()
                    && let Some(gif) = self.preview_gif_path.clone()
                {
                    platform::open_with_default_app(&gif);
                }
            });
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(
                        self.preview_gif_rx.is_none(),
                        egui::Button::new(texts.preview_discard),
                    )
                    .clicked()
                {
                    let _ = std::fs::remove_file(&path);
                    let _ = std::fs::remove_file(path.with_extension("thumb.png"));
                    if let Some(gif) = &self.preview_gif_path {
                        let _ = std::fs::remove_file(gif);
                    }
                    self.close_preview(&ctx);
                    return;
                }
                if ui
                    .add_enabled(
                        self.preview_gif_rx.is_none(),
                        egui::Button::new(texts.preview_close),
                    )
                    .clicked()
                {
                    self.close_preview(&ctx);
                }
            });
            if !self.preview_status.is_empty() {
                let status = self.preview_status.clone();
                ui.label(egui::RichText::new(status).weak());
            }
        });
    }

    fn settings_ui(&mut self, ui: &mut Ui) {
        let texts = self.texts();
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.add(
                        egui::Image::new(egui::include_image!(
                            "../assets/iconos/rusty-snip-icon-256.png"
                        ))
                        .max_size(egui::vec2(56.0, 56.0)),
                    );
                    ui.vertical(|ui| {
                        ui.heading(texts.app_title);
                        ui.label(format!("v{}", env!("CARGO_PKG_VERSION")));
                    });
                });
                ui.separator();

                // Atajo global
                ui.label(texts.hotkey_label);
                ui.horizontal(|ui| {
                    let width = ui.available_width() - 130.0;
                    ui.add(egui::TextEdit::singleline(&mut self.hotkey_edit).desired_width(width));
                    if ui.button(texts.apply_hotkey).clicked() {
                        self.apply_hotkey();
                    }
                });
                ui.label(egui::RichText::new(texts.hotkey_hint).weak());
                if let Some(active) = self.hotkey.as_ref().and_then(|h| {
                    let label = h.current_label().to_string();
                    if label.is_empty() { None } else { Some(label) }
                }) {
                    ui.label(format!("✓ {active}"));
                }

                // Atajo OCR directo (Hito 3)
                ui.label(texts.ocr_hotkey_label);
                ui.horizontal(|ui| {
                    let width = ui.available_width() - 130.0;
                    ui.add(egui::TextEdit::singleline(&mut self.ocr_edit).desired_width(width));
                    if ui.button(texts.apply_hotkey).clicked() {
                        self.apply_ocr_hotkey();
                    }
                });
                if let Some(active) = self.hotkey.as_ref().and_then(|h| {
                    let label = h.ocr_label().to_string();
                    if label.is_empty() { None } else { Some(label) }
                }) {
                    ui.label(format!("✓ {active}"));
                }

                // Atajo de grabación (Hito 4)
                ui.label(texts.record_hotkey_label);
                ui.horizontal(|ui| {
                    let width = ui.available_width() - 130.0;
                    ui.add(egui::TextEdit::singleline(&mut self.video_edit).desired_width(width));
                    if ui.button(texts.apply_hotkey).clicked() {
                        self.apply_video_hotkey();
                    }
                });
                if let Some(active) = self.hotkey.as_ref().and_then(|h| {
                    let label = h.video_label().to_string();
                    if label.is_empty() { None } else { Some(label) }
                }) {
                    ui.label(format!("✓ {active}"));
                }
                ui.separator();

                // Captura
                let mut delay = self.config.capture.delay_seconds;
                if ui
                    .add(egui::Slider::new(&mut delay, 0..=5).text(texts.delay_label))
                    .changed()
                {
                    self.config.capture.delay_seconds = delay;
                }
                ui.checkbox(&mut self.config.capture.copy_to_clipboard, texts.copy_label);
                ui.checkbox(&mut self.config.capture.auto_save, texts.autosave_label);
                ui.checkbox(
                    &mut self.config.capture.open_editor,
                    texts.open_editor_label,
                );
                ui.checkbox(&mut self.config.capture.recent_history, texts.history_label);
                let mut auto_start = self.config.capture.auto_start;
                if ui
                    .checkbox(&mut auto_start, texts.auto_start_label)
                    .changed()
                {
                    // Se aplica al instante en el registro (HKCU\...\Run).
                    match platform::set_auto_start(auto_start) {
                        Ok(()) => {
                            self.config.capture.auto_start = auto_start;
                            if let Err(e) = self.config.save() {
                                self.notice = Some(format!("{e}"));
                            }
                        }
                        Err(e) => self.notice = Some(e),
                    }
                }
                egui::ComboBox::from_label(texts.default_mode_label)
                    .selected_text(match self.config.capture.default_mode.as_str() {
                        "freeform" => texts.mode_freeform,
                        "window" => texts.mode_window,
                        "fullscreen" => texts.mode_fullscreen,
                        _ => texts.mode_rectangle,
                    })
                    .show_ui(ui, |ui| {
                        ui.selectable_value(
                            &mut self.config.capture.default_mode,
                            "rectangle".to_string(),
                            texts.mode_rectangle,
                        );
                        ui.selectable_value(
                            &mut self.config.capture.default_mode,
                            "freeform".to_string(),
                            texts.mode_freeform,
                        );
                        ui.selectable_value(
                            &mut self.config.capture.default_mode,
                            "window".to_string(),
                            texts.mode_window,
                        );
                        ui.selectable_value(
                            &mut self.config.capture.default_mode,
                            "fullscreen".to_string(),
                            texts.mode_fullscreen,
                        );
                    });
                egui::ComboBox::from_label(texts.fullscreen_scope_label)
                    .selected_text(
                        if self.config.capture.fullscreen_scope == "virtual_desktop" {
                            texts.virtual_desktop
                        } else {
                            texts.current_monitor
                        },
                    )
                    .show_ui(ui, |ui| {
                        ui.selectable_value(
                            &mut self.config.capture.fullscreen_scope,
                            "current_monitor".to_string(),
                            texts.current_monitor,
                        );
                        ui.selectable_value(
                            &mut self.config.capture.fullscreen_scope,
                            "virtual_desktop".to_string(),
                            texts.virtual_desktop,
                        );
                    });
                ui.separator();

                // Carpeta
                ui.label(texts.folder_label);
                ui.horizontal(|ui| {
                    let width = ui.available_width() - 110.0;
                    ui.add(egui::TextEdit::singleline(&mut self.folder_edit).desired_width(width));
                    if ui.button(texts.browse).clicked()
                        && let Some(path) = rfd::FileDialog::new().pick_folder()
                    {
                        self.folder_edit = path.to_string_lossy().into_owned();
                    }
                });
                ui.separator();

                // Vídeo (Hito 4)
                ui.label(egui::RichText::new(texts.video_title).strong());
                egui::ComboBox::from_label(texts.fps_label)
                    .selected_text(format!("{} fps", self.config.video.fps))
                    .show_ui(ui, |ui| {
                        for fps in [15u32, 30, 60] {
                            ui.selectable_value(
                                &mut self.config.video.fps,
                                fps,
                                format!("{fps} fps"),
                            );
                        }
                    });
                ui.checkbox(&mut self.config.video.microphone, texts.rec_mic);
                ui.checkbox(&mut self.config.video.system_audio, texts.rec_system_audio);
                ui.label(texts.video_folder_label);
                ui.horizontal(|ui| {
                    let width = ui.available_width() - 110.0;
                    ui.add(
                        egui::TextEdit::singleline(&mut self.video_folder_edit)
                            .desired_width(width),
                    );
                    if ui.button(texts.browse).clicked()
                        && let Some(path) = rfd::FileDialog::new().pick_folder()
                    {
                        self.video_folder_edit = path.to_string_lossy().into_owned();
                    }
                });
                ui.separator();

                // Historial de recientes (Hito 3, opcional)
                if self.config.capture.recent_history {
                    ui.label(egui::RichText::new(texts.history_title).strong());
                    let entries: Vec<RecentEntry> = self
                        .recent_history
                        .entries
                        .iter()
                        .rev()
                        .take(10)
                        .cloned()
                        .collect();
                    if entries.is_empty() {
                        ui.label(egui::RichText::new(texts.history_empty).weak());
                    }
                    for entry in entries {
                        let path = PathBuf::from(&entry.path);
                        ui.horizontal(|ui| {
                            if path.exists()
                                && let Some(texture) = self.recent_thumbnail(ui.ctx(), &path)
                            {
                                let (thumb_rect, thumb_response) = ui.allocate_exact_size(
                                    Vec2::new(72.0, 45.0),
                                    egui::Sense::click(),
                                );
                                ui.painter().image(
                                    texture.id(),
                                    thumb_rect,
                                    Rect::from_min_size(Pos2::ZERO, Vec2::new(1.0, 1.0)),
                                    Color32::WHITE,
                                );
                                if thumb_response.clicked() {
                                    let ctx = ui.ctx().clone();
                                    self.open_history_entry(&ctx, &path);
                                }
                            }
                            ui.vertical(|ui| {
                                ui.label(&entry.timestamp);
                                ui.label(
                                    path.file_name()
                                        .map(|n| n.to_string_lossy().into_owned())
                                        .unwrap_or_default(),
                                );
                                if ui.button(texts.history_open).clicked() {
                                    let ctx = ui.ctx().clone();
                                    self.open_history_entry(&ctx, &path);
                                }
                            });
                        });
                    }
                    ui.separator();
                }

                if ui.button(texts.save_settings).clicked() {
                    let trimmed = self.folder_edit.trim();
                    self.config.storage.image_dir = if trimmed.is_empty() {
                        None
                    } else {
                        Some(trimmed.to_string())
                    };
                    let video_trimmed = self.video_folder_edit.trim();
                    self.config.storage.video_dir = if video_trimmed.is_empty() {
                        None
                    } else {
                        Some(video_trimmed.to_string())
                    };
                    self.config.normalize();
                    match self.config.save() {
                        Ok(()) => {
                            self.status = texts.saved_settings.to_string();
                            self.notice = None;
                        }
                        Err(e) => self.notice = Some(format!("{e}")),
                    }
                }
                if ui.button(texts.new_capture_button).clicked() {
                    let ctx = ui.ctx().clone();
                    self.begin_capture(&ctx);
                    return;
                }
                if ui.button(texts.ocr_direct).clicked() {
                    self.pending_ocr_after_capture = true;
                    self.begin_capture(&ui.ctx().clone());
                    return;
                }
                if ui.button(texts.record_video).clicked() {
                    self.next_capture_is_video = true;
                    self.begin_capture(&ui.ctx().clone());
                    return;
                }
                if ui.button(texts.exit).clicked() {
                    self.quit_requested = true;
                    return;
                }
                ui.separator();

                if let Some(notice) = &self.notice.clone() {
                    ui.label(egui::RichText::new(notice).color(Color32::LIGHT_RED));
                }
                ui.label(&self.status);
                ui.label(egui::RichText::new(texts.editor_hito2_note).weak());
                ui.label(egui::RichText::new(texts.limits_note).weak());
            });
    }

    fn apply_hotkey(&mut self) {
        let parsed = match parse_hotkey(&self.hotkey_edit) {
            Ok(parsed) => parsed,
            Err(e) => {
                self.notice = Some(format!("{e}"));
                return;
            }
        };
        let Some(manager) = self.hotkey.as_mut() else {
            self.notice = Some("El registro de atajos no está disponible.".to_string());
            return;
        };
        match manager.register(parsed) {
            Ok(()) => {
                self.config.hotkeys.capture_image = format_hotkey(&parsed);
                self.hotkey_edit
                    .clone_from(&self.config.hotkeys.capture_image);
                self.notice = None;
                self.status = self.texts().saved_settings.to_string();
                if let Err(e) = self.config.save() {
                    self.notice = Some(format!("{e}"));
                }
            }
            Err(e) => {
                // Conflicto: se conserva el atajo anterior (hotkeys.rs) y se
                // restaura el texto al atajo realmente activo.
                self.notice = Some(format!("{e}"));
                let label = manager.current_label().to_string();
                if !label.is_empty() {
                    self.hotkey_edit = label;
                }
            }
        }
    }

    fn apply_ocr_hotkey(&mut self) {
        let parsed = match parse_hotkey(&self.ocr_edit) {
            Ok(parsed) => parsed,
            Err(e) => {
                self.notice = Some(format!("{e}"));
                return;
            }
        };
        let Some(manager) = self.hotkey.as_mut() else {
            self.notice = Some("El registro de atajos no está disponible.".to_string());
            return;
        };
        match manager.register_ocr(parsed) {
            Ok(()) => {
                self.config.hotkeys.ocr_region = format_hotkey(&parsed);
                self.ocr_edit.clone_from(&self.config.hotkeys.ocr_region);
                self.notice = None;
                self.status = self.texts().saved_settings.to_string();
                if let Err(e) = self.config.save() {
                    self.notice = Some(format!("{e}"));
                }
            }
            Err(e) => {
                self.notice = Some(format!("{e}"));
                let label = manager.ocr_label().to_string();
                if !label.is_empty() {
                    self.ocr_edit = label;
                }
            }
        }
    }

    fn apply_video_hotkey(&mut self) {
        let parsed = match parse_hotkey(&self.video_edit) {
            Ok(parsed) => parsed,
            Err(e) => {
                self.notice = Some(format!("{e}"));
                return;
            }
        };
        let Some(manager) = self.hotkey.as_mut() else {
            self.notice = Some("El registro de atajos no está disponible.".to_string());
            return;
        };
        match manager.register_video(parsed) {
            Ok(()) => {
                self.config.hotkeys.record_video = format_hotkey(&parsed);
                self.video_edit
                    .clone_from(&self.config.hotkeys.record_video);
                self.notice = None;
                self.status = self.texts().saved_settings.to_string();
                if let Err(e) = self.config.save() {
                    self.notice = Some(format!("{e}"));
                }
            }
            Err(e) => {
                self.notice = Some(format!("{e}"));
                let label = manager.video_label().to_string();
                if !label.is_empty() {
                    self.video_edit = label;
                }
            }
        }
    }

    /// Miniatura cacheada de una captura reciente (para la lista de Ajustes).
    fn recent_thumbnail(
        &mut self,
        ctx: &egui::Context,
        path: &std::path::Path,
    ) -> Option<egui::TextureHandle> {
        if let Some(texture) = self.recent_thumbs.get(path) {
            return Some(texture.clone());
        }
        let image = image::open(path).ok()?.thumbnail(144, 90).to_rgba8();
        let color_image = egui::ColorImage::from_rgba_unmultiplied(
            [image.width() as usize, image.height() as usize],
            image.as_raw(),
        );
        let name = format!("rustysnip-history-{}", self.texture_counter);
        self.texture_counter = self.texture_counter.saturating_add(1);
        let texture = ctx.load_texture(name, color_image, egui::TextureOptions::LINEAR);
        self.recent_thumbs
            .insert(path.to_path_buf(), texture.clone());
        Some(texture)
    }

    /// Abre una captura del historial en el editor.
    fn open_history_entry(&mut self, ctx: &egui::Context, path: &std::path::Path) {
        match image::open(path) {
            Ok(dynamic) => {
                let mut editor = EditorState::new(dynamic.to_rgba8());
                editor.last_saved_path = Some(path.to_path_buf());
                editor.status = path.display().to_string();
                self.editor = Some(editor);
                self.state = AppState::Editing;
                self.settings_open = false;
                self.ocr_result = None;
                self.ocr_selected.clear();
                self.ocr_rx = None;
                self.ocr_panel_open = false;
                ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
                ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(Vec2::new(1180.0, 800.0)));
                ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
            }
            Err(e) => {
                self.notice = Some(format!("No se pudo abrir la captura del historial: {e}"));
            }
        }
    }

    // -- Overlay -------------------------------------------------------------

    fn spawn_overlays(&mut self, ctx: &egui::Context) {
        let monitors: Vec<crate::geometry::MonitorInfo> = match &self.session {
            Some(session) => session
                .frozen
                .monitors
                .iter()
                .map(|m| m.info.clone())
                .collect(),
            None => return,
        };
        for (index, info) in monitors.iter().enumerate() {
            if self.pending_outcome.is_some() {
                break;
            }
            let logical = info.logical_bounds();
            let builder = egui::ViewportBuilder::default()
                .with_title(self.texts().app_title)
                .with_position(egui::pos2(logical.x, logical.y))
                .with_inner_size(egui::vec2(logical.width, logical.height))
                .with_clamp_size_to_monitor_size(false)
                .with_decorations(false)
                .with_transparent(true)
                .with_resizable(false)
                .with_always_on_top()
                .with_taskbar(false)
                .with_has_shadow(false)
                .with_active(index == primary_index(&monitors))
                .with_visible(true);
            let viewport_id = egui::ViewportId::from_hash_of(format!("rustysnip-overlay-{index}"));
            ctx.show_viewport_immediate(viewport_id, builder, |ui, _class| {
                self.overlay_monitor_ui(ui, index);
            });
        }
    }

    fn overlay_monitor_ui(&mut self, ui: &mut Ui, index: usize) {
        let ctx = ui.ctx().clone();
        ctx.set_cursor_icon(CursorIcon::Crosshair);
        ctx.request_repaint_after(Duration::from_millis(16));

        // Foto de este monitor (clones cortos para no pelear con el préstamo).
        let (info, texture) = match &self.session {
            Some(session) => match (
                session.frozen.monitors.get(index),
                session.frozen.textures.get(index),
            ) {
                (Some(monitor), Some(texture)) => (monitor.info.clone(), texture.clone()),
                _ => return,
            },
            None => return,
        };

        let avail = ui.available_rect_before_wrap();
        let painter = ui.painter();
        painter.image(
            texture.id(),
            avail,
            Rect::from_min_size(Pos2::ZERO, Vec2::new(1.0, 1.0)),
            Color32::WHITE,
        );

        let response = ui.allocate_rect(avail, egui::Sense::click_and_drag());
        let pointer = ctx.input(|i| i.pointer.interact_pos());

        // Fotograma de teclas: modos (R/L/V/P/C), marcado (M), Mayús, Enter, Esc.
        let (shift, enter, escape, key_rect, key_free, key_window, key_full, key_color, key_mark) =
            ctx.input(|i| {
                (
                    i.modifiers.shift,
                    i.key_pressed(Key::Enter),
                    i.key_pressed(Key::Escape),
                    i.key_pressed(Key::R),
                    i.key_pressed(Key::L),
                    i.key_pressed(Key::V),
                    i.key_pressed(Key::P),
                    i.key_pressed(Key::C),
                    i.key_pressed(Key::M),
                )
            });

        let fullscreen_scope = self.config.capture.fullscreen_scope.clone();
        let mut confirm: Option<ConfirmedSelection> = None;

        {
            let Some(Session { frozen, selection }) = &mut self.session else {
                return;
            };

            // Marcado rápido (M) y pipeta (C).
            if key_mark {
                selection.marking_enabled = !selection.marking_enabled;
                if !selection.marking_enabled {
                    selection.clear_marking();
                }
            }
            if key_color {
                selection.set_mode(CaptureMode::ColorPicker);
            }

            // Esc / clic derecho: primero salen del marcado, luego cancelan.
            if escape {
                if selection.mark_current.is_some() {
                    selection.mark_current = None;
                } else if selection.mark_rect.is_some() {
                    selection.clear_marking();
                } else {
                    self.pending_outcome = Some(OverlayOutcome::Cancel);
                }
                return;
            }
            if response.secondary_clicked() {
                if selection.mark_current.is_some() {
                    selection.mark_current = None;
                } else if selection.mark_rect.is_some() {
                    selection.clear_marking();
                } else {
                    self.pending_outcome = Some(OverlayOutcome::Cancel);
                }
                return;
            }

            if key_rect {
                selection.set_mode(CaptureMode::Rectangle);
            } else if key_free {
                selection.set_mode(CaptureMode::Freeform);
            } else if key_window {
                selection.set_mode(CaptureMode::Window);
            } else if key_full {
                selection.set_mode(CaptureMode::Fullscreen);
            }

            match selection.mode {
                CaptureMode::Rectangle => {
                    if selection.mark_rect.is_some() {
                        // Marcado rápido: dibujar sobre el rectángulo ya elegido.
                        if response.drag_started()
                            && let Some(p) = pointer
                        {
                            selection.mark_current = Some(vec![to_logical(p)]);
                        }
                        if response.dragged()
                            && let Some(p) = pointer
                            && let Some(current) = &mut selection.mark_current
                            && current
                                .last()
                                .is_none_or(|last| (to_pos2(*last) - p).length() >= 2.0)
                        {
                            current.push(to_logical(p));
                        }
                        if response.drag_stopped()
                            && let Some(current) = selection.mark_current.take()
                            && !current.is_empty()
                        {
                            selection.mark_strokes.push(current);
                        }
                        if enter || selection.mark_confirm_requested {
                            selection.mark_confirm_requested = false;
                            if let Some(rect) = selection.mark_rect {
                                let strokes = selection
                                    .mark_strokes
                                    .iter()
                                    .map(|s| physical_polygon_from_local(&info, s))
                                    .collect();
                                confirm = Some(ConfirmedSelection::Marked { rect, strokes });
                            }
                        }
                        Self::draw_marking(ui, &info, selection, avail);
                    } else {
                        if response.drag_started()
                            && let Some(p) = pointer
                        {
                            selection.drag_start = Some(to_logical(p));
                            selection.drag_current = Some(to_logical(p));
                            selection.keyboard_start = None;
                            selection.keyboard_end = None;
                        }
                        if response.dragged()
                            && let (Some(p), Some(start)) = (pointer, selection.drag_start)
                        {
                            selection.drag_current = Some(if shift {
                                square_end(start, to_logical(p))
                            } else {
                                to_logical(p)
                            });
                        }
                        if response.drag_stopped() {
                            match selection.current_logical_rect() {
                                Some(rect) => {
                                    let physical = physical_rect_from_local(&info, rect);
                                    if is_usable_rect(&physical) && selection.marking_enabled {
                                        // Con marcado rápido no se confirma aún:
                                        // se entra en el subestado de dibujo.
                                        selection.mark_rect = Some(physical);
                                        selection.mark_rect_local = Some(rect);
                                        selection.mark_strokes.clear();
                                        selection.mark_current = None;
                                        selection.drag_start = None;
                                        selection.drag_current = None;
                                        selection.keyboard_start = None;
                                        selection.keyboard_end = None;
                                    } else {
                                        if is_usable_rect(&physical) {
                                            confirm = Some(ConfirmedSelection::Rect(physical));
                                        }
                                        selection.clear_selection();
                                    }
                                }
                                None => selection.clear_selection(),
                            }
                        } else {
                            Self::keyboard_rectangle(&ctx, selection, &info, avail, &mut confirm);
                        }
                        Self::draw_rect_selection(ui, &info, selection, avail);
                    }
                }
                CaptureMode::Freeform => {
                    if response.drag_started() {
                        selection.freeform_local.clear();
                        if let Some(p) = pointer {
                            selection.freeform_local.push(to_logical(p));
                        }
                    }
                    if response.dragged()
                        && let Some(p) = pointer
                    {
                        let far_enough = selection
                            .freeform_local
                            .last()
                            .is_none_or(|last| (to_pos2(*last) - p).length() >= 2.0);
                        if far_enough {
                            selection.freeform_local.push(to_logical(p));
                        }
                    }
                    if response.drag_stopped() {
                        if selection.freeform_local.len() >= 3 {
                            let polygon =
                                physical_polygon_from_local(&info, &selection.freeform_local);
                            confirm = Some(ConfirmedSelection::Polygon(polygon));
                        }
                        selection.clear_selection();
                    }
                    Self::draw_freeform(ui, &info, selection, avail);
                }
                CaptureMode::Window => {
                    let hover = pointer.and_then(|p| {
                        let physical = info.physical_point_from_local(LogicalPoint::new(p.x, p.y));
                        window_at(&frozen.windows, physical).cloned()
                    });
                    if response.clicked()
                        && let Some(window) = &hover
                        && is_usable_rect(&window.rect)
                    {
                        confirm = Some(ConfirmedSelection::Rect(window.rect));
                    }
                    Self::draw_window_selection(ui, &info, selection, avail, hover.as_ref());
                }
                CaptureMode::ColorPicker => {
                    // Pipeta: muestra el color bajo el cursor y copia el HEX al clicar.
                    if let Some(p) = pointer {
                        let physical = info.physical_point_from_local(to_logical(p));
                        let local_x = physical.x - info.bounds.x;
                        let local_y = physical.y - info.bounds.y;
                        let monitor_img = &frozen.monitors[index].image;
                        if local_x >= 0
                            && local_y >= 0
                            && (local_x as u32) < monitor_img.width()
                            && (local_y as u32) < monitor_img.height()
                        {
                            let px = monitor_img.get_pixel(local_x as u32, local_y as u32).0;
                            let hex = format!("#{:02X}{:02X}{:02X}", px[0], px[1], px[2]);
                            let (h, s, l) = rgb_to_hsl(px[0], px[1], px[2]);
                            let label = format!(
                                "{hex}\nRGB({}, {}, {})\nHSL({}, {}%, {}%)",
                                px[0], px[1], px[2], h, s, l
                            );
                            let painter_owned = foreground_painter(ui, "rustysnip-color");
                            let painter = &painter_owned;
                            let sx = (p.x + 14.0).min((avail.right() - 150.0).max(avail.left()));
                            let sy = (p.y + 14.0).min((avail.bottom() - 76.0).max(avail.top()));
                            let swatch =
                                Rect::from_min_size(Pos2::new(sx, sy), Vec2::new(46.0, 28.0));
                            painter.rect_filled(swatch, CornerRadius::same(4), col32(px));
                            painter.rect_stroke(
                                swatch,
                                CornerRadius::same(4),
                                Stroke::new(1.0, Color32::WHITE),
                                egui::StrokeKind::Middle,
                            );
                            let font = FontId::proportional(12.0);
                            let galley =
                                painter.layout_no_wrap(label.clone(), font.clone(), Color32::WHITE);
                            let text_pos = Pos2::new(sx, sy + 32.0);
                            painter.rect_filled(
                                Rect::from_min_size(
                                    text_pos - Vec2::new(4.0, 2.0),
                                    galley.size() + Vec2::new(8.0, 4.0),
                                ),
                                CornerRadius::same(3),
                                Color32::from_black_alpha(190),
                            );
                            painter.text(text_pos, Align2::LEFT_TOP, label, font, Color32::WHITE);
                            if response.clicked() {
                                self.pending_outcome = Some(OverlayOutcome::CopyText(hex));
                            }
                        }
                    }
                }
                CaptureMode::Fullscreen => {
                    if response.clicked() || enter {
                        let rect = if fullscreen_scope == "virtual_desktop" {
                            frozen.virtual_bounds()
                        } else {
                            info.bounds
                        };
                        confirm = Some(ConfirmedSelection::Rect(rect));
                    }
                    // Marco sobre todo el monitor + leve oscurecimiento fuera.
                    let fg = foreground_painter(ui, "rustysnip-fullscreen");
                    stroke_rect(&fg, avail.shrink(1.0), 2.0, ACCENT);
                }
            }
        }

        if let Some(selection) = confirm {
            self.pending_outcome = Some(OverlayOutcome::Confirm(selection));
            return;
        }

        if info.is_primary {
            self.draw_toolbar(ui, avail);
        }
    }

    /// Selección por teclado: flechas mueven, Mayús+flechas ajustan, Enter confirma.
    fn keyboard_rectangle(
        ctx: &egui::Context,
        selection: &mut SelectionSession,
        info: &crate::geometry::MonitorInfo,
        avail: Rect,
        confirm: &mut Option<ConfirmedSelection>,
    ) {
        let (left, right, up, down, shift, enter) = ctx.input(|i| {
            (
                i.key_pressed(Key::ArrowLeft),
                i.key_pressed(Key::ArrowRight),
                i.key_pressed(Key::ArrowUp),
                i.key_pressed(Key::ArrowDown),
                i.modifiers.shift,
                i.key_pressed(Key::Enter),
            )
        });
        if !(left || right || up || down || enter) {
            return;
        }
        if selection.keyboard_start.is_none() {
            let center = avail.center();
            selection.keyboard_start = Some(to_logical(center - Vec2::new(100.0, 75.0)));
            selection.keyboard_end = Some(to_logical(center + Vec2::new(100.0, 75.0)));
        }
        let step = 8.0;
        let delta = Vec2::new(
            if right {
                step
            } else if left {
                -step
            } else {
                0.0
            },
            if down {
                step
            } else if up {
                -step
            } else {
                0.0
            },
        );
        if delta != Vec2::ZERO {
            if shift {
                if let Some(end) = &mut selection.keyboard_end {
                    *end = to_logical(clamp_point(to_pos2(*end) + delta, avail));
                }
            } else {
                if let Some(start) = &mut selection.keyboard_start {
                    *start = to_logical(clamp_point(to_pos2(*start) + delta, avail));
                }
                if let Some(end) = &mut selection.keyboard_end {
                    *end = to_logical(clamp_point(to_pos2(*end) + delta, avail));
                }
            }
        }
        if enter {
            if let Some(rect) = selection.current_logical_rect() {
                let physical = physical_rect_from_local(info, rect);
                if is_usable_rect(&physical) {
                    *confirm = Some(ConfirmedSelection::Rect(physical));
                }
            }
            selection.keyboard_start = None;
            selection.keyboard_end = None;
        }
    }

    /// Dibuja el rectángulo en marcado rápido y sus trazos en curso.
    fn draw_marking(
        ui: &Ui,
        info: &crate::geometry::MonitorInfo,
        selection: &SelectionSession,
        avail: Rect,
    ) {
        let painter_owned = foreground_painter(ui, "rustysnip-marking");
        let painter = &painter_owned;
        if let Some(local) = selection.mark_rect_local {
            let egui_rect = Rect::from_min_size(
                Pos2::new(local.x, local.y),
                Vec2::new(local.width, local.height),
            );
            dim_outside(painter, avail, egui_rect);
            stroke_rect(painter, egui_rect, 2.0, ACCENT);
            if let Some(physical) = selection.mark_rect {
                draw_size_label(
                    painter,
                    egui_rect,
                    &format!("{} × {}", physical.width, physical.height),
                );
            }
        }
        let stroke = Stroke::new(3.0, ACCENT);
        let draw_points = |points: &[LogicalPoint]| {
            for pair in points.windows(2) {
                painter.line_segment([to_pos2(pair[0]), to_pos2(pair[1])], stroke);
            }
        };
        for stroke_points in &selection.mark_strokes {
            draw_points(stroke_points);
        }
        if let Some(current) = &selection.mark_current {
            draw_points(current);
        }
        let _ = info;
    }

    fn draw_rect_selection(
        ui: &Ui,
        info: &crate::geometry::MonitorInfo,
        selection: &SelectionSession,
        avail: Rect,
    ) {
        let painter_owned = foreground_painter(ui, "rustysnip-selection");
        let painter = &painter_owned;
        match selection.current_logical_rect() {
            Some(rect) => {
                let egui_rect = Rect::from_min_size(
                    Pos2::new(rect.x, rect.y),
                    Vec2::new(rect.width, rect.height),
                );
                dim_outside(painter, avail, egui_rect);
                stroke_rect(painter, egui_rect, 2.0, ACCENT);
                let physical = physical_rect_from_local(info, rect);
                draw_size_label(
                    painter,
                    egui_rect,
                    &format!("{} × {}", physical.width, physical.height),
                );
            }
            None => {
                painter.rect_filled(avail, CornerRadius::ZERO, Color32::from_black_alpha(110));
            }
        }
    }

    fn draw_freeform(
        ui: &Ui,
        info: &crate::geometry::MonitorInfo,
        selection: &SelectionSession,
        avail: Rect,
    ) {
        let painter_owned = foreground_painter(ui, "rustysnip-freeform");
        let painter = &painter_owned;
        painter.rect_filled(avail, CornerRadius::ZERO, Color32::from_black_alpha(110));
        let points = &selection.freeform_local;
        if points.len() >= 2 {
            for pair in points.windows(2) {
                painter.line_segment(
                    [to_pos2(pair[0]), to_pos2(pair[1])],
                    Stroke::new(2.0, ACCENT),
                );
            }
            if let (Some(first), Some(last)) = (points.first(), points.last()) {
                painter.line_segment(
                    [to_pos2(*last), to_pos2(*first)],
                    Stroke::new(1.0, Color32::from_rgba_unmultiplied(255, 138, 0, 140)),
                );
                let polygon = physical_polygon_from_local(info, points);
                if let Some(bbox) = polygon_bounding_box(&polygon) {
                    let top_left = info.local_from_physical(PhysicalPoint::new(bbox.x, bbox.y));
                    draw_size_label(
                        painter,
                        Rect::from_min_size(Pos2::new(top_left.x, top_left.y), Vec2::new(1.0, 1.0)),
                        &format!("{} × {}", bbox.width, bbox.height),
                    );
                }
            }
        }
    }

    fn draw_window_selection(
        ui: &Ui,
        info: &crate::geometry::MonitorInfo,
        _selection: &SelectionSession,
        avail: Rect,
        hover: Option<&WindowInfo>,
    ) {
        let painter_owned = foreground_painter(ui, "rustysnip-window");
        let painter = &painter_owned;
        match hover.and_then(|w| info.local_rect_from_physical(&w.rect)) {
            Some(local) => {
                let egui_rect = Rect::from_min_size(
                    Pos2::new(local.x, local.y),
                    Vec2::new(local.width, local.height),
                );
                dim_outside(painter, avail, egui_rect);
                stroke_rect(painter, egui_rect, 2.0, ACCENT);
                draw_size_label(
                    painter,
                    egui_rect,
                    &format!("{} × {}", local.width as u32, local.height as u32),
                );
            }
            None => {
                painter.rect_filled(avail, CornerRadius::ZERO, Color32::from_black_alpha(110));
            }
        }
    }

    // -- Editor (Hito 2) -----------------------------------------------------

    fn close_editor(&mut self, ctx: &egui::Context) {
        self.editor = None;
        self.state = AppState::Idle;
        self.ocr_result = None;
        self.ocr_selected.clear();
        self.ocr_rx = None;
        self.ocr_panel_open = false;
        self.pending_ocr_after_capture = false;
        self.hide_root(ctx);
        self.status = self.texts().ready.to_string();
    }

    fn set_editor_status(&mut self, message: String) {
        if let Some(editor) = &mut self.editor {
            editor.status = message;
        }
    }

    fn copy_ocr_text(&mut self, text: String) {
        let english = Language::from_code(&self.config.ui.language) == Language::En;
        let message = match clipboard::copy_text(&text) {
            Ok(()) => {
                if english {
                    "Text copied".to_string()
                } else {
                    "Texto copiado".to_string()
                }
            }
            Err(e) => format!("{e}"),
        };
        self.set_editor_status(message);
    }

    fn handle_editor_action(&mut self, ctx: &egui::Context, action: EditorAction) {
        self.invalidate_stale_ocr();
        match action {
            EditorAction::None => {}
            EditorAction::Close => self.close_editor(ctx),
            EditorAction::NewCapture => {
                self.close_editor(ctx);
                self.begin_capture(ctx);
            }
            EditorAction::Copy => {
                let english = Language::from_code(&self.config.ui.language) == Language::En;
                if let Some(editor) = &mut self.editor {
                    let flat = editor.flattened().clone();
                    editor.status = match clipboard::copy_image(&flat) {
                        Ok(()) => {
                            if english {
                                "Copied with annotations".to_string()
                            } else {
                                "Copiado con las anotaciones".to_string()
                            }
                        }
                        Err(e) => format!("{e}"),
                    };
                }
            }
            EditorAction::Save => self.save_editor(false),
            EditorAction::SaveAs => self.save_editor(true),
            EditorAction::OcrToggle => {
                self.ocr_panel_open = !self.ocr_panel_open;
                if self.ocr_panel_open && self.ocr_rx.is_none() && self.ocr_result.is_none() {
                    let image = self.editor.as_mut().map(|ed| ed.flattened().clone());
                    if let Some(image) = image {
                        self.start_ocr_job(image);
                    }
                }
            }
            EditorAction::OcrCopyAll => {
                if let Some(data) = &self.ocr_result {
                    let text = data.full_text();
                    self.copy_ocr_text(text);
                }
            }
            EditorAction::OcrCopyTable => {
                if let Some(data) = &self.ocr_result {
                    let text = data.table_text();
                    self.copy_ocr_text(text);
                }
            }
            EditorAction::OcrCopySelection => {
                let text = self
                    .ocr_result
                    .as_ref()
                    .map(|data| data.selected_text(&self.ocr_selected));
                if let Some(text) = text {
                    self.copy_ocr_text(text);
                }
            }
            EditorAction::OcrRedact => {
                let english = Language::from_code(&self.config.ui.language) == Language::En;
                let annotations = self
                    .ocr_result
                    .as_ref()
                    .map(|data| crate::ocr::redaction_annotations(&data.lines))
                    .unwrap_or_default();
                let count = annotations.len();
                if let Some(editor) = &mut self.editor {
                    for annotation in annotations {
                        editor.add_annotation(annotation);
                    }
                    editor.status = format!(
                        "{}: {count}",
                        if english {
                            "Redacted items"
                        } else {
                            "Datos tachados"
                        }
                    );
                }
            }
        }
    }

    fn save_editor(&mut self, as_dialog: bool) {
        let english = Language::from_code(&self.config.ui.language) == Language::En;
        let save_title = self.texts().save_as_action.to_string();
        let default_dir = resolve_image_dir(&self.config);
        let Some(editor) = &mut self.editor else {
            return;
        };
        let flat = editor.flattened().clone();

        if as_dialog {
            let n = local_now();
            let name = format!(
                "RustySnip_{:04}-{:02}-{:02}_{:02}-{:02}-{:02}.png",
                n.year, n.month, n.day, n.hour, n.minute, n.second
            );
            let Some(path) = rfd::FileDialog::new()
                .set_title(save_title)
                .set_file_name(name)
                .add_filter("PNG", &["png"])
                .add_filter("JPG", &["jpg", "jpeg"])
                .add_filter("BMP", &["bmp"])
                .save_file()
            else {
                return;
            };
            match save_export_image(&flat, &path) {
                Ok(()) => {
                    editor.status = format!(
                        "{}: {}",
                        if english { "Saved" } else { "Guardado" },
                        path.display()
                    );
                    editor.last_saved_path = Some(path);
                }
                Err(e) => editor.status = e,
            }
        } else if let Some(path) = editor.last_saved_path.clone() {
            // "Guardar": sobrescribe el archivo automático de esta captura,
            // ahora ya con las anotaciones.
            match save_export_image(&flat, &path) {
                Ok(()) => {
                    editor.status = format!(
                        "{}: {}",
                        if english { "Saved" } else { "Guardado" },
                        path.display()
                    );
                }
                Err(e) => editor.status = e,
            }
        } else {
            let dynamic = image::DynamicImage::ImageRgba8(flat);
            match save_png(&dynamic, &default_dir, local_now()) {
                Ok(path) => {
                    editor.status = format!(
                        "{}: {}",
                        if english { "Saved" } else { "Guardado" },
                        path.display()
                    );
                    editor.last_saved_path = Some(path);
                }
                Err(e) => editor.status = format!("{e}"),
            }
        }
    }

    fn editor_ui(&mut self, ui: &mut Ui) -> EditorAction {
        let ctx = ui.ctx().clone();
        let texts = self.texts();
        let mut action = EditorAction::None;
        let Some(editor) = self.editor.as_mut() else {
            return action;
        };

        // Atajos del editor (no mientras se escribe en un campo de texto).
        if !ctx.memory(|m| m.focused().is_some()) {
            let (ctrl, shift) = ctx.input(|i| (i.modifiers.ctrl, i.modifiers.shift));
            if ctrl && ctx.input(|i| i.key_pressed(Key::C)) {
                action = EditorAction::Copy;
            } else if ctrl && ctx.input(|i| i.key_pressed(Key::S)) {
                action = EditorAction::Save;
            } else if ctrl && ctx.input(|i| i.key_pressed(Key::Z)) {
                if shift {
                    editor.redo();
                } else {
                    editor.undo();
                }
            } else if ctrl && ctx.input(|i| i.key_pressed(Key::Y)) {
                editor.redo();
            } else if ctx.input(|i| i.key_pressed(Key::Escape)) {
                if editor.active.is_some() {
                    editor.active = None;
                } else {
                    action = EditorAction::Close;
                }
            }
        }

        ui.vertical(|ui| {
            // Barra de herramientas.
            ui.horizontal_wrapped(|ui| {
                if ui.button(texts.new_capture_button).clicked() {
                    action = EditorAction::NewCapture;
                }
                ui.separator();
                for (tool, label) in [
                    (Tool::Pen, texts.tool_pen),
                    (Tool::Highlighter, texts.tool_highlighter),
                    (Tool::Eraser, texts.tool_eraser),
                    (Tool::Line, texts.tool_line),
                    (Tool::Arrow, texts.tool_arrow),
                    (Tool::Rectangle, texts.tool_rect),
                    (Tool::Ellipse, texts.tool_ellipse),
                    (Tool::Text, texts.tool_text),
                    (Tool::Emoji, texts.tool_emoji),
                    (Tool::Pixelate, texts.tool_pixelate),
                    (Tool::Redaction, texts.tool_redaction),
                    (Tool::Crop, texts.tool_crop),
                    (Tool::Pan, texts.tool_pan),
                ] {
                    if ui
                        .selectable_label(editor.settings.tool == tool, label)
                        .clicked()
                    {
                        editor.settings.tool = tool;
                        editor.active = None;
                    }
                }
                ui.separator();
                if ui
                    .add_enabled(editor.history.can_undo(), egui::Button::new(texts.undo))
                    .clicked()
                {
                    editor.undo();
                }
                if ui
                    .add_enabled(editor.history.can_redo(), egui::Button::new(texts.redo))
                    .clicked()
                {
                    editor.redo();
                }
                if ui.button(texts.clear_annotations).clicked() {
                    editor.clear_annotations();
                }
                if ui.button(texts.ocr_button).clicked() {
                    action = EditorAction::OcrToggle;
                }
                ui.separator();
                ui.label(texts.color_label);
                egui::color_picker::color_edit_button_srgba(
                    ui,
                    &mut editor.settings.color,
                    egui::color_picker::Alpha::OnlyBlend,
                );
                ui.separator();
                if ui.button(texts.copy_action).clicked() {
                    action = EditorAction::Copy;
                }
                if ui.button(texts.save_action).clicked() {
                    action = EditorAction::Save;
                }
                if ui.button(texts.save_as_action).clicked() {
                    action = EditorAction::SaveAs;
                }
                if ui.button(texts.close_editor).clicked() {
                    action = EditorAction::Close;
                }
                ui.separator();
                if ui.button(texts.fit_zoom).clicked() {
                    editor.reset_view();
                }
                ui.label(format!("{}%", (editor.zoom * 100.0).round() as i32));
            });

            // Controles propios de la herramienta activa.
            match editor.settings.tool {
                Tool::Text => {
                    ui.horizontal(|ui| {
                        ui.label(texts.text_label);
                        ui.add(
                            egui::TextEdit::singleline(&mut editor.settings.text)
                                .desired_width(220.0),
                        );
                        ui.label(texts.size_label);
                        ui.add(egui::Slider::new(
                            &mut editor.settings.text_size,
                            12.0..=160.0,
                        ));
                    });
                }
                Tool::Emoji => {
                    ui.horizontal_wrapped(|ui| {
                        for emoji in EMOJI_PRESETS {
                            if ui
                                .selectable_label(editor.settings.emoji == *emoji, *emoji)
                                .clicked()
                            {
                                editor.settings.emoji = (*emoji).to_string();
                            }
                        }
                        ui.label(texts.size_label);
                        ui.add(egui::Slider::new(
                            &mut editor.settings.text_size,
                            16.0..=200.0,
                        ));
                    });
                }
                Tool::Pixelate => {
                    ui.horizontal(|ui| {
                        ui.label(texts.block_label);
                        ui.add(egui::Slider::new(&mut editor.settings.block, 4..=64));
                    });
                }
                Tool::Pen
                | Tool::Highlighter
                | Tool::Eraser
                | Tool::Line
                | Tool::Arrow
                | Tool::Rectangle
                | Tool::Ellipse => {
                    ui.horizontal(|ui| {
                        ui.label(texts.width_label);
                        ui.add(egui::Slider::new(&mut editor.settings.width, 1.0..=60.0));
                    });
                }
                _ => {}
            }
            if !editor.status.is_empty() {
                let status = editor.status.clone();
                ui.label(egui::RichText::new(status).weak());
            }

            // Panel de acciones de texto (OCR, Hito 3).
            if self.ocr_panel_open {
                let running = self.ocr_rx.is_some();
                let has_result = self.ocr_result.is_some();
                let has_selection = !self.ocr_selected.is_empty();
                ui.horizontal_wrapped(|ui| {
                    if running {
                        ui.label(texts.ocr_running);
                    } else if has_result {
                        if ui.button(texts.ocr_copy_all).clicked() {
                            action = EditorAction::OcrCopyAll;
                        }
                        if ui
                            .add_enabled(has_selection, egui::Button::new(texts.ocr_copy_selection))
                            .clicked()
                        {
                            action = EditorAction::OcrCopySelection;
                        }
                        if ui.button(texts.ocr_copy_table).clicked() {
                            action = EditorAction::OcrCopyTable;
                        }
                        if ui.button(texts.ocr_redact).clicked() {
                            action = EditorAction::OcrRedact;
                        }
                    } else if ui.button(texts.ocr_button).clicked() {
                        action = EditorAction::OcrToggle;
                    }
                    if ui.button(texts.ocr_close).clicked() {
                        action = EditorAction::OcrToggle;
                    }
                });
                if let Some(data) = &self.ocr_result {
                    let full = data.full_text();
                    egui::ScrollArea::vertical()
                        .max_height(84.0)
                        .show(ui, |ui| {
                            ui.label(&full);
                        });
                    ui.label(egui::RichText::new(texts.ocr_hint).weak());
                }
            }

            // Lienzo.
            let avail = ui.available_rect_before_wrap();
            let img_w = editor.original.width().max(1) as f32;
            let img_h = editor.original.height().max(1) as f32;
            let fit = (avail.width() / img_w)
                .min(avail.height() / img_h)
                .max(0.001);
            let mut scale = fit * editor.zoom;
            let pointer_pos = ctx.input(|i| i.pointer.interact_pos());
            let (ctrl_down, wheel_y, space_down) = ctx.input(|i| {
                (
                    i.modifiers.ctrl,
                    i.smooth_scroll_delta.y,
                    i.keys_down.contains(&Key::Space),
                )
            });

            let mut origin =
                avail.center() - Vec2::new(img_w * scale, img_h * scale) / 2.0 + editor.pan;
            if ctrl_down
                && wheel_y != 0.0
                && let Some(cursor) = pointer_pos
            {
                let image_point = (cursor - origin) / scale;
                editor.zoom =
                    (editor.zoom * if wheel_y > 0.0 { 1.12 } else { 0.89 }).clamp(0.05, 10.0);
                scale = fit * editor.zoom;
                origin = cursor - image_point * scale;
                editor.pan =
                    origin - (avail.center() - Vec2::new(img_w * scale, img_h * scale) / 2.0);
            }
            let display_rect = Rect::from_min_size(origin, Vec2::new(img_w * scale, img_h * scale));

            ctx.set_cursor_icon(match editor.settings.tool {
                Tool::Pan => CursorIcon::Grab,
                _ => CursorIcon::Crosshair,
            });
            ui.painter()
                .rect_filled(avail, CornerRadius::ZERO, Color32::from_gray(28));
            let texture = editor.texture(&ctx);
            ui.painter().image(
                texture.id(),
                display_rect,
                Rect::from_min_size(Pos2::ZERO, Vec2::new(1.0, 1.0)),
                Color32::WHITE,
            );
            stroke_rect(
                ui.painter(),
                display_rect,
                1.0,
                Color32::from_black_alpha(160),
            );

            // Rectángulos OCR sobre la imagen cuando el panel está abierto.
            if self.ocr_panel_open
                && let Some(data) = &self.ocr_result
            {
                let painter = ui.painter();
                for (li, line) in data.lines.iter().enumerate() {
                    let line_rect = Rect::from_min_size(
                        to_display(
                            PhysicalPoint::new(line.rect.x, line.rect.y),
                            display_rect,
                            scale,
                        ),
                        Vec2::new(
                            line.rect.width as f32 * scale,
                            line.rect.height as f32 * scale,
                        ),
                    );
                    stroke_rect(
                        painter,
                        line_rect,
                        1.0,
                        Color32::from_rgba_unmultiplied(255, 255, 255, 110),
                    );
                    for (wi, word) in line.words.iter().enumerate() {
                        let word_rect = Rect::from_min_size(
                            to_display(
                                PhysicalPoint::new(word.rect.x, word.rect.y),
                                display_rect,
                                scale,
                            ),
                            Vec2::new(
                                word.rect.width as f32 * scale,
                                word.rect.height as f32 * scale,
                            ),
                        );
                        if self.ocr_selected.contains(&(li, wi)) {
                            painter.rect_filled(
                                word_rect,
                                CornerRadius::ZERO,
                                Color32::from_rgba_unmultiplied(255, 138, 0, 90),
                            );
                            stroke_rect(painter, word_rect, 1.5, ACCENT);
                        }
                    }
                }
            }

            let response = ui.allocate_rect(avail, egui::Sense::click_and_drag());
            let image_pt = pointer_pos.map(|p| {
                canvas_to_image(
                    p,
                    display_rect,
                    scale,
                    editor.original.width(),
                    editor.original.height(),
                )
            });
            let panning = editor.settings.tool == Tool::Pan || space_down;

            if panning {
                if response.dragged() {
                    editor.pan += response.drag_delta();
                }
            } else if let Some(pt) = image_pt {
                // Con el panel OCR abierto, clicar selecciona palabras.
                let ocr_click =
                    self.ocr_panel_open && self.ocr_result.is_some() && response.clicked();
                if ocr_click {
                    let mut found: Option<(usize, usize)> = None;
                    if let Some(data) = &self.ocr_result {
                        for (li, line) in data.lines.iter().enumerate() {
                            for (wi, word) in line.words.iter().enumerate() {
                                if word.rect.contains(pt) {
                                    found = Some((li, wi));
                                    break;
                                }
                            }
                            if found.is_some() {
                                break;
                            }
                        }
                    }
                    if let Some(key) = found
                        && !self.ocr_selected.remove(&key)
                    {
                        self.ocr_selected.insert(key);
                    }
                } else {
                    match editor.settings.tool {
                        Tool::Pen | Tool::Highlighter => {
                            if response.drag_started() {
                                editor.active = Some(ActiveDraw::Stroke(vec![pt]));
                            }
                            if response.dragged()
                                && let Some(ActiveDraw::Stroke(points)) = &mut editor.active
                                && points.last().is_none_or(|last| {
                                    let dx = (last.x - pt.x) as f32;
                                    let dy = (last.y - pt.y) as f32;
                                    dx * dx + dy * dy >= 1.0
                                })
                            {
                                points.push(pt);
                            }
                            if response.drag_stopped()
                                && let Some(ActiveDraw::Stroke(points)) = editor.active.take()
                            {
                                let color = editor.settings.effective_color();
                                let width = editor.settings.width;
                                let ann = if editor.settings.tool == Tool::Pen {
                                    Annotation::Stroke {
                                        points,
                                        color,
                                        width,
                                    }
                                } else {
                                    Annotation::Highlight {
                                        points,
                                        color,
                                        width,
                                    }
                                };
                                editor.add_annotation(ann);
                            }
                        }
                        Tool::Line | Tool::Arrow | Tool::Rectangle | Tool::Ellipse => {
                            if response.drag_started() {
                                editor.active = Some(ActiveDraw::Shape { from: pt, to: pt });
                            }
                            if response.dragged()
                                && let Some(ActiveDraw::Shape { to, .. }) = &mut editor.active
                            {
                                *to = pt;
                            }
                            if response.drag_stopped()
                                && let Some(ActiveDraw::Shape { from, to }) = editor.active.take()
                                && (from.x != to.x || from.y != to.y)
                            {
                                let kind = match editor.settings.tool {
                                    Tool::Line => ShapeKind::Line,
                                    Tool::Arrow => ShapeKind::Arrow,
                                    Tool::Ellipse => ShapeKind::Ellipse,
                                    _ => ShapeKind::Rect,
                                };
                                editor.add_annotation(Annotation::Shape {
                                    kind,
                                    from,
                                    to,
                                    color: editor.settings.effective_color(),
                                    width: editor.settings.width,
                                });
                            }
                        }
                        Tool::Pixelate | Tool::Redaction | Tool::Crop => {
                            if response.drag_started() {
                                editor.active = Some(ActiveDraw::Rect { from: pt, to: pt });
                            }
                            if response.dragged()
                                && let Some(ActiveDraw::Rect { to, .. }) = &mut editor.active
                            {
                                *to = pt;
                            }
                            if response.drag_stopped()
                                && let Some(ActiveDraw::Rect { from, to }) = editor.active.take()
                            {
                                let rect = crate::geometry::rect_from_points(from, to);
                                match editor.settings.tool {
                                    Tool::Pixelate => {
                                        editor.add_annotation(Annotation::Pixelate {
                                            rect,
                                            block: editor.settings.block,
                                        });
                                    }
                                    Tool::Redaction => {
                                        editor.add_annotation(Annotation::Redaction {
                                            rect,
                                            color: [0, 0, 0, 255],
                                        });
                                    }
                                    _ => {
                                        if rect.width >= 2 && rect.height >= 2 {
                                            editor.apply_crop(rect);
                                        }
                                    }
                                }
                            }
                        }
                        Tool::Text => {
                            if response.clicked() && !editor.settings.text.trim().is_empty() {
                                let ann = Annotation::Text {
                                    pos: pt,
                                    text: editor.settings.text.clone(),
                                    size: editor.settings.text_size,
                                    color: editor.settings.color_rgba(),
                                };
                                editor.add_annotation(ann);
                            }
                        }
                        Tool::Emoji => {
                            if response.clicked() {
                                let ann = Annotation::Emoji {
                                    pos: pt,
                                    emoji: editor.settings.emoji.clone(),
                                    size: editor.settings.text_size,
                                };
                                editor.add_annotation(ann);
                            }
                        }
                        Tool::Eraser => {
                            if response.clicked() || response.dragged() {
                                let radius = (editor.settings.width / 2.0).max(4.0);
                                if let Some(index) = editor.hit_index(pt, radius) {
                                    editor.remove_annotation(index);
                                }
                            }
                        }
                        Tool::Pan => {}
                    }
                }
            }

            // Vista previa del dibujo en curso (aún no confirmada).
            if let Some(active) = &editor.active {
                let painter = ui.painter();
                let col = col32(editor.settings.effective_color());
                match active {
                    ActiveDraw::Stroke(points) => {
                        let w = (editor.settings.width * scale).max(1.0);
                        if points.len() == 1 {
                            painter.circle(
                                to_display(points[0], display_rect, scale),
                                w / 2.0,
                                col,
                                Stroke::NONE,
                            );
                        }
                        for pair in points.windows(2) {
                            painter.line_segment(
                                [
                                    to_display(pair[0], display_rect, scale),
                                    to_display(pair[1], display_rect, scale),
                                ],
                                Stroke::new(w, col),
                            );
                        }
                    }
                    ActiveDraw::Shape { from, to } => {
                        let (a, b) = (
                            to_display(*from, display_rect, scale),
                            to_display(*to, display_rect, scale),
                        );
                        let w = (editor.settings.width * scale).max(1.0);
                        match editor.settings.tool {
                            Tool::Ellipse => {
                                let center = a + (b - a) / 2.0;
                                let rx = ((b.x - a.x) / 2.0).abs();
                                let ry = ((b.y - a.y) / 2.0).abs();
                                let steps = 72;
                                let at = |i: usize| {
                                    let t = i as f32 / steps as f32 * std::f32::consts::TAU;
                                    Pos2::new(center.x + rx * t.cos(), center.y + ry * t.sin())
                                };
                                for i in 0..steps {
                                    painter.line_segment([at(i), at(i + 1)], Stroke::new(w, col));
                                }
                            }
                            Tool::Rectangle => {
                                stroke_rect(painter, Rect::from_two_pos(a, b), w, col);
                            }
                            Tool::Arrow => {
                                painter.line_segment([a, b], Stroke::new(w, col));
                                let dir = b - a;
                                let len = dir.length().max(0.001);
                                let dir = dir / len;
                                let head = (w * 3.0).max(12.0 * scale).min(len * 0.45 + 4.0);
                                for sign in [-1.0f32, 1.0] {
                                    let ang = 0.45 * sign;
                                    let rot = Vec2::new(
                                        dir.x * ang.cos() - dir.y * ang.sin(),
                                        dir.x * ang.sin() + dir.y * ang.cos(),
                                    );
                                    painter.line_segment([b, b - rot * head], Stroke::new(w, col));
                                }
                            }
                            _ => {
                                painter.line_segment([a, b], Stroke::new(w, col));
                            }
                        }
                    }
                    ActiveDraw::Rect { from, to } => {
                        let rect = Rect::from_two_pos(
                            to_display(*from, display_rect, scale),
                            to_display(*to, display_rect, scale),
                        );
                        let (fill, stroke) = match editor.settings.tool {
                            Tool::Pixelate => {
                                (Color32::from_rgba_unmultiplied(255, 138, 0, 70), ACCENT)
                            }
                            Tool::Redaction => (Color32::from_black_alpha(170), Color32::WHITE),
                            _ => (Color32::TRANSPARENT, ACCENT),
                        };
                        painter.rect_filled(rect, CornerRadius::ZERO, fill);
                        stroke_rect(painter, rect, 2.0, stroke);
                    }
                }
            }
        });
        action
    }

    fn draw_toolbar(&mut self, ui: &mut Ui, avail: Rect) {
        let texts = self.texts();
        let mode = self
            .session
            .as_ref()
            .map_or(CaptureMode::Rectangle, |s| s.selection.mode);
        let marking_enabled = self
            .session
            .as_ref()
            .is_some_and(|s| s.selection.marking_enabled);
        let marking_active = self
            .session
            .as_ref()
            .is_some_and(|s| s.selection.mark_rect.is_some());
        let total_width = 640.0;
        let pos = Pos2::new(
            (avail.center().x - total_width / 2.0).max(avail.left() + 4.0),
            avail.top() + 10.0,
        );
        // Fondo oscuro tras los botones: sin él se leen mal sobre la foto.
        let bg_rect = Rect::from_min_size(
            pos - Vec2::new(8.0, 6.0),
            Vec2::new(total_width + 24.0, 42.0),
        );
        ui.painter().rect_filled(
            bg_rect,
            CornerRadius::same(8),
            Color32::from_black_alpha(205),
        );

        ui.painter().rect_stroke(
            bg_rect,
            CornerRadius::same(8),
            Stroke::new(1.0, Color32::from_rgba_unmultiplied(255, 138, 0, 160)),
            egui::StrokeKind::Middle,
        );
        egui::Area::new(egui::Id::unique("rustysnip-overlay-toolbar"))
            .fixed_pos(pos)
            .show(ui.ctx(), |ui| {
                ui.horizontal(|ui| {
                    let mut chosen: Option<CaptureMode> = None;
                    if ui
                        .selectable_label(mode == CaptureMode::Rectangle, texts.mode_rectangle)
                        .clicked()
                    {
                        chosen = Some(CaptureMode::Rectangle);
                    }
                    if ui
                        .selectable_label(mode == CaptureMode::Freeform, texts.mode_freeform)
                        .clicked()
                    {
                        chosen = Some(CaptureMode::Freeform);
                    }
                    if ui
                        .selectable_label(mode == CaptureMode::Window, texts.mode_window)
                        .clicked()
                    {
                        chosen = Some(CaptureMode::Window);
                    }
                    if ui
                        .selectable_label(mode == CaptureMode::Fullscreen, texts.mode_fullscreen)
                        .clicked()
                    {
                        chosen = Some(CaptureMode::Fullscreen);
                    }
                    if ui
                        .selectable_label(
                            mode == CaptureMode::ColorPicker,
                            texts.color_picker_label,
                        )
                        .clicked()
                    {
                        chosen = Some(CaptureMode::ColorPicker);
                    }
                    if ui
                        .selectable_label(marking_enabled, texts.quick_mark)
                        .clicked()
                        && let Some(session) = &mut self.session
                    {
                        session.selection.marking_enabled = !session.selection.marking_enabled;
                        if !session.selection.marking_enabled {
                            session.selection.clear_marking();
                        }
                    }
                    if marking_active
                        && ui.button(texts.mark_confirm).clicked()
                        && let Some(session) = &mut self.session
                    {
                        session.selection.mark_confirm_requested = true;
                    }
                    if ui.button(texts.cancel).clicked() {
                        self.pending_outcome = Some(OverlayOutcome::Cancel);
                    }
                    if let (Some(mode), Some(session)) = (chosen, &mut self.session) {
                        session.selection.set_mode(mode);
                    }
                });
            });
    }
}

fn primary_index(monitors: &[crate::geometry::MonitorInfo]) -> usize {
    monitors.iter().position(|m| m.is_primary).unwrap_or(0)
}

/// egui trabaja en `Pos2` y la sesión en puntos lógicos propios: conversión en un solo sitio.
fn to_logical(p: Pos2) -> LogicalPoint {
    LogicalPoint::new(p.x, p.y)
}

fn to_pos2(p: LogicalPoint) -> Pos2 {
    Pos2::new(p.x, p.y)
}

/// Punto de imagen (píxeles) a posición en pantalla dentro del lienzo.
fn to_display(p: PhysicalPoint, display_rect: Rect, scale: f32) -> Pos2 {
    display_rect.min + Vec2::new((p.x as f32 + 0.5) * scale, (p.y as f32 + 0.5) * scale)
}

/// Posición en pantalla a píxel de imagen (acotado a la imagen).
fn canvas_to_image(
    pos: Pos2,
    display_rect: Rect,
    scale: f32,
    width: u32,
    height: u32,
) -> PhysicalPoint {
    let x = (((pos.x - display_rect.min.x) / scale).round() as i32)
        .clamp(0, (width.saturating_sub(1)) as i32);
    let y = (((pos.y - display_rect.min.y) / scale).round() as i32)
        .clamp(0, (height.saturating_sub(1)) as i32);
    PhysicalPoint::new(x, y)
}

fn col32(c: [u8; 4]) -> Color32 {
    Color32::from_rgba_unmultiplied(c[0], c[1], c[2], c[3])
}

/// Guarda la imagen exportada respetando la extensión (PNG/JPG/BMP).
/// En JPG el alfa se compone sobre blanco (spec §3.4).
fn save_export_image(rgba: &RgbaImage, path: &std::path::Path) -> Result<(), String> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("png")
        .to_ascii_lowercase();
    let dynamic = if ext == "jpg" || ext == "jpeg" {
        let mut out = image::RgbImage::new(rgba.width(), rgba.height());
        for (x, y, px) in rgba.enumerate_pixels() {
            let a = px[3] as u32;
            let blend = |c: u8| ((u32::from(c) * a + 255 * (255 - a)) / 255) as u8;
            out.put_pixel(x, y, image::Rgb([blend(px[0]), blend(px[1]), blend(px[2])]));
        }
        image::DynamicImage::ImageRgb8(out)
    } else {
        image::DynamicImage::ImageRgba8(rgba.clone())
    };
    dynamic.save(path).map_err(|e| e.to_string())
}

/// HWND de la ventana raíz de eframe (para `SetWindowDisplayAffinity`).
fn root_hwnd(frame: &eframe::Frame) -> Option<isize> {
    let window = frame.winit_window()?;
    let handle = window.window_handle().ok()?;
    match handle.as_raw() {
        RawWindowHandle::Win32(win32) => Some(win32.hwnd.get()),
        _ => None,
    }
}

fn format_mmss(duration: Duration) -> String {
    let secs = duration.as_secs();
    format!("{:02}:{:02}", secs / 60, secs % 60)
}

/// Painter en capa foreground: en los viewports hijos inmediatos las
/// formas del painter base de la selección no se componían en pantalla
/// (verificado con capturas DXGI); la capa foreground sí.
fn foreground_painter(ui: &Ui, name: &str) -> egui::Painter {
    ui.painter().clone().with_layer_id(egui::LayerId::new(
        egui::Order::Foreground,
        egui::Id::unique(name),
    ))
}

/// Borde rectangular con tiras rellenas (más fiable en viewports hijos
/// que `rect_stroke` con `StrokeKind::Middle` en esta versión de egui).
fn stroke_rect(painter: &egui::Painter, rect: Rect, width: f32, color: Color32) {
    let (x0, y0, x1, y1) = (rect.left(), rect.top(), rect.right(), rect.bottom());
    let strips = [
        Rect::from_min_size(Pos2::new(x0, y0), Vec2::new(x1 - x0, width)),
        Rect::from_min_size(Pos2::new(x0, y1 - width), Vec2::new(x1 - x0, width)),
        Rect::from_min_size(Pos2::new(x0, y0), Vec2::new(width, y1 - y0)),
        Rect::from_min_size(Pos2::new(x1 - width, y0), Vec2::new(width, y1 - y0)),
    ];
    for strip in strips {
        painter.rect_filled(strip, CornerRadius::ZERO, color);
    }
}

fn clamp_point(p: Pos2, rect: Rect) -> Pos2 {
    Pos2::new(
        p.x.clamp(rect.left(), rect.right()),
        p.y.clamp(rect.top(), rect.bottom()),
    )
}

/// Oscurece todo lo que queda fuera del rectángulo de selección.
fn dim_outside(painter: &egui::Painter, avail: Rect, selection: Rect) {
    let dim = Color32::from_black_alpha(110);
    let left = Rect::from_min_max(
        avail.min,
        Pos2::new(selection.left().max(avail.left()), avail.bottom()),
    );
    let right_rect = Rect::from_min_max(
        Pos2::new(selection.right().min(avail.right()), avail.top()),
        avail.max,
    );
    let top = Rect::from_min_max(
        Pos2::new(selection.left(), avail.top()),
        Pos2::new(selection.right(), selection.top()),
    );
    let bottom = Rect::from_min_max(
        Pos2::new(selection.left(), selection.bottom()),
        Pos2::new(selection.right(), avail.bottom()),
    );
    for rect in [left, right_rect, top, bottom] {
        if rect.width() > 0.0 && rect.height() > 0.0 {
            painter.rect_filled(rect.intersect(avail), CornerRadius::ZERO, dim);
        }
    }
}

/// Etiqueta `ancho × alto` (píxeles físicos) junto a la selección.
fn draw_size_label(painter: &egui::Painter, selection: Rect, text: &str) {
    let font = FontId::proportional(13.0);
    let galley = painter.layout_no_wrap(text.to_string(), font.clone(), Color32::WHITE);
    let size = galley.size();
    let mut pos = Pos2::new(selection.left(), selection.top() - size.y - 6.0);
    if pos.y < selection.top() {
        pos.y = selection.top() + 4.0;
    }
    painter.rect_filled(
        Rect::from_min_size(pos - Vec2::new(4.0, 2.0), size + Vec2::new(8.0, 4.0)),
        CornerRadius::same(3),
        Color32::from_black_alpha(190),
    );
    painter.text(pos, Align2::LEFT_TOP, text, font, Color32::WHITE);
}

fn window_icon() -> Option<egui::IconData> {
    let bytes = include_bytes!("../assets/iconos/rusty-snip-icon-256.png");
    let image = image::load_from_memory(bytes).ok()?.to_rgba8();
    let (width, height) = image.dimensions();
    Some(egui::IconData {
        rgba: image.into_raw(),
        width,
        height,
    })
}

/// Entrada de la aplicación eframe.
pub fn run() -> Result<(), eframe::Error> {
    let viewport = egui::ViewportBuilder::default()
        .with_title("RustySnip")
        .with_inner_size(SETTINGS_SIZE)
        .with_min_inner_size(egui::vec2(340.0, 300.0))
        .with_visible(cfg!(target_os = "linux"));
    let viewport = match window_icon() {
        Some(icon) => viewport.with_icon(std::sync::Arc::new(icon)),
        None => viewport,
    };
    let native_options = eframe::NativeOptions {
        viewport,
        // Glow: arranque ligero (sin enumerar adaptadores wgpu) y overlay
        // transparente clásico, que es justo lo que necesita la selección.
        renderer: eframe::Renderer::Glow,
        ..Default::default()
    };
    eframe::run_native(
        "RustySnip",
        native_options,
        Box::new(|cc| Ok(Box::new(RustySnipApp::new(cc)))),
    )
}
