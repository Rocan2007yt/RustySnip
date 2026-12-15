//! Editor (Hito 2): rasterizado de anotaciones, historial y recorte posterior.
//! Lo que se exporta es exactamente lo que rasteriza `annotations::rasterize`.

use image::{Rgba, RgbaImage};
use rustysnip::annotations::{Annotation, ShapeKind, cropped_annotations, rasterize};
use rustysnip::editor::EditorState;
use rustysnip::geometry::{PhysicalPoint, PhysicalRect};

const RED: [u8; 4] = [255, 0, 0, 255];
const WHITE: [u8; 4] = [255, 255, 255, 255];
const BLACK: [u8; 4] = [0, 0, 0, 255];

fn base(w: u32, h: u32) -> RgbaImage {
    RgbaImage::from_pixel(w, h, Rgba(WHITE))
}

fn stroke() -> Annotation {
    Annotation::Stroke {
        points: vec![PhysicalPoint::new(5, 10), PhysicalPoint::new(35, 10)],
        color: RED,
        width: 4.0,
    }
}

#[test]
fn pen_stroke_paints_and_leaves_rest() {
    let out = rasterize(&base(40, 20), &[stroke()]);
    assert_eq!(out.get_pixel(20, 10).0, RED);
    assert_eq!(out.get_pixel(20, 2).0, WHITE);
}

#[test]
fn highlighter_blends_instead_of_covering() {
    let ann = Annotation::Highlight {
        points: vec![PhysicalPoint::new(2, 10), PhysicalPoint::new(38, 10)],
        color: [255, 255, 0, 110],
        width: 8.0,
    };
    let out = rasterize(&base(40, 20), &[ann]);
    let px = out.get_pixel(20, 10).0;
    // Semitransparente sobre blanco: no es amarillo puro, conserva alfa 255.
    assert_ne!(px, [255, 255, 0, 255]);
    assert_eq!(px[0], 255);
    assert_eq!(px[3], 255);
    assert!(
        px[1] > 200,
        "el verde del fondo debe seguir viéndose: {px:?}"
    );
}

#[test]
fn rectangle_shape_only_paints_border() {
    let ann = Annotation::Shape {
        kind: ShapeKind::Rect,
        from: PhysicalPoint::new(5, 5),
        to: PhysicalPoint::new(20, 15),
        color: BLACK,
        width: 2.0,
    };
    let out = rasterize(&base(30, 20), &[ann]);
    assert_eq!(out.get_pixel(5, 10).0[0], 0); // en el borde
    assert_eq!(out.get_pixel(12, 10).0, WHITE); // interior intacto
}

#[test]
fn pixelate_covers_stroke_drawn_before() {
    let anns = vec![
        stroke(),
        Annotation::Pixelate {
            rect: PhysicalRect::new(0, 0, 40, 20),
            block: 10,
        },
    ];
    let out = rasterize(&base(40, 20), &anns);
    // Dentro del mismo bloque de 10x10 el color es uniforme...
    assert_eq!(out.get_pixel(21, 12).0, out.get_pixel(28, 18).0);
    // ...y ya no es rojo puro (el trazo quedó bajo el pixelado).
    assert_ne!(out.get_pixel(21, 12).0, RED);
}

#[test]
fn redaction_fills_opaque() {
    let anns = vec![Annotation::Redaction {
        rect: PhysicalRect::new(4, 4, 10, 6),
        color: BLACK,
    }];
    let out = rasterize(&base(20, 20), &anns);
    assert_eq!(out.get_pixel(8, 6).0, BLACK);
    assert_eq!(out.get_pixel(18, 18).0, WHITE);
}

#[test]
fn text_renders_with_system_font() {
    if !std::path::Path::new(r"C:\Windows\Fonts\segoeui.ttf").exists() {
        return; // sin fuente en esta máquina: nada que comprobar
    }
    let anns = vec![Annotation::Text {
        pos: PhysicalPoint::new(10, 45),
        text: "Hola".to_string(),
        size: 36.0,
        color: RED,
    }];
    let transparent = RgbaImage::from_pixel(220, 70, Rgba([0, 0, 0, 0]));
    let out = rasterize(&transparent, &anns);
    let painted = out.pixels().filter(|p| p[3] > 0).count();
    assert!(
        painted > 100,
        "el texto debería pintar píxeles, fueron {painted}"
    );
    assert!(
        out.pixels().any(|p| p[0] > 180 && p[3] > 80),
        "debe haber píxeles rojos del texto"
    );
}

#[test]
fn emoji_renders_silhouette_with_emoji_font() {
    if !std::path::Path::new(r"C:\Windows\Fonts\seguiemj.ttf").exists() {
        return;
    }
    let anns = vec![Annotation::Emoji {
        pos: PhysicalPoint::new(10, 70),
        emoji: "😀".to_string(),
        size: 56.0,
    }];
    let transparent = RgbaImage::from_pixel(90, 90, Rgba([0, 0, 0, 0]));
    let out = rasterize(&transparent, &anns);
    let painted = out.pixels().filter(|p| p[3] > 0).count();
    assert!(
        painted > 100,
        "el emoji debería pintar píxeles, fueron {painted}"
    );
}

#[test]
fn undo_redo_and_eraser_history() {
    let mut editor = EditorState::new(base(40, 20));
    editor.add_annotation(stroke());
    assert_eq!(editor.annotations.len(), 1);

    assert!(editor.undo());
    assert!(editor.annotations.is_empty());
    assert!(editor.redo());
    assert_eq!(editor.annotations.len(), 1);

    // El borrador encuentra la anotación bajo el cursor y se puede deshacer.
    let idx = editor
        .hit_index(PhysicalPoint::new(20, 10), 2.0)
        .expect("el cursor está sobre el trazo");
    editor.remove_annotation(idx);
    assert!(editor.annotations.is_empty());
    assert!(editor.undo());
    assert_eq!(editor.annotations.len(), 1);

    // Una anotación nueva limpia la pila de rehacer.
    assert!(editor.undo());
    editor.add_annotation(Annotation::Redaction {
        rect: PhysicalRect::new(0, 0, 5, 5),
        color: BLACK,
    });
    assert!(!editor.history.can_redo());
}

#[test]
fn cropped_annotations_shift_and_clip() {
    let anns = vec![
        stroke(),
        Annotation::Pixelate {
            rect: PhysicalRect::new(40, 40, 50, 50),
            block: 8,
        },
    ];
    let crop = PhysicalRect::new(30, 30, 40, 40);
    let out = cropped_annotations(&anns, crop);
    match &out[0] {
        Annotation::Stroke { points, .. } => {
            assert_eq!(points[0], PhysicalPoint::new(-25, -20));
        }
        other => panic!("se esperaba trazo, salió {other:?}"),
    }
    match &out[1] {
        Annotation::Pixelate { rect, block } => {
            assert_eq!(*rect, PhysicalRect::new(10, 10, 30, 30));
            assert_eq!(*block, 8);
        }
        other => panic!("se esperaba pixelado, salió {other:?}"),
    }
}

#[test]
fn apply_crop_transforms_editor_image() {
    let mut editor = EditorState::new(base(100, 80));
    editor.add_annotation(stroke());
    editor.apply_crop(PhysicalRect::new(10, 5, 40, 20));
    assert_eq!(editor.original.dimensions(), (40, 20));
    match &editor.annotations[0] {
        Annotation::Stroke { points, .. } => {
            assert_eq!(points[0], PhysicalPoint::new(-5, 5));
        }
        other => panic!("se esperaba trazo, salió {other:?}"),
    }
    assert!(!editor.history.can_undo(), "el recorte limpia el historial");
}
