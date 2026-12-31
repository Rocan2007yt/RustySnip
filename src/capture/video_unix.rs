//! Grabación de región en Unix (macOS/Linux) con `xcap` + ffmpeg:
//! la misma API pública que el backend de Windows (`RegionRecorder`).
//! Captura por muestreo del monitor (X11/Wayland vía xcap; en macOS vía
//! ScreenCaptureKit dentro de xcap), codifica H.264 + AAC con ffmpeg
//! enlazado y mezcla el audio de `cpal`. La pausa excluye su duración
//! del reloj de medios igual que en Windows.

use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant};

use ffmpeg_next as ffmpeg;
use ffmpeg_next::format::Pixel;
use ffmpeg_next::frame::{Audio as AudioFrame, Video as VideoFrame};
use image::RgbaImage;

use super::audio_unix::spawn_mixer;
use super::resampler::{AudioChunk, AudioKind};
use crate::geometry::{MonitorInfo, PhysicalRect};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RecordCommand {
    Pause,
    Resume,
    Stop,
}

#[derive(Clone, Debug, Default)]
pub struct RecordingStats {
    pub media_elapsed: Duration,
    pub frames: u64,
    pub paused: bool,
}

#[derive(Clone, Copy, Debug)]
pub struct RecordingSettings {
    pub fps: u32,
    pub microphone: bool,
    pub system_audio: bool,
    pub include_cursor: bool,
}

#[derive(Clone, Debug)]
pub struct RegionRequest {
    pub rect: PhysicalRect,
    pub monitor: MonitorInfo,
    pub monitor_index: usize,
    pub settings: RecordingSettings,
    pub output_path: PathBuf,
}

/// Recorte efectivo: intersección región∩monitor a dimensiones pares,
/// más el crop (x0,y0,x1,y1) en coordenadas del monitor.
pub fn compute_crop(
    rect: &PhysicalRect,
    monitor: &PhysicalRect,
) -> Option<(PhysicalRect, (u32, u32, u32, u32))> {
    let inter = rect.intersection(monitor)?;
    let width = inter.width & !1;
    let height = inter.height & !1;
    if width < 2 || height < 2 {
        return None;
    }
    let even = PhysicalRect::new(inter.x, inter.y, width, height);
    let crop = (
        (even.x - monitor.x) as u32,
        (even.y - monitor.y) as u32,
        (even.x - monitor.x) as u32 + width,
        (even.y - monitor.y) as u32 + height,
    );
    Some((even, crop))
}

pub struct RegionRecorder {
    thread: Option<std::thread::JoinHandle<Result<(), String>>>,
    done: Arc<AtomicBool>,
    cmd_tx: mpsc::Sender<RecordCommand>,
    pub shared: Arc<Mutex<RecordingStats>>,
    pub paused: Arc<AtomicBool>,
    pub mic_enabled: Arc<AtomicBool>,
    pub system_enabled: Arc<AtomicBool>,
    audio_stop: Arc<AtomicBool>,
    audio_join: Option<std::thread::JoinHandle<()>>,
    pub audio_status_rx: mpsc::Receiver<String>,
    pub path: PathBuf,
    force_stop: Arc<AtomicBool>,
}

