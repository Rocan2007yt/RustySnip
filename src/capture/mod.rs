//! Capa de captura: fija con `xcap` (todos los sistemas), vídeo de región
//! (`windows-capture` en Windows, ffmpeg+xcap en Unix), audio WASAPI/cpal
//! y exportación GIF (MediaFoundation en Windows, ffmpeg en Unix).

#[cfg(windows)]
pub mod audio;
#[cfg(not(windows))]
pub mod audio_unix;
#[cfg(not(windows))]
pub mod gif_unix;
#[cfg(windows)]
pub mod gif_windows;
pub mod resampler;
pub mod still;
#[cfg(not(windows))]
pub mod video_unix;
#[cfg(windows)]
pub mod video_windows;
pub mod windows;

#[cfg(not(windows))]
pub use gif_unix as gif;
#[cfg(windows)]
pub use gif_windows as gif;
#[cfg(not(windows))]
pub use video_unix as video;
#[cfg(windows)]
pub use video_windows as video;

use std::path::Path;

use image::RgbaImage;

use crate::geometry::MonitorInfo;

pub use still::{XcapStillCapture, capture_all_monitors};
pub use video::{RecordCommand, RecordingSettings, RecordingStats, RegionRecorder, RegionRequest};
pub use windows::{WindowInfo, list_windows, window_at};

#[derive(Debug, thiserror::Error)]
pub enum CaptureError {
    #[error("no se pudo capturar la pantalla: {0}")]
    Backend(String),
    #[error("no se encontró ningún monitor")]
    NoMonitors,
}

/// Una captura congelada de un monitor (imagen = píxeles físicos del monitor).
#[derive(Debug, Clone)]
pub struct MonitorCapture {
    pub info: MonitorInfo,
    pub image: RgbaImage,
}

/// Backend de vídeo: ver `video::RegionRecorder`.
pub trait VideoCaptureBackend: Send {
    fn is_available(&self) -> bool {
        true
    }
}

/// Tamaño de presentación (tkhd) del primer track de vídeo del MP4:
/// lo visible, sin el relleno por macroblocks del tamaño codificado.
pub(crate) fn display_size_from_mp4(path: &Path) -> Option<(u32, u32)> {
    use std::fs::File;
    use std::io::{Read, Seek, SeekFrom};

    fn read_box_header(file: &mut File, start: u64, end: u64) -> Option<(String, u64, u64)> {
        if start.checked_add(8)? > end {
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
        let box_end = start.checked_add(size)?;
        let content = start.checked_add(header)?;
        if box_end > end || content > box_end {
            return None;
        }
        Some((typ, content, box_end))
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

#[cfg(test)]
mod recording_audio_tests {
    #[cfg(windows)]
    use super::audio::spawn_mixer;
    #[cfg(not(windows))]
    use super::audio_unix::spawn_mixer;
    use super::resampler::{AudioKind, CHUNK_FRAMES};
    use std::sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    };
    use std::time::Duration;

    #[test]
    fn disabled_sources_emit_silence_without_opening_devices() {
        let (tx, rx) = mpsc::channel();
        let (status_tx, status_rx) = mpsc::channel();
        let stop = Arc::new(AtomicBool::new(false));
        let paused = Arc::new(AtomicBool::new(false));
        let mic = Arc::new(AtomicBool::new(false));
        let system = Arc::new(AtomicBool::new(false));
        let thread = spawn_mixer(
            &[AudioKind::Microphone, AudioKind::SystemOutput],
            tx,
            status_tx,
            stop.clone(),
            paused,
            mic,
            system,
        );
        let chunk = rx.recv_timeout(Duration::from_secs(3));
        stop.store(true, Ordering::Relaxed);
        thread.join().unwrap();
        let chunk = chunk.expect("silence even before an audio source is enabled");
        assert_eq!(chunk.samples.len(), CHUNK_FRAMES * 4);
        assert!(chunk.samples.iter().all(|sample| *sample == 0));
        assert!(
            status_rx.try_recv().is_err(),
            "disabled devices must not be opened"
        );
    }
}

#[cfg(test)]
mod mp4_parser_tests {
    use super::display_size_from_mp4;
    #[test]
    fn extended_box_size_cannot_overflow() {
        let path =
            std::env::temp_dir().join(format!("rustysnip-box-{}-invalid.mp4", std::process::id()));
        let mut bytes = vec![
            0, 0, 0, 8, b'f', b't', b'y', b'p', 0, 0, 0, 1, b'm', b'o', b'o', b'v',
        ];
        bytes.extend_from_slice(&u64::MAX.to_be_bytes());
        std::fs::write(&path, bytes).unwrap();
        assert_eq!(display_size_from_mp4(&path), None);
        let _ = std::fs::remove_file(path);
    }
}
