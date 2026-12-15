//! Exportación a GIF en Unix decodificando el MP4 con ffmpeg (sin
//! herramientas externas en tiempo de ejecución; la librería ffmpeg va
//! enlazada). Mismo muestreo Bresenham y recorte tkhd que en Windows.

use std::fs::File;
use std::path::Path;

use ffmpeg_next as ffmpeg;
use image::codecs::gif::GifEncoder;
use image::{Delay, DynamicImage, Frame, RgbaImage};

pub const GIF_MAX_SECONDS: f64 = 30.0;
pub const GIF_FPS: u32 = 12;
pub const GIF_MAX_WIDTH: u32 = 640;

struct GifState {
    encoder: GifEncoder<File>,
    prev_ts: Option<f64>,
    accumulator: f64,
    written: u32,
    crop_w: u32,
    crop_h: u32,
    factor: f64,
}

impl GifState {
    fn process(
        &mut self,
        scaler: &mut ffmpeg::software::scaling::Context,
        frame: &ffmpeg::frame::Video,
    ) -> Result<bool, String> {
        let ts = frame.timestamp().unwrap_or(0) as f64 * self.factor;
        if ts > GIF_MAX_SECONDS {
            return Ok(true);
        }
        let dt = self.prev_ts.map_or(0.0, |prev| (ts - prev).max(0.0));
        self.prev_ts = Some(ts);
        self.accumulator += dt / (1.0 / GIF_FPS as f64);
        let should_write = self.written == 0 || self.accumulator >= 1.0;
        if !should_write {
            return Ok(false);
        }
        self.accumulator = (self.accumulator - 1.0).max(0.0);

        let src_w = frame.width();
        let src_h = frame.height();
        let mut rgba = ffmpeg::frame::Video::empty();
        rgba.set_format(ffmpeg::format::Pixel::RGBA);
        rgba.set_width(src_w);
        rgba.set_height(src_h);
        scaler
            .run(frame, &mut rgba)
            .map_err(|e| format!("convirtiendo frame: {e}"))?;
        let image = frame_to_image(&rgba, src_w, src_h);
        let image = if self.crop_w < src_w || self.crop_h < src_h {
            image::imageops::crop_imm(&image, 0, 0, self.crop_w, self.crop_h).to_image()
        } else {
            image
        };
        let image = resize_for_gif(image);
        let frame = Frame::from_parts(image, 0, 0, Delay::from_numer_denom_ms(1000, GIF_FPS));
        self.encoder
            .encode_frame(frame)
            .map_err(|e| format!("escribiendo el GIF: {e}"))?;
        self.written += 1;
        Ok(false)
    }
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

fn frame_to_image(frame: &ffmpeg::frame::Video, width: u32, height: u32) -> RgbaImage {
    let stride = frame.stride(0);
    let data = frame.data(0);
    let mut image = RgbaImage::new(width, height);
    let row_bytes = (width * 4) as usize;
    for y in 0..height as usize {
        let start = y * stride;
        let end = (start + row_bytes).min(data.len());
        if start >= data.len() {
            break;
        }
        let row = &data[start..end];
        for x in 0..width as usize {
            let i = x * 4;
            if i + 3 < row.len() {
                image.put_pixel(
                    x as u32,
                    y as u32,
                    image::Rgba([row[i], row[i + 1], row[i + 2], 255]),
                );
            }
        }
    }
    image
}

/// Exporta los primeros `GIF_MAX_SECONDS` del MP4 a GIF en `gif_path`.
pub fn export_gif(mp4_path: &Path, gif_path: &Path) -> Result<(), String> {
    ffmpeg::init().map_err(|e| format!("ffmpeg init: {e}"))?;
    let mut input = ffmpeg::format::input(mp4_path).map_err(|e| format!("abrir vídeo: {e}"))?;
    let Some(stream) = input.streams().best(ffmpeg::media::Type::Video) else {
        return Err("sin pista de vídeo".to_string());
    };
    let video_index = stream.index();
    let time_base = stream.time_base();
    let decoder_ctx = ffmpeg::codec::context::Context::from_parameters(stream.parameters())
        .map_err(|e| format!("parámetros de vídeo: {e}"))?;
    let mut decoder = decoder_ctx
        .decoder()
        .video()
        .map_err(|e| format!("decoder de vídeo: {e}"))?;
    let (src_w, src_h) = (decoder.width(), decoder.height());
    if src_w == 0 || src_h == 0 {
        return Err("el vídeo no tiene tamaño".to_string());
    }
    let (display_w, display_h) =
        crate::capture::display_size_from_mp4(mp4_path).unwrap_or((src_w, src_h));

    let mut scaler = ffmpeg::software::scaling::Context::get(
        decoder.format(),
        src_w,
        src_h,
        ffmpeg::format::Pixel::RGBA,
        src_w,
        src_h,
        ffmpeg::software::scaling::Flags::BILINEAR,
    )
    .map_err(|e| format!("sin escalador: {e}"))?;

    let file = File::create(gif_path).map_err(|e| format!("no se pudo crear el GIF: {e}"))?;
    let mut state = GifState {
        encoder: GifEncoder::new(file),
        prev_ts: None,
        accumulator: 0.0,
        written: 0,
        crop_w: display_w.min(src_w).max(1),
        crop_h: display_h.min(src_h).max(1),
        factor: time_base.0 as f64 / time_base.1.max(1) as f64,
    };

    let mut stop = false;
    for (stream, packet) in input.packets() {
        if stream.index() != video_index {
            continue;
        }
        decoder
            .send_packet(&packet)
            .map_err(|e| format!("decoder: {e}"))?;
        let mut frame = ffmpeg::frame::Video::empty();
        while decoder.receive_frame(&mut frame).is_ok() {
            if state.process(&mut scaler, &frame)? {
                stop = true;
                break;
            }
        }
        if stop {
            break;
        }
    }
    if !stop {
        let _ = decoder.send_eof();
        let mut frame = ffmpeg::frame::Video::empty();
        while decoder.receive_frame(&mut frame).is_ok() {
            if state.process(&mut scaler, &frame)? {
                break;
            }
        }
    }

    if state.written == 0 {
        return Err("el vídeo no contiene frames utilizables".to_string());
    }
    Ok(())
}
