//! Guardado automático: carpeta, nombre y "nunca sobrescribir" (spec §4.8).

use std::path::{Path, PathBuf};

use image::DynamicImage;
use serde::{Deserialize, Serialize};

use crate::config::Config;

#[derive(Debug, thiserror::Error)]
pub enum StorageError {
    #[error("no se pudo crear la carpeta de capturas «{0}»: {1}")]
    CreateDir(PathBuf, String),
    #[error("no se pudo escribir la captura «{0}»: {1}")]
    Write(PathBuf, String),
}

/// Fecha/hora **local** descompuesta, para el nombre de archivo.
/// La hora se obtiene en `platform::local_now_parts` (UTC como respaldo).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DateTimeParts {
    pub year: i32,
    pub month: u32,
    pub day: u32,
    pub hour: u32,
    pub minute: u32,
    pub second: u32,
}

/// Carpeta por defecto: Imágenes\Capturas de pantalla.
pub fn default_image_dir() -> PathBuf {
    match dirs::picture_dir() {
        Some(pictures) => pictures.join("Capturas de pantalla"),
        None => PathBuf::from("Capturas de pantalla"),
    }
}

pub fn resolve_image_dir(config: &Config) -> PathBuf {
    match &config.storage.image_dir {
        Some(dir) if !dir.trim().is_empty() => PathBuf::from(dir),
        _ => default_image_dir(),
    }
}

/// Ruta única `RustySnip_AAAA-MM-DD_HH-mm-ss.png`; si existe, sufijo `_2`, `_3`…
/// Nunca devuelve una ruta que ya exista en disco.
pub fn unique_png_path(dir: &Path, now: DateTimeParts) -> PathBuf {
    unique_path_with_ext(dir, now, "png")
}

/// Como `unique_png_path` pero para cualquier extensión (mp4, gif…).
pub fn unique_media_path(dir: &Path, now: DateTimeParts, ext: &str) -> PathBuf {
    unique_path_with_ext(dir, now, ext)
}

fn unique_path_with_ext(dir: &Path, now: DateTimeParts, ext: &str) -> PathBuf {
    let stem = format!(
        "RustySnip_{:04}-{:02}-{:02}_{:02}-{:02}-{:02}",
        now.year, now.month, now.day, now.hour, now.minute, now.second
    );
    let mut candidate = dir.join(format!("{stem}.{ext}"));
    let mut suffix = 2u32;
    while candidate.exists() {
        candidate = dir.join(format!("{stem}_{suffix}.{ext}"));
        suffix = suffix.saturating_add(1);
    }
    candidate
}

/// Carpeta por defecto de vídeos: Vídeos\Grabaciones de pantalla.
pub fn default_video_dir() -> PathBuf {
    match dirs::video_dir() {
        Some(videos) => videos.join("Grabaciones de pantalla"),
        None => PathBuf::from("Grabaciones de pantalla"),
    }
}

pub fn resolve_video_dir(config: &Config) -> PathBuf {
    match &config.storage.video_dir {
        Some(dir) if !dir.trim().is_empty() => PathBuf::from(dir),
        _ => default_video_dir(),
    }
}

/// Guarda la imagen como PNG en `dir` (creándola si hace falta) sin
/// sobrescribir ninguna captura anterior.
pub fn save_png(
    image: &DynamicImage,
    dir: &Path,
    now: DateTimeParts,
) -> Result<PathBuf, StorageError> {
    std::fs::create_dir_all(dir)
        .map_err(|e| StorageError::CreateDir(dir.to_path_buf(), e.to_string()))?;
    loop {
        let path = unique_png_path(dir, now);
        let file = match std::fs::OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(file) => file,
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(StorageError::Write(path, e.to_string())),
        };
        let mut writer = std::io::BufWriter::new(file);
        use std::io::Write;
        let result = image.write_to(&mut writer, image::ImageFormat::Png)
            .map_err(|e| e.to_string())
            .and_then(|_| writer.flush().map_err(|e| e.to_string()));
        drop(writer);
        if let Err(e) = result {
            let _ = std::fs::remove_file(&path);
            return Err(StorageError::Write(path, e));
        }
        return Ok(path);
    }
}

// ---------------------------------------------------------------------------
// Historial de recientes (Hito 3, opcional)
// ---------------------------------------------------------------------------

pub const MAX_HISTORY_ENTRIES: usize = 50;

/// Una captura reciente del historial local.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RecentEntry {
    pub timestamp: String,
    pub path: String,
    pub width: u32,
    pub height: u32,
}

/// Contenido de `%APPDATA%\RustySnip\history.toml`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct RecentHistoryFile {
    pub entries: Vec<RecentEntry>,
}

impl RecentHistoryFile {
    pub fn history_path() -> PathBuf {
        Config::config_dir().join("history.toml")
    }

    /// Carpeta donde se guardan las copias del historial si el autoguardado
    /// está apagado.
    pub fn history_dir() -> PathBuf {
        Config::config_dir().join("history")
    }

    pub fn load() -> Self {
        let path = Self::history_path();
        match std::fs::read_to_string(&path) {
            Ok(text) => toml::from_str(&text).unwrap_or_default(),
            Err(_) => Self::default(),
        }
    }

    pub fn save(&self) -> Result<(), String> {
        let dir = Config::config_dir();
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let text = toml::to_string_pretty(self).map_err(|e| e.to_string())?;
        std::fs::write(Self::history_path(), text).map_err(|e| e.to_string())
    }

    /// Añade una entrada al final y recorta a las últimas
    /// `MAX_HISTORY_ENTRIES` (las más recientes quedan al final).
    pub fn push(&mut self, entry: RecentEntry) {
        self.entries.push(entry);
        if self.entries.len() > MAX_HISTORY_ENTRIES {
            let excess = self.entries.len() - MAX_HISTORY_ENTRIES;
            self.entries.drain(0..excess);
        }
    }
}
