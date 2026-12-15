//! Exportación a GIF desde un MP4 ya grabado, decodificando con
//! MediaFoundation (`IMFSourceReader`) — sin herramientas externas.
//! Solo los primeros 30 segundos, a 12 fps y máximo 640 px de ancho.

use std::fs::File;
use std::path::Path;

use image::codecs::gif::GifEncoder;
use image::{Delay, DynamicImage, Frame, RgbaImage};
use windows::Win32::Media::MediaFoundation::{
    IMFMediaBuffer, IMFSourceReader, MF_MT_DEFAULT_STRIDE, MF_MT_FRAME_RATE, MF_MT_FRAME_SIZE,
    MF_MT_INTERLACE_MODE, MF_MT_MAJOR_TYPE, MF_MT_PIXEL_ASPECT_RATIO, MF_MT_SUBTYPE,
    MF_SOURCE_READER_FIRST_VIDEO_STREAM, MF_SOURCE_READERF_ENDOFSTREAM, MF_VERSION,
    MFCreateMediaType, MFCreateSourceReaderFromURL, MFMediaType_Video, MFShutdown, MFStartup,
    MFVideoFormat_NV12, MFVideoFormat_RGB32,
};
use windows::core::PCWSTR;

pub const GIF_MAX_SECONDS: f64 = 30.0;
pub const GIF_FPS: u32 = 12;
pub const GIF_MAX_WIDTH: u32 = 640;

struct MfGuard;

impl MfGuard {
    fn init() -> Result<Self, String> {
        // SAFETY: MFStartup con la versión por defecto del sistema.
        unsafe { MFStartup(MF_VERSION, 0) }.map_err(|e| format!("MFStartup: {e}"))?;
        Ok(Self)
    }
}

impl Drop for MfGuard {
    fn drop(&mut self) {
        let _ = unsafe { MFShutdown() };
    }
}

