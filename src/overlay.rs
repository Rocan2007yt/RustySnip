//! Estado y lógica pura del overlay de selección (spec §3.3-3.4).
//! El renderizado vive en `app.rs`; aquí solo hay conversiones y decisiones
//! testeables sin ventana.

use crate::config::Config;
use crate::geometry::{LogicalPoint, LogicalRect, MonitorInfo, PhysicalPoint, PhysicalRect};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CaptureMode {
    #[default]
    Rectangle,
    Freeform,
    Window,
    Fullscreen,
    /// Pipeta de color sobre la pantalla congelada (Hito 3).
    ColorPicker,
}

impl CaptureMode {
    pub fn from_config(config: &Config) -> Self {
        match config.capture.default_mode.as_str() {
            "freeform" => Self::Freeform,
            "window" => Self::Window,
            "fullscreen" => Self::Fullscreen,
            "color" => Self::ColorPicker,
            _ => Self::Rectangle,
        }
    }

    pub fn code(self) -> &'static str {
        match self {
            CaptureMode::Rectangle => "rectangle",
            CaptureMode::Freeform => "freeform",
            CaptureMode::Window => "window",
            CaptureMode::Fullscreen => "fullscreen",
            CaptureMode::ColorPicker => "color",
        }
    }
}

/// Resultado confirmado por el usuario en el overlay.
#[derive(Clone, Debug, PartialEq)]
pub enum ConfirmedSelection {
    /// Rectángulo en píxeles físicos globales.
    Rect(PhysicalRect),
    /// Polígono de forma libre en píxeles físicos globales.
    Polygon(Vec<PhysicalPoint>),
    /// Rectángulo con marcado rápido: trazos a mano alzada ya en píxeles
    /// físicos globales (se aplican sobre el recorte al confirmar).
    Marked {
        rect: PhysicalRect,
        strokes: Vec<Vec<PhysicalPoint>>,
    },
}

/// Estado de la selección en curso. Los puntos de arrastre son **lógicos y
/// locales al viewport** donde empezó el arrastre; se convierten a físicos
/// al confirmar (o en cada muestra, para la forma libre).
#[derive(Debug, Default)]
pub struct SelectionSession {
    pub mode: CaptureMode,
    /// Inicio del arrastre (rectángulo), coordenadas del viewport activo.
    pub drag_start: Option<LogicalPoint>,
    pub drag_current: Option<LogicalPoint>,
    /// Puntos de la forma libre (viewport activo), en orden de dibujo.
    pub freeform_local: Vec<LogicalPoint>,
    /// Selección por teclado (viewport activo): origen y esquina opuesta.
    pub keyboard_start: Option<LogicalPoint>,
    pub keyboard_end: Option<LogicalPoint>,
    /// Marcado rápido activado (Hito 3): tras arrastrar el rectángulo,
    /// permite dibujar trazos sobre él antes de confirmar.
    pub marking_enabled: bool,
    /// Rectángulo completado en espera de marcado (físico y lógico local).
    pub mark_rect: Option<PhysicalRect>,
    pub mark_rect_local: Option<LogicalRect>,
    /// Trazos de marcado ya terminados (lógicos locales al viewport).
    pub mark_strokes: Vec<Vec<LogicalPoint>>,
    /// Trazo en curso.
    pub mark_current: Option<Vec<LogicalPoint>>,
    /// La barra flotante pidió confirmar el marcado.
    pub mark_confirm_requested: bool,
}

impl SelectionSession {
    pub fn new(mode: CaptureMode) -> Self {
        Self {
            mode,
            ..Default::default()
        }
    }

    pub fn set_mode(&mut self, mode: CaptureMode) {
        self.mode = mode;
        self.clear_selection();
    }

    pub fn clear_selection(&mut self) {
        self.drag_start = None;
        self.drag_current = None;
        self.freeform_local.clear();
        self.keyboard_start = None;
        self.keyboard_end = None;
        self.clear_marking();
    }

    /// Abandona el subestado de marcado rápido (vuelve a selección normal).
    pub fn clear_marking(&mut self) {
        self.mark_rect = None;
        self.mark_rect_local = None;
        self.mark_strokes.clear();
        self.mark_current = None;
        self.mark_confirm_requested = false;
    }

    /// Rectángulo lógico actual (arrastre o teclado), normalizado.
    pub fn current_logical_rect(&self) -> Option<LogicalRect> {
        let (a, b) = match (self.drag_start, self.drag_current) {
            (Some(a), Some(b)) => (a, b),
            _ => (self.keyboard_start?, self.keyboard_end?),
        };
        Some(LogicalRect::new(
            a.x.min(b.x),
            a.y.min(b.y),
            (a.x - b.x).abs(),
            (a.y - b.y).abs(),
        ))
    }
}

/// Ajusta el extremo de un arrastre para que el rectángulo sea cuadrado
/// (Mayús durante el arrastre, spec §3.3).
pub fn square_end(start: LogicalPoint, end: LogicalPoint) -> LogicalPoint {
    let dx = end.x - start.x;
    let dy = end.y - start.y;
    let side = dx.abs().max(dy.abs());
    LogicalPoint::new(
        start.x + if dx < 0.0 { -side } else { side },
        start.y + if dy < 0.0 { -side } else { side },
    )
}

/// Convierte el rectángulo lógico local de un monitor a píxeles físicos
/// globales, listo para recortar la imagen virtual.
pub fn physical_rect_from_local(monitor: &MonitorInfo, rect: LogicalRect) -> PhysicalRect {
    let a = LogicalPoint::new(rect.x, rect.y);
    let b = LogicalPoint::new(rect.right(), rect.bottom());
    monitor.physical_rect_from_local_points(a, b)
}

/// Convierte los puntos de la forma libre (lógicos locales) a píxeles
/// físicos globales.
pub fn physical_polygon_from_local(
    monitor: &MonitorInfo,
    points: &[LogicalPoint],
) -> Vec<PhysicalPoint> {
    points
        .iter()
        .map(|&p| monitor.physical_point_from_local(p))
        .collect()
}

/// Tamaño mínimo aceptado: 2×2 px; un clic accidental no genera captura.
pub fn is_usable_rect(rect: &PhysicalRect) -> bool {
    rect.width >= 2 && rect.height >= 2
}

/// RGB (0-255) a HSL: (grados 0-360, saturación %, luminancia %).
pub fn rgb_to_hsl(r: u8, g: u8, b: u8) -> (u16, u8, u8) {
    let (r, g, b) = (r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0);
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let delta = max - min;
    let lightness = (max + min) / 2.0;
    let saturation = if delta == 0.0 {
        0.0
    } else {
        delta / (1.0 - (2.0 * lightness - 1.0).abs())
    };
    let hue = if delta == 0.0 {
        0.0
    } else if max == r {
        (((g - b) / delta) % 6.0 + 6.0) % 6.0 * 60.0
    } else if max == g {
        ((b - r) / delta + 2.0) * 60.0
    } else {
        ((r - g) / delta + 4.0) * 60.0
    };
    (
        hue.round() as u16 % 360,
        (saturation * 100.0).round() as u8,
        (lightness * 100.0).round() as u8,
    )
}
