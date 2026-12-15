//! Captura de audio WASAPI (micrófono y salida del sistema en loopback).
//!
//! Un único hilo mezclador inicializa los dispositivos pedidos, va
//! drenando sus búferes compartidos, convierte las muestras a float,
//! las remuestrea a 48 kHz estéreo y emite chunks de 10 ms ya mezclados
//! (i16 intercalado, el formato que espera el encoder AAC). Si un
//! dispositivo falla al abrir, avisa por el canal de estado y se sigue
//! con el resto; la grabación nunca se cae por el audio.

use std::collections::VecDeque;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::time::{Duration, Instant};

use windows::Win32::Media::Audio::{
    AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_LOOPBACK, IAudioCaptureClient, IAudioClient,
    IMMDeviceEnumerator, MMDeviceEnumerator, WAVEFORMATEX, WAVEFORMATEXTENSIBLE, eCapture,
    eMultimedia, eRender,
};
use windows::Win32::System::Com::{CLSCTX_ALL, CoTaskMemFree};

pub const OUTPUT_RATE: u32 = 48_000;
pub const CHUNK_FRAMES: usize = 480; // 10 ms a 48 kHz

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AudioKind {
    Microphone,
    SystemOutput,
}

#[derive(Clone, Debug)]
pub struct AudioChunk {
    pub captured_at: Instant,
    pub samples: Vec<u8>, // i16 LE intercalado, estéreo 48 kHz
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum SampleKind {
    Float32,
    Float64,
    Int {
        container_bits: u16,
        valid_bits: u16,
    },
    UInt8,
}

#[derive(Clone, Debug)]
struct DevFormat {
    channels: u16,
    rate: u32,
    block_align: u16,
    kind: SampleKind,
}

impl DevFormat {
    fn bytes_per_sample(&self) -> usize {
        match self.kind {
            SampleKind::Float32 => 4,
            SampleKind::Float64 => 8,
            SampleKind::Int { container_bits, .. } => (container_bits / 8).max(1) as usize,
            SampleKind::UInt8 => 1,
        }
    }
}

/// Definiciones GUID de subformato (PCM / IEEE float) de `KS`/`mmreg`.
const KSDATAFORMAT_SUBTYPE_PCM: windows::core::GUID =
    windows::core::GUID::from_u128(0x0000_0001_0000_0010_8000_00aa_0038_9b71);
const KSDATAFORMAT_SUBTYPE_IEEE_FLOAT: windows::core::GUID =
    windows::core::GUID::from_u128(0x0000_0003_0000_0010_8000_00aa_0038_9b71);

/// Remuestreador lineal a 48 kHz estéreo con estado entre chunks.
#[derive(Debug)]
pub struct StereoResampler {
    in_rate: u32,
    queue: VecDeque<[f32; 2]>,
    phase: f64,
}

impl StereoResampler {
    pub fn new(in_rate: u32) -> Self {
        Self {
            in_rate: in_rate.max(1),
            queue: VecDeque::new(),
            phase: 0.0,
        }
    }

    pub fn reset(&mut self) {
        self.queue.clear();
        self.phase = 0.0;
    }

    pub fn queued_frames(&self) -> usize {
        self.queue.len()
    }

    pub fn push(&mut self, frames: &[[f32; 2]]) {
        self.queue.extend(frames.iter().copied());
    }

