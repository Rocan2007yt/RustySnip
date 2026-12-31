//! Grabación de vídeo de una región con `windows-capture` (WGC + encoder
//! MP4/H.264+A AC de MediaFoundation). La región se recorta de la captura
//! del monitor con `buffer_crop`; la barra de control de RustySnip se
//! excluye de la captura vía `WDA_EXCLUDEFROMCAPTURE` (ver `platform`).
//!
//! Pausa/reanudar: el reloj de medios excluye el tiempo pausado tanto en
//! vídeo (timestamps propios corregidos) como en audio (el encoder usa un
//! reloj monotónico por muestras enviadas y en pausa no se envía nada),
//! así la sincronía se mantiene tras reanudar.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant};

use windows_capture::capture::{CaptureControl, Context, GraphicsCaptureApiHandler};
use windows_capture::encoder::{
    AudioSettingsBuilder, ContainerSettingsBuilder, VideoEncoder, VideoSettingsBuilder,
};
use windows_capture::frame::Frame;
use windows_capture::graphics_capture_api::InternalCaptureControl;
use windows_capture::monitor::Monitor;
use windows_capture::settings::{
    ColorFormat, CursorCaptureSettings, DirtyRegionSettings, DrawBorderSettings,
    MinimumUpdateIntervalSettings, SecondaryWindowSettings, Settings,
};

use super::audio::{AudioChunk, AudioKind, spawn_mixer};
use crate::geometry::{MonitorInfo, PhysicalRect};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RecordCommand {
    Pause,
    Resume,
    Stop,
}

#[derive(Clone, Debug, Default)]
pub struct RecordingStats {
    /// Reloj de medios (sin contar pausas).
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
    /// Región a grabar en píxeles físicos del escritorio virtual
    /// (se recorta al monitor indicado y a dimensiones pares).
    pub rect: PhysicalRect,
    /// Monitor destino (su `bounds` marca el origen del recorte).
    pub monitor: MonitorInfo,
    /// Índice del monitor en la enumeración de `xcap` (mismo orden que
    /// `windows_capture::Monitor::enumerate` en la práctica).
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

fn find_monitor(info: &MonitorInfo, index: usize) -> Result<Monitor, String> {
    let monitors = Monitor::enumerate().map_err(|e| format!("sin monitores para grabar: {e}"))?;
    // 1) Mismo índice y mismas dimensiones que el monitor de xcap.
    for monitor in &monitors {
        if monitor.index().unwrap_or(usize::MAX) == index
            && monitor.width().ok() == Some(info.bounds.width)
            && monitor.height().ok() == Some(info.bounds.height)
        {
            return Ok(*monitor);
        }
    }
    // 2) Dimensiones únicas coincidentes.
    let matches: Vec<&Monitor> = monitors
        .iter()
        .filter(|m| {
            m.width().ok() == Some(info.bounds.width) && m.height().ok() == Some(info.bounds.height)
        })
        .collect();
    if matches.len() == 1 {
        return Ok(*matches[0]);
    }
    // 3) Por posición en la enumeración.
    monitors
        .into_iter()
        .nth(index)
        .ok_or_else(|| "monitor de grabación no encontrado".to_string())
}

pub struct RecordFlags {
    path: PathBuf,
    width: u32,
    height: u32,
    bitrate: u32,
    fps: u32,
    crop: (u32, u32, u32, u32),
    audio_rx: mpsc::Receiver<AudioChunk>,
    cmd_rx: mpsc::Receiver<RecordCommand>,
    shared: Arc<Mutex<RecordingStats>>,
}

pub struct RegionHandler {
    encoder: Option<VideoEncoder>,
    flags: RecordFlags,
    scratch: Vec<u8>,
    send_buffer: Vec<u8>,
    accumulated_ticks: i64,
    segment_start: Option<i64>,
    paused: bool,
    stop_requested: bool,
    first_frame_at: Option<Instant>,
    thumbnail_saved: bool,
}

impl RegionHandler {
    /// Finaliza el encoder si sigue vivo (lo llama la app como último
    /// recurso si no llega ningún frame para procesar el Stop).
    pub fn force_finish(&mut self) {
        if let Some(encoder) = self.encoder.take() {
            let _ = encoder.finish();
        }
    }

    fn finish_encoder(&mut self) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        if let Some(encoder) = self.encoder.take() {
            encoder.finish()?;
        }
        Ok(())
    }
}

type HandlerError = Box<dyn std::error::Error + Send + Sync>;

impl GraphicsCaptureApiHandler for RegionHandler {
    type Flags = RecordFlags;
    type Error = HandlerError;

