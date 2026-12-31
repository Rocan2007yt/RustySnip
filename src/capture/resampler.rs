//! Remuestreo lineal compartido (Windows WASAPI y Unix cpal) a 48 kHz
//! estéreo, con estado entre chunks de 10 ms.

use std::collections::VecDeque;

pub const OUTPUT_RATE: u32 = 48_000;
pub const CHUNK_FRAMES: usize = 480; // 10 ms a 48 kHz

/// Fuente de audio a capturar (micrófono o salida del sistema en loopback).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AudioKind {
    Microphone,
    SystemOutput,
}

/// Chunk de audio mezclado listo para el encoder (i16 LE estéreo 48 kHz).
#[derive(Clone, Debug)]
pub struct AudioChunk {
    pub captured_at: std::time::Instant,
    pub samples: Vec<u8>,
}

/// Remuestreador lineal con fase persistente entre llamadas.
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

    pub fn chunk_ready(&self) -> bool {
        let ratio = self.in_rate as f64 / OUTPUT_RATE as f64;
        let required = (CHUNK_FRAMES as f64 * ratio).ceil() as usize + 2;
        self.queue.len() >= required
    }

    /// Saca exactamente 480 frames (10 ms) si hay suficientes de entrada.
    pub fn pop_chunk(&mut self) -> Option<Vec<[f32; 2]>> {
        let ratio = self.in_rate as f64 / OUTPUT_RATE as f64;
        if !self.chunk_ready() {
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
}
