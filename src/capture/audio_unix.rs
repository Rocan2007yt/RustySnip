//! Captura de audio Unix con `cpal` (micrófono en macOS/Linux; audio del
//! sistema vía fuente monitor de PulseAudio/PipeWire en Linux; en macOS el
//! loopback no está disponible por API pública y se avisa sin romper nada).
//! Misma salida que el mezclador WASAPI de Windows: chunks i16 estéreo
//! 48 kHz de 10 ms, con pausa/activación en caliente.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, mpsc::Sender};
use std::time::{Duration, Instant};

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{FromSample, Sample, SampleFormat, SizedSample};

use super::resampler::{AudioChunk, AudioKind, CHUNK_FRAMES, OUTPUT_RATE, StereoResampler};

struct UnixSource {
    kind: AudioKind,
    // El stream debe vivir mientras se lee de su búfer.
    #[allow(dead_code)]
    stream: cpal::Stream,
    buffer: Arc<Mutex<VecDeque<f32>>>,
    channels: usize,
    resampler: StereoResampler,
    enabled: Arc<AtomicBool>,
    was_enabled: bool,
}

fn build_stream<T>(
    device: &cpal::Device,
    config: cpal::StreamConfig,
    buffer: Arc<Mutex<VecDeque<f32>>>,
) -> Result<cpal::Stream, String>
where
    T: SizedSample + Send + 'static,
    f32: FromSample<T>,
{
    let err_fn = move |e: cpal::Error| {
        tracing::warn!("error de audio cpal: {e}");
    };
    device
        .build_input_stream(
            config,
            move |data: &[T], _: &cpal::InputCallbackInfo| {
                if let Ok(mut queue) = buffer.lock() {
                    // NOTA: FromSample<f32> convierte cualquier muestra a f32 [-1,1].
                    queue.extend(data.iter().map(|s| f32::from_sample(*s)));
                }
            },
            err_fn,
            None,
        )
        .map_err(|e| format!("no se pudo abrir el stream de audio: {e}"))
}

fn open_source(
    host: &cpal::Host,
    kind: AudioKind,
    enabled: Arc<AtomicBool>,
) -> Result<UnixSource, String> {
    let device = match kind {
        AudioKind::Microphone => host
            .default_input_device()
            .ok_or_else(|| "sin dispositivo de entrada (micrófono)".to_string())?,
        AudioKind::SystemOutput => {
            #[cfg(target_os = "linux")]
            {
                let devices = host
                    .input_devices()
                    .map_err(|e| format!("sin dispositivos de entrada: {e}"))?;
                devices
                    .filter_map(|d| {
                        let name = d
                            .description()
                            .map(|desc| desc.name().to_ascii_lowercase())
                            .unwrap_or_default();
                        if name.contains("monitor") {
                            Some(d)
                        } else {
                            None
                        }
                    })
                    .next()
                    .ok_or_else(|| {
                        "sin fuente monitor de PulseAudio/PipeWire para el audio del sistema"
                            .to_string()
                    })?
            }
            #[cfg(not(target_os = "linux"))]
            {
                return Err(
                    "el audio del sistema no está disponible en macOS por API pública".to_string(),
                );
            }
        }
    };

    let supported = device
        .default_input_config()
        .map_err(|e| format!("sin configuración de entrada: {e}"))?;
    let channels = supported.channels() as usize;
    let rate = supported.sample_rate();
    let config = supported.config();
    let buffer: Arc<Mutex<VecDeque<f32>>> = Arc::new(Mutex::new(VecDeque::new()));
    let stream = match supported.sample_format() {
        SampleFormat::F32 => build_stream::<f32>(&device, config, Arc::clone(&buffer))?,
        SampleFormat::F64 => build_stream::<f64>(&device, config, Arc::clone(&buffer))?,
        SampleFormat::I8 => build_stream::<i8>(&device, config, Arc::clone(&buffer))?,
        SampleFormat::I16 => build_stream::<i16>(&device, config, Arc::clone(&buffer))?,
        SampleFormat::I32 => build_stream::<i32>(&device, config, Arc::clone(&buffer))?,
        SampleFormat::I64 => build_stream::<i64>(&device, config, Arc::clone(&buffer))?,
        SampleFormat::U8 => build_stream::<u8>(&device, config, Arc::clone(&buffer))?,
        SampleFormat::U16 => build_stream::<u16>(&device, config, Arc::clone(&buffer))?,
        SampleFormat::U32 => build_stream::<u32>(&device, config, Arc::clone(&buffer))?,
        SampleFormat::U64 => build_stream::<u64>(&device, config, Arc::clone(&buffer))?,
        other => return Err(format!("formato de audio no soportado: {other:?}")),
    };
    stream
        .play()
        .map_err(|e| format!("no se pudo arrancar el audio: {e}"))?;

    Ok(UnixSource {
        kind,
        stream,
        buffer,
        channels: channels.max(1),
        resampler: StereoResampler::new(rate),
        enabled,
        was_enabled: false,
    })
}

