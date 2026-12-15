//! Operaciones sobre la imagen congelada: composición del escritorio
//! virtual, recortes y máscara de forma libre. Todo en píxeles físicos
//! (spec §3.4 y §4.5). Esta imagen se captura ANTES de mostrar el overlay.

use image::RgbaImage;

use crate::capture::MonitorCapture;
use crate::geometry::{PhysicalPoint, PhysicalRect};

/// Compone el escritorio virtual completo en una sola imagen RGBA.
/// Devuelve (imagen, origen global del escritorio virtual).
/// Las zonas sin monitor (disposición no rectangular) quedan transparentes.
pub fn compose_virtual(monitors: &[MonitorCapture]) -> (RgbaImage, PhysicalPoint) {
    let Some(first) = monitors.first() else {
        return (RgbaImage::new(0, 0), PhysicalPoint::new(0, 0));
    };
    let mut bounds = first.info.bounds;
    for m in monitors.iter().skip(1) {
        bounds = bounds.union(&m.info.bounds);
    }
    let mut canvas = RgbaImage::new(bounds.width.max(1), bounds.height.max(1));
    for m in monitors {
        let dx = (m.info.bounds.x - bounds.x).max(0) as u32;
        let dy = (m.info.bounds.y - bounds.y).max(0) as u32;
        // Copia recortada al lienzo (por si un monitor devuelve otro tamaño).
        let copy_w = m.image.width().min(bounds.width.saturating_sub(dx));
        let copy_h = m.image.height().min(bounds.height.saturating_sub(dy));
        for y in 0..copy_h {
            for x in 0..copy_w {
                let px = m.image.get_pixel(x, y);
                canvas.put_pixel(dx + x, dy + y, *px);
            }
        }
    }
    (canvas, PhysicalPoint::new(bounds.x, bounds.y))
}

/// Recorta un rectángulo en coordenadas físicas globales de la imagen
/// virtual. Lo que caiga fuera de la imagen queda transparente.
pub fn crop_virtual(
    virtual_img: &RgbaImage,
    origin: PhysicalPoint,
    rect: PhysicalRect,
) -> RgbaImage {
    let mut out = RgbaImage::new(rect.width.max(1), rect.height.max(1));
    let src_x0 = rect.x - origin.x;
    let src_y0 = rect.y - origin.y;
    for y in 0..rect.height {
        let sy = src_y0 + y as i32;
        if sy < 0 || sy as u32 >= virtual_img.height() {
            continue;
        }
        for x in 0..rect.width {
            let sx = src_x0 + x as i32;
            if sx < 0 || sx as u32 >= virtual_img.width() {
                continue;
            }
            let px = virtual_img.get_pixel(sx as u32, sy as u32);
            out.put_pixel(x, y, *px);
        }
    }
    out
}

/// Rectángulo envolvente de un polígono (coordenadas físicas globales).
pub fn polygon_bounding_box(points: &[PhysicalPoint]) -> Option<PhysicalRect> {
    let first = points.first()?;
    let mut bounds = PhysicalRect::new(first.x, first.y, 0, 0);
    let mut right = first.x;
    let mut bottom = first.y;
    for p in points.iter().skip(1) {
        bounds.x = bounds.x.min(p.x);
        bounds.y = bounds.y.min(p.y);
        right = right.max(p.x);
        bottom = bottom.max(p.y);
    }
    // +1: right/bottom son píxeles incluidos dentro del polígono.
    let width = (right - bounds.x + 1).max(0) as u32;
    let height = (bottom - bounds.y + 1).max(0) as u32;
    Some(PhysicalRect::new(bounds.x, bounds.y, width, height))
}

/// ¿Está el punto (centro de píxel) dentro del polígono? (ray casting).
pub fn point_in_polygon(p: PhysicalPoint, polygon: &[PhysicalPoint]) -> bool {
    if polygon.len() < 3 {
        return false;
    }
    let x = p.x as f32 + 0.5;
    let y = p.y as f32 + 0.5;
    let mut inside = false;
    let mut j = polygon.len() - 1;
    for i in 0..polygon.len() {
        let (xi, yi) = (polygon[i].x as f32, polygon[i].y as f32);
        let (xj, yj) = (polygon[j].x as f32, polygon[j].y as f32);
        if (yi > y) != (yj > y) {
            let x_intersect = xi + (y - yi) * (xj - xi) / (yj - yi);
            if x < x_intersect {
                inside = !inside;
            }
        }
        j = i;
    }
    inside
}

/// Recorte de forma libre: rectángulo envolvente con alfa 0 fuera del
/// polígono (relleno por scanlines, regla par-impar).
pub fn crop_freeform(
    virtual_img: &RgbaImage,
    origin: PhysicalPoint,
    polygon: &[PhysicalPoint],
) -> Option<RgbaImage> {
    let bbox = polygon_bounding_box(polygon)?;
    let cropped = crop_virtual(virtual_img, origin, bbox);
    let mut out = RgbaImage::new(cropped.width(), cropped.height());

    for row in 0..cropped.height() {
        let global_y = bbox.y + row as i32;
        let y_center = global_y as f32 + 0.5;

        // Intersecciones de los bordes con lascanline y = centro de la fila.
        let mut xs: Vec<f32> = Vec::new();
        for i in 0..polygon.len() {
            let a = polygon[i];
            let b = polygon[(i + 1) % polygon.len()];
            if a.y == b.y {
                continue;
            }
            let (ymin, ymax) = (a.y.min(b.y) as f32, a.y.max(b.y) as f32);
            if y_center < ymin || y_center >= ymax {
                continue;
            }
            let t = (y_center - a.y as f32) / (b.y - a.y) as f32;
            xs.push(a.x as f32 + t * (b.x - a.x) as f32);
        }
        xs.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));

        let mut k = 0;
        while k + 1 < xs.len() {
            let x_left = xs[k];
            let x_right = xs[k + 1];
            // Píxeles cuyo centro cae en [x_left, x_right).
            let mut px = ((x_left - 0.5).ceil() as i32).max(bbox.x);
            while (px as f32 + 0.5) < x_right && px < bbox.right() {
                let local_x = (px - bbox.x) as u32;
                out.put_pixel(local_x, row, *cropped.get_pixel(local_x, row));
                px += 1;
            }
            k += 2;
        }
    }
    Some(out)
}
