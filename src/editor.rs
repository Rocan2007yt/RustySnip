//! Editor de la captura (Hito 2): estado, herramientas y caché de vista previa.
//!
//! La imagen original nunca se toca al anotar: `annotations` son objetos
//! vectoriales y `flattened()` los quema con `annotations::rasterize`
//! (misma ruta que copiar/exportar). Recortar sí transforma la original
//! (las anotaciones se desplazan/recortan, el historial se limpia).

use std::path::PathBuf;

use egui::{Color32, TextureHandle, Vec2};
use image::RgbaImage;

use crate::annotations::{Annotation, History, cropped_annotations, rasterize};
use crate::geometry::{PhysicalPoint, PhysicalRect};
use crate::image_ops::crop_virtual;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tool {
    #[default]
    Pen,
    Highlighter,
    Eraser,
    Line,
    Arrow,
    Rectangle,
    Ellipse,
    Text,
    Emoji,
    Pixelate,
    Redaction,
    Crop,
    Pan,
}

/// Dibujo en curso (todavía no es una anotación confirmada).
#[derive(Clone, Debug)]
pub enum ActiveDraw {
    /// Trazo libre (lápiz/resaltador), puntos ya en píxeles de imagen.
    Stroke(Vec<PhysicalPoint>),
    /// Forma (línea/flecha/rectángulo/elipse) entre dos esquinas.
    Shape {
        from: PhysicalPoint,
        to: PhysicalPoint,
    },
    /// Zona rectangular (pixelar/tachar/recortar).
    Rect {
        from: PhysicalPoint,
        to: PhysicalPoint,
    },
}

#[derive(Clone, Debug)]
pub struct EditorSettings {
    pub tool: Tool,
    pub color: Color32,
    /// Grosor de lápiz/resaltador/formas y radio del borrador.
    pub width: f32,
    pub text: String,
    pub text_size: f32,
    pub emoji: String,
    /// Tamaño de bloque del pixelado.
    pub block: u32,
}

impl Default for EditorSettings {
    fn default() -> Self {
        Self {
            tool: Tool::Pen,
            color: Color32::from_rgb(255, 120, 0),
            width: 6.0,
            text: "Texto".to_string(),
            text_size: 40.0,
            emoji: "\u{1F600}".to_string(),
            block: 16,
        }
    }
}

impl EditorSettings {
    pub fn color_rgba(&self) -> [u8; 4] {
        self.color.to_array()
    }

    /// Color efectivo según la herramienta (el resaltador es semitransparente).
    pub fn effective_color(&self) -> [u8; 4] {
        if self.tool == Tool::Highlighter {
            let [r, g, b, _] = self.color.to_array();
            [r, g, b, 110]
        } else {
            self.color_rgba()
        }
    }
}

pub struct EditorState {
    pub original: RgbaImage,
    pub annotations: Vec<Annotation>,
    pub history: History,
    pub settings: EditorSettings,
    /// Zoom relativo al ajuste a ventana (1.0 = "encajar").
    pub zoom: f32,
    /// Desplazamiento de la vista, en puntos lógicos de egui.
    pub pan: Vec2,
    pub active: Option<ActiveDraw>,
    /// Última ruta usada al guardar (para "Guardar" sin diálogo).
    pub last_saved_path: Option<PathBuf>,
    pub status: String,
    flattened_cache: Option<RgbaImage>,
    texture: Option<TextureHandle>,
    texture_counter: u64,
    revision: u64,
}

impl EditorState {
    pub fn new(image: RgbaImage) -> Self {
        Self {
            original: image,
            annotations: Vec::new(),
            history: History::default(),
            settings: EditorSettings::default(),
            zoom: 1.0,
            pan: Vec2::ZERO,
            active: None,
            last_saved_path: None,
            status: String::new(),
            flattened_cache: None,
            texture: None,
            texture_counter: 0,
            revision: 0,
        }
    }

