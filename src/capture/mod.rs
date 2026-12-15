//! Capa de captura: fija con `xcap` (Hito 1), vídeo de región con
//! `windows-capture`/WGC (Hito 4), audio WASAPI y exportación GIF.

pub mod audio;
pub mod gif;
pub mod still;
pub mod video;
pub mod windows;

use image::RgbaImage;

use crate::geometry::MonitorInfo;

pub use still::{XcapStillCapture, capture_all_monitors};
pub use video::{RecordCommand, RecordingSettings, RecordingStats, RegionRecorder, RegionRequest};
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

/// Backend de vídeo (Hito 4): ver `video::RegionRecorder`.
pub trait VideoCaptureBackend: Send {
    fn is_available(&self) -> bool {
        true
    }
}
