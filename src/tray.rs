//! Bandeja del sistema (`tray-icon`): icono propio (naranja sobre tema
//! claro, blanco sobre tema oscuro) y menú Nueva captura / Ajustes / Salir.
//! Los eventos se recogen por los canales `MenuEvent`/`TrayIconEvent` en `app.rs`.

use std::io::Cursor;

use tray_icon::{
    Icon, TrayIcon, TrayIconBuilder,
    menu::{Menu, MenuItem, PredefinedMenuItem},
};

use crate::i18n::Strings;

pub const MENU_CAPTURE: &str = "capture";
pub const MENU_RECORD: &str = "record";
pub const MENU_OCR: &str = "ocr";
pub const MENU_RECENT: &str = "recent";
pub const MENU_SETTINGS: &str = "settings";
pub const MENU_QUIT: &str = "quit";

#[derive(Debug, thiserror::Error)]
pub enum TrayError {
    #[error("no se pudo cargar el icono de bandeja: {0}")]
    Icon(String),
    #[error("no se pudo crear el icono de bandeja: {0}")]
    Build(String),
}

/// Mantiene vivo el icono de bandeja (si se suelta, desaparece).
pub struct Tray {
    _icon: TrayIcon,
}

fn load_icon(bytes: &[u8]) -> Result<Icon, TrayError> {
    let image = image::ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .map_err(|e| TrayError::Icon(e.to_string()))?
        .decode()
        .map_err(|e| TrayError::Icon(e.to_string()))?
        .to_rgba8();
    let (width, height) = image.dimensions();
    Icon::from_rgba(image.into_raw(), width, height).map_err(|e| TrayError::Icon(e.to_string()))
}

pub fn build_tray(
    texts: &Strings,
    tooltip: &str,
    light_theme_taskbar: bool,
) -> Result<Tray, TrayError> {
    // El backend AppIndicator/muda necesita GTK inicializado en el mismo hilo
    // que crea el menú. eframe usa winit, que no inicializa GTK.
    #[cfg(target_os = "linux")]
    gtk::init().map_err(|e| TrayError::Build(format!("GTK: {e}")))?;
    // Tema claro de Windows -> icono naranja (contrasta); oscuro -> blanco.
    let icon_bytes: &[u8] = if light_theme_taskbar {
        include_bytes!("../assets/iconos/rusty-snip-tray-naranja-64.png")
    } else {
        include_bytes!("../assets/iconos/rusty-snip-tray-blanco-64.png")
    };
    let icon = load_icon(icon_bytes)?;

    let menu = Menu::new();
    let capture_item = MenuItem::with_id(MENU_CAPTURE, texts.new_capture, true, None);
    let record_item = MenuItem::with_id(MENU_RECORD, texts.record_video, true, None);
    let ocr_item = MenuItem::with_id(MENU_OCR, texts.ocr_direct, true, None);
    let recent_item = MenuItem::with_id(MENU_RECENT, texts.history_title, true, None);
    let settings_item = MenuItem::with_id(MENU_SETTINGS, texts.settings, true, None);
    let separator = PredefinedMenuItem::separator();
    let quit_item = MenuItem::with_id(MENU_QUIT, texts.exit, true, None);
    menu.append(&capture_item)
        .map_err(|e| TrayError::Build(e.to_string()))?;
    menu.append(&record_item)
        .map_err(|e| TrayError::Build(e.to_string()))?;
    menu.append(&ocr_item)
        .map_err(|e| TrayError::Build(e.to_string()))?;
    menu.append(&recent_item)
        .map_err(|e| TrayError::Build(e.to_string()))?;
    menu.append(&settings_item)
        .map_err(|e| TrayError::Build(e.to_string()))?;
    menu.append(&separator)
        .map_err(|e| TrayError::Build(e.to_string()))?;
    menu.append(&quit_item)
        .map_err(|e| TrayError::Build(e.to_string()))?;

    let tray = TrayIconBuilder::new()
        .with_menu(Box::new(menu))
        .with_tooltip(tooltip)
        .with_icon(icon)
        .build()
        .map_err(|e| TrayError::Build(e.to_string()))?;
    Ok(Tray { _icon: tray })
}

/// eframe/winit no ejecuta el bucle GLib de la bandeja Linux.
pub fn poll_events() {
    #[cfg(target_os = "linux")]
    if gtk::is_initialized() {
        for _ in 0..32 {
            if !gtk::events_pending() {
                break;
            }
            gtk::main_iteration_do(false);
        }
    }
}
