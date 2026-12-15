//! Hito 4 (vídeo/GIF): todavía SIN implementar.
//!
//! Aquí vivirá la barra de control de grabación y la vista previa MP4/GIF.
//! El backend de captura de vídeo (`windows-capture`/WGC) se conectará a
//! través del trait `capture::VideoCaptureBackend`.

/// Hueco del Hito 4.
pub struct RecorderUiPlaceholder;

impl RecorderUiPlaceholder {
    pub const AVAILABLE: bool = false;
}
