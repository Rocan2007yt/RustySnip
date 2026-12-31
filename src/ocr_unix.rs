//! OCR local en Unix con Tesseract (Hito 3 en macOS/Linux).
//! Mismos tipos y misma redacción rápida que la versión de Windows
//! (`ocr_windows`); el reconocimiento usa las cajas del TSV de Tesseract.
//! Si no hay datos de Tesseract instalados, devuelve error claro y la
//! app sigue funcionando sin OCR.

use std::collections::HashSet;
use std::io::Cursor;

use image::{ImageFormat, RgbaImage};

use super::annotations::Annotation;
use super::geometry::PhysicalRect;

#[derive(Debug, Clone, PartialEq)]
pub struct OcrWord {
    pub text: String,
    pub rect: PhysicalRect,
}

#[derive(Debug, Clone, PartialEq)]
pub struct OcrLine {
    pub text: String,
    pub rect: PhysicalRect,
    pub words: Vec<OcrWord>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct OcrResultData {
    pub lines: Vec<OcrLine>,
}

impl OcrResultData {
    pub fn full_text(&self) -> String {
        self.lines
            .iter()
            .map(|line| line.text.clone())
            .collect::<Vec<_>>()
            .join("\n")
    }

    pub fn table_text(&self) -> String {
        let structured = self
            .lines
            .iter()
            .filter(|line| line.words.len() >= 2)
            .count();
        if structured >= 2 {
            self.lines
                .iter()
                .map(|line| {
                    line.words
                        .iter()
                        .map(|word| word.text.clone())
                        .collect::<Vec<_>>()
                        .join("\t")
                })
                .collect::<Vec<_>>()
                .join("\n")
        } else {
            self.full_text()
        }
    }

    pub fn selected_text(&self, selected: &HashSet<(usize, usize)>) -> String {
        let mut out_lines: Vec<String> = Vec::new();
        for (li, line) in self.lines.iter().enumerate() {
            let words: Vec<&str> = line
                .words
                .iter()
                .enumerate()
                .filter(|(wi, _)| selected.contains(&(li, *wi)))
                .map(|(_, w)| w.text.as_str())
                .collect();
            if !words.is_empty() {
                out_lines.push(words.join(" "));
            }
        }
        out_lines.join("\n")
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum OcrError {
    /// No hay motor/paquete OCR para los idiomas del usuario.
    NoLanguagePack,
    /// Otro fallo del backend OCR.
    Backend(String),
}

impl std::fmt::Display for OcrError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            OcrError::NoLanguagePack => write!(f, "no OCR language pack"),
            OcrError::Backend(detail) => write!(f, "OCR backend error: {detail}"),
        }
    }
}

impl std::error::Error for OcrError {}

/// Reconoce el texto de `image` con Tesseract (hilo trabajador recomendado).
pub fn recognize(image: &RgbaImage) -> Result<OcrResultData, OcrError> {
    let mut png_bytes: Vec<u8> = Vec::new();
    image
        .write_to(&mut Cursor::new(&mut png_bytes), ImageFormat::Png)
        .map_err(|e| OcrError::Backend(e.to_string()))?;

    let lang_env = std::env::var("LANG").unwrap_or_default();
    let preferred: Vec<&str> = if lang_env.to_ascii_lowercase().starts_with("es") {
        vec!["spa+eng", "spa", "eng"]
    } else {
        vec!["eng+spa", "eng", "spa"]
    };

    // Datos tessdata: junto al ejecutable (AppDir/tarball) o los del sistema.
    let datapath = tessdata_datapath();
    let mut last_init_error = String::new();
    for lang in &preferred {
        let api = match tesseract::Tesseract::new(datapath.as_deref(), Some(lang)) {
            Ok(api) => api,
            Err(e) => {
                last_init_error = format!("tesseract ({lang}): {e:?}");
                continue;
            }
        };
        let tsv = recognize_with(api, &png_bytes)?;
        return parse_tsv(&tsv);
    }
    Err(OcrError::Backend(format!(
        "sin datos de Tesseract instalados ({last_init_error})"
    )))
}

/// Busca la carpeta tessdata empaquetada junto al ejecutable
/// (`../share/tessdata` en layouts AppImage/tarball) y, si no está,
/// devuelve `None` para usar la instalación del sistema.
fn tessdata_datapath() -> Option<String> {
    let exe = std::env::current_exe().ok()?;
    let exe_dir = exe.parent()?;
    let candidate = exe_dir.join("../share/tessdata");
    if candidate.join("eng.traineddata").exists() {
        Some(candidate.to_string_lossy().into_owned())
    } else {
        None
    }
}

fn recognize_with(api: tesseract::Tesseract, png_bytes: &[u8]) -> Result<String, OcrError> {
    let backend = |detail: String| OcrError::Backend(detail);
    let mut api = api
        .set_image_from_mem(png_bytes)
        .map_err(|e| backend(format!("cargando imagen en tesseract: {e:?}")))?;
    api = api
        .recognize()
        .map_err(|e| backend(format!("reconociendo con tesseract: {e:?}")))?;
    api.get_tsv_text(0)
        .map_err(|e| backend(format!("leyendo TSV de tesseract: {e:?}")))
}

