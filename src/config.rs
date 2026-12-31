//! Ajustes persistentes en `%APPDATA%\RustySnip\config.toml` (spec §4.8).
//! Nunca se tumba la app por un config roto: si no se puede leer, se avisa
//! en el log y se usan los valores por defecto.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

pub const DEFAULT_CAPTURE_HOTKEY: &str = "Ctrl+Shift+S";

#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    #[error("no se pudo leer la configuración ({0})")]
    Io(String),
    #[error("la configuración está dañada: {0}")]
    Parse(String),
    #[error("no se pudo guardar la configuración: {0}")]
    Save(String),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Config {
    pub hotkeys: HotkeysCfg,
    pub capture: CaptureCfg,
    pub storage: StorageCfg,
    pub video: VideoCfg,
    pub ui: UiCfg,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct HotkeysCfg {
    pub capture_image: String,
    /// Reservados para Hito 4 (grabación) y Hito 3 (OCR): se conservan en el
    /// archivo, pero en el Hito 1 solo se registra `capture_image`.
    pub record_video: String,
    pub ocr_region: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CaptureCfg {
    /// Retraso antes de congelar la pantalla: 0..=5 segundos.
    pub delay_seconds: u8,
    pub copy_to_clipboard: bool,
    pub auto_save: bool,
    /// Abrir el editor tras capturar (Hito 2).
    pub open_editor: bool,
    pub include_cursor: bool,
    /// "rectangle" | "freeform" | "window" | "fullscreen"
    pub default_mode: String,
    /// "current_monitor" | "virtual_desktop" (solo modo pantalla completa)
    pub fullscreen_scope: String,
    /// Historial local opcional de capturas recientes (Hito 3): guarda copia
    /// en `%APPDATA%\RustySnip\history\` aunque el autoguardado esté apagado.
    #[serde(default)]
    pub recent_history: bool,
    /// Arrancar con Windows (Hito 5, HKCU\...\Run, sin administrador).
    #[serde(default)]
    pub auto_start: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct StorageCfg {
    pub image_format: String,
    /// `None` = carpeta por defecto (Imágenes\Capturas de pantalla).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub image_dir: Option<String>,
    /// `None` = carpeta por defecto (Vídeos\Grabaciones de pantalla).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub video_dir: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct VideoCfg {
    /// Hito 4 (todavía sin implementar): se conserva para no reescribir el archivo.
    pub fps: u32,
    pub microphone: bool,
    pub system_audio: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct UiCfg {
    /// "es" (por defecto) o "en".
    pub language: String,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            hotkeys: HotkeysCfg {
                capture_image: DEFAULT_CAPTURE_HOTKEY.to_string(),
                record_video: "Ctrl+Shift+R".to_string(),
                ocr_region: "Ctrl+Shift+T".to_string(),
            },
            capture: CaptureCfg {
                delay_seconds: 0,
                copy_to_clipboard: true,
                auto_save: true,
                open_editor: true,
                include_cursor: false,
                default_mode: "rectangle".to_string(),
                fullscreen_scope: "current_monitor".to_string(),
                recent_history: false,
                auto_start: false,
            },
            storage: StorageCfg {
                image_format: "png".to_string(),
                image_dir: None,
                video_dir: None,
            },
            video: VideoCfg {
                fps: 30,
                microphone: false,
                system_audio: false,
            },
            ui: UiCfg {
                language: "es".to_string(),
            },
        }
    }
}

impl Config {
    /// Directorio `%APPDATA%\RustySnip` (con fallback sensato si no hay APPDATA).
    pub fn config_dir() -> PathBuf {
        dirs::config_dir()
            .map(|p| p.join("RustySnip"))
            .unwrap_or_else(|| std::env::temp_dir().join("RustySnip"))
    }

    pub fn config_path() -> PathBuf {
        Self::config_dir().join("config.toml")
    }

    /// Carga el archivo si existe; si falta o está dañado, devuelve los
    /// valores por defecto (y registra el problema, sin tumbar la app).
    pub fn load() -> Config {
        let path = Self::config_path();
        match std::fs::read_to_string(&path) {
            Ok(text) => match toml::from_str::<Config>(&text) {
                Ok(mut cfg) => {
                    cfg.normalize();
                    cfg
                }
                Err(e) => {
                    tracing::warn!("config.toml dañado, se usan valores por defecto: {e}");
                    Config::default()
                }
            },
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Config::default(),
            Err(e) => {
                tracing::warn!("no se pudo leer config.toml ({e}), se usan valores por defecto");
                Config::default()
            }
        }
    }

    pub fn save(&self) -> Result<(), ConfigError> {
        let dir = Self::config_dir();
        std::fs::create_dir_all(&dir).map_err(|e| ConfigError::Save(e.to_string()))?;
        let text = toml::to_string_pretty(self)
            .or_else(|_| toml::to_string(self))
            .map_err(|e| ConfigError::Save(e.to_string()))?;
        crate::storage::write_atomic(&Self::config_path(), text.as_bytes())
            .map_err(|e| ConfigError::Save(e.to_string()))
    }

    /// Sanea valores imposibles (retraso fuera de rango, modo desconocido…).
    pub fn normalize(&mut self) {
        self.capture.delay_seconds = self.capture.delay_seconds.min(5);
        if !matches!(
            self.capture.default_mode.as_str(),
            "rectangle" | "freeform" | "window" | "fullscreen" | "color"
        ) {
            self.capture.default_mode = "rectangle".to_string();
        }
        if !matches!(
            self.capture.fullscreen_scope.as_str(),
            "current_monitor" | "virtual_desktop"
        ) {
            self.capture.fullscreen_scope = "current_monitor".to_string();
        }
        if self.ui.language != "en" {
            self.ui.language = "es".to_string();
        }
        if crate::hotkeys::parse_hotkey(&self.hotkeys.capture_image).is_err() {
            self.hotkeys.capture_image = DEFAULT_CAPTURE_HOTKEY.to_string();
        }
        if crate::hotkeys::parse_hotkey(&self.hotkeys.ocr_region).is_err() {
            self.hotkeys.ocr_region = "Ctrl+Shift+T".to_string();
        }
        if crate::hotkeys::parse_hotkey(&self.hotkeys.record_video).is_err() {
            self.hotkeys.record_video = "Ctrl+Shift+R".to_string();
        }
        if !matches!(self.video.fps, 15 | 30 | 60) {
            self.video.fps = 30;
        }
    }
}
