//! Modelo de anotaciones del editor (Hito 2, spec §4.6) y su rasterizado.
//!
//! Las anotaciones son **no destructivas**: viven como objetos sobre la
//! imagen original y solo se queman al copiar/exportar, con el mismo código
//! que genera la vista previa del editor (WYSIWYG a resolución nativa).
//!
//! El rasterizado de trazos/formas se hace por estampado de círculos con
//! borde suavizado sobre el `RgbaImage` (sin dependencias de dibujo);
//! el texto se dibuja con `ab_glyph` rellenando sus contornos.

use std::sync::OnceLock;

use ab_glyph::{Font, FontArc, OutlineCurve, Point, ScaleFont};
use image::{Rgba, RgbaImage};

use crate::geometry::{PhysicalPoint, PhysicalRect};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShapeKind {
    Line,
    Arrow,
    Rect,
    Ellipse,
}

/// Una anotación del editor. Las coordenadas son píxeles de la imagen
/// (el mismo espacio físico que las capturas; la imagen es el "monitor").
#[derive(Clone, Debug, PartialEq)]
pub enum Annotation {
    Stroke {
        points: Vec<PhysicalPoint>,
        color: [u8; 4],
        width: f32,
    },
    Highlight {
        points: Vec<PhysicalPoint>,
        color: [u8; 4],
        width: f32,
    },
    Shape {
        kind: ShapeKind,
        from: PhysicalPoint,
        to: PhysicalPoint,
        color: [u8; 4],
        width: f32,
    },
    Text {
        /// Esquina inferior izquierda del texto (baseline).
        pos: PhysicalPoint,
        text: String,
        size: f32,
        color: [u8; 4],
    },
    Emoji {
        pos: PhysicalPoint,
        emoji: String,
        size: f32,
    },
    Pixelate {
        rect: PhysicalRect,
        block: u32,
    },
    Redaction {
        rect: PhysicalRect,
        color: [u8; 4],
    },
}