    fn new(ctx: Context<Self::Flags>) -> Result<Self, Self::Error> {
        let flags = ctx.flags;
        let video = VideoSettingsBuilder::new(flags.width, flags.height)
            .bitrate(flags.bitrate)
            .frame_rate(flags.fps);
        // Pista de audio siempre creada (48 kHz estéreo): permite activar
        // o silenciar cada fuente en caliente desde la barra de control.
        let audio = AudioSettingsBuilder::new()
            .sample_rate(48_000)
            .channel_count(2)
            .bitrate(192_000);
        let encoder = VideoEncoder::new(
            video,
            audio,
            ContainerSettingsBuilder::default(),
            &flags.path,
        )?;
        Ok(Self {
            encoder: Some(encoder),
            flags,
            scratch: Vec::new(),
            send_buffer: Vec::new(),
            accumulated_ticks: 0,
            segment_start: None,
            paused: false,
            stop_requested: false,
            first_frame_at: None,
            thumbnail_saved: false,
        })
    }

    fn on_frame_arrived(
        &mut self,
        frame: &mut Frame,
        capture_control: InternalCaptureControl,
    ) -> Result<(), Self::Error> {
        let frame_ts = frame.timestamp().map(|t| t.Duration).unwrap_or(0);

        // Comandos de la barra de control.
        while let Ok(command) = self.flags.cmd_rx.try_recv() {
            match command {
                RecordCommand::Pause if !self.paused => {
                    self.paused = true;
                    if let Some(segment) = self.segment_start.take() {
                        self.accumulated_ticks += frame_ts - segment;
                    }
                }
                RecordCommand::Resume => {
                    self.paused = false;
                }
                RecordCommand::Stop => {
                    self.stop_requested = true;
                }
                _ => {}
            }
        }

        if self.first_frame_at.is_none() {
            self.first_frame_at = Some(Instant::now());
        }

        {
            if let Ok(mut stats) = self.flags.shared.lock() {
                stats.paused = self.paused;
                let active_ticks = if self.paused {
                    self.accumulated_ticks
                } else {
                    self.accumulated_ticks
                        + frame_ts.saturating_sub(self.segment_start.unwrap_or(frame_ts))
                };
                stats.media_elapsed =
                    Duration::from_nanos((active_ticks.max(0) as u64).saturating_mul(100));
                if !self.paused && self.encoder.is_some() {
                    stats.frames += 1;
                }
            }
        }

        if self.paused {
            if self.stop_requested {
                self.finish_encoder()?;
                capture_control.stop();
            }
            return Ok(());
        }
        if self.encoder.is_none() {
            if self.stop_requested {
                capture_control.stop();
            }
            return Ok(());
        }
        if self.segment_start.is_none() {
            self.segment_start = Some(frame_ts);
        }

        // Audio acumulado: se descarta lo capturado antes del primer frame
        // (deriva de arranque) y se envía el resto con su reloj monotónico.
        let first_at = self.first_frame_at.unwrap_or_else(Instant::now);
        while let Ok(chunk) = self.flags.audio_rx.try_recv() {
            if chunk.captured_at < first_at {
                continue;
            }
            if let Some(encoder) = &mut self.encoder {
                encoder.send_audio_buffer(&chunk.samples, 0)?;
            }
        }

        // Recorte de la región y volteo vertical (el encoder espera
        // BGRA de abajo arriba en la ruta por buffer).
        let (x0, y0, x1, y1) = self.flags.crop;
        let cropped = frame.buffer_crop(x0, y0, x1, y1)?;
        let nopad_owned: Vec<u8> = cropped.as_nopadding_buffer(&mut self.scratch).to_vec();
        if !self.thumbnail_saved {
            self.thumbnail_saved = true;
            save_thumbnail(
                &nopad_owned,
                self.flags.width,
                self.flags.height,
                &self.flags.path,
            );
        }
        let row_len = (self.flags.width * 4) as usize;
        self.send_buffer.clear();
        if row_len > 0 && nopad_owned.len() >= row_len * self.flags.height as usize {
            for row in (0..self.flags.height as usize).rev() {
                self.send_buffer
                    .extend_from_slice(&nopad_owned[row * row_len..(row + 1) * row_len]);
            }
        } else {
            self.send_buffer.extend_from_slice(&nopad_owned);
        }

        let media_ts = self.accumulated_ticks + (frame_ts - self.segment_start.unwrap_or(frame_ts));
        if let Some(encoder) = &mut self.encoder {
            encoder.send_frame_buffer(&self.send_buffer, media_ts)?;
        }

        if self.stop_requested {
            self.finish_encoder()?;
            capture_control.stop();
        }
        Ok(())
    }
}

fn save_thumbnail(bgra_top_down: &[u8], width: u32, height: u32, mp4_path: &std::path::Path) {
    let mut rgba = Vec::with_capacity(bgra_top_down.len());
    for px in bgra_top_down.as_chunks::<4>().0 {
        rgba.extend_from_slice(&[px[2], px[1], px[0], 255]);
    }
    let Some(image) = image::RgbaImage::from_raw(width, height, rgba) else {
        return;
    };
    let thumb_path = mp4_path.with_extension("thumb.png");
    let thumb = image::DynamicImage::ImageRgba8(image).thumbnail(480, 270);
    let _ = thumb.save(&thumb_path);
}