    pub fn revision(&self) -> u64 {
        self.revision
    }

    pub fn invalidate(&mut self) {
        self.revision = self.revision.wrapping_add(1);
        self.flattened_cache = None;
        self.texture = None;
    }

    /// Imagen con las anotaciones aplicadas (cacheada hasta el próximo cambio).
    pub fn flattened(&mut self) -> &RgbaImage {
        if self.flattened_cache.is_none() {
            self.flattened_cache = Some(rasterize(&self.original, &self.annotations));
        }
        self.flattened_cache.as_ref().unwrap_or(&self.original)
    }

    /// Textura egui de la imagen aplanada (para pintar el lienzo).
    pub fn texture(&mut self, ctx: &egui::Context) -> TextureHandle {
        if self.texture.is_none() {
            let flat = self.flattened().clone();
            let color_image = egui::ColorImage::from_rgba_unmultiplied(
                [flat.width() as usize, flat.height() as usize],
                flat.as_raw(),
            );
            let name = format!("rustysnip-editor-{}", self.texture_counter);
            self.texture_counter = self.texture_counter.saturating_add(1);
            self.texture = Some(ctx.load_texture(name, color_image, egui::TextureOptions::LINEAR));
        }
        self.texture.clone().unwrap_or_else(|| {
            ctx.load_texture(
                "rustysnip-editor-fallback",
                egui::ColorImage::new([1, 1], vec![Color32::TRANSPARENT]),
                egui::TextureOptions::LINEAR,
            )
        })
    }

    pub fn add_annotation(&mut self, annotation: Annotation) {
        self.history.record_added(&annotation);
        self.annotations.push(annotation);
        self.invalidate();
    }

    /// Borra la anotación nº `index` (registrando el borrado para deshacer).
    pub fn remove_annotation(&mut self, index: usize) {
        if index < self.annotations.len() {
            let removed = self.annotations.remove(index);
            self.history.record_removed(&removed, index);
            self.invalidate();
        }
    }

    pub fn undo(&mut self) -> bool {
        let changed = self.history.undo(&mut self.annotations);
        if changed {
            self.invalidate();
        }
        changed
    }

    pub fn redo(&mut self) -> bool {
        let changed = self.history.redo(&mut self.annotations);
        if changed {
            self.invalidate();
        }
        changed
    }

    /// Índice (de arriba abajo) de la anotación que toca el punto, si hay.
    pub fn hit_index(&self, point: PhysicalPoint, radius: f32) -> Option<usize> {
        self.annotations
            .iter()
            .rposition(|ann| ann.hit_test(point, radius))
    }

    pub fn clear_annotations(&mut self) {
        if self.annotations.is_empty() {
            return;
        }
        self.annotations.clear();
        self.history.clear();
        self.invalidate();
    }

    /// Recorte posterior: nueva imagen original + anotaciones trasladadas.
    /// El historial se limpia (el recorte no se deshace con Ctrl+Z).
    pub fn apply_crop(&mut self, rect: PhysicalRect) {
        if rect.width < 2 || rect.height < 2 {
            return;
        }
        self.original = crop_virtual(&self.original, PhysicalPoint::new(0, 0), rect);
        self.annotations = cropped_annotations(&self.annotations, rect);
        self.history.clear();
        self.active = None;
        self.zoom = 1.0;
        self.pan = Vec2::ZERO;
        self.invalidate();
    }

    pub fn reset_view(&mut self) {
        self.zoom = 1.0;
        self.pan = Vec2::ZERO;
    }
}

/// Emojis para el selector rápido del editor.
pub const EMOJI_PRESETS: &[&str] = &[
    "😀", "😂", "😍", "🤔", "🔥", "✅", "❌", "⚠️", "⭐", "❤️", "👍", "👎", "🌟", "🚀", "👀", "❓",
    "❗", "✏️", "📌", "⚡", "🙂", "🙁", "💩",
];