/// Exporta los primeros `GIF_MAX_SECONDS` del MP4 a GIF en `gif_path`.
/// Pensado para ejecutarse en un hilo trabajador.
pub fn export_gif(mp4_path: &Path, gif_path: &Path) -> Result<(), String> {
    let _mf = MfGuard::init()?;

    let url_wide: Vec<u16> = mp4_path
        .to_string_lossy()
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    // SAFETY: cadena wide terminada en NUL viva durante la llamada.
    let reader: IMFSourceReader = unsafe {
        MFCreateSourceReaderFromURL(
            PCWSTR(url_wide.as_ptr()),
            None::<&windows::Win32::Media::MediaFoundation::IMFAttributes>,
        )
    }
    .map_err(|e| format!("no se pudo abrir el vídeo: {e}"))?;

    let first_stream = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;
    let end_of_stream_flag = MF_SOURCE_READERF_ENDOFSTREAM.0 as u32;

    // Tamaño nativo desde el tipo actual.
    let native_type = unsafe { reader.GetCurrentMediaType(first_stream) }
        .map_err(|e| format!("sin tipo de medio de vídeo: {e}"))?;
    let packed = unsafe { native_type.GetUINT64(&MF_MT_FRAME_SIZE) }
        .map_err(|e| format!("sin tamaño de frame: {e}"))?;
    let (src_w, src_h) = ((packed >> 32) as u32, (packed & 0xFFFF_FFFF) as u32);
    if src_w == 0 || src_h == 0 {
        return Err("el vídeo no tiene tamaño".to_string());
    }

    // Salida sin comprimir: algunos decodificadores solo aceptan ciertas
    // combinaciones de atributos, así que se prueban tipos parciales de
    // más a menos completo hasta que el lector acepte uno.
    let frame_rate =
        unsafe { native_type.GetUINT64(&MF_MT_FRAME_RATE) }.unwrap_or((30u64) << 32 | 1);
    let interlace = unsafe { native_type.GetUINT32(&MF_MT_INTERLACE_MODE) }.unwrap_or(2);
    let aspect =
        unsafe { native_type.GetUINT64(&MF_MT_PIXEL_ASPECT_RATIO) }.unwrap_or((1u64) << 32 | 1);
    let mut last_error = String::new();
    let mut accepted = false;
    for attempt in 0..4 {
        let out_type = match unsafe { MFCreateMediaType() } {
            Ok(t) => t,
            Err(e) => {
                last_error = e.to_string();
                continue;
            }
        };
        let subtype = if attempt == 2 {
            &MFVideoFormat_RGB32
        } else {
            &MFVideoFormat_NV12
        };
        let mut build: windows::core::Result<()> = Ok(());
        build = build
            .and_then(|()| unsafe { out_type.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video) })
            .and_then(|()| unsafe { out_type.SetGUID(&MF_MT_SUBTYPE, subtype) });
        if attempt >= 1 {
            build = build.and_then(|()| unsafe { out_type.SetUINT64(&MF_MT_FRAME_SIZE, packed) });
        }
        if attempt == 3 {
            build = build
                .and_then(|()| unsafe { out_type.SetUINT64(&MF_MT_FRAME_RATE, frame_rate) })
                .and_then(|()| unsafe { out_type.SetUINT32(&MF_MT_INTERLACE_MODE, interlace) })
                .and_then(|()| unsafe { out_type.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, aspect) })
                .and_then(|()| unsafe { out_type.SetUINT32(&MF_MT_DEFAULT_STRIDE, src_w) });
        }
        if let Err(e) = build {
            last_error = format!("tipo de salida: {e}");
            continue;
        }
        match unsafe { reader.SetCurrentMediaType(first_stream, None, &out_type) } {
            Ok(()) => {
                accepted = true;
                break;
            }
            Err(e) => {
                last_error = e.to_string();
            }
        }
    }
    if !accepted {
        return Err(format!("no se pudo fijar la salida: {last_error}"));
    }

    let actual_type = unsafe { reader.GetCurrentMediaType(first_stream) }
        .map_err(|e| format!("sin tipo actual: {e}"))?;

    // El decoder puede entregar el tamaño codificado (p. ej. 384 macroblock)
    // mayor que el visible (360): el tamaño de presentación real está en el
    // tkhd del MP4. Se recorta la esquina superior izquierda a ese tamaño.
    let (display_w, display_h) = display_size_from_mp4(mp4_path).unwrap_or((src_w, src_h));
    let crop_w = display_w.min(src_w).max(1);
    let crop_h = display_h.min(src_h).max(1);
    let stride = match unsafe { actual_type.GetUINT32(&MF_MT_DEFAULT_STRIDE) } {
        Ok(v) => v as i32,
        Err(_) => src_w as i32,
    };

    let file = File::create(gif_path).map_err(|e| format!("no se pudo crear el GIF: {e}"))?;
    let mut encoder = GifEncoder::new(file);

    let frame_step = 1.0 / GIF_FPS as f64;
    // Remuestreo Bresenham: acumula dt/paso y escribe al cruzar 1,0 para
    // promediar exactamente GIF_FPS aunque la fuente sea a 30/60 fps.
    let mut prev_ts: Option<f64> = None;
    let mut accumulator = 0.0f64;
    let mut frames_written: u32 = 0;

    loop {
        let mut stream_no: u32 = 0;
        let mut flags: u32 = 0;
        let mut timestamp: i64 = 0;
        let mut sample: Option<windows::Win32::Media::MediaFoundation::IMFSample> = None;
        // SAFETY: punteros de salida válidos durante la llamada sincrónica.
        unsafe {
            reader.ReadSample(
                first_stream,
                0,
                Some(&mut stream_no),
                Some(&mut flags),
                Some(&mut timestamp),
                Some(&mut sample),
            )
        }
        .map_err(|e| format!("leyendo el vídeo: {e}"))?;

        let end_of_stream = flags & end_of_stream_flag != 0;
        let Some(sample) = sample else {
            if end_of_stream {
                break;
            }
            continue;
        };

        let ts_secs = timestamp as f64 / 10_000_000.0;
        if ts_secs > GIF_MAX_SECONDS {
            break;
        }
        let dt = prev_ts.map_or(0.0, |prev| (ts_secs - prev).max(0.0));
        prev_ts = Some(ts_secs);
        accumulator += dt / frame_step;
        let should_write = frames_written == 0 || accumulator >= 1.0;
        if should_write {
            accumulator = (accumulator - 1.0).max(0.0);
            let image = sample_to_image(&sample, src_w, src_h, stride)?;
            let image = if crop_w < src_w || crop_h < src_h {
                image::imageops::crop_imm(&image, 0, 0, crop_w, crop_h).to_image()
            } else {
                image
            };
            let image = resize_for_gif(image);
            let frame = Frame::from_parts(image, 0, 0, Delay::from_numer_denom_ms(1000, GIF_FPS));
            encoder
                .encode_frame(frame)
                .map_err(|e| format!("escribiendo el GIF: {e}"))?;
            frames_written += 1;
        }
        if end_of_stream {
            break;
        }
    }

    if frames_written == 0 {
        return Err("el vídeo no contiene frames utilizables".to_string());
    }
    Ok(())
}

