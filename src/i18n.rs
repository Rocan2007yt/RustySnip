//! Textos de la interfaz: español por defecto, inglés preparado (spec §2.1).
//! Sin crate de i18n en este hito: dos tablas estáticas seleccionables.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Language {
    Es,
    En,
}

impl Language {
    pub fn from_code(code: &str) -> Self {
        if code == "en" { Self::En } else { Self::Es }
    }

    pub fn code(self) -> &'static str {
        match self {
            Language::Es => "es",
            Language::En => "en",
        }
    }
}

pub struct Strings {
    pub new_capture: &'static str,
    pub settings: &'static str,
    pub exit: &'static str,
    pub app_title: &'static str,
    pub hotkey_label: &'static str,
    pub apply_hotkey: &'static str,
    pub hotkey_hint: &'static str,
    pub delay_label: &'static str,
    pub copy_label: &'static str,
    pub autosave_label: &'static str,
    pub default_mode_label: &'static str,
    pub fullscreen_scope_label: &'static str,
    pub current_monitor: &'static str,
    pub virtual_desktop: &'static str,
    pub folder_label: &'static str,
    pub browse: &'static str,
    pub save_settings: &'static str,
    pub new_capture_button: &'static str,
    pub mode_rectangle: &'static str,
    pub mode_freeform: &'static str,
    pub mode_window: &'static str,
    pub mode_fullscreen: &'static str,
    pub cancel: &'static str,
    pub saved_settings: &'static str,
    pub cancelled: &'static str,
    pub ready: &'static str,
    pub countdown: &'static str,
    pub editor_hito2_note: &'static str,
    pub limits_note: &'static str,
}

const ES: Strings = Strings {
    new_capture: "Nueva captura",
    settings: "Ajustes",
    exit: "Salir",
    app_title: "RustySnip",
    hotkey_label: "Atajo de captura",
    apply_hotkey: "Aplicar atajo",
    hotkey_hint: "Formato: Ctrl+Shift+S (Win+Shift+S lo reserva Windows).",
    delay_label: "Retraso antes de capturar (segundos)",
    copy_label: "Copiar automáticamente al portapapeles",
    autosave_label: "Guardar automáticamente en Imágenes\\Capturas de pantalla",
    default_mode_label: "Modo por defecto",
    fullscreen_scope_label: "Pantalla completa captura",
    current_monitor: "El monitor actual",
    virtual_desktop: "Todo el escritorio virtual",
    folder_label: "Carpeta de guardado (vacío = por defecto)",
    browse: "Elegir…",
    save_settings: "Guardar ajustes",
    new_capture_button: "Nueva captura",
    mode_rectangle: "Rectángulo",
    mode_freeform: "Forma libre",
    mode_window: "Ventana",
    mode_fullscreen: "Pantalla completa",
    cancel: "Cancelar",
    saved_settings: "Ajustes guardados.",
    cancelled: "Captura cancelada (sin guardar nada).",
    ready: "Listo. Pulsa el atajo o «Nueva captura».",
    countdown: "Capturando en",
    editor_hito2_note: "El editor llega en el Hito 2; en esta versión la captura se copia y se guarda tal cual.",
    limits_note: "Limitaciones: contenido protegido (DRM), juegos a pantalla completa exclusiva y ventanas elevadas pueden salir en negro o no capturarse. Ver README.",
};

const EN: Strings = Strings {
    new_capture: "New capture",
    settings: "Settings",
    exit: "Exit",
    app_title: "RustySnip",
    hotkey_label: "Capture shortcut",
    apply_hotkey: "Apply shortcut",
    hotkey_hint: "Format: Ctrl+Shift+S (Windows reserves Win+Shift+S).",
    delay_label: "Delay before capturing (seconds)",
    copy_label: "Copy to clipboard automatically",
    autosave_label: "Save automatically to Pictures\\Screenshots",
    default_mode_label: "Default mode",
    fullscreen_scope_label: "Fullscreen captures",
    current_monitor: "The current monitor",
    virtual_desktop: "The whole virtual desktop",
    folder_label: "Save folder (empty = default)",
    browse: "Browse…",
    save_settings: "Save settings",
    new_capture_button: "New capture",
    mode_rectangle: "Rectangle",
    mode_freeform: "Freeform",
    mode_window: "Window",
    mode_fullscreen: "Fullscreen",
    cancel: "Cancel",
    saved_settings: "Settings saved.",
    cancelled: "Capture cancelled (nothing saved).",
    ready: "Ready. Press the shortcut or “New capture”.",
    countdown: "Capturing in",
    editor_hito2_note: "The editor arrives in Milestone 2; in this version the capture is copied and saved as-is.",
    limits_note: "Limitations: protected content (DRM), exclusive fullscreen games and elevated windows may appear black or not be captured. See README.",
};

pub fn strings(language: Language) -> &'static Strings {
    match language {
        Language::Es => &ES,
        Language::En => &EN,
    }
}
