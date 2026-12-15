//! Capa de captura. En el Hito 1 solo se construye la captura fija (`still`);
//! el trait deja el hueco para el backend de vídeo del Hito 4 (`windows-capture`).

pub mod still;
pub mod windows;

use image::RgbaImage;

use crate::geometry::MonitorInfo;

pub use still::{XcapStillCapture, capture_all_monitors};
pub use windows::{WindowInfo, list_windows, window_at};

#[derive(Debug, thiserror::Error)]
pub enum CaptureError {
    #[error("no se pudo capturar la pantalla: {0}")]
    Backend(String),
    #[error("no se encontró ningún monitor")]
    NoMonitors,
}

/// Una captura congelada de un monitor (imagen = píxeles físicos del monitor).
#[derive(Debug, Clone)]
pub struct MonitorCapture {
    pub info: MonitorInfo,
    pub image: RgbaImage,
}

/// Hueco para el Hito 4: grabación con Windows Graphics Capture.
/// No se implementa en esta entrega.
pub trait VideoCaptureBackend: Send {
    fn is_available(&self) -> bool {
        false
    }
}