impl RegionRecorder {
    pub fn start(request: RegionRequest) -> Result<Self, String> {
        if let Some(dir) = request
            .output_path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
        {
            std::fs::create_dir_all(dir)
                .map_err(|e| format!("no se pudo crear la carpeta de grabaciones: {e}"))?;
        }
        let (even_rect, crop) = compute_crop(&request.rect, &request.monitor.bounds)
            .ok_or_else(|| "la región seleccionada es demasiado pequeña".to_string())?;
        let fps = match request.settings.fps {
            15 | 30 | 60 => request.settings.fps,
            other => {
                if other < 15 {
                    15
                } else if other > 30 {
                    60
                } else {
                    30
                }
            }
        };
        let pixels = u64::from(even_rect.width) * u64::from(even_rect.height);
        let bitrate = ((pixels * u64::from(fps)) / 6).clamp(2_000_000, 25_000_000) as u32;

        let shared = Arc::new(Mutex::new(RecordingStats::default()));
        let paused = Arc::new(AtomicBool::new(false));
        let mic_enabled = Arc::new(AtomicBool::new(request.settings.microphone));
        let system_enabled = Arc::new(AtomicBool::new(request.settings.system_audio));
        let audio_stop = Arc::new(AtomicBool::new(false));
        let force_stop = Arc::new(AtomicBool::new(false));
        let done = Arc::new(AtomicBool::new(false));

        let (audio_tx, audio_rx) = mpsc::channel::<AudioChunk>();
        let (status_tx, status_rx) = mpsc::channel::<String>();
        let (cmd_tx, cmd_rx) = mpsc::channel::<RecordCommand>();

        // Mantener el mezclador disponible incluso cuando ambas fuentes empiezan
        // apagadas. Cada fuente se abre únicamente tras activar su interruptor.
        let audio_join = Some(spawn_mixer(
            &[AudioKind::Microphone, AudioKind::SystemOutput],
            audio_tx,
            status_tx,
            Arc::clone(&audio_stop),
            Arc::clone(&paused),
            Arc::clone(&mic_enabled),
            Arc::clone(&system_enabled),
        ));

        let job = RecordJob {
            rect: even_rect,
            crop,
            monitor_index: request.monitor_index,
            monitor_bounds: request.monitor.bounds,
            fps,
            bitrate,
            output_path: request.output_path.clone(),
            cmd_rx,
            audio_rx,
            shared: Arc::clone(&shared),
            force_stop: Arc::clone(&force_stop),
            done: Arc::clone(&done),
        };
        let thread = match std::thread::Builder::new()
            .name("rustysnip-record".to_string())
            .spawn(move || job.run())
        {
            Ok(thread) => thread,
            Err(e) => {
                audio_stop.store(true, Ordering::Relaxed);
                if let Some(join) = audio_join {
                    let _ = join.join();
                }
                return Err(format!("no se pudo lanzar la grabación: {e}"));
            }
        };

        Ok(Self {
            thread: Some(thread),
            done,
            cmd_tx,
            shared,
            paused,
            mic_enabled,
            system_enabled,
            audio_stop,
            audio_join,
            audio_status_rx: status_rx,
            path: request.output_path,
            force_stop,
        })
    }

    pub fn pause(&self) {
        self.paused.store(true, Ordering::Relaxed);
        let _ = self.cmd_tx.send(RecordCommand::Pause);
    }

    pub fn resume(&self) {
        self.paused.store(false, Ordering::Relaxed);
        let _ = self.cmd_tx.send(RecordCommand::Resume);
    }

    pub fn request_stop(&self) {
        let _ = self.cmd_tx.send(RecordCommand::Stop);
    }

    pub fn is_finished(&self) -> bool {
        self.done.load(Ordering::Relaxed)
    }

    pub fn is_paused(&self) -> bool {
        self.paused.load(Ordering::Relaxed)
    }

    pub fn stats(&self) -> RecordingStats {
        self.shared.lock().map(|s| s.clone()).unwrap_or_default()
    }

    pub fn force_finish(&self) {
        self.force_stop.store(true, Ordering::Relaxed);
    }

    pub fn wait(mut self) -> Result<(), String> {
        self.audio_stop.store(true, Ordering::Relaxed);
        self.force_stop.store(true, Ordering::Relaxed);
        let mut result: Result<(), String> = Ok(());
        if let Some(thread) = self.thread.take() {
            result = match thread.join() {
                Ok(inner) => inner,
                Err(_) => Err("el hilo de grabación falló".to_string()),
            };
        }
        if let Some(join) = self.audio_join.take() {
            let _ = join.join();
        }
        result
    }
}