impl Annotation {
    /// ¿Toca esta anotación al punto dado (para el borrador)? `radius` es
    /// el radio extra del propio borrador, en píxeles de imagen.
    pub fn hit_test(&self, point: PhysicalPoint, radius: f32) -> bool {
        let p = (point.x as f32, point.y as f32);
        match self {
            Annotation::Stroke { points, width, .. }
            | Annotation::Highlight { points, width, .. } => {
                let tol = *width / 2.0 + radius;
                points
                    .windows(2)
                    .any(|w| dist_point_segment(p, pt(w[0]), pt(w[1])) <= tol)
                    || (points.len() == 1 && dist(p, pt(points[0])) <= tol)
            }
            Annotation::Shape {
                kind,
                from,
                to,
                width,
                ..
            } => {
                let tol = *width / 2.0 + radius;
                let (a, b) = (pt(*from), pt(*to));
                match kind {
                    ShapeKind::Line | ShapeKind::Arrow => dist_point_segment(p, a, b) <= tol,
                    ShapeKind::Rect => {
                        let corners = [a, (b.0, a.1), b, (a.0, b.1)];
                        corners
                            .windows(2)
                            .chain(std::iter::once(&corners[..2]))
                            .any(|w| {
                                dist_point_segment(p, w[0], if w.len() > 1 { w[1] } else { w[0] })
                                    <= tol
                            })
                            || dist_point_segment(p, corners[3], corners[0]) <= tol
                    }
                    ShapeKind::Ellipse => {
                        let center = ((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0);
                        let rx = ((b.0 - a.0) / 2.0).abs().max(0.1);
                        let ry = ((b.1 - a.1) / 2.0).abs().max(0.1);
                        (0..72).any(|i| {
                            let t = i as f32 / 72.0 * std::f32::consts::TAU;
                            let q = (center.0 + rx * t.cos(), center.1 + ry * t.sin());
                            dist(p, q) <= tol
                        })
                    }
                }
            }
            Annotation::Text {
                pos, text, size, ..
            }
            | Annotation::Emoji {
                pos,
                emoji: text,
                size,
                ..
            } => {
                let est_w = (text.chars().count() as f32 * size * 0.65).max(*size);
                let x0 = pos.x as f32 - radius;
                let x1 = pos.x as f32 + est_w + radius;
                let y0 = pos.y as f32 - *size - radius;
                let y1 = pos.y as f32 + radius * 0.4;
                p.0 >= x0 && p.0 <= x1 && p.1 >= y0 && p.1 <= y1
            }
            Annotation::Pixelate { rect, .. } | Annotation::Redaction { rect, .. } => {
                point_in_rect_expanded(p, *rect, radius)
            }
        }
    }
}

fn pt(p: PhysicalPoint) -> (f32, f32) {
    (p.x as f32, p.y as f32)
}

fn dist(a: (f32, f32), b: (f32, f32)) -> f32 {
    ((a.0 - b.0).powi(2) + (a.1 - b.1).powi(2)).sqrt()
}

fn dist_point_segment(p: (f32, f32), a: (f32, f32), b: (f32, f32)) -> f32 {
    let ab = (b.0 - a.0, b.1 - a.1);
    let len2 = ab.0 * ab.0 + ab.1 * ab.1;
    if len2 == 0.0 {
        return dist(p, a);
    }
    let t = (((p.0 - a.0) * ab.0 + (p.1 - a.1) * ab.1) / len2).clamp(0.0, 1.0);
    dist(p, (a.0 + ab.0 * t, a.1 + ab.1 * t))
}

fn point_in_rect_expanded(p: (f32, f32), rect: PhysicalRect, radius: f32) -> bool {
    p.0 >= rect.x as f32 - radius
        && p.0 <= rect.right() as f32 + radius
        && p.1 >= rect.y as f32 - radius
        && p.1 <= rect.bottom() as f32 + radius
}

// ---------------------------------------------------------------------------
// Historial deshacer/rehacer
// ---------------------------------------------------------------------------

#[derive(Clone, Debug)]
enum HistoryAction {
    /// Se añadió esta anotación (al final).
    Added(Annotation),
    /// Se eliminó esta anotación en el índice dado.
    Removed(Annotation, usize),
}

/// Pilas de deshacer/rehacer del editor.
#[derive(Debug, Default)]
pub struct History {
    undo_stack: Vec<HistoryAction>,
    redo_stack: Vec<HistoryAction>,
}

impl History {
    pub fn can_undo(&self) -> bool {
        !self.undo_stack.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo_stack.is_empty()
    }

    pub fn record_added(&mut self, annotation: &Annotation) {
        self.undo_stack
            .push(HistoryAction::Added(annotation.clone()));
        self.redo_stack.clear();
    }

    pub fn record_removed(&mut self, annotation: &Annotation, index: usize) {
        self.undo_stack
            .push(HistoryAction::Removed(annotation.clone(), index));
        self.redo_stack.clear();
    }

    pub fn clear(&mut self) {
        self.undo_stack.clear();
        self.redo_stack.clear();
    }

    /// Deshace la última acción sobre `annotations`. Devuelve si hubo cambio.
    pub fn undo(&mut self, annotations: &mut Vec<Annotation>) -> bool {
        let Some(action) = self.undo_stack.pop() else {
            return false;
        };
        match action {
            HistoryAction::Added(annotation) => {
                // Deshacer una inserción = quitarla; rehacer = volver a insertarla.
                if let Some(index) = annotations.iter().rposition(|a| *a == annotation) {
                    annotations.remove(index);
                    self.redo_stack.push(HistoryAction::Added(annotation));
                }
            }
            HistoryAction::Removed(annotation, index) => {
                // Deshacer un borrado = reinsertarla; rehacer = volver a borrarla.
                let at = index.min(annotations.len());
                annotations.insert(at, annotation.clone());
                self.redo_stack
                    .push(HistoryAction::Removed(annotation, index));
            }
        }
        true
    }

