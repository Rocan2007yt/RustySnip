//! Copia al portapapeles con `arboard` (en Windows: `CF_DIB`/`CF_BITMAP`).
//! Es el formato estándar que aceptan Paint, Discord, Word y el navegador.

use std::borrow::Cow;

use image::RgbaImage;

#[derive(Debug, thiserror::Error)]
pub enum ClipboardError {
    #[error("no se pudo abrir el portapapeles: {0}")]
    Open(String),
    #[error("no se pudo copiar la imagen al portapapeles: {0}")]
    Copy(String),
}

/// Copia texto plano (para OCR y para el selector de color).
pub fn copy_text(text: &str) -> Result<(), ClipboardError> {
    let mut clipboard =
        arboard::Clipboard::new().map_err(|e| ClipboardError::Open(e.to_string()))?;
    clipboard
        .set_text(text.to_string())
        .map_err(|e| ClipboardError::Copy(e.to_string()))
}

pub fn copy_image(image: &RgbaImage) -> Result<(), ClipboardError> {
    let mut clipboard =
        arboard::Clipboard::new().map_err(|e| ClipboardError::Open(e.to_string()))?;
    let data = arboard::ImageData {
        width: image.width() as usize,
        height: image.height() as usize,
        bytes: Cow::Borrowed(image.as_raw()),
    };
    clipboard
        .set_image(data)
        .map_err(|e| ClipboardError::Copy(e.to_string()))
}
