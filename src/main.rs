//! Arranque: instancia única → logging local → `eframe`.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use rustysnip::config::Config;
use rustysnip::platform::{self, InstanceState};

fn main() {
    match platform::acquire_single_instance() {
        Ok(InstanceState::First(_guard)) => {
            // `_guard` mantiene vivo el mutex hasta el final de main().
            run_app();
        }
        Ok(InstanceState::AlreadyRunning) => {
            // La especificación pide "activar la existente"; con el mutex
            // garantizamos que nunca haya dos copias. El aviso nativo evita
            // abrir una segunda bandeja en silencio.
            platform::show_message(
                "RustySnip ya está en ejecución.\nBúscalo en la bandeja del sistema (flecha ^ junto al reloj).",
                "RustySnip",
            );
        }
        Err(error) => {
            eprintln!("RustySnip: no se pudo comprobar la instancia única: {error}");
            run_app();
        }
    }
}

fn run_app() {
    init_logging();
    match rustysnip::app::run() {
        Ok(()) => tracing::info!("RustySnip terminado correctamente"),
        Err(error) => {
            tracing::error!("la aplicación terminó con error: {error}");
            platform::show_message(
                &format!("RustySnip no pudo iniciarse:\n{error}"),
                "RustySnip",
            );
        }
    }
}

/// Log local con rotación diaria en `%APPDATA%\RustySnip\logs\`.
/// Sin telemetría ni envío a internet; sin contenido de capturas.
fn init_logging() {
    let log_dir = Config::config_dir().join("logs");
    if std::fs::create_dir_all(&log_dir).is_err() {
        return;
    }
    let appender = tracing_appender::rolling::daily(log_dir, "rustysnip.log");
    let (writer, guard) = tracing_appender::non_blocking(appender);
    // El guard debe vivir todo el programa para vaciar el buffer al salir.
    Box::leak(Box::new(guard));
    // Solo nuestro crate en INFO; el resto (drivers wgpu/glutin…) en WARN,
    // para que el log sea legible. RUST_LOG puede sobrescribirlo si se define.
    let filter = tracing_subscriber::EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("rustysnip=info,warn"));
    let _ = tracing_subscriber::fmt()
        .with_writer(writer)
        .with_ansi(false)
        .with_env_filter(filter)
        .try_init();
}
