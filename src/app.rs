//! Aplicación principal: máquina de estados, bandeja/atajo, ajustes y
//! overlay de selección (un viewport eframe por monitor).
//!
//! Flujo crítico (spec §3.2): **se congela la pantalla ANTES de mostrar el
//! overlay**. `freeze()` captura todos los monitores con xcap y solo después
//! `ui()` crea los viewports de selección, así el overlay nunca sale en la
//! imagen y los menús desplegables quedan en la foto.

use std::time::{Duration, Instant};

use egui::{Align2, Color32, CornerRadius, CursorIcon, FontId, Key, Pos2, Rect, Stroke, Ui, Vec2};
use global_hotkey::{GlobalHotKeyEvent, HotKeyState};
use image::RgbaImage;
use tray_icon::{MouseButton, TrayIconEvent, menu::MenuEvent};

use crate::capture::{MonitorCapture, WindowInfo, capture_all_monitors, list_windows, window_at};
use crate::clipboard;
use crate::config::Config;
use crate::geometry::{LogicalPoint, PhysicalPoint, PhysicalRect};
use crate::hotkeys::{CaptureHotkey, format_hotkey, parse_hotkey};
use crate::i18n::{Language, Strings, strings};
use crate::image_ops::{compose_virtual, crop_freeform, crop_virtual, polygon_bounding_box};
use crate::overlay::{
    CaptureMode, ConfirmedSelection, SelectionSession, is_usable_rect, physical_polygon_from_local,
    physical_rect_from_local, square_end,
};
use crate::platform;
use crate::storage::{DateTimeParts, resolve_image_dir, save_png};
use crate::tray::{MENU_CAPTURE, MENU_QUIT, MENU_SETTINGS, Tray, build_tray};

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
}

/// Resultado que el overlay deja para procesar al terminar el pase de UI.
enum OverlayOutcome {
    Cancel,
    Confirm(ConfirmedSelection),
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
    status: String,
    notice: Option<String>,
    hotkey_edit: String,
    folder_edit: String,
    session: Option<Session>,
    pending_outcome: Option<OverlayOutcome>,
    texture_counter: u64,
}

impl RustySnipApp {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        cc.egui_ctx.set_visuals(egui::Visuals::dark());

        let config = Config::load();
        let language = Language::from_code(&config.ui.language);
        let texts = strings(language);

        let mut notice: Option<String> = None;
        let hotkey = match CaptureHotkey::new() {
            Ok(mut manager) => match parse_hotkey(&config.hotkeys.capture_image) {
                Ok(parsed) => match manager.register(parsed) {
                    Ok(()) => Some(manager),
                    Err(e) => {
                        notice = Some(format!("{e}"));
                        Some(manager)
                    }
                },
                Err(e) => {
                    notice = Some(format!("{e}"));
                    Some(manager)
                }
            },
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
        Self {
            folder_edit: config.storage.image_dir.clone().unwrap_or_default(),
            hotkey_edit: config.hotkeys.capture_image.clone(),
            config,
            hotkey,
            tray,
            state: AppState::Idle,
            settings_open: false,
            quit_requested: false,
            status: texts.ready.to_string(),
            notice,
            session: None,
            pending_outcome: None,
            texture_counter: 0,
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
                self.notice = Some(format!("No se pudo capturar la pantalla: {e}"));
                self.open_settings(ctx);
                return;
            }
        };
        let windows = list_windows().unwrap_or_else(|e| {
            tracing::warn!("no se pudieron enumerar las ventanas: {e}");
            Vec::new()
        });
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
        // Atajo global de captura.
        let active_id = self.hotkey.as_ref().and_then(CaptureHotkey::active_id);
        while let Ok(event) = GlobalHotKeyEvent::receiver().try_recv() {
            if Some(event.id) == active_id && event.state == HotKeyState::Pressed {
                self.begin_capture(ctx);
            }
        }

        // Menú de la bandeja.
        while let Ok(event) = MenuEvent::receiver().try_recv() {
            match event.id.0.as_str() {
                MENU_CAPTURE => self.begin_capture(ctx),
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
            _ => {}
        }
    }

    // -- Confirmar / cancelar ------------------------------------------------