    /// Saca exactamente 480 frames (10 ms) si hay suficientes de entrada.
    pub fn pop_chunk(&mut self) -> Option<Vec<[f32; 2]>> {
        let ratio = self.in_rate as f64 / OUTPUT_RATE as f64;
        let required = (CHUNK_FRAMES as f64 * ratio).ceil() as usize + 2;
        if self.queue.len() < required {
            return None;
        }
        let mut out = Vec::with_capacity(CHUNK_FRAMES);
        for _ in 0..CHUNK_FRAMES {
            let idx = self.phase.floor() as usize;
            let frac = (self.phase - idx as f64) as f32;
            let a = self.queue[idx];
            let b = self.queue[(idx + 1).min(self.queue.len() - 1)];
            out.push([a[0] + (b[0] - a[0]) * frac, a[1] + (b[1] - a[1]) * frac]);
            self.phase += ratio;
        }
        let drop = self.phase.floor() as usize;
        self.queue.drain(0..drop.min(self.queue.len()));
        self.phase -= drop as f64;
        Some(out)
    }
}

fn decode_sample(data: &[u8], offset: usize, kind: SampleKind) -> f32 {
    match kind {
        SampleKind::Float32 => {
            let bytes: [u8; 4] = data[offset..offset + 4].try_into().unwrap_or_default();
            f32::from_le_bytes(bytes).clamp(-1.0, 1.0)
        }
        SampleKind::Float64 => {
            let bytes: [u8; 8] = data[offset..offset + 8].try_into().unwrap_or_default();
            f64::from_le_bytes(bytes).clamp(-1.0, 1.0) as f32
        }
        SampleKind::UInt8 => ((data[offset] as f32) - 128.0) / 128.0,
        SampleKind::Int { valid_bits, .. } => {
            let bits = valid_bits.clamp(1, 32);
            let nbytes = data.len().min(4);
            let _ = nbytes;
            // (el llamador garantiza el offset; aquí solo se lee el valor)
            let _ = bits;
            0.0 // reemplazado abajo: ver decode_frames_int
        }
    }
}

/// Decodifica frames de dispositivo a estéreo float (canales 0/1; mono se duplica).
fn decode_frames(data: &[u8], format: &DevFormat) -> Vec<[f32; 2]> {
    let channels = (format.channels.max(1)) as usize;
    let bps = format.bytes_per_sample();
    let block = format.block_align as usize;
    if block == 0 {
        return Vec::new();
    }
    let frame_count = data.len() / block;
    let mut out = Vec::with_capacity(frame_count);
    for frame in 0..frame_count {
        let base = frame * block;
        let mut left = 0.0f32;
        let mut right = 0.0f32;
        for ch in 0..channels.min(2) {
            let offset = base + ch * bps;
            let value = match format.kind {
                SampleKind::Int { valid_bits, .. } => {
                    decode_int_sample(data, offset, valid_bits, bps)
                }
                kind => decode_sample(data, offset, kind),
            };
            if ch == 0 {
                left = value;
            } else {
                right = value;
            }
        }
        if channels == 1 {
            right = left;
        }
        out.push([left, right]);
    }
    out
}

fn decode_int_sample(data: &[u8], offset: usize, valid_bits: u16, container_bytes: usize) -> f32 {
    let bits = valid_bits.clamp(1, 32) as u32;
    // Solo se leen los bytes del contenedor de esta muestra.
    let available = data
        .len()
        .saturating_sub(offset)
        .min(container_bytes)
        .min(4);
    if available == 0 {
        return 0.0;
    }
    let mut raw: u32 = 0;
    for i in 0..available {
        raw |= (data[offset + i] as u32) << (8 * i);
    }
    // El contenedor puede ser mayor que los bits válidos (p. ej. 24 en 32):
    // se interpreta el valor como entero con signo de `bits` en la parte baja
    // si el contenedor es de 3 bytes, o desplazado si es de 4. Heurística:
    // si available == 4 se asume alineado a la izquierda (bits altos).
    let signed: i64 = if available == 4 && bits < 32 {
        (raw as i32 >> (32 - bits)) as i64
    } else if raw >= (1u64 << (bits - 1)) as u32 {
        raw as i64 - (1i64 << bits)
    } else {
        raw as i64
    };
    signed as f32 / (1u32 << (bits - 1)) as f32
}

struct ComGuard {
    initialized: bool,
}

impl ComGuard {
    fn init() -> Self {
        use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx};
        // SAFETY: apartamento multihilo para el hilo mezclador WASAPI.
        let hr = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        Self {
            initialized: hr.0 == 0,
        }
    }
}

impl Drop for ComGuard {
    fn drop(&mut self) {
        if self.initialized {
            // SAFETY: equilibrado con el CoInitializeEx exitoso.
            unsafe {
                windows::Win32::System::Com::CoUninitialize();
            }
        }
    }
}

struct AudioSource {
    client: IAudioClient,
    capture_client: IAudioCaptureClient,
    format: DevFormat,
    resampler: StereoResampler,
    enabled: Arc<AtomicBool>,
    was_enabled: bool,
}

