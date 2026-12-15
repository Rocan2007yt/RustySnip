//! Modelo de anotaciones del Hito 2: todavía SIN implementar.
//!
//! Diseño previsto (spec §4.6): anotaciones vectoriales no destructivas
//! sobre la imagen original, rasterizadas solo al copiar/exportar
//! (trazos con `tiny-skia`, texto con `ab_glyph`).

/// Hueco del Hito 2.
pub struct AnnotationsPlaceholder;

impl AnnotationsPlaceholder {
    pub const AVAILABLE: bool = false;
}