    /// Rehace la última acción deshecha.
    pub fn redo(&mut self, annotations: &mut Vec<Annotation>) -> bool {
        let Some(action) = self.redo_stack.pop() else {
            return false;
        };
        match action {
            HistoryAction::Added(annotation) => {
                annotations.push(annotation.clone());
                self.undo_stack.push(HistoryAction::Added(annotation));
            }
            HistoryAction::Removed(annotation, index) => {
                if index < annotations.len() && annotations[index] == annotation {
                    annotations.remove(index);
                } else if let Some(at) = annotations.iter().rposition(|a| *a == annotation) {
                    annotations.remove(at);
                }
                self.undo_stack
                    .push(HistoryAction::Removed(annotation, index));
            }
        }
        true
    }
}

// ---------------------------------------------------------------------------
// Recorte posterior: traslada (y recorta) las anotaciones
// ---------------------------------------------------------------------------

/// Devuelve las anotaciones desplazadas al nuevo origen tras recortar por
/// `crop` (coordenadas de la imagen anterior). Los trazos conservan sus
/// puntos aunque queden fuera (el rasterizado los ignora/clipa); los
/// rectángulos de pixelado/tachado se intersectan con el recorte.
pub fn cropped_annotations(annotations: &[Annotation], crop: PhysicalRect) -> Vec<Annotation> {
    fn shift(p: PhysicalPoint, crop: PhysicalRect) -> PhysicalPoint {
        PhysicalPoint::new(p.x - crop.x, p.y - crop.y)
    }
    fn shift_rect(rect: PhysicalRect, crop: PhysicalRect) -> Option<PhysicalRect> {
        let visible = rect.intersection(&crop)?;
        Some(PhysicalRect::new(
            visible.x - crop.x,
            visible.y - crop.y,
            visible.width,
            visible.height,
        ))
    }

    annotations
        .iter()
        .filter_map(|ann| match ann {
            Annotation::Stroke {
                points,
                color,
                width,
            } => Some(Annotation::Stroke {
                points: points.iter().map(|&p| shift(p, crop)).collect(),
                color: *color,
                width: *width,
            }),
            Annotation::Highlight {
                points,
                color,
                width,
            } => Some(Annotation::Highlight {
                points: points.iter().map(|&p| shift(p, crop)).collect(),
                color: *color,
                width: *width,
            }),
            Annotation::Shape {
                kind,
                from,
                to,
                color,
                width,
            } => Some(Annotation::Shape {
                kind: *kind,
                from: shift(*from, crop),
                to: shift(*to, crop),
                color: *color,
                width: *width,
            }),
            Annotation::Text {
                pos,
                text,
                size,
                color,
            } => Some(Annotation::Text {
                pos: shift(*pos, crop),
                text: text.clone(),
                size: *size,
                color: *color,
            }),
            Annotation::Emoji { pos, emoji, size } => Some(Annotation::Emoji {
                pos: shift(*pos, crop),
                emoji: emoji.clone(),
                size: *size,
            }),
            Annotation::Pixelate { rect, block } => {
                shift_rect(*rect, crop).map(|r| Annotation::Pixelate {
                    rect: r,
                    block: *block,
                })
            }
            Annotation::Redaction { rect, color } => {
                shift_rect(*rect, crop).map(|r| Annotation::Redaction {
                    rect: r,
                    color: *color,
                })
            }
        })
        .collect()
}

// ---------------------------------------------------------------------------
// Rasterizado
// ---------------------------------------------------------------------------

/// Quema las anotaciones sobre una copia de `base`, en orden de creación.
/// Es la única vía de exportación: lo que se ve en el editor es lo que sale.
pub fn rasterize(base: &RgbaImage, annotations: &[Annotation]) -> RgbaImage {
    let mut img = base.clone();
    for ann in annotations {
        apply(&mut img, ann);
    }
    img
}

fn apply(img: &mut RgbaImage, ann: &Annotation) {
    match ann {
        Annotation::Stroke {
            points,
            color,
            width,
        }
        | Annotation::Highlight {
            points,
            color,
            width,
        } => {
            stamp_polyline(img, points, *width, *color);
        }
        Annotation::Shape {
            kind,
            from,
            to,
            color,
            width,
        } => match kind {
            ShapeKind::Line => stamp_segment(img, pt(*from), pt(*to), *width, *color),
            ShapeKind::Arrow => {
                stamp_segment(img, pt(*from), pt(*to), *width, *color);
                let (a, b) = (pt(*from), pt(*to));
                let dir = (b.0 - a.0, b.1 - a.1);
                let len = (dir.0 * dir.0 + dir.1 * dir.1).sqrt().max(0.001);
                let dir = (dir.0 / len, dir.1 / len);
                let head = (*width * 3.0).max(12.0).min(len * 0.45 + 4.0);
                for sign in [-1.0f32, 1.0] {
                    let ang = 0.45 * sign;
                    let rot = (
                        dir.0 * ang.cos() - dir.1 * ang.sin(),
                        dir.0 * ang.sin() + dir.1 * ang.cos(),
                    );
                    let tip = (b.0 - rot.0 * head, b.1 - rot.1 * head);
                    stamp_segment(img, b, tip, *width, *color);
                }
            }
            ShapeKind::Rect => {
                let (a, b) = (pt(*from), pt(*to));
                let corners = [a, (b.0, a.1), b, (a.0, b.1)];
                for i in 0..4 {
                    stamp_segment(img, corners[i], corners[(i + 1) % 4], *width, *color);
                }
            }
            ShapeKind::Ellipse => {
                let (a, b) = (pt(*from), pt(*to));
                let center = ((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0);
                let rx = ((b.0 - a.0) / 2.0).abs();
                let ry = ((b.1 - a.1) / 2.0).abs();
                let steps = 96;
                let point_at = |i: usize| {
                    let t = i as f32 / steps as f32 * std::f32::consts::TAU;
                    (center.0 + rx * t.cos(), center.1 + ry * t.sin())
                };
                for i in 0..=steps {
                    stamp_segment(
                        img,
                        point_at(i % steps),
                        point_at((i + 1) % steps),
                        *width,
                        *color,
                    );
                }
            }
        },
        Annotation::Text {
            pos,
            text,
            size,
            color,
        } => {
            draw_text(img, *pos, text, *size, *color, false);
        }
        Annotation::Emoji { pos, emoji, size } => {
            draw_text(img, *pos, emoji, *size, [255, 255, 255, 255], true);
        }
        Annotation::Pixelate { rect, block } => pixelate(img, *rect, *block),
        Annotation::Redaction { rect, color } => fill_rect_blend(img, *rect, *color),
    }
}

/// Composición normal (src-over) con cobertura extra (0..=1) para suavizar bordes.
fn blend_pixel(img: &mut RgbaImage, x: i32, y: i32, color: [u8; 4], coverage: f32) {
    if x < 0 || y < 0 || x as u32 >= img.width() || y as u32 >= img.height() {
        return;
    }
    let cov = coverage.clamp(0.0, 1.0);
    if cov <= 0.0 {
        return;
    }
    let sa = (color[3] as f32 / 255.0) * cov;
    if sa <= 0.0 {
        return;
    }
    let px = img.get_pixel_mut(x as u32, y as u32);
    let da = px[3] as f32 / 255.0;
    let out_a = sa + da * (1.0 - sa);
    if out_a <= 0.0 {
        *px = Rgba([0, 0, 0, 0]);
        return;
    }
    for c in 0..3 {
        let s = color[c] as f32 / 255.0;
        let d = px[c] as f32 / 255.0;
        px[c] = (((s * sa + d * da * (1.0 - sa)) / out_a) * 255.0).round() as u8;
    }
    px[3] = (out_a * 255.0).round() as u8;
}

fn stamp_circle(img: &mut RgbaImage, center: (f32, f32), radius: f32, color: [u8; 4]) {
    let r = radius.max(0.1);
    let x0 = (center.0 - r - 1.0).floor() as i32;
    let x1 = (center.0 + r + 1.0).ceil() as i32;
    let y0 = (center.1 - r - 1.0).floor() as i32;
    let y1 = (center.1 + r + 1.0).ceil() as i32;
    for y in y0..=y1 {
        for x in x0..=x1 {
            let d = dist((x as f32 + 0.5, y as f32 + 0.5), center);
            let coverage = (r + 0.5 - d).clamp(0.0, 1.0);
            if coverage > 0.0 {
                blend_pixel(img, x, y, color, coverage);
            }
        }
    }
}

fn stamp_segment(img: &mut RgbaImage, a: (f32, f32), b: (f32, f32), width: f32, color: [u8; 4]) {
    let steps = (dist(a, b) / 0.5).ceil().max(1.0) as usize;
    for i in 0..=steps {
        let t = i as f32 / steps as f32;
        let p = (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t);
        stamp_circle(img, p, width / 2.0, color);
    }
}

fn stamp_polyline(img: &mut RgbaImage, points: &[PhysicalPoint], width: f32, color: [u8; 4]) {
    if points.is_empty() {
        return;
    }
    if points.len() == 1 {
        stamp_circle(img, pt(points[0]), width / 2.0, color);
        return;
    }
    for pair in points.windows(2) {
        stamp_segment(img, pt(pair[0]), pt(pair[1]), width, color);
    }
}

fn pixelate(img: &mut RgbaImage, rect: PhysicalRect, block: u32) {
    if block == 0 || rect.is_empty() {
        return;
    }
    let x0 = rect.x.max(0);
    let y0 = rect.y.max(0);
    let x1 = rect.right().min(img.width() as i32);
    let y1 = rect.bottom().min(img.height() as i32);
    if x1 <= x0 || y1 <= y0 {
        return;
    }
    let snapshot = img.clone();
    let b = block as i32;
    let mut by = y0;
    while by < y1 {
        let mut bx = x0;
        while bx < x1 {
            let (sum_r, sum_g, sum_b, sum_a, count) = {
                let mut acc = (0u64, 0u64, 0u64, 0u64, 0u64);
                for y in by..(by + b).min(y1) {
                    for x in bx..(bx + b).min(x1) {
                        let p = snapshot.get_pixel(x as u32, y as u32).0;
                        acc.0 += u64::from(p[0]);
                        acc.1 += u64::from(p[1]);
                        acc.2 += u64::from(p[2]);
                        acc.3 += u64::from(p[3]);
                        acc.4 += 1;
                    }
                }
                acc
            };
            if let (Some(avg_r), Some(avg_g), Some(avg_b), Some(avg_a)) = (
                sum_r.checked_div(count),
                sum_g.checked_div(count),
                sum_b.checked_div(count),
                sum_a.checked_div(count),
            ) {
                let avg = [avg_r as u8, avg_g as u8, avg_b as u8, avg_a as u8];
                for y in by..(by + b).min(y1) {
                    for x in bx..(bx + b).min(x1) {
                        img.put_pixel(x as u32, y as u32, Rgba(avg));
                    }
                }
            }
            bx += b;
        }
        by += b;
    }
}

fn fill_rect_blend(img: &mut RgbaImage, rect: PhysicalRect, color: [u8; 4]) {
    for y in rect.y.max(0)..rect.bottom().min(img.height() as i32) {
        for x in rect.x.max(0)..rect.right().min(img.width() as i32) {
            blend_pixel(img, x, y, color, 1.0);
        }
    }
}

// ---------------------------------------------------------------------------
// Texto / emoji con ab_glyph
// ---------------------------------------------------------------------------

static TEXT_FONT: OnceLock<Option<FontArc>> = OnceLock::new();
static EMOJI_FONT: OnceLock<Option<FontArc>> = OnceLock::new();

fn load_font_from(paths: &[&str]) -> Option<FontArc> {
    for path in paths {
        if let Ok(bytes) = std::fs::read(path) {
            // FontArc::try_from_slice exige &'static [u8]: la fuente se carga
            // una sola vez en el programa, así que filtramos los bytes a
            // propósito (unas decenas de KB por fuente y por proceso).
            let leaked: &'static [u8] = Box::leak(bytes.into_boxed_slice());
            if let Ok(font) = FontArc::try_from_slice(leaked) {
                return Some(font);
            }
        }
    }
    None
}

fn text_font() -> Option<&'static FontArc> {
    TEXT_FONT
        .get_or_init(|| {
            load_font_from(&[
                r"C:\Windows\Fonts\segoeui.ttf",
                r"C:\Windows\Fonts\arial.ttf",
                r"C:\Windows\Fonts\tahoma.ttf",
                "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
                "/usr/share/fonts/truetype/liberation/LiberationSans-Regular.ttf",
                "/usr/share/fonts/TTF/DejaVuSans.ttf",
                "/System/Library/Fonts/Supplemental/Arial.ttf",
                "/Library/Fonts/Arial.ttf",
            ])
        })
        .as_ref()
}

fn emoji_font() -> Option<&'static FontArc> {
    EMOJI_FONT
        .get_or_init(|| {
            load_font_from(&[
                r"C:\Windows\Fonts\seguiemj.ttf",
                "/usr/share/fonts/truetype/noto/NotoColorEmoji.ttf",
                "/usr/share/fonts/noto/NotoColorEmoji.ttf",
            ])
        })
        .as_ref()
        .or_else(text_font)
}