fn resize_for_gif(image: RgbaImage) -> RgbaImage {
    if image.width() <= GIF_MAX_WIDTH {
        return image;
    }
    let ratio = GIF_MAX_WIDTH as f64 / image.width() as f64;
    let new_h = ((image.height() as f64 * ratio).round() as u32).max(2);
    DynamicImage::ImageRgba8(image)
        .resize(GIF_MAX_WIDTH, new_h, image::imageops::FilterType::Triangle)
        .to_rgba8()
}

/// Tamaño de presentación (tkhd) del primer track de vídeo del MP4:
/// lo visible, sin el relleno por macroblocks del tamaño codificado.
fn display_size_from_mp4(path: &Path) -> Option<(u32, u32)> {
    use std::io::{Read, Seek, SeekFrom};

    fn read_box_header(file: &mut File, start: u64, end: u64) -> Option<(String, u64, u64)> {
        if start + 8 > end {
            return None;
        }
        file.seek(SeekFrom::Start(start)).ok()?;
        let mut head = [0u8; 8];
        file.read_exact(&mut head).ok()?;
        let size32 = u32::from_be_bytes(head[0..4].try_into().ok()?);
        let typ = String::from_utf8_lossy(&head[4..8]).into_owned();
        let (size, header) = if size32 == 1 {
            let mut ext = [0u8; 8];
            file.read_exact(&mut ext).ok()?;
            (u64::from_be_bytes(ext), 16u64)
        } else if size32 == 0 {
            (end - start, 8u64)
        } else {
            (u64::from(size32), 8u64)
        };
        if size < header {
            return None;
        }
        Some((typ, start + header, (start + size).min(end)))
    }

    let mut file = File::open(path).ok()?;
    let file_len = file.metadata().ok()?.len();

    // Nivel superior: buscar moov.
    let (moov_start, moov_end) = {
        let mut pos = 0u64;
        let mut found = None;
        while let Some((typ, content, box_end)) = read_box_header(&mut file, pos, file_len) {
            if typ == "moov" {
                found = Some((content, box_end));
                break;
            }
            pos = box_end;
        }
        found?
    };

    // Dentro de moov: cada trak, buscando su tkhd.
    let mut pos = moov_start;
    while let Some((typ, content, box_end)) = read_box_header(&mut file, pos, moov_end) {
        if typ == "trak" {
            let mut inner = content;
            while let Some((inner_typ, inner_content, inner_end)) =
                read_box_header(&mut file, inner, box_end)
            {
                if inner_typ == "tkhd" && inner_end > inner_content + 4 {
                    file.seek(SeekFrom::Start(inner_content)).ok()?;
                    let mut version = [0u8; 1];
                    file.read_exact(&mut version).ok()?;
                    // Ancho/alto (16.16) tras: versión/flags(4) + campos
                    // previos (84 en v1, 72 en v0 desde el contenido).
                    let width_at = inner_content + 4 + if version[0] == 1 { 84 } else { 72 };
                    if width_at + 8 <= inner_end {
                        file.seek(SeekFrom::Start(width_at)).ok()?;
                        let mut dims = [0u8; 8];
                        file.read_exact(&mut dims).ok()?;
                        let w = u32::from_be_bytes(dims[0..4].try_into().ok()?) >> 16;
                        let h = u32::from_be_bytes(dims[4..8].try_into().ok()?) >> 16;
                        if w > 0 && h > 0 {
                            return Some((w, h));
                        }
                    }
                }
                inner = inner_end;
                if inner >= box_end {
                    break;
                }
            }
        }
        pos = box_end;
        if pos >= moov_end {
            break;
        }
    }
    None
}