/// Lanza el hilo mezclador Unix (misma firma que el de WASAPI).
pub fn spawn_mixer(
    kinds: &[AudioKind],
    tx: Sender<AudioChunk>,
    status_tx: Sender<String>,
    stop: Arc<AtomicBool>,
    paused: Arc<AtomicBool>,
    mic_enabled: Arc<AtomicBool>,
    system_enabled: Arc<AtomicBool>,
) -> std::thread::JoinHandle<()> {
    let kinds = kinds.to_vec();
    std::thread::Builder::new()
        .name("rustysnip-audio-unix".to_string())
        .spawn(move || {
            let host = cpal::default_host();
            let mut sources: Vec<UnixSource> = Vec::new();
            for kind in &kinds {
                let enabled = match kind {
                    AudioKind::Microphone => Arc::clone(&mic_enabled),
                    AudioKind::SystemOutput => Arc::clone(&system_enabled),
                };
                match open_source(&host, *kind, enabled) {
                    Ok(source) => sources.push(source),
                    Err(e) => {
                        let label = match kind {
                            AudioKind::Microphone => "micrófono",
                            AudioKind::SystemOutput => "audio del sistema",
                        };
                        let _ = status_tx.send(format!("{label}: {e}"));
                    }
                }
            }
            if sources.is_empty() {
                return;
            }

            while !stop.load(Ordering::Relaxed) {
                let paused_now = paused.load(Ordering::Relaxed);
                let mut drained_any = false;

                for source in sources.iter_mut() {
                    let enabled_now = source.enabled.load(Ordering::Relaxed) && !paused_now;
                    if enabled_now != source.was_enabled {
                        source.resampler.reset();
                        source.was_enabled = enabled_now;
                    }
                    let mut samples: Vec<f32> = Vec::new();
                    if let Ok(mut queue) = source.buffer.lock() {
                        samples.extend(queue.drain(..));
                    }
                    if !samples.is_empty() {
                        drained_any = true;
                    }
                    if enabled_now && !samples.is_empty() {
                        let frames: Vec<[f32; 2]> = samples
                            .chunks_exact(source.channels.max(1))
                            .map(|chunk| {
                                if chunk.len() >= 2 {
                                    [chunk[0], chunk[1]]
                                } else {
                                    [chunk[0], chunk[0]]
                                }
                            })
                            .collect();
                        source.resampler.push(&frames);
                    }
                    let _ = source.kind;
                }

                if !paused_now {
                    let active: Vec<usize> = sources
                        .iter()
                        .enumerate()
                        .filter(|(_, s)| s.enabled.load(Ordering::Relaxed))
                        .map(|(i, _)| i)
                        .collect();
                    if !active.is_empty() {
                        let mut chunks: Vec<Vec<[f32; 2]>> = Vec::new();
                        let mut all_ready = true;
                        for &i in &active {
                            if sources[i].resampler.queued_frames() > OUTPUT_RATE as usize * 2 {
                                sources[i].resampler.reset();
                            }
                        }
                        if !active.iter().all(|&i| sources[i].resampler.chunk_ready()) {
                            std::thread::sleep(Duration::from_millis(5));
                            continue;
                        }
                        for &i in &active {
                            match sources[i].resampler.pop_chunk() {
                                Some(chunk) => chunks.push(chunk),
                                None => {
                                    all_ready = false;
                                    break;
                                }
                            }
                        }
                        if all_ready && !chunks.is_empty() {
                            let mut out = Vec::with_capacity(CHUNK_FRAMES * 2 * 2);
                            for frame in 0..CHUNK_FRAMES {
                                let mut l = 0.0f32;
                                let mut r = 0.0f32;
                                for chunk in &chunks {
                                    l += chunk[frame][0];
                                    r += chunk[frame][1];
                                }
                                for value in [l, r] {
                                    let clamped = value.clamp(-1.0, 1.0);
                                    out.extend_from_slice(
                                        &((clamped * i16::MAX as f32) as i16).to_le_bytes(),
                                    );
                                }
                            }
                            if tx
                                .send(AudioChunk {
                                    captured_at: Instant::now(),
                                    samples: out,
                                })
                                .is_err()
                            {
                                break;
                            }
                        }
                    }
                }

                if !drained_any {
                    std::thread::sleep(Duration::from_millis(5));
                }
            }
        })
        .unwrap_or_else(|_| std::thread::spawn(|| {}))
}