/// Dibuja `text` con la baseline empezando en `origin` (esquina inferior
/// izquierda del texto). Si la fuente de emoji no trae glifo, usa la de texto.
fn draw_text(
    img: &mut RgbaImage,
    origin: PhysicalPoint,
    text: &str,
    size_px: f32,
    color: [u8; 4],
    emoji: bool,
) {
    let Some(font) = (if emoji { emoji_font() } else { text_font() }) else {
        return;
    };
    let scaled = font.as_scaled(size_px.max(4.0));
    let factor = scaled.scale_factor();
    let chars: Vec<char> = text.chars().collect();

    let mut cursor_x = origin.x as f32;
    let mut baseline_y = origin.y as f32;
    for (i, &ch) in chars.iter().enumerate() {
        if ch == '\n' {
            cursor_x = origin.x as f32;
            baseline_y += size_px * 1.25;
            continue;
        }
        if ch == ' ' {
            cursor_x += scaled.h_advance(font.glyph_id(' '));
            continue;
        }
        let id = font.glyph_id(ch);
        if id.0 == 0 {
            continue; // .notdef: no dibujar el rectángulo de caja
        }
        if let Some(outline) = font.outline(id) {
            fill_outline(
                img,
                &outline.curves,
                factor.horizontal,
                factor.vertical,
                cursor_x,
                baseline_y,
                color,
            );
        }
        let mut advance = scaled.h_advance(id);
        if let Some(&next) = chars.get(i + 1) {
            advance += scaled.kern(id, font.glyph_id(next));
        }
        cursor_x += advance;
    }
}