/// Convierte un sample NV12 de MediaFoundation a `RgbaImage`
/// (Y + UV entrelazado, BT.601 rango limitado, alfa opaco).
fn sample_to_image(
    sample: &windows::Win32::Media::MediaFoundation::IMFSample,
    width: u32,
    height: u32,
    stride: i32,
) -> Result<RgbaImage, String> {
    let buffer: IMFMediaBuffer = unsafe { sample.ConvertToContiguousBuffer() }
        .map_err(|e| format!("sin búfer contiguo: {e}"))?;
    let mut ptr: *mut u8 = std::ptr::null_mut();
    let mut max_len: u32 = 0;
    let mut cur_len: u32 = 0;
    // SAFETY: Lock/Unlock envuelven la copia síncrona de abajo.
    unsafe { buffer.Lock(&mut ptr, Some(&mut max_len), Some(&mut cur_len)) }
        .map_err(|e| format!("bloqueando el frame: {e}"))?;
    let result = (|| -> Result<RgbaImage, String> {
        if ptr.is_null() {
            return Err("frame nulo de MediaFoundation".to_string());
        }
        let available = cur_len as usize;
        let pitch = stride.unsigned_abs() as usize;
        let y_plane = pitch * height as usize;
        let uv_plane = pitch * (height as usize / 2);
        if available < y_plane + uv_plane {
            return Err(format!(
                "frame NV12 incompleto: {available} < {} bytes",
                y_plane + uv_plane
            ));
        }
        // SAFETY: rangos verificados contra `available` con el Lock vigente.
        let data = unsafe { std::slice::from_raw_parts(ptr, y_plane + uv_plane) };
        let flip = stride < 0;
        let mut image = RgbaImage::new(width, height);
        for y in 0..height {
            let src_y = if flip { height - 1 - y } else { y } as usize;
            let src_uv_row = if flip {
                (height / 2).saturating_sub(1) - (y / 2)
            } else {
                y / 2
            } as usize;
            let y_row = &data[src_y * pitch..src_y * pitch + width as usize];
            let uv_row =
                &data[y_plane + src_uv_row * pitch..y_plane + src_uv_row * pitch + width as usize];
            for x in 0..width {
                let lum = (y_row[x as usize] as f32 - 16.0) * 1.164_383;
                let u = uv_row[x as usize & !1] as f32 - 128.0;
                let v = uv_row[(x as usize & !1) + 1] as f32 - 128.0;
                let r = (lum + 1.596_027 * v).round().clamp(0.0, 255.0) as u8;
                let g = (lum - 0.391_762 * u - 0.812_968 * v)
                    .round()
                    .clamp(0.0, 255.0) as u8;
                let b = (lum + 2.017_232 * u).round().clamp(0.0, 255.0) as u8;
                image.put_pixel(x, y, image::Rgba([r, g, b, 255]));
            }
        }
        Ok(image)
    })();
    let _ = unsafe { buffer.Unlock() };
    result
}