/// Sesión de grabación en curso (control + audio + estado compartido).
pub struct RegionRecorder {
    control: Option<CaptureControl<RegionHandler, HandlerError>>,
    cmd_tx: mpsc::Sender<RecordCommand>,
    pub shared: Arc<Mutex<RecordingStats>>,
    pub paused: Arc<AtomicBool>,
    pub mic_enabled: Arc<AtomicBool>,
    pub system_enabled: Arc<AtomicBool>,
    audio_stop: Arc<AtomicBool>,
    audio_join: Option<std::thread::JoinHandle<()>>,
    /// Avisos de audio (p. ej. dispositivo no disponible), para la barra.
    pub audio_status_rx: mpsc::Receiver<String>,
    pub path: PathBuf,
}

impl RegionRecorder {
    /// Arranca la captura en su propio hilo (vía `start_free_threaded`).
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
        // Bitrate automático acotado según resolución/fps (spec §3.6).
        let pixels = u64::from(even_rect.width) * u64::from(even_rect.height);
        let bitrate = ((pixels * u64::from(fps)) / 6).clamp(2_000_000, 25_000_000) as u32;

        let monitor_item = find_monitor(&request.monitor, request.monitor_index)?;

        let shared = Arc::new(Mutex::new(RecordingStats::default()));
        let paused = Arc::new(AtomicBool::new(false));
        let mic_enabled = Arc::new(AtomicBool::new(request.settings.microphone));
        let system_enabled = Arc::new(AtomicBool::new(request.settings.system_audio));
        let audio_stop = Arc::new(AtomicBool::new(false));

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

        let flags = RecordFlags {
            path: request.output_path.clone(),
            width: even_rect.width,
            height: even_rect.height,
            bitrate,
            fps,
            crop,
            audio_rx,
            cmd_rx,
            shared: Arc::clone(&shared),
        };

        let settings = Settings::new(
            monitor_item,
            if request.settings.include_cursor {
                CursorCaptureSettings::WithCursor
            } else {
                CursorCaptureSettings::WithoutCursor
            },
            DrawBorderSettings::WithoutBorder,
            SecondaryWindowSettings::Default,
            MinimumUpdateIntervalSettings::Custom(
                Duration::from_millis((1000 / fps).max(1) as u64),
            ),
            DirtyRegionSettings::ReportAndRender,
            ColorFormat::Bgra8,
            flags,
        );

        let control = match RegionHandler::start_free_threaded(settings) {
            Ok(control) => control,
            Err(e) => {
                audio_stop.store(true, Ordering::Relaxed);
                if let Some(join) = audio_join {
                    let _ = join.join();
                }
                return Err(format!("no se pudo iniciar la grabación: {e}"));
            }
        };

        Ok(Self {
            control: Some(control),
            cmd_tx,
            shared,
            paused,
            mic_enabled,
            system_enabled,
            audio_stop,
            audio_join,
            audio_status_rx: status_rx,
            path: request.output_path,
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
        self.control
            .as_ref()
            .is_none_or(|control| control.is_finished())
    }

    pub fn is_paused(&self) -> bool {
        self.paused.load(Ordering::Relaxed)
    }

    pub fn stats(&self) -> RecordingStats {
        self.shared.lock().map(|s| s.clone()).unwrap_or_default()
    }

    /// Último recurso: finaliza el encoder desde este hilo si no llega
    /// ningún frame para procesar el Stop.
    pub fn force_finish(&self) {
        if let Some(control) = &self.control {
            let callback = control.callback();
            let mut handler = callback.lock();
            handler.force_finish();
        }
    }

    /// Detiene audio y captura, y espera a que todo termine de escribir.
    pub fn wait(mut self) -> Result<(), String> {
        self.audio_stop.store(true, Ordering::Relaxed);
        let mut result: Result<(), String> = Ok(());
        if let Some(control) = self.control.take() {
            result = control.stop().map_err(|e| format!("{e}"));
        }
        if let Some(join) = self.audio_join.take() {
            let _ = join.join();
        }
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crop_clips_to_monitor_and_evens_size() {
        let monitor = PhysicalRect::new(-1920, 0, 1920, 1080);
        // La región cruza al primario (x>=0): se recorta al monitor y a pares.
        let rect = PhysicalRect::new(-100, 10, 301, 201);
        let (even, crop) = compute_crop(&rect, &monitor).expect("recorte válido");
        assert_eq!(even, PhysicalRect::new(-100, 10, 100, 200));
        assert_eq!(crop, (1820, 10, 1920, 210));
    }

    #[test]
    fn crop_rejects_tiny_regions() {
        let monitor = PhysicalRect::new(0, 0, 1920, 1080);
        assert!(compute_crop(&PhysicalRect::new(0, 0, 1, 100), &monitor).is_none());
        assert!(compute_crop(&PhysicalRect::new(5000, 0, 100, 100), &monitor).is_none());
    }
}
