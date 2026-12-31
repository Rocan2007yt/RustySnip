//! Captura fija con `xcap` (spec §4.1): todos los monitores, en píxeles
//! físicos, **antes** de mostrar el overlay.

use super::{CaptureError, MonitorCapture};
use crate::geometry::{MonitorInfo, PhysicalRect};

/// Backend de captura fija sobre `xcap`.
pub struct XcapStillCapture;

impl XcapStillCapture {
    /// Captura cada monitor una vez y devuelve su imagen junto a sus
    /// límites físicos (x/y pueden ser negativos) y su factor DPI.
    pub fn capture_monitors(&self) -> Result<Vec<MonitorCapture>, CaptureError> {
        let monitors = xcap::Monitor::all().map_err(|e| CaptureError::Backend(e.to_string()))?;
        if monitors.is_empty() {
            return Err(CaptureError::NoMonitors);
        }

        let mut captures = Vec::with_capacity(monitors.len());
        for (index, monitor) in monitors.iter().enumerate() {
            let image = monitor
                .capture_image()
                .map_err(|e| CaptureError::Backend(e.to_string()))?;
            let x = monitor
                .x()
                .map_err(|e| CaptureError::Backend(e.to_string()))?;
            let y = monitor
                .y()
                .map_err(|e| CaptureError::Backend(e.to_string()))?;
            let scale = monitor.scale_factor().unwrap_or(1.0);
            let name = monitor
                .name()
                .unwrap_or_else(|_| format!("Monitor {index}"));
            let is_primary = monitor.is_primary().unwrap_or(index == 0);
            captures.push(MonitorCapture {
                info: MonitorInfo {
                    id: format!("xcap-{index}"),
                    name,
                    // Los límites mandan sobre la foto: el recorte se hace
                    // contra píxeles reales de la imagen capturada.
                    bounds: PhysicalRect::new(x, y, image.width(), image.height()),
                    scale_factor: scale,
                    is_primary,
                },
                image,
            });
        }
        Ok(captures)
    }
}

/// Atajo funcional usado por la app.
///
/// En Linux/Wayland, `xcap` (vía libwayshot) puede entrar en pánico en
/// compositores no soportados en vez de devolver error: se captura el
/// pánico y se convierte en un error claro, nunca un crash.
pub fn capture_all_monitors() -> Result<Vec<MonitorCapture>, CaptureError> {
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        XcapStillCapture.capture_monitors()
    }));
    match result {
        Ok(inner) => inner,
        Err(_) => {
            let message = if cfg!(target_os = "linux") {
                "la captura no es compatible con este servidor gráfico; prueba una sesión X11"
            } else if cfg!(target_os = "macos") {
                "falló la captura de pantalla; comprueba el permiso de Grabación de pantalla en Ajustes del Sistema"
            } else {
                "falló el backend de captura; comprueba que la sesión de escritorio esté activa"
            };
            Err(CaptureError::Backend(message.to_string()))
        }
    }
}
