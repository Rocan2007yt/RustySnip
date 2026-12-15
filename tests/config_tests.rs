//! Defaults, saneamiento y round-trip TOML de la configuración.

use rustysnip::config::{Config, DEFAULT_CAPTURE_HOTKEY};
use rustysnip::hotkeys::parse_hotkey;

#[test]
fn defaults_match_spec() {
    let cfg = Config::default();
    assert_eq!(cfg.hotkeys.capture_image, DEFAULT_CAPTURE_HOTKEY);
    assert_eq!(cfg.capture.delay_seconds, 0);
    assert!(cfg.capture.copy_to_clipboard);
    assert!(cfg.capture.auto_save);
    assert!(
        cfg.capture.open_editor,
        "el editor se abre por defecto (Hito 2)"
    );
    assert_eq!(cfg.capture.default_mode, "rectangle");
    assert_eq!(cfg.ui.language, "es");
}

#[test]
fn normalize_clamps_and_repairs() {
    let mut cfg = Config::default();
    cfg.capture.delay_seconds = 9;
    cfg.capture.default_mode = "inventado".to_string();
    cfg.capture.fullscreen_scope = "todo".to_string();
    cfg.ui.language = "fr".to_string();
    cfg.hotkeys.capture_image = "esto no vale".to_string();
    cfg.normalize();
    assert_eq!(cfg.capture.delay_seconds, 5);
    assert_eq!(cfg.capture.default_mode, "rectangle");
    assert_eq!(cfg.capture.fullscreen_scope, "current_monitor");
    assert_eq!(cfg.ui.language, "es");
    assert_eq!(cfg.hotkeys.capture_image, DEFAULT_CAPTURE_HOTKEY);
}

#[test]
fn toml_roundtrip_preserves_values() {
    let mut cfg = Config::default();
    cfg.capture.delay_seconds = 3;
    cfg.capture.copy_to_clipboard = false;
    cfg.storage.image_dir = Some("D:\\Capturas".to_string());
    cfg.ui.language = "en".to_string();
    let text = toml::to_string_pretty(&cfg).expect("serializar");
    let back: Config = toml::from_str(&text).expect("deserializar");
    assert_eq!(back, cfg);
}

#[test]
fn hotkey_parser_accepts_common_forms() {
    let parsed = parse_hotkey("Ctrl+Shift+S").expect("Ctrl+Shift+S");
    assert!(
        parsed
            .mods
            .contains(global_hotkey::hotkey::Modifiers::CONTROL)
    );
    assert!(
        parsed
            .mods
            .contains(global_hotkey::hotkey::Modifiers::SHIFT)
    );
    assert_eq!(format!("{:?}", parsed.key), "KeyS");

    assert!(parse_hotkey("Alt+F9").is_ok());
    assert!(parse_hotkey("ctrl+alt+r").is_ok());
    assert!(parse_hotkey("Win+Shift+S").is_ok());
    assert!(parse_hotkey("").is_err());
    assert!(parse_hotkey("Ctrl+").is_err());
    assert!(parse_hotkey("Ctrl+Shift+").is_err());
    assert!(parse_hotkey("Hola+Mundo").is_err());
    // El color del hotkey en config se normaliza al canónico guardado.
    assert_eq!(
        rustysnip::hotkeys::format_hotkey(&parse_hotkey("shift+ctrl+s").expect("minúsculas")),
        "Ctrl+Shift+S"
    );
}
