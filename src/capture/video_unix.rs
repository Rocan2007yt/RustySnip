//! Grabación de región en Unix (macOS/Linux) con `xcap` + ffmpeg:
//! la misma API pública que el backend de Windows (`RegionRecorder`).
//! Captura por muestreo del monitor (X11/Wayland vía xcap; en macOS vía
//! ScreenCaptureKit dentro de xcap), codifica H.264 + AAC con ffmpeg
//! enlazado y mezcla el audio de `cpal`. La pausa excluye su duración
//! del reloj de medios igual que en Windows.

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

        let mut kinds: Vec<AudioKind> = Vec::new();
        if request.settings.microphone {
            kinds.push(AudioKind::Microphone);
        }
        if request.settings.system_audio {
            kinds.push(AudioKind::SystemOutput);
        }
        let audio_join = if kinds.is_empty() {
            drop(audio_tx);
            None
        } else {
            Some(spawn_mixer(
                &kinds,
                audio_tx,
                status_tx,
                Arc::clone(&audio_stop),
                Arc::clone(&paused),
                Arc::clone(&mic_enabled),
                Arc::clone(&system_enabled),
            ))
        };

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
        let thread = std::thread::Builder::new()
            .name("rustysnip-record".to_string())
            .spawn(move || job.run())
            .map_err(|e| format!("no se pudo lanzar la grabación: {e}"))?;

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
        let result = self.run_inner();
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
        let video_time_base = vstream.time_base();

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
        let audio_time_base = astream.time_base();

        output
            .write_header()
            .map_err(|e| format!("cabecera MP4: {e}"))?;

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
            if self.force_stop.load(Ordering::Relaxed) {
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
            yuv_frame.set_pts(Some((media_elapsed.as_secs_f64() * fps as f64) as i64));
            venc.send_frame(&yuv_frame)
                .map_err(|e| format!("encoder de vídeo: {e}"))?;
            while venc.receive_packet(&mut packet).is_ok() {
                packet.set_stream(video_index);
                if packet.dts().is_none() {
                    packet.set_dts(packet.pts());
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
                let frames = chunk.samples.len() / 4;
                if frames == 0 {
                    continue;
                }
                let mut aframe = AudioFrame::new(
                    ffmpeg::format::Sample::F32(ffmpeg::util::format::sample::Type::Planar),
                    frames,
                    ffmpeg::ChannelLayout::STEREO,
                );
                aframe.set_rate(48_000);
                // Desentrelazar i16 estéreo a planos float L/R.
                let mut left = aframe.data_mut(0).to_vec();
                let mut right = aframe.data_mut(1).to_vec();
                for i in 0..frames {
                    let l = i16::from_le_bytes([chunk.samples[i * 4], chunk.samples[i * 4 + 1]])
                        as f32
                        / 32768.0;
                    let r = i16::from_le_bytes([chunk.samples[i * 4 + 2], chunk.samples[i * 4 + 3]])
                        as f32
                        / 32768.0;
                    if i * 4 + 4 <= left.len() {
                        left[i * 4..i * 4 + 4].copy_from_slice(&l.to_le_bytes());
                    }
                    if i * 4 + 4 <= right.len() {
                        right[i * 4..i * 4 + 4].copy_from_slice(&r.to_le_bytes());
                    }
                }
                aframe.data_mut(0)[..left.len()].copy_from_slice(&left);
                aframe.data_mut(1)[..right.len()].copy_from_slice(&right);
                aframe.set_pts(Some(audio_samples_sent as i64));
                aenc.send_frame(&aframe)
                    .map_err(|e| format!("encoder de audio: {e}"))?;
                audio_samples_sent += frames as u64;
                while aenc.receive_packet(&mut packet).is_ok() {
                    packet.set_stream(audio_index);
                    if packet.dts().is_none() {
                        packet.set_dts(packet.pts());
                    }
                    packet.rescale_ts((1, 48_000), audio_time_base);
                    packet
                        .write_interleaved(&mut output)
                        .map_err(|e| format!("escribiendo audio: {e}"))?;
                }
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

        // Flush de ambos encoders y trailer del contenedor.
        let _ = venc.send_eof();
        while venc.receive_packet(&mut packet).is_ok() {
            packet.set_stream(video_index);
            if packet.dts().is_none() {
                packet.set_dts(packet.pts());
            }
            packet.rescale_ts((1, fps as i32), video_time_base);
            let _ = packet.write_interleaved(&mut output);
        }
        let _ = aenc.send_eof();
        while aenc.receive_packet(&mut packet).is_ok() {
            packet.set_stream(audio_index);
            if packet.dts().is_none() {
                packet.set_dts(packet.pts());
            }
            packet.rescale_ts((1, 48_000), audio_time_base);
            let _ = packet.write_interleaved(&mut output);
        }
        output
            .write_trailer()
            .map_err(|e| format!("finalizando MP4: {e}"))?;
        Ok(())
    }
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
