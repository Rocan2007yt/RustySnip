//! OCR (Hito 3): tablas, selección, redacción rápida y reconocimiento real.

use std::collections::HashSet;

use image::{Rgba, RgbaImage};
use rustysnip::annotations::{Annotation, rasterize};
use rustysnip::geometry::{PhysicalPoint, PhysicalRect};
use rustysnip::ocr::{OcrError, OcrLine, OcrResultData, OcrWord, find_sensitive_rects, recognize};
use rustysnip::overlay::rgb_to_hsl;

fn word(text: &str, x: i32, y: i32, w: u32, h: u32) -> OcrWord {
    OcrWord {
        text: text.to_string(),
        rect: PhysicalRect::new(x, y, w, h),
    }
}

fn line(words: Vec<OcrWord>) -> OcrLine {
    let text = words
        .iter()
        .map(|w| w.text.clone())
        .collect::<Vec<_>>()
        .join(" ");
    let rect = words
        .iter()
        .map(|w| w.rect)
        .reduce(|acc, r| acc.union(&r))
        .unwrap_or_default();
    OcrLine { text, rect, words }
}

/// Palabras con rectángulos contiguos de 10 px por carácter (como el OCR real).
fn words_from(text: &str, y: i32) -> Vec<OcrWord> {
    let mut x = 0i32;
    text.split(' ')
        .map(|part| {
            let w = (part.chars().count() as u32) * 10;
            let word = OcrWord {
                text: part.to_string(),
                rect: PhysicalRect::new(x, y, w, 12),
            };
            x += w as i32 + 10;
            word
        })
        .collect()
}

#[test]
fn table_text_when_structured() {
    let data = OcrResultData {
        lines: vec![
            line(vec![
                word("Nombre", 0, 0, 60, 10),
                word("Edad", 70, 0, 40, 10),
            ]),
            line(vec![word("Ana", 0, 20, 30, 10), word("31", 70, 20, 20, 10)]),
        ],
    };
    assert_eq!(data.table_text(), "Nombre\tEdad\nAna\t31");
}

#[test]
fn plain_text_when_no_structure() {
    let data = OcrResultData {
        lines: vec![
            line(vec![word("Hola", 0, 0, 40, 10)]),
            line(vec![word("mundo", 0, 20, 50, 10)]),
        ],
    };
    assert_eq!(data.table_text(), "Hola\nmundo");
    assert_eq!(data.full_text(), "Hola\nmundo");
}

#[test]
fn selected_text_in_reading_order() {
    let data = OcrResultData {
        lines: vec![
            line(vec![word("uno", 0, 0, 30, 10), word("dos", 40, 0, 30, 10)]),
            line(vec![word("tres", 0, 20, 40, 10)]),
        ],
    };
    let selected: HashSet<(usize, usize)> = [(0, 1), (1, 0), (0, 0)].into_iter().collect();
    assert_eq!(data.selected_text(&selected), "uno dos\ntres");
    assert_eq!(data.selected_text(&HashSet::new()), "");
}

#[test]
fn redaction_finds_email_word_rect() {
    let lines = vec![line(words_from("Escríbeme a ana.perez@example.com hoy", 0))];
    let rects = find_sensitive_rects(&lines);
    assert_eq!(rects.len(), 1, "debe encontrar exactamente el correo");
    // El rect del correo es el de la palabra del correo.
    let email_word = &lines[0].words[2];
    assert_eq!(rects[0], email_word.rect);
}

#[test]
fn redaction_finds_phone_across_words() {
    let lines = vec![line(words_from("Llama al +34 612 345 678", 0))];
    let rects = find_sensitive_rects(&lines);
    assert_eq!(rects.len(), 1, "debe encontrar el teléfono completo");
    let first = lines[0].words[2].rect; // +34
    let last = lines[0].words[5].rect; // 678
    assert_eq!(rects[0].x, first.x);
    assert_eq!(rects[0].right(), last.right());
}

#[test]
fn redaction_ignores_plain_numbers() {
    let lines = vec![line(words_from("La reunión es a las 10:30 en 2026", 0))];
    assert!(find_sensitive_rects(&lines).is_empty());
}

#[test]
fn hsl_conversion_basics() {
    assert_eq!(rgb_to_hsl(255, 0, 0), (0, 100, 50));
    assert_eq!(rgb_to_hsl(0, 0, 255), (240, 100, 50));
    assert_eq!(rgb_to_hsl(128, 128, 128), (0, 0, 50));
    assert_eq!(rgb_to_hsl(255, 255, 255), (0, 0, 100));
}

#[test]
fn recognize_rendered_text_when_engine_available() {
    if !std::path::Path::new(r"C:\Windows\Fonts\segoeui.ttf").exists() {
        return;
    }
    let base = RgbaImage::from_pixel(520, 90, Rgba([255, 255, 255, 255]));
    let anns = vec![Annotation::Text {
        pos: PhysicalPoint::new(20, 62),
        text: "Hola mundo".to_string(),
        size: 44.0,
        color: [0, 0, 0, 255],
    }];
    let image = rasterize(&base, &anns);
    match recognize(&image) {
        Ok(data) => {
            assert!(
                data.full_text().to_lowercase().contains("hola"),
                "OCR no leyó «Hola»: {:?}",
                data.full_text()
            );
            assert!(!data.lines.is_empty());
        }
        Err(OcrError::NoLanguagePack) => {
            // Esta máquina no tiene el paquete OCR del idioma: la app debe
            // degradar con gracia (esto es el comportamiento esperado).
            eprintln!("sin paquete OCR instalado; se omite la aserción");
        }
        Err(e) => panic!("el OCR falló con un error inesperado: {e}"),
    }
}