struct RecordJob {
    rect: PhysicalRect,
    crop: (u32, u32, u32, u32),
    monitor_index: usize,
    monitor_bounds: PhysicalRect,
    fps: u32,
    bitrate: u32,
    output_path: PathBuf,
    cmd_rx: mpsc::Receiver<RecordCommand>,
    audio_rx: mpsc::Receiver<AudioChunk>,
    shared: Arc<Mutex<RecordingStats>>,
    force_stop: Arc<AtomicBool>,
    done: Arc<AtomicBool>,
}

impl RecordJob {
    fn run(mut self) -> Result<(), String> {
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| self.run_inner()))
            .unwrap_or_else(|_| Err("falló el hilo de grabación".to_string()));
        self.done.store(true, Ordering::Relaxed);
        result
    }

    fn run_inner(&mut self) -> Result<(), String> {
        ffmpeg::init().map_err(|e| format!("ffmpeg init: {e}"))?;

        // Monitor de xcap por índice (misma enumeración que al congelar).
        let monitors = xcap::Monitor::all().map_err(|e| format!("sin monitores: {e}"))?;
        let monitor = monitors
            .into_iter()
            .nth(self.monitor_index)
            .ok_or_else(|| "monitor de grabación no encontrado".to_string())?;
        if monitor.width().unwrap_or(0) != self.monitor_bounds.width
            || monitor.height().unwrap_or(0) != self.monitor_bounds.height
        {
            tracing::warn!("el monitor de xcap no coincide en tamaño con el esperado");
        }

        let (w, h) = (self.rect.width, self.rect.height);
        let fps = self.fps;

        let mut output =
            ffmpeg::format::output(&self.output_path).map_err(|e| format!("sin salida: {e}"))?;
        let global_header = output
            .format()
            .flags()
            .contains(ffmpeg::format::flag::Flags::GLOBAL_HEADER);

        // --- Vídeo (libx264 -> libopenh264 -> nativo) ---
        let codec = ["libx264", "libopenh264", "h264"]
            .iter()
            .find_map(|name| ffmpeg::encoder::find_by_name(name))
            .ok_or_else(|| {
                "ningún codificador H.264 disponible en ffmpeg (libx264/libopenh264)".to_string()
            })?;
        let mut vstream = output
            .add_stream(codec)
            .map_err(|e| format!("stream de vídeo: {e}"))?;
        let video_index = vstream.index();
        let mut venc_builder = ffmpeg::codec::Context::new_with_codec(codec)
            .encoder()
            .video()
            .map_err(|e| format!("encoder de vídeo: {e}"))?;
        venc_builder.set_width(w);
        venc_builder.set_height(h);
        venc_builder.set_format(Pixel::YUV420P);
        venc_builder.set_time_base((1, fps as i32));
        venc_builder.set_frame_rate(Some(ffmpeg::Rational(fps as i32, 1)));
        venc_builder.set_bit_rate(self.bitrate as usize);
        venc_builder.set_gop(fps);
        // Sin B-frames: evita DTS negativos al inicio (el muxer MP4 los rechaza).
        venc_builder.set_max_b_frames(0);
        if global_header {
            venc_builder.set_flags(ffmpeg::codec::Flags::GLOBAL_HEADER);
        }
        let mut venc = if codec.name() == "libx264" {
            let mut opts = ffmpeg::Dictionary::new();
            opts.set("preset", "veryfast");
            opts.set("crf", "23");
            venc_builder
                .open_with(opts)
                .map_err(|e| format!("abriendo libx264: {e}"))?
        } else {
            venc_builder
                .open()
                .map_err(|e| format!("abriendo encoder de vídeo: {e}"))?
        };
        vstream.set_parameters(&venc);
        // Timescale del muxer MP4 para vídeo: el tb del stream manda sobre
        // el timescale del track; con 1/15360 los pts rescalados coinciden.
        vstream.set_time_base((1, 15360));

        // --- Audio (AAC nativo, siempre creada: permite toggles en caliente) ---
        let aac_codec = ffmpeg::encoder::find_by_name("aac")
            .ok_or_else(|| "sin encoder AAC en ffmpeg".to_string())?;
        let mut astream = output
            .add_stream(aac_codec)
            .map_err(|e| format!("stream de audio: {e}"))?;
        let audio_index = astream.index();
        let mut aenc_builder = ffmpeg::codec::Context::new_with_codec(aac_codec)
            .encoder()
            .audio()
            .map_err(|e| format!("encoder de audio: {e}"))?;
        aenc_builder.set_rate(48_000);
        aenc_builder.set_channel_layout(ffmpeg::ChannelLayout::STEREO);
        // El AAC nativo de ffmpeg solo acepta float planar (FLTP).
        aenc_builder.set_format(ffmpeg::format::Sample::F32(
            ffmpeg::util::format::sample::Type::Planar,
        ));
        aenc_builder.set_bit_rate(192_000);
        aenc_builder.set_time_base((1, 48_000));
        if global_header {
            aenc_builder.set_flags(ffmpeg::codec::Flags::GLOBAL_HEADER);
        }
        let mut aenc = aenc_builder
            .open()
            .map_err(|e| format!("abriendo AAC: {e}"))?;
        astream.set_parameters(&aenc);
        astream.set_time_base((1, 48_000));

        output
            .write_header()
            .map_err(|e| format!("cabecera MP4: {e}"))?;
        let video_time_base = output
            .stream(video_index)
            .ok_or("stream de vídeo ausente")?
            .time_base();
        let audio_time_base = output
            .stream(audio_index)
            .ok_or("stream de audio ausente")?
            .time_base();
        let audio_frame_size = aenc.frame_size() as usize;
        if audio_frame_size == 0 {
            return Err("tamaño de frame AAC inválido".to_string());
        }
        let mut audio_pending = VecDeque::<u8>::new();
        let mut last_video_pts = -1i64;

        let mut scaler = ffmpeg::software::scaling::Context::get(
            Pixel::RGBA,
            w,
            h,
            Pixel::YUV420P,
            w,
            h,
            ffmpeg::software::scaling::Flags::BILINEAR,
        )
        .map_err(|e| format!("sin escalador: {e}"))?;

        let mut packet = ffmpeg::Packet::empty();
        let mut accumulated = Duration::ZERO;
        let mut segment_start: Option<Instant> = None;
        let mut paused = false;
        let mut stop_requested = false;
        let mut first_frame_at: Option<Instant> = None;
        let mut thumbnail_saved = false;
        let mut audio_samples_sent: u64 = 0;
        let mut consecutive_errors: u32 = 0;

        'outer: loop {
            // Comandos de la barra.
            while let Ok(command) = self.cmd_rx.try_recv() {
                match command {
                    RecordCommand::Pause => {
                        if let Some(start) = segment_start.take() {
                            accumulated += start.elapsed();
                        }
                        paused = true;
                    }
                    RecordCommand::Resume => {
                        paused = false;
                    }
                    RecordCommand::Stop => {
                        stop_requested = true;
                    }
                }
            }
            if let Ok(mut stats) = self.shared.lock() {
                stats.paused = paused;
            }
            if self.force_stop.load(Ordering::Relaxed) || (stop_requested && last_video_pts >= 0) {
                break;
            }
            if paused {
                if stop_requested {
                    break;
                }
                std::thread::sleep(Duration::from_millis(10));
                continue;
            }

            let frame_start = Instant::now();
            // xcap en Wayland puede entrar en pánico en compositores no
            // soportados: se convierte en error de frame, nunca en crash.
            let capture_result =
                std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| monitor.capture_image()));
            let captured = match capture_result {
                Ok(Ok(image)) => {
                    consecutive_errors = 0;
                    image
                }
                Ok(Err(e)) => {
                    consecutive_errors += 1;
                    tracing::warn!("captura de frame falló ({consecutive_errors}): {e}");
                    if consecutive_errors > 60 {
                        return Err(format!(
                            "la captura de pantalla ha dejado de funcionar: {e}"
                        ));
                    }
                    std::thread::sleep(Duration::from_millis(50));
                    continue;
                }
                Err(_) => {
                    consecutive_errors += 1;
                    tracing::warn!(
                        "captura de frame no soportada en este servidor gráfico ({consecutive_errors})"
                    );
                    if consecutive_errors > 60 {
                        return Err(
                            "la captura de pantalla no es compatible con este servidor gráfico (Wayland)"
                                .to_string(),
                        );
                    }
                    std::thread::sleep(Duration::from_millis(50));
                    continue;
                }
            };
            let (cx0, cy0, cx1, cy1) = self.crop;
            if cx1 > captured.width() || cy1 > captured.height() {
                return Err("el tamaño del monitor cambió durante la grabación".to_string());
            }
            let cropped = image::imageops::crop_imm(
                &captured,
                cx0,
                cy0,
                (cx1 - cx0).min(w),
                (cy1 - cy0).min(h),
            )
            .to_image();

            if segment_start.is_none() {
                segment_start = Some(frame_start);
                first_frame_at = Some(frame_start);
            }
            if !thumbnail_saved {
                thumbnail_saved = true;
                save_thumbnail(&cropped, &self.output_path);
            }
            let media_elapsed = accumulated + segment_start.map_or(Duration::ZERO, |s| s.elapsed());

            // Vídeo: RGBA -> YUV420P -> encoder + drenar paquetes.
            let mut rgba_frame = VideoFrame::new(Pixel::RGBA, w, h);
            copy_rgba_into_frame(&cropped, &mut rgba_frame);
            let mut yuv_frame = VideoFrame::new(Pixel::YUV420P, w, h);
            scaler
                .run(&rgba_frame, &mut yuv_frame)
                .map_err(|e| format!("escalando frame: {e}"))?;
            let pts = ((media_elapsed.as_secs_f64() * fps as f64) as i64).max(last_video_pts + 1);
            yuv_frame.set_pts(Some(pts));
            last_video_pts = pts;
            venc.send_frame(&yuv_frame)
                .map_err(|e| format!("encoder de vídeo: {e}"))?;
            while venc.receive_packet(&mut packet).is_ok() {
                packet.set_stream(video_index);
                if packet.dts().is_none() {
                    packet.set_dts(packet.pts());
                }
                if packet.duration() <= 0 {
                    packet.set_duration(1);
                }
                packet.rescale_ts((1, fps as i32), video_time_base);
                packet
                    .write_interleaved(&mut output)
                    .map_err(|e| format!("escribiendo vídeo: {e}"))?;
            }

            // Audio acumulado desde el último frame (se descarta lo
            // capturado antes del primer frame para alinear el arranque).
            let first_at = first_frame_at.unwrap_or_else(Instant::now);
            while let Ok(chunk) = self.audio_rx.try_recv() {
                if chunk.captured_at < first_at {
                    continue;
                }
                audio_pending.extend(chunk.samples);
            }
            // AAC requiere bloques de tamaño fijo (normalmente 1024 muestras);
            // los chunks de captura tienen 480. Nunca enviar frames parciales
            // hasta el cierre del encoder.
            while audio_pending.len() >= audio_frame_size * 4 {
                let bytes: Vec<u8> = audio_pending.drain(..audio_frame_size * 4).collect();
                encode_audio(
                    &mut aenc,
                    &mut output,
                    &mut packet,
                    audio_index,
                    audio_time_base,
                    &bytes,
                    audio_samples_sent,
                )?;
                audio_samples_sent += audio_frame_size as u64;
            }

            if let Ok(mut stats) = self.shared.lock() {
                stats.media_elapsed = media_elapsed;
                stats.frames += 1;
                stats.paused = false;
            }

            if stop_requested {
                break 'outer;
            }

            // Ritmo: dormir lo que falta hasta el siguiente slot.
            let interval = Duration::from_secs_f64(1.0 / fps.max(1) as f64);
            let elapsed = frame_start.elapsed();
            if elapsed < interval {
                std::thread::sleep(interval - elapsed);
            }
        }

        if last_video_pts < 0 {
            return Err("la grabación no contiene ningún frame".to_string());
        }
        if !audio_pending.is_empty() {
            // Rellenar el último frame; evita perder los últimos samples.
            audio_pending.resize(audio_frame_size * 4, 0);
            let bytes: Vec<u8> = audio_pending.drain(..).collect();
            encode_audio(
                &mut aenc,
                &mut output,
                &mut packet,
                audio_index,
                audio_time_base,
                &bytes,
                audio_samples_sent,
            )?;
        }
        // Flush de ambos encoders y trailer del contenedor.
        venc.send_eof()
            .map_err(|e| format!("finalizando encoder de vídeo: {e}"))?;
        while venc.receive_packet(&mut packet).is_ok() {
            packet.set_stream(video_index);
            if packet.dts().is_none() {
                packet.set_dts(packet.pts());
            }
            if packet.duration() <= 0 {
                packet.set_duration(1);
            }
            packet.rescale_ts((1, fps as i32), video_time_base);
            packet
                .write_interleaved(&mut output)
                .map_err(|e| format!("finalizando paquetes: {e}"))?;
        }
        aenc.send_eof()
            .map_err(|e| format!("finalizando encoder de audio: {e}"))?;
        while aenc.receive_packet(&mut packet).is_ok() {
            packet.set_stream(audio_index);
            if packet.dts().is_none() {
                packet.set_dts(packet.pts());
            }
            packet.rescale_ts((1, 48_000), audio_time_base);
            packet
                .write_interleaved(&mut output)
                .map_err(|e| format!("finalizando paquetes: {e}"))?;
        }
        output
            .write_trailer()
            .map_err(|e| format!("finalizando MP4: {e}"))?;
        Ok(())
    }
}