/// Rellena la silueta de un glifo (contornos aplanados, regla par-impar,
/// supersampling 2×2 para suavizar el borde).
#[allow(clippy::too_many_arguments)]
fn fill_outline(
    img: &mut RgbaImage,
    curves: &[OutlineCurve],
    h_factor: f32,
    v_factor: f32,
    cursor_x: f32,
    baseline_y: f32,
    color: [u8; 4],
) {
    let xform = |p: Point| (cursor_x + p.x * h_factor, baseline_y - p.y * v_factor);

    // Aplanar curvas a contornos cerrados en coordenadas de imagen.
    let mut contours: Vec<Vec<(f32, f32)>> = Vec::new();
    let mut current: Vec<(f32, f32)> = Vec::new();
    let push = |pt: (f32, f32), current: &mut Vec<(f32, f32)>| {
        if current.last().is_none_or(|last| dist(*last, pt) > 0.01) {
            current.push(pt);
        }
    };
    for curve in curves {
        let (pts, closed_start): (Vec<(f32, f32)>, (f32, f32)) = match curve {
            OutlineCurve::Line(a, b) => (vec![xform(*b)], xform(*a)),
            OutlineCurve::Quad(a, c, b) => {
                let (p0, p1, p2) = (xform(*a), xform(*c), xform(*b));
                let mut v = Vec::new();
                for i in 1..=12 {
                    let t = i as f32 / 12.0;
                    let mt = 1.0 - t;
                    v.push((
                        mt * mt * p0.0 + 2.0 * mt * t * p1.0 + t * t * p2.0,
                        mt * mt * p0.1 + 2.0 * mt * t * p1.1 + t * t * p2.1,
                    ));
                }
                (v, p0)
            }
            OutlineCurve::Cubic(a, c1, c2, b) => {
                let (p0, p1, p2, p3) = (xform(*a), xform(*c1), xform(*c2), xform(*b));
                let mut v = Vec::new();
                for i in 1..=16 {
                    let t = i as f32 / 16.0;
                    let mt = 1.0 - t;
                    v.push((
                        mt.powi(3) * p0.0
                            + 3.0 * mt.powi(2) * t * p1.0
                            + 3.0 * mt * t.powi(2) * p2.0
                            + t.powi(3) * p3.0,
                        mt.powi(3) * p0.1
                            + 3.0 * mt.powi(2) * t * p1.1
                            + 3.0 * mt * t.powi(2) * p2.1
                            + t.powi(3) * p3.1,
                    ));
                }
                (v, p0)
            }
        };
        if let Some(last) = current.last()
            && dist(*last, closed_start) > 0.01
        {
            if current.len() >= 2 {
                contours.push(std::mem::take(&mut current));
            } else {
                current.clear();
            }
        }
        for p in pts {
            push(p, &mut current);
        }
    }
    if current.len() >= 2 {
        contours.push(current);
    }
    if contours.is_empty() {
        return;
    }

    // Bordes (incluye el cierre de cada contorno).
    let mut edges: Vec<((f32, f32), (f32, f32))> = Vec::new();
    let (mut min_x, mut min_y, mut max_x, mut max_y) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
    for contour in &contours {
        for i in 0..contour.len() {
            let a = contour[i];
            let b = contour[(i + 1) % contour.len()];
            edges.push((a, b));
            min_x = min_x.min(a.0).min(b.0);
            min_y = min_y.min(a.1).min(b.1);
            max_x = max_x.max(a.0).max(b.0);
            max_y = max_y.max(a.1).max(b.1);
        }
    }

    let ss = 2usize;
    let x0 = min_x.floor() as i32;
    let x1 = max_x.ceil() as i32;
    let y0 = min_y.floor() as i32;
    let y1 = max_y.ceil() as i32;
    for py in y0..y1 {
        for px in x0..x1 {
            let mut hits = 0u32;
            for sy in 0..ss {
                let y = py as f32 + (sy as f32 + 0.5) / ss as f32;
                let mut xs: Vec<f32> = Vec::new();
                for (a, b) in &edges {
                    if (a.1 > y) == (b.1 > y) {
                        continue;
                    }
                    if (b.1 - a.1).abs() < f32::EPSILON {
                        continue;
                    }
                    let t = (y - a.1) / (b.1 - a.1);
                    xs.push(a.0 + t * (b.0 - a.0));
                }
                xs.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
                for sub in 0..ss {
                    let x = px as f32 + (sub as f32 + 0.5) / ss as f32;
                    let mut inside = false;
                    for pair in xs.chunks(2) {
                        if pair.len() == 2 && x >= pair[0] && x < pair[1] {
                            inside = true;
                            break;
                        }
                    }
                    if inside {
                        hits += 1;
                    }
                }
            }
            if hits > 0 {
                blend_pixel(img, px, py, color, hits as f32 / (ss * ss) as f32);
            }
        }
    }
}
