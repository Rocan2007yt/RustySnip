//! OCR local con `Windows.Media.Ocr` (Hito 3, spec §3.7). Sin internet.
//!
//! `recognize()` debe llamarse desde un hilo trabajador (no el de UI): crea
//! un apartamento COM multihilo, decodifica la imagen con `BitmapDecoder` y
//! ejecuta el motor OCR del idioma del usuario con `pollster`.
//! Si Windows no tiene paquete de OCR para el idioma, devuelve
//! [`OcrError::NoLanguagePack`] y la app sigue funcionando.

use std::io::Cursor;

use image::{ImageFormat, RgbaImage};
use windows::Graphics::Imaging::BitmapDecoder;
use windows::Media::Ocr::OcrEngine;
use windows::Storage::Streams::{DataWriter, InMemoryRandomAccessStream};

use crate::annotations::Annotation;
use crate::geometry::PhysicalRect;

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
    /// Texto completo, líneas unidas por salto de línea.
    pub fn full_text(&self) -> String {
        self.lines
            .iter()
            .map(|line| line.text.clone())
            .collect::<Vec<_>>()
            .join("\n")
    }

    /// Copia como tabla (tabulaciones) cuando hay estructura de filas y
    /// columnas; si no, el texto plano por líneas.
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

    /// Texto de las palabras seleccionadas (índices línea/palabra), en orden
    /// de lectura: palabras con espacio dentro de la línea, líneas con salto.
    pub fn selected_text(&self, selected: &std::collections::HashSet<(usize, usize)>) -> String {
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
    /// Otro fallo de WinRT al reconocer.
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

/// Guarda COM: inicializa el apartamento multihilo al crearse y lo cierra
/// al destruirse (solo si esta llamada lo creó).
struct ComGuard {
    initialized: bool,
}

impl ComGuard {
    fn init() -> Self {
        use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx};
        // SAFETY: COINIT_MULTITHREADED es el modelo estándar para hilos
        // trabajadores que usan WinRT sin bomba de mensajes propia.
        let hr = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        // S_OK = 0 (esta llamada lo inicializó); S_FALSE = 1 (ya estaba).
        Self {
            initialized: hr.0 == 0,
        }
    }
}

impl Drop for ComGuard {
    fn drop(&mut self) {
        if self.initialized {
            // SAFETY: equilibrado con el CoInitializeEx exitoso anterior.
            unsafe {
                windows::Win32::System::Com::CoUninitialize();
            }
        }
    }
}

/// Reconoce el texto de `image`. Pensado para ejecutarse en un hilo aparte.
pub fn recognize(image: &RgbaImage) -> Result<OcrResultData, OcrError> {
    let _com = ComGuard::init();
    pollster::block_on(recognize_async(image))
}

async fn recognize_async(image: &RgbaImage) -> Result<OcrResultData, OcrError> {
    let backend = |e: windows::core::Error| OcrError::Backend(e.to_string());

    // Motor para los idiomas del perfil del usuario.
    let languages = OcrEngine::AvailableRecognizerLanguages().map_err(backend)?;
    if languages.Size().unwrap_or(0) == 0 {
        return Err(OcrError::NoLanguagePack);
    }
    let engine =
        OcrEngine::TryCreateFromUserProfileLanguages().map_err(|_| OcrError::NoLanguagePack)?;

    // PNG en memoria -> stream -> SoftwareBitmap (sin tocar píxeles a mano).
    let mut png_bytes: Vec<u8> = Vec::new();
    image
        .write_to(&mut Cursor::new(&mut png_bytes), ImageFormat::Png)
        .map_err(|e| OcrError::Backend(e.to_string()))?;

    let stage = |name: &'static str| {
        move |e: windows::core::Error| OcrError::Backend(format!("{name}: {e}"))
    };
    let stream = InMemoryRandomAccessStream::new().map_err(backend)?;
    let writer = DataWriter::CreateDataWriter(&stream).map_err(backend)?;
    writer.WriteBytes(&png_bytes).map_err(stage("write"))?;
    writer
        .StoreAsync()
        .map_err(stage("store"))?
        .await
        .map_err(stage("store"))?;
    // OJO: no cerrar el writer aquí; Close() puede cerrar el stream
    // subyacente y el decoder falla luego con "el objeto se cerró".
    stream.Seek(0).map_err(stage("seek"))?;

    let decoder = BitmapDecoder::CreateAsync(&stream)
        .map_err(stage("decode"))?
        .await
        .map_err(stage("decode"))?;
    let bitmap = decoder
        .GetSoftwareBitmapAsync()
        .map_err(stage("bitmap"))?
        .await
        .map_err(stage("bitmap"))?;
    let result = engine
        .RecognizeAsync(&bitmap)
        .map_err(stage("recognize"))?
        .await
        .map_err(stage("recognize"))?;

    let mut lines = Vec::new();
    for line in result.Lines().map_err(backend)? {
        let mut words = Vec::new();
        for word in line.Words().map_err(backend)? {
            let bounds = word.BoundingRect().map_err(backend)?;
            words.push(OcrWord {
                text: word.Text().map_err(backend)?.to_string_lossy(),
                rect: PhysicalRect::new(
                    bounds.X.round() as i32,
                    bounds.Y.round() as i32,
                    bounds.Width.max(0.0).round() as u32,
                    bounds.Height.max(0.0).round() as u32,
                ),
            });
        }
        let rect = words
            .iter()
            .map(|w| w.rect)
            .reduce(|acc, r| acc.union(&r))
            .unwrap_or_default();
        lines.push(OcrLine {
            text: line.Text().map_err(backend)?.to_string_lossy(),
            rect,
            words,
        });
    }
    Ok(OcrResultData { lines })
}

// ---------------------------------------------------------------------------
// Redacción rápida: correos y teléfonos
// ---------------------------------------------------------------------------

/// Rectángulos (sobre la imagen) de correos y teléfonos detectados en las
/// líneas OCR, listos para convertirse en anotaciones `Redaction`.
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

/// Convierte los rect de texto en anotaciones opacas (negras por defecto).
pub fn redaction_annotations(lines: &[OcrLine]) -> Vec<Annotation> {
    find_sensitive_rects(lines)
        .into_iter()
        .map(|rect| Annotation::Redaction {
            rect,
            color: [0, 0, 0, 255],
        })
        .collect()
}

/// Rectángulo de un rango de caracteres dentro de una línea, uniendo las
/// palabras OCR que se solapan; si no hay palabras, proporcional al total.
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
        offset = we + 1; // el espacio entre palabras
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

/// Rangos [inicio, fin) en caracteres de los correos de la línea.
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

/// Rangos [inicio, fin) en caracteres de los teléfonos (9-15 dígitos,
/// con `+`, espacios, guiones o paréntesis como separadores).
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