fn encode_audio(
    encoder: &mut ffmpeg::encoder::Audio,
    output: &mut ffmpeg::format::context::Output,
    packet: &mut ffmpeg::Packet,
    stream_index: usize,
    time_base: ffmpeg::Rational,
    samples: &[u8],
    pts: u64,
) -> Result<(), String> {
    let frames = samples.len() / 4;
    let mut aframe = AudioFrame::new(
        ffmpeg::format::Sample::F32(ffmpeg::util::format::sample::Type::Planar),
        frames,
        ffmpeg::ChannelLayout::STEREO,
    );
    aframe.set_rate(48_000);
    for channel in 0..2 {
        let plane = aframe.data_mut(channel);
        for (i, sample) in samples.chunks_exact(4).enumerate() {
            let at = channel * 2;
            let value = i16::from_le_bytes([sample[at], sample[at + 1]]) as f32 / 32768.0;
            plane[i * 4..i * 4 + 4].copy_from_slice(&value.to_ne_bytes());
        }
    }
    aframe.set_pts(Some(pts as i64));
    encoder
        .send_frame(&aframe)
        .map_err(|e| format!("encoder de audio: {e}"))?;
    while encoder.receive_packet(packet).is_ok() {
        packet.set_stream(stream_index);
        if packet.dts().is_none() {
            packet.set_dts(packet.pts());
        }
        packet.rescale_ts((1, 48_000), time_base);
        packet
            .write_interleaved(output)
            .map_err(|e| format!("escribiendo audio: {e}"))?;
    }
    Ok(())
}

fn copy_rgba_into_frame(image: &RgbaImage, frame: &mut VideoFrame) {
    let stride = frame.stride(0);
    if stride == 0 {
        return;
    }
    let data = frame.data_mut(0);
    for y in 0..image.height() as usize {
        let row_start = y * stride;
        let row_end = (row_start + image.width() as usize * 4).min(data.len());
        if row_start >= data.len() {
            break;
        }
        let src_start = y * image.width() as usize * 4;
        let src_end = (src_start + image.width() as usize * 4).min(image.as_raw().len());
        data[row_start..row_end].copy_from_slice(&image.as_raw()[src_start..src_end]);
    }
}

fn save_thumbnail(image: &RgbaImage, mp4_path: &std::path::Path) {
    let thumb_path = mp4_path.with_extension("thumb.png");
    let thumb = image::DynamicImage::ImageRgba8(image.clone()).thumbnail(480, 270);
    let _ = thumb.save(&thumb_path);
}