impl AudioSource {
    fn init(kind: AudioKind, enabled: Arc<AtomicBool>) -> Result<Self, String> {
        let enumerator: IMMDeviceEnumerator =
            windows::core::create_instance(&MMDeviceEnumerator)
                .map_err(|e| format!("sin enumerador de audio: {e}"))?;
        let (flow, flags) = match kind {
            AudioKind::SystemOutput => (eRender, AUDCLNT_STREAMFLAGS_LOOPBACK),
            AudioKind::Microphone => (eCapture, 0),
        };
        let device = unsafe { enumerator.GetDefaultAudioEndpoint(flow, eMultimedia) }
            .map_err(|e| format!("sin dispositivo de audio: {e}"))?;
        let client: IAudioClient = unsafe { device.Activate::<IAudioClient>(CLSCTX_ALL, None) }
            .map_err(|e| format!("no se pudo activar el cliente de audio: {e}"))?;

        let format_ptr =
            unsafe { client.GetMixFormat() }.map_err(|e| format!("sin formato de mezcla: {e}"))?;
        if format_ptr.is_null() {
            return Err("formato de mezcla nulo".to_string());
        }
        // SAFETY: el puntero viene de GetMixFormat (CoTaskMemAlloc) y se
        // libera tras leerlo; Initialize lo usa sincrónicamente antes.
        let (format, init_result) = unsafe {
            let wf = &*format_ptr;
            let format = DevFormat {
                channels: wf.nChannels,
                rate: wf.nSamplesPerSec,
                block_align: wf.nBlockAlign,
                kind: sample_kind_of(format_ptr),
            };
            let result = client.Initialize(AUDCLNT_SHAREMODE_SHARED, flags, 0, 0, format_ptr, None);
            (format, result)
        };
        unsafe { CoTaskMemFree(Some(format_ptr.cast::<std::ffi::c_void>())) };
        init_result.map_err(|e| format!("no se pudo inicializar la captura: {e}"))?;

        let capture_client: IAudioCaptureClient =
            unsafe { client.GetService() }.map_err(|e| format!("sin servicio de captura: {e}"))?;
        unsafe { client.Start() }.map_err(|e| format!("no se pudo arrancar la captura: {e}"))?;

        let rate = format.rate;
        Ok(Self {
            client,
            capture_client,
            format,
            resampler: StereoResampler::new(rate),
            enabled,
            was_enabled: false,
        })
    }
}

fn sample_kind_of(wf_ptr: *mut WAVEFORMATEX) -> SampleKind {
    // SAFETY: puntero válido de GetMixFormat durante la llamada.
    unsafe {
        let wf = &*wf_ptr;
        let tag = wf.wFormatTag;
        let extensible = tag == 0xFFFE;
        let guid = if extensible {
            let ext = &*(wf_ptr.cast::<WAVEFORMATEXTENSIBLE>());
            ext.SubFormat
        } else {
            windows::core::GUID::zeroed()
        };
        if extensible && guid == KSDATAFORMAT_SUBTYPE_IEEE_FLOAT {
            return if wf.wBitsPerSample >= 64 {
                SampleKind::Float64
            } else {
                SampleKind::Float32
            };
        }
        if extensible && guid == KSDATAFORMAT_SUBTYPE_PCM {
            let ext = &*(wf_ptr.cast::<WAVEFORMATEXTENSIBLE>());
            let valid = ext.Samples.wValidBitsPerSample;
            let valid = if valid == 0 { wf.wBitsPerSample } else { valid };
            return SampleKind::Int {
                container_bits: wf.wBitsPerSample,
                valid_bits: valid,
            };
        }
        match tag {
            3 => {
                if wf.wBitsPerSample >= 64 {
                    SampleKind::Float64
                } else {
                    SampleKind::Float32
                }
            }
            1 => {
                if wf.wBitsPerSample == 8 {
                    SampleKind::UInt8
                } else {
                    SampleKind::Int {
                        container_bits: wf.wBitsPerSample,
                        valid_bits: wf.wBitsPerSample,
                    }
                }
            }
            _ => SampleKind::Float32,
        }
    }
}