/// Parsea el TSV de Tesseract (nivel 5 = palabras) en líneas con rectángulos.
fn parse_tsv(tsv: &str) -> Result<OcrResultData, OcrError> {
    #[derive(PartialEq)]
    struct RawWord {
        text: String,
        rect: PhysicalRect,
    }
    let mut lines: Vec<OcrLine> = Vec::new();
    let mut current_key: Option<(i32, i32, i32)> = None;
    let mut current_words: Vec<RawWord> = Vec::new();

    let flush =
        |key: Option<(i32, i32, i32)>, words: &mut Vec<RawWord>, lines: &mut Vec<OcrLine>| {
            if key.is_some() && !words.is_empty() {
                let rect = words
                    .iter()
                    .map(|w| w.rect)
                    .reduce(|acc, r| acc.union(&r))
                    .unwrap_or_default();
                lines.push(OcrLine {
                    text: words
                        .iter()
                        .map(|w| w.text.clone())
                        .collect::<Vec<_>>()
                        .join(" "),
                    rect,
                    words: words
                        .drain(..)
                        .map(|w| OcrWord {
                            text: w.text,
                            rect: w.rect,
                        })
                        .collect(),
                });
            }
        };

    for row in tsv.lines().skip(1) {
        let cols: Vec<&str> = row.split('\t').collect();
        if cols.len() < 12 {
            continue;
        }
        if cols[0] != "5" {
            continue;
        }
        let text = cols[11].trim();
        if text.is_empty() {
            continue;
        }
        let parse_i32 = |s: &str| s.trim().parse::<i32>().unwrap_or(0);
        let key = (parse_i32(cols[2]), parse_i32(cols[3]), parse_i32(cols[4]));
        if current_key != Some(key) {
            flush(current_key, &mut current_words, &mut lines);
            current_key = Some(key);
        }
        current_words.push(RawWord {
            text: text.to_string(),
            rect: PhysicalRect::new(
                parse_i32(cols[6]),
                parse_i32(cols[7]),
                parse_i32(cols[8]).max(0) as u32,
                parse_i32(cols[9]).max(0) as u32,
            ),
        });
    }
    flush(current_key, &mut current_words, &mut lines);
    Ok(OcrResultData { lines })
}

// ---------------------------------------------------------------------------
// Redacción rápida: correos y teléfonos (misma lógica que en Windows)
// ---------------------------------------------------------------------------

pub fn find_sensitive_rects(lines: &[OcrLine]) -> Vec<PhysicalRect> {
    let mut rects = Vec::new();
    for line in lines {
        let chars: Vec<char> = line.text.chars().collect();
        for (start, end) in find_emails(&chars).into_iter().chain(find_phones(&chars)) {
            if let Some(rect) = span_rect(line, start, end) {
                rects.push(rect);
            }
        }
    }
    rects
}

pub fn redaction_annotations(lines: &[OcrLine]) -> Vec<Annotation> {
    find_sensitive_rects(lines)
        .into_iter()
        .map(|rect| Annotation::Redaction {
            rect,
            color: [0, 0, 0, 255],
        })
        .collect()
}

fn span_rect(line: &OcrLine, start: usize, end: usize) -> Option<PhysicalRect> {
    let mut offset = 0usize;
    let mut union: Option<PhysicalRect> = None;
    for word in &line.words {
        let word_len = word.text.chars().count();
        let (ws, we) = (offset, offset + word_len);
        if ws < end && we > start {
            union = Some(match union {
                Some(acc) => acc.union(&word.rect),
                None => word.rect,
            });
        }
        offset = we + 1;
    }
    if union.is_some() {
        return union;
    }
    let total = line.text.chars().count().max(1) as f32;
    let width = line.rect.width as f32;
    let x = line.rect.x + (width * start as f32 / total) as i32;
    let w = (width * (end - start) as f32 / total).max(1.0) as u32;
    Some(PhysicalRect::new(x, line.rect.y, w, line.rect.height))
}

fn find_emails(chars: &[char]) -> Vec<(usize, usize)> {
    let is_local = |c: char| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '%' | '+' | '-');
    let is_domain = |c: char| c.is_ascii_alphanumeric() || matches!(c, '.' | '-');
    let mut spans = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '@' {
            let mut s = i;
            while s > 0 && is_local(chars[s - 1]) {
                s -= 1;
            }
            let mut e = i + 1;
            while e < chars.len() && is_domain(chars[e]) {
                e += 1;
            }
            while e > i + 1 && (chars[e - 1] == '.' || chars[e - 1] == '-') {
                e -= 1;
            }
            let has_local = s < i && chars[s] != '.' && chars[s] != '-';
            let domain: String = chars[i + 1..e].iter().collect();
            let has_dot =
                domain.contains('.') && !domain.starts_with('.') && !domain.starts_with('-');
            if has_local && has_dot {
                spans.push((s, e));
                i = e;
                continue;
            }
        }
        i += 1;
    }
    spans
}

fn find_phones(chars: &[char]) -> Vec<(usize, usize)> {
    let is_part = |c: char| c.is_ascii_digit() || matches!(c, '+' | '(' | ')' | '-' | ' ');
    let mut spans = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        let starts = (chars[i].is_ascii_digit() || chars[i] == '+' || chars[i] == '(')
            && (i == 0 || !chars[i - 1].is_ascii_digit());
        if !starts {
            i += 1;
            continue;
        }
        let mut e = i;
        while e < chars.len() && is_part(chars[e]) {
            e += 1;
        }
        while e > i && !chars[e - 1].is_ascii_digit() {
            e -= 1;
        }
        let digits = chars[i..e].iter().filter(|c| c.is_ascii_digit()).count();
        let plus_ok = !chars[i..e].iter().skip(1).any(|c| *c == '+');
        if (9..=15).contains(&digits) && plus_ok {
            spans.push((i, e));
            i = e;
        } else {
            i += 1;
        }
    }
    spans
}
