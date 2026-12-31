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

// X11/Wayland conservan el contenido en la aplicación que lo publica.
// Mantener vivo el objeto hasta salir, no sólo durante cada llamada.
thread_local! {
    static CLIPBOARD: std::cell::RefCell<Option<arboard::Clipboard>> = const {
        std::cell::RefCell::new(None)
    };
}

fn with_clipboard<T>(
    f: impl FnOnce(&mut arboard::Clipboard) -> Result<T, arboard::Error>,
) -> Result<T, ClipboardError> {
    CLIPBOARD.with(|slot| {
        let mut slot = slot.borrow_mut();
        if slot.is_none() {
            *slot =
                Some(arboard::Clipboard::new().map_err(|e| ClipboardError::Open(e.to_string()))?);
        }
        f(slot.as_mut().expect("clipboard initialized"))
            .map_err(|e| ClipboardError::Copy(e.to_string()))
    })
}

/// Soltar antes de salir del bucle de winit.
pub fn release() {
    CLIPBOARD.with(|slot| {
        slot.borrow_mut().take();
    });
}

/// Copia texto plano (para OCR y para el selector de color).
pub fn copy_text(text: &str) -> Result<(), ClipboardError> {
    with_clipboard(|clipboard| clipboard.set_text(text.to_string()))
}

pub fn copy_image(image: &RgbaImage) -> Result<(), ClipboardError> {
    let data = arboard::ImageData {
        width: image.width() as usize,
        height: image.height() as usize,
        bytes: Cow::Borrowed(image.as_raw()),
    };
    with_clipboard(|clipboard| clipboard.set_image(data))
}