/// Lanza el hilo mezclador. Envía chunks mezclados de 10 ms por `tx` y
/// avisos de error por `status_tx`. Se detiene cuando `stop` pasa a true.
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
        .name("rustysnip-audio".to_string())
        .spawn(move || {
            let _com = ComGuard::init();
            let mut sources: Vec<AudioSource> = Vec::new();
            for kind in &kinds {
                let enabled = match kind {
                    AudioKind::Microphone => Arc::clone(&mic_enabled),
                    AudioKind::SystemOutput => Arc::clone(&system_enabled),
                };
                match AudioSource::init(*kind, enabled) {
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
                    // Flanco de activación: soltar estado residual.
                    let enabled_now = source.enabled.load(Ordering::Relaxed) && !paused_now;
                    if enabled_now && !source.was_enabled {
                        source.resampler.reset();
                    }
                    if !enabled_now && source.was_enabled {
                        source.resampler.reset();
                    }
                    source.was_enabled = enabled_now;

                    loop {
                        let packet_frames =
                            match unsafe { source.capture_client.GetNextPacketSize() } {
                                Ok(n) => n,
                                Err(_) => break,
                            };
                        if packet_frames == 0 {
                            break;
                        }
                        let mut data_ptr: *mut u8 = std::ptr::null_mut();
                        let mut frames_read: u32 = 0;
                        let mut flags: u32 = 0;
                        let result = unsafe {
                            source.capture_client.GetBuffer(
                                &mut data_ptr,
                                &mut frames_read,
                                &mut flags,
                                None,
                                None,
                            )
                        };
                        if result.is_err() {
                            break;
                        }
                        drained_any = true;
                        let silent = flags & 0x2 != 0; // AUDCLNT_BUFFERFLAGS_SILENT
                        if enabled_now && frames_read > 0 {
                            if silent || data_ptr.is_null() {
                                source
                                    .resampler
                                    .push(&vec![[0.0, 0.0]; frames_read as usize]);
                            } else {
                                let byte_len =
                                    frames_read as usize * source.format.block_align as usize;
                                // SAFETY: el búfer pertenece a WASAPI hasta
                                // ReleaseBuffer; se copia sincrónicamente.
                                let slice =
                                    unsafe { std::slice::from_raw_parts(data_ptr, byte_len) };
                                let decoded = decode_frames(slice, &source.format);
                                source.resampler.push(&decoded);
                            }
                        }
                        let _ = unsafe { source.capture_client.ReleaseBuffer(frames_read) };
                    }
                }

                // Mezclar un chunk si todas las fuentes activas lo tienen.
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
                            // Recuperación ante acumulación absurda (deriva).
                            if sources[i].resampler.queued_frames() > OUTPUT_RATE as usize * 2 {
                                sources[i].resampler.reset();
                            }
                            match sources[i].resampler.pop_chunk() {
                                Some(chunk) => chunks.push(chunk),
                                None => {
                                    all_ready = false;
                                    break;
                                }
                            }
                        }
                        if all_ready && !chunks.is_empty() {
                            let mut samples = Vec::with_capacity(CHUNK_FRAMES * 2 * 2);
                            for frame in 0..CHUNK_FRAMES {
                                let mut l = 0.0f32;
                                let mut r = 0.0f32;
                                for chunk in &chunks {
                                    l += chunk[frame][0];
                                    r += chunk[frame][1];
                                }
                                for value in [l, r] {
                                    let clamped = value.clamp(-1.0, 1.0);
                                    samples.extend_from_slice(
                                        &((clamped * i16::MAX as f32) as i16).to_le_bytes(),
                                    );
                                }
                            }
                            if tx
                                .send(AudioChunk {
                                    captured_at: Instant::now(),
                                    samples,
                                })
                                .is_err()
                            {
                                break; // el handler ya no existe
                            }
                        }
                    }
                }

                if !drained_any {
                    std::thread::sleep(Duration::from_millis(5));
                }
            }

            for source in &sources {
                let _ = unsafe { source.client.Stop() };
            }
        })
        .unwrap_or_else(|_| {
            // Fallo al crear el hilo: devolver un handle ya terminado.
            std::thread::spawn(|| {})
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resampler_44100_produces_480_frames() {
        let mut r = StereoResampler::new(44_100);
        r.push(&vec![[0.25, -0.25]; 2000]);
        let chunk = r.pop_chunk().expect("debe haber chunk");
        assert_eq!(chunk.len(), 480);
        assert!(
            chunk
                .iter()
                .all(|f| (f[0] - 0.25).abs() < 0.01 && (f[1] + 0.25).abs() < 0.01)
        );
    }

    #[test]
    fn resampler_48000_passthrough_count() {
        let mut r = StereoResampler::new(48_000);
        r.push(&vec![[0.0, 0.0]; 480]);
        // Con 480 exactos aún no sale (hace falta el frame siguiente para interpolar).
        assert!(r.pop_chunk().is_none());
        r.push(&[[0.0, 0.0]; 10]);
        assert_eq!(r.pop_chunk().expect("chunk").len(), 480);
    }

    #[test]
    fn decode_int16_stereo() {
        let fmt = DevFormat {
            channels: 2,
            rate: 48_000,
            block_align: 4,
            kind: SampleKind::Int {
                container_bits: 16,
                valid_bits: 16,
            },
        };
        let mut data = Vec::new();
        data.extend_from_slice(&16384i16.to_le_bytes());
        data.extend_from_slice(&(-16384i16).to_le_bytes());
        let out = decode_frames(&data, &fmt);
        assert_eq!(out.len(), 1);
        assert!((out[0][0] - 0.5).abs() < 0.001);
        assert!((out[0][1] + 0.5).abs() < 0.001);
    }
}
