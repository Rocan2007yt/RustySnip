//! Atajo global de captura (`global-hotkey`, sin hooks invasivos).
//!
//! `Win+Shift+S` está reservado por Windows y **no** se intenta sustituir:
//! el defecto es `Ctrl+Shift+S`. Un conflicto al registrar conserva el atajo
//! anterior y devuelve error para que la UI avise (spec §3.1).

use global_hotkey::{
    GlobalHotKeyManager,
    hotkey::{Code, HotKey, Modifiers},
};

#[derive(Debug, thiserror::Error)]
pub enum HotkeyError {
    #[error("no se pudo inicializar el registro de atajos globales: {0}")]
    Manager(String),
    #[error("atajo «{0}» inválido: {1}")]
    Invalid(String, String),
    #[error("el sistema rechazó el atajo «{0}» (probablemente ya lo usa otro programa): {1}")]
    Conflict(String, String),
}

/// Parsea el formato legible de `config.toml` (`Ctrl+Shift+S`, `Alt+F9`…)
/// a un [`HotKey`] de `global-hotkey` (que exige modificadores primero).
pub fn parse_hotkey(text: &str) -> Result<HotKey, HotkeyError> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Err(HotkeyError::Invalid(
            text.to_string(),
            "está vacío".to_string(),
        ));
    }
    let parts: Vec<&str> = trimmed.split('+').map(str::trim).collect();
    if parts.iter().any(|p| p.is_empty()) {
        return Err(HotkeyError::Invalid(
            text.to_string(),
            "hay un «+» de más (formato: Ctrl+Shift+S)".to_string(),
        ));
    }
    let (key_part, mod_parts) = parts
        .split_last()
        .ok_or_else(|| HotkeyError::Invalid(text.to_string(), "sin tecla principal".to_string()))?;

    let mut mods = Modifiers::empty();
    for part in mod_parts {
        match part.to_ascii_lowercase().as_str() {
            "ctrl" | "control" => mods |= Modifiers::CONTROL,
            "shift" | "mayus" | "mayús" => mods |= Modifiers::SHIFT,
            "alt" => mods |= Modifiers::ALT,
            "win" | "windows" | "super" | "meta" => mods |= Modifiers::META,
            other => {
                return Err(HotkeyError::Invalid(
                    text.to_string(),
                    format!("«{other}» no es un modificador (Ctrl, Shift, Alt, Win)"),
                ));
            }
        }
    }

    let key = parse_key(key_part).ok_or_else(|| {
        HotkeyError::Invalid(
            text.to_string(),
            format!("la tecla «{key_part}» no se reconoce (usa una letra, un número o F1-F12)"),
        )
    })?;
    Ok(HotKey::new(Some(mods), key))
}

fn parse_key(part: &str) -> Option<Code> {
    let upper = part.to_ascii_uppercase();
    if upper.len() == 1 {
        let c = upper.chars().next()?;
        return match c {
            'A' => Some(Code::KeyA),
            'B' => Some(Code::KeyB),
            'C' => Some(Code::KeyC),
            'D' => Some(Code::KeyD),
            'E' => Some(Code::KeyE),
            'F' => Some(Code::KeyF),
            'G' => Some(Code::KeyG),
            'H' => Some(Code::KeyH),
            'I' => Some(Code::KeyI),
            'J' => Some(Code::KeyJ),
            'K' => Some(Code::KeyK),
            'L' => Some(Code::KeyL),
            'M' => Some(Code::KeyM),
            'N' => Some(Code::KeyN),
            'O' => Some(Code::KeyO),
            'P' => Some(Code::KeyP),
            'Q' => Some(Code::KeyQ),
            'R' => Some(Code::KeyR),
            'S' => Some(Code::KeyS),
            'T' => Some(Code::KeyT),
            'U' => Some(Code::KeyU),
            'V' => Some(Code::KeyV),
            'W' => Some(Code::KeyW),
            'X' => Some(Code::KeyX),
            'Y' => Some(Code::KeyY),
            'Z' => Some(Code::KeyZ),
            '0' => Some(Code::Digit0),
            '1' => Some(Code::Digit1),
            '2' => Some(Code::Digit2),
            '3' => Some(Code::Digit3),
            '4' => Some(Code::Digit4),
            '5' => Some(Code::Digit5),
            '6' => Some(Code::Digit6),
            '7' => Some(Code::Digit7),
            '8' => Some(Code::Digit8),
            '9' => Some(Code::Digit9),
            _ => None,
        };
    }
    match upper.as_str() {
        "F1" => Some(Code::F1),
        "F2" => Some(Code::F2),
        "F3" => Some(Code::F3),
        "F4" => Some(Code::F4),
        "F5" => Some(Code::F5),
        "F6" => Some(Code::F6),
        "F7" => Some(Code::F7),
        "F8" => Some(Code::F8),
        "F9" => Some(Code::F9),
        "F10" => Some(Code::F10),
        "F11" => Some(Code::F11),
        "F12" => Some(Code::F12),
        "SPACE" | "ESPACIO" => Some(Code::Space),
        "ESCAPE" | "ESC" => Some(Code::Escape),
        _ => None,
    }
}