    fn handle_outcome(&mut self, ctx: &egui::Context, outcome: OverlayOutcome) {
        let Some(session) = self.session.take() else {
            self.state = AppState::Idle;
            return;
        };
        self.state = AppState::Idle;
        match outcome {
            OverlayOutcome::Cancel => {
                // Sin archivos ni portapapeles: la única salida que escribe
                // está tras confirmar, más abajo.
                self.status = self.texts().cancelled.to_string();
            }
            OverlayOutcome::Confirm(selection) => {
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
                };
                match image {
                    Some(image) => self.finish_capture(ctx, image),
                    None => {
                        self.notice = Some(self.texts().cancelled.to_string());
                        self.open_settings(ctx);
                    }
                }
            }
        }
    }

    fn finish_capture(&mut self, ctx: &egui::Context, image: RgbaImage) {
        let english = Language::from_code(&self.config.ui.language) == Language::En;
        let dynamic = image::DynamicImage::ImageRgba8(image);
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
                Ok(path) => notes.push(format!(
                    "{}: {}",
                    if english { "Saved" } else { "Guardado" },
                    path.display()
                )),
                Err(e) => errors.push(format!("{e}")),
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
        self.poll_events(ctx);
        self.update_timers(ctx);
        if self.quit_requested {
            self.quit_requested = false;
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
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

    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        // Sin esto, eframe 0.38 no pintaría los viewports hijos del overlay
        // mientras la raíz está oculta en la bandeja.
        ctx.send_viewport_cmd(egui::ViewportCommand::RequestPaintWhileHidden);
        ctx.request_repaint_after(Duration::from_millis(16));

        // Cerrar la ventana de ajustes = ocultarla en la bandeja, no salir.
        if self.settings_open && ctx.input(|i| i.viewport().close_requested()) {
            self.settings_open = false;
            ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
        }

        let root_visible = ctx.input(|i| i.viewport().visible()) == Some(true);
        if root_visible && (self.settings_open || matches!(self.state, AppState::Countdown { .. }))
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
            if self.settings_open {
                self.settings_ui(ui);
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

                if ui.button(texts.save_settings).clicked() {
                    let trimmed = self.folder_edit.trim();
                    self.config.storage.image_dir = if trimmed.is_empty() {
                        None
                    } else {
                        Some(trimmed.to_string())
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

        if ctx.input(|i| i.key_pressed(Key::Escape)) {
            self.pending_outcome = Some(OverlayOutcome::Cancel);
            return;
        }

        let response = ui.allocate_rect(avail, egui::Sense::click_and_drag());
        if response.secondary_clicked() {
            self.pending_outcome = Some(OverlayOutcome::Cancel);
            return;
        }
        let pointer = ctx.input(|i| i.pointer.interact_pos());

        // Fotograma de las teclas de modo (R/F/L/V/P y Mayús).
        let (shift, enter, key_rect, key_free, key_window, key_full) = ctx.input(|i| {
            (
                i.modifiers.shift,
                i.key_pressed(Key::Enter),
                i.key_pressed(Key::R),
                i.key_pressed(Key::L),
                i.key_pressed(Key::V),
                i.key_pressed(Key::P),
            )
        });

        let fullscreen_scope = self.config.capture.fullscreen_scope.clone();
        let mut confirm: Option<ConfirmedSelection> = None;

        {
            let Some(Session { frozen, selection }) = &mut self.session else {
                return;
            };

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
                        if let Some(rect) = selection.current_logical_rect() {
                            let physical = physical_rect_from_local(&info, rect);
                            if is_usable_rect(&physical) {
                                confirm = Some(ConfirmedSelection::Rect(physical));
                            }
                        }
                        selection.clear_selection();
                    } else {
                        Self::keyboard_rectangle(&ctx, selection, &info, avail, &mut confirm);
                    }
                    Self::draw_rect_selection(ui, &info, selection, avail);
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
                    ui.painter().rect_stroke(
                        avail.shrink(1.0),
                        CornerRadius::ZERO,
                        Stroke::new(2.0, ACCENT),
                        egui::StrokeKind::Middle,
                    );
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

    fn draw_rect_selection(
        ui: &Ui,
        info: &crate::geometry::MonitorInfo,
        selection: &SelectionSession,
        avail: Rect,
    ) {
        let painter = ui.painter();
        match selection.current_logical_rect() {
            Some(rect) => {
                let egui_rect = Rect::from_min_size(
                    Pos2::new(rect.x, rect.y),
                    Vec2::new(rect.width, rect.height),
                );
                dim_outside(painter, avail, egui_rect);
                painter.rect_stroke(
                    egui_rect,
                    CornerRadius::ZERO,
                    Stroke::new(2.0, ACCENT),
                    egui::StrokeKind::Middle,
                );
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
        let painter = ui.painter();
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
        let painter = ui.painter();
        match hover.and_then(|w| info.local_rect_from_physical(&w.rect)) {
            Some(local) => {
                let egui_rect = Rect::from_min_size(
                    Pos2::new(local.x, local.y),
                    Vec2::new(local.width, local.height),
                );
                dim_outside(painter, avail, egui_rect);
                painter.rect_stroke(
                    egui_rect,
                    CornerRadius::ZERO,
                    Stroke::new(2.0, ACCENT),
                    egui::StrokeKind::Middle,
                );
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

    fn draw_toolbar(&mut self, ui: &mut Ui, avail: Rect) {
        let texts = self.texts();
        let mode = self
            .session
            .as_ref()
            .map_or(CaptureMode::Rectangle, |s| s.selection.mode);
        let total_width = 450.0;
        let pos = Pos2::new(
            (avail.center().x - total_width / 2.0).max(avail.left() + 4.0),
            avail.top() + 10.0,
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
        .with_visible(false);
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
