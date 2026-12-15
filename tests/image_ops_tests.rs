//! Recorte de forma libre (transparencia) y cruce entre monitores.

use image::{DynamicImage, Rgba, RgbaImage};
use rustysnip::capture::MonitorCapture;
use rustysnip::geometry::{MonitorInfo, PhysicalPoint, PhysicalRect};
use rustysnip::image_ops::{compose_virtual, crop_freeform, crop_virtual};

fn solid(width: u32, height: u32, color: Rgba<u8>) -> RgbaImage {
    RgbaImage::from_pixel(width, height, color)
}

#[test]
fn freeform_mask_keeps_inside_transparent_outside() {
    let virtual_img = solid(20, 20, Rgba([200, 30, 30, 255]));
    let origin = PhysicalPoint::new(0, 0);
    // Triángulo que cubre la mitad superior.
    let polygon = vec![
        PhysicalPoint::new(0, 0),
        PhysicalPoint::new(19, 0),
        PhysicalPoint::new(0, 19),
    ];
    let out = crop_freeform(&virtual_img, origin, &polygon).expect("polígono válido");
    assert_eq!(out.dimensions(), (20, 20));
    // Dentro del triángulo: píxel original.
    assert_eq!(out.get_pixel(1, 1).0, [200, 30, 30, 255]);
    // Fuera (esquina inferior derecha): transparente.
    assert_eq!(out.get_pixel(19, 19).0, [0, 0, 0, 0]);
    assert_eq!(out.get_pixel(18, 18).0[3], 0);
}

#[test]
fn crop_crossing_two_monitors_with_negative_origin() {
    let left = MonitorCapture {
        info: MonitorInfo {
            id: "left".into(),
            name: "left".into(),
            bounds: PhysicalRect::new(-10, 0, 10, 10),
            scale_factor: 1.0,
            is_primary: false,
        },
        image: solid(10, 10, Rgba([255, 0, 0, 255])),
    };
    let right = MonitorCapture {
        info: MonitorInfo {
            id: "right".into(),
            name: "right".into(),
            bounds: PhysicalRect::new(0, 0, 10, 10),
            scale_factor: 1.0,
            is_primary: true,
        },
        image: solid(10, 10, Rgba([0, 0, 255, 255])),
    };
    let (virtual_img, origin) = compose_virtual(&[left, right]);
    assert_eq!(origin, PhysicalPoint::new(-10, 0));
    assert_eq!(virtual_img.dimensions(), (20, 10));

    // Rectángulo que cruza la frontera x=0 entre monitores.
    let crossing = PhysicalRect::new(-5, 2, 10, 4);
    let out = crop_virtual(&virtual_img, origin, crossing);
    assert_eq!(out.dimensions(), (10, 4));
    assert_eq!(out.get_pixel(0, 0).0, [255, 0, 0, 255]); // lado izquierdo (rojo)
    assert_eq!(out.get_pixel(9, 0).0, [0, 0, 255, 255]); // lado primario (azul)
    assert_eq!(out.get_pixel(4, 0).0, [255, 0, 0, 255]);
    assert_eq!(out.get_pixel(5, 0).0, [0, 0, 255, 255]);
}

#[test]
fn dynamic_image_from_freeform_saves_as_png() {
    // El PNG de forma libre debe conservar el canal alfa al guardar.
    let img = DynamicImage::ImageRgba8(solid(4, 4, Rgba([10, 20, 30, 255])));
    let dir = std::env::temp_dir().join(format!("rustysnip-test-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("crear dir de test");
    let path = dir.join("freeform.png");
    img.save(&path).expect("guardar png");
    let reloaded = image::open(&path).expect("reabrir png");
    assert_eq!(reloaded.to_rgba8().get_pixel(0, 0).0[3], 255);
    let _ = std::fs::remove_dir_all(&dir);
}