/// Formato legible (`Ctrl+Shift+S`) para mostrar en ajustes/bandeja.
pub fn format_hotkey(hotkey: &HotKey) -> String {
    let mut parts: Vec<String> = Vec::new();
    if hotkey.mods.contains(Modifiers::CONTROL) {
        parts.push("Ctrl".to_string());
    }
    if hotkey.mods.contains(Modifiers::SHIFT) {
        parts.push("Shift".to_string());
    }
    if hotkey.mods.contains(Modifiers::ALT) {
        parts.push("Alt".to_string());
    }
    if hotkey.mods.contains(Modifiers::META) {
        parts.push("Win".to_string());
    }
    parts.push(format_key(hotkey.key));
    parts.join("+")
}

fn format_key(key: Code) -> String {
    let debug = format!("{key:?}");
    match debug
        .strip_prefix("Key")
        .or_else(|| debug.strip_prefix("Digit"))
    {
        Some(stripped) => stripped.to_string(),
        None => debug,
    }
}

/// Gestor de atajos globales: captura de imagen y OCR directo (Hito 3).
/// El de grabación (Hito 4) se registrará aquí mismo cuando exista.
pub struct CaptureHotkey {
    manager: GlobalHotKeyManager,
    current: Option<HotKey>,
    current_label: String,
    ocr: Option<HotKey>,
    ocr_label: String,
    video: Option<HotKey>,
    video_label: String,
}

impl CaptureHotkey {
    pub fn new() -> Result<Self, HotkeyError> {
        let manager =
            GlobalHotKeyManager::new().map_err(|e| HotkeyError::Manager(e.to_string()))?;
        Ok(Self {
            manager,
            current: None,
            current_label: String::new(),
            ocr: None,
            ocr_label: String::new(),
            video: None,
            video_label: String::new(),
        })
    }

    /// Registra el atajo de captura. Si el sistema lo rechaza, conserva el anterior.
    pub fn register(&mut self, hotkey: HotKey) -> Result<(), HotkeyError> {
        register_into(
            &self.manager,
            &mut self.current,
            &mut self.current_label,
            hotkey,
        )
    }

    /// Registra el atajo de OCR directo. Igual: conserva el anterior si falla.
    pub fn register_ocr(&mut self, hotkey: HotKey) -> Result<(), HotkeyError> {
        register_into(&self.manager, &mut self.ocr, &mut self.ocr_label, hotkey)
    }

    /// Registra el atajo de grabación de vídeo (Hito 4).
    pub fn register_video(&mut self, hotkey: HotKey) -> Result<(), HotkeyError> {
        register_into(
            &self.manager,
            &mut self.video,
            &mut self.video_label,
            hotkey,
        )
    }

    pub fn current(&self) -> Option<HotKey> {
        self.current
    }

    pub fn current_label(&self) -> &str {
        &self.current_label
    }

    pub fn ocr_label(&self) -> &str {
        &self.ocr_label
    }

    /// Id del evento cuando se pulsa el atajo de captura.
    pub fn active_id(&self) -> Option<u32> {
        self.current.map(|h| h.id())
    }

    /// Id del evento cuando se pulsa el atajo de OCR directo.
    pub fn ocr_id(&self) -> Option<u32> {
        self.ocr.map(|h| h.id())
    }

    pub fn video_label(&self) -> &str {
        &self.video_label
    }

    /// Id del evento cuando se pulsa el atajo de grabación.
    pub fn video_id(&self) -> Option<u32> {
        self.video.map(|h| h.id())
    }
}

fn register_into(
    manager: &GlobalHotKeyManager,
    slot: &mut Option<HotKey>,
    label_slot: &mut String,
    hotkey: HotKey,
) -> Result<(), HotkeyError> {
    let label = format_hotkey(&hotkey);
    if let Some(active) = *slot {
        // Mismo atajo ya activo: nada que hacer.
        if active.key == hotkey.key && active.mods == hotkey.mods {
            return Ok(());
        }
    }
    manager
        .register(hotkey)
        .map_err(|e| HotkeyError::Conflict(label.clone(), e.to_string()))?;
    if let Some(previous) = slot.take() {
        // No debería fallar; si falla, el nuevo ya quedó activo y el
        // anterior duplicado no molesta más allá de un conflicto futuro.
        if let Err(e) = manager.unregister(previous) {
            tracing::warn!("no se pudo desregistrar el atajo anterior: {e}");
        }
    }
    *slot = Some(hotkey);
    *label_slot = label;
    Ok(())
}
