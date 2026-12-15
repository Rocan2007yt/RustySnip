//! El guardado automático nunca sobrescribe (spec §4.8).

use rustysnip::storage::{
    DateTimeParts, RecentEntry, RecentHistoryFile, save_png, unique_png_path,
};

fn parts() -> DateTimeParts {
    DateTimeParts {
        year: 2026,
        month: 12,
        day: 15,
        hour: 13,
        minute: 51,
        second: 7,
    }
}

fn temp_dir(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("rustysnip-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("crear dir temporal");
    dir
}

#[test]
fn unique_path_avoids_existing_files() {
    let dir = temp_dir("unique");
    let first = unique_png_path(&dir, parts());
    assert!(first.ends_with("RustySnip_2026-12-15_13-51-07.png"));
    std::fs::write(&first, b"x").expect("crear ocupante");
    let second = unique_png_path(&dir, parts());
    assert!(second.ends_with("RustySnip_2026-12-15_13-51-07_2.png"));
    std::fs::write(&second, b"y").expect("crear ocupante 2");
    let third = unique_png_path(&dir, parts());
    assert!(third.ends_with("RustySnip_2026-12-15_13-51-07_3.png"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn save_png_never_overwrites() {
    let dir = temp_dir("save");
    let image = image::DynamicImage::ImageRgba8(image::RgbaImage::from_pixel(
        3,
        3,
        image::Rgba([1, 2, 3, 255]),
    ));
    let first = save_png(&image, &dir, parts()).expect("primer guardado");
    let second = save_png(&image, &dir, parts()).expect("segundo guardado");
    assert_ne!(first, second);
    assert!(first.exists() && second.exists());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn history_caps_at_50_and_keeps_newest() {
    let mut history = RecentHistoryFile::default();
    for i in 0..55 {
        history.push(RecentEntry {
            timestamp: format!("entry-{i}"),
            path: format!("C:\\tmp\\snap-{i}.png"),
            width: 800,
            height: 600,
        });
    }
    assert_eq!(history.entries.len(), 50);
    assert_eq!(
        history.entries.first().expect("hay entradas").timestamp,
        "entry-5"
    );
    assert_eq!(
        history.entries.last().expect("hay entradas").timestamp,
        "entry-54"
    );
}

#[test]
fn history_toml_roundtrip() {
    let mut history = RecentHistoryFile::default();
    history.push(RecentEntry {
        timestamp: "2026-12-15 13:51:07".to_string(),
        path: "C:\\Users\\x\\Pictures\\Capturas de pantalla\\RustySnip_2026-12-15_13-51-07.png"
            .to_string(),
        width: 1920,
        height: 1080,
    });
    let text = toml::to_string_pretty(&history).expect("serializar historial");
    let back: RecentHistoryFile = toml::from_str(&text).expect("deserializar historial");
    assert_eq!(back, history);
}
