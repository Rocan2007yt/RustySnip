//! Enumeración de ventanas para el modo "Ventana".
//!
//! Se apoya en `xcap::Window` (en Windows usa los límites reales de la
//! ventana vía DWM/GDI según su backend) y filtra: ventanas propias,
//! minimizadas, sin título (overlays del sistema) y degeneradas.
//! La lista se toma al congelar la pantalla; el acierto es por posición
//! sobre la imagen congelada, así que si una ventana se mueve después,
//! se captura lo que se veía en la foto (spec §3.4).

use super::CaptureError;
use crate::geometry::{PhysicalPoint, PhysicalRect};

#[derive(Debug, Clone, PartialEq)]
pub struct WindowInfo {
    pub rect: PhysicalRect,
    pub title: String,
    #[allow(dead_code)]
    pub pid: u32,
}

/// Lista las ventanas capturables en orden de frente a fondo (xcap ya las
/// devuelve en orden Z). La primera que contiene un punto es la visible.
pub fn list_windows() -> Result<Vec<WindowInfo>, CaptureError> {
    let own_pid = std::process::id();
    let windows = xcap::Window::all().map_err(|e| CaptureError::Backend(e.to_string()))?;

    let mut out = Vec::new();
    for window in &windows {
        let pid = window.pid().unwrap_or(0);
        if pid == own_pid {
            continue; // nunca capturarnos a nosotros mismos (ni el overlay)
        }
        if window.is_minimized().unwrap_or(false) {
            continue;
        }
        let title = window.title().unwrap_or_default();
        if title.trim().is_empty() {
            continue; // overlays del sistema sin título: no son útiles
        }
        let (Ok(x), Ok(y), Ok(w), Ok(h)) =
            (window.x(), window.y(), window.width(), window.height())
        else {
            continue;
        };
        if w == 0 || h == 0 {
            continue;
        }
        out.push(WindowInfo {
            rect: PhysicalRect::new(x, y, w, h),
            title,
            pid,
        });
    }
    Ok(out)
}

/// Ventana superior visible que contiene el punto físico dado.
pub fn window_at(windows: &[WindowInfo], point: PhysicalPoint) -> Option<&WindowInfo> {
    windows.iter().find(|w| w.rect.contains(point))
}
