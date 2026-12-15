//! RustySnip — clon funcional de la Herramienta Recortes, con identidad propia.
//!
//! Hito 1 (MVP de captura): bandeja, atajo global, overlay con pantalla
//! congelada (rectángulo / forma libre / ventana / pantalla completa),
//! multimonitor con DPI por monitor, portapapeles, guardado automático y
//! ajustes persistentes. Editor, OCR y vídeo quedan como huecos (Hitos 2-4).

pub mod annotations;
pub mod app;
pub mod capture;
pub mod clipboard;
pub mod config;
pub mod editor;
pub mod geometry;
pub mod hotkeys;
pub mod i18n;
pub mod image_ops;
#[cfg(not(windows))]
pub mod ocr_unix;
#[cfg(windows)]
pub mod ocr_windows;
#[cfg(not(windows))]
pub use ocr_unix as ocr;
#[cfg(windows)]
pub use ocr_windows as ocr;
pub mod overlay;
pub mod platform;
pub mod recorder_ui;
pub mod storage;
pub mod tray;
