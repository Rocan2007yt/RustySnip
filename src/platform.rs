//! Plataforma aislada por sistema operativo (spec §4.3): instancia única,
//! mensajes, tema de la bandeja, hora local, apertura de archivos y
//! inicio automático. Todo el `unsafe` de Win32 vive en la sección Windows.

use crate::storage::DateTimeParts;

/// Guarda de instancia única: mientras viva, no hay otra copia.
#[cfg(windows)]
pub struct SingleInstanceGuard {
    handle: windows::Win32::Foundation::HANDLE,
}

#[cfg(not(windows))]
pub struct SingleInstanceGuard {
    #[allow(dead_code)]
    listener: std::os::unix::net::UnixListener,
    sock_path: std::path::PathBuf,
}

impl Drop for SingleInstanceGuard {
    fn drop(&mut self) {
        #[cfg(windows)]
        {
            // Cerrar el handle libera el mutex al salir (también al terminar el proceso).
            let _ = unsafe { windows::Win32::Foundation::CloseHandle(self.handle) };
        }
        #[cfg(not(windows))]
        {
            let _ = std::fs::remove_file(&self.sock_path);
        }
    }
}

pub enum InstanceState {
    First(SingleInstanceGuard),
    AlreadyRunning,
}

/// Mutex con nombre en el espacio de sesión (`Local\...`).
#[cfg(windows)]
pub fn acquire_single_instance() -> Result<InstanceState, String> {
    use windows::Win32::System::Threading::CreateMutexW;
    use windows::core::PCWSTR;

    let name: Vec<u16> = "Local\\RustySnip.SingleInstance\0".encode_utf16().collect();
    // SAFETY: `name` es una cadena wide terminada en NUL que vive durante la llamada.
    let handle =
        unsafe { CreateMutexW(None, false, PCWSTR(name.as_ptr())).map_err(|e| e.to_string())? };
    // Si el mutex ya existía, otra instancia está viva.
    let last_error = unsafe { windows::Win32::Foundation::GetLastError() };
    if last_error == windows::Win32::Foundation::ERROR_ALREADY_EXISTS {
        let _ = unsafe { windows::Win32::Foundation::CloseHandle(handle) };
        return Ok(InstanceState::AlreadyRunning);
    }
    Ok(InstanceState::First(SingleInstanceGuard { handle }))
}

/// Instancia única en Unix: socket local en el directorio de configuración.
/// Si se puede conectar al socket, otra instancia está viva; si no, se
/// limpia el resto y se enlaza este proceso.
#[cfg(not(windows))]
pub fn acquire_single_instance() -> Result<InstanceState, String> {
    use std::os::unix::net::{UnixListener, UnixStream};

    let dir = crate::config::Config::config_dir();
    std::fs::create_dir_all(&dir).map_err(|e| format!("sin directorio de configuración: {e}"))?;
    let sock_path = dir.join("instance.sock");
    if sock_path.exists() {
        match UnixStream::connect(&sock_path) {
            Ok(_) => return Ok(InstanceState::AlreadyRunning),
            Err(_) => {
                let _ = std::fs::remove_file(&sock_path);
            }
        }
    }
    let listener = UnixListener::bind(&sock_path)
        .map_err(|e| format!("no se pudo reservar la instancia única: {e}"))?;
    Ok(InstanceState::First(SingleInstanceGuard {
        listener,
        sock_path,
    }))
}

/// Mensaje nativo sencillo (para "ya hay una instancia" y errores al arrancar).
#[cfg(windows)]
pub fn show_message(text: &str, title: &str) {
    use windows::Win32::UI::WindowsAndMessaging::{MB_ICONINFORMATION, MB_OK, MessageBoxW};
    use windows::core::PCWSTR;

    let text_w: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
    let title_w: Vec<u16> = title.encode_utf16().chain(std::iter::once(0)).collect();
    // SAFETY: ambas cadenas wide terminadas en NUL viven durante la llamada.
    unsafe {
        let _ = MessageBoxW(
            None,
            PCWSTR(text_w.as_ptr()),
            PCWSTR(title_w.as_ptr()),
            MB_OK | MB_ICONINFORMATION,
        );
    }
}

/// Fuera de Windows no hay diálogo nativo sencillo sin crates extra:
/// se registra y se muestra por stderr (la bandeja ya comunica el estado).
#[cfg(not(windows))]
pub fn show_message(text: &str, title: &str) {
    tracing::error!("{title}: {text}");
    eprintln!("{title}: {text}");
}

/// ¿La barra de tareas/tema de apps está en modo claro?
/// Windows: `AppsUseLightTheme` de HKCU\...\Themes\Personalize. `None` si falla.
/// Otros sistemas: icono naranja por defecto (`Some(true)`).
#[cfg(windows)]
pub fn windows_uses_light_theme() -> Option<bool> {
    use windows::Win32::Foundation::WIN32_ERROR;
    use windows::Win32::System::Registry::{
        HKEY_CURRENT_USER, KEY_READ, RegCloseKey, RegOpenKeyExW, RegQueryValueExW,
    };
    use windows::core::PCWSTR;

    let subkey: Vec<u16> = "Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize\0"
        .encode_utf16()
        .collect();
    let value_name: Vec<u16> = "AppsUseLightTheme\0".encode_utf16().collect();

    let mut hkey = windows::Win32::System::Registry::HKEY::default();
    // SAFETY: rutas wide terminadas en NUL; `hkey` es salida de la apertura.
    let status = unsafe {
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(subkey.as_ptr()),
            None,
            KEY_READ,
            &mut hkey,
        )
    };
    if status != WIN32_ERROR(0) {
        return None;
    }

    let mut dword: u32 = 1;
    let mut size = std::mem::size_of::<u32>() as u32;
    // SAFETY: `dword`/`size` son memoria válida para la salida; cerramos el handle siempre.
    let status = unsafe {
        RegQueryValueExW(
            hkey,
            PCWSTR(value_name.as_ptr()),
            None,
            None,
            Some((&mut dword as *mut u32).cast::<u8>()),
            Some(&mut size),
        )
    };
    let _ = unsafe { RegCloseKey(hkey) };
    if status != WIN32_ERROR(0) {
        return None;
    }
    Some(dword != 0)
}

#[cfg(not(windows))]
pub fn windows_uses_light_theme() -> Option<bool> {
    Some(true)
}

/// Hora local actual (para el nombre de archivo). UTC como respaldo
/// (en Unix se usa directamente el cálculo UTC).
pub fn local_now_parts() -> DateTimeParts {
    #[cfg(windows)]
    {
        use windows::Win32::System::SystemInformation::GetLocalTime;

        let st = unsafe { GetLocalTime() };
        if st.wYear > 0 {
            return DateTimeParts {
                year: st.wYear as i32,
                month: st.wMonth as u32,
                day: st.wDay as u32,
                hour: st.wHour as u32,
                minute: st.wMinute as u32,
                second: st.wSecond as u32,
            };
        }
    }
    utc_now_parts()
}

/// Respaldo UTC con aritmética de calendario (algoritmo civil de H. Hinnant).
fn utc_now_parts() -> DateTimeParts {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    let days = secs.div_euclid(86_400);
    let secs_of_day = secs.rem_euclid(86_400);
    let (hour, minute, second) = (
        (secs_of_day / 3600) as u32,
        ((secs_of_day % 3600) / 60) as u32,
        (secs_of_day % 60) as u32,
    );
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let month = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    let year = if month <= 2 { y + 1 } else { y };
    DateTimeParts {
        year: year as i32,
        month,
        day,
        hour,
        minute,
        second,
    }
}

/// Abre un archivo con la aplicación asociada del sistema.
#[cfg(windows)]
pub fn open_with_default_app(path: &std::path::Path) {
    use windows::Win32::UI::Shell::ShellExecuteW;
    use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
    use windows::core::PCWSTR;

    let file_w: Vec<u16> = path
        .to_string_lossy()
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    let op_w: Vec<u16> = "open".encode_utf16().chain(std::iter::once(0)).collect();
    // SAFETY: cadenas wide terminadas en NUL durante la llamada.
    unsafe {
        let _ = ShellExecuteW(
            None,
            PCWSTR(op_w.as_ptr()),
            PCWSTR(file_w.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        );
    }
}

#[cfg(not(windows))]
pub fn open_with_default_app(path: &std::path::Path) {
    #[cfg(target_os = "macos")]
    let program = "open";
    #[cfg(not(target_os = "macos"))]
    let program = "xdg-open";
    let _ = std::process::Command::new(program).arg(path).spawn();
}

/// Abre el explorador de archivos con el archivo seleccionado.
#[cfg(windows)]
pub fn open_containing_folder(path: &std::path::Path) {
    use windows::Win32::UI::Shell::ShellExecuteW;
    use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
    use windows::core::PCWSTR;

    let params_w: Vec<u16> = format!("/select,\"{}\"", path.display())
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    let explorer_w: Vec<u16> = "explorer.exe"
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    // SAFETY: cadenas wide terminadas en NUL durante la llamada.
    unsafe {
        let _ = ShellExecuteW(
            None,
            PCWSTR::null(),
            PCWSTR(explorer_w.as_ptr()),
            PCWSTR(params_w.as_ptr()),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        );
    }
}

#[cfg(not(windows))]
pub fn open_containing_folder(path: &std::path::Path) {
    #[cfg(target_os = "macos")]
    {
        let _ = std::process::Command::new("open")
            .arg("-R")
            .arg(path)
            .spawn();
    }
    #[cfg(not(target_os = "macos"))]
    {
        if let Some(parent) = path.parent() {
            let _ = std::process::Command::new("xdg-open").arg(parent).spawn();
        }
    }
}

// ---------------------------------------------------------------------------
// Inicio automático con el sistema (por usuario, sin administrador)
// ---------------------------------------------------------------------------

/// Clave de inicio automático de Windows (usuario actual, sin admin).
#[cfg(windows)]
const RUN_KEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
#[cfg(windows)]
const RUN_VALUE: &str = "RustySnip";

/// ¿Está RustySnip en el inicio automático del sistema?
#[cfg(windows)]
pub fn auto_start_enabled() -> bool {
    use windows::Win32::System::Registry::{
        HKEY_CURRENT_USER, KEY_READ, RegCloseKey, RegOpenKeyExW, RegQueryValueExW,
    };
    use windows::core::PCWSTR;

    let subkey: Vec<u16> = RUN_KEY.encode_utf16().chain(std::iter::once(0)).collect();
    let value_name: Vec<u16> = RUN_VALUE.encode_utf16().chain(std::iter::once(0)).collect();
    let mut hkey = windows::Win32::System::Registry::HKEY::default();
    // SAFETY: rutas wide terminadas en NUL; `hkey` es salida de la apertura.
    let status = unsafe {
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(subkey.as_ptr()),
            None,
            KEY_READ,
            &mut hkey,
        )
    };
    if status != windows::Win32::Foundation::WIN32_ERROR(0) {
        return false;
    }
    let mut buffer = vec![0u8; 1024];
    let mut size = buffer.len() as u32;
    // SAFETY: búfer válido para la salida; el handle se cierra siempre.
    let status = unsafe {
        RegQueryValueExW(
            hkey,
            PCWSTR(value_name.as_ptr()),
            None,
            None,
            Some(buffer.as_mut_ptr()),
            Some(&mut size),
        )
    };
    let _ = unsafe { RegCloseKey(hkey) };
    status == windows::Win32::Foundation::WIN32_ERROR(0) && size > 2
}

#[cfg(not(windows))]
pub fn auto_start_enabled() -> bool {
    auto_start_path().is_some_and(|path| path.exists())
}

/// Activa o desactiva el inicio automático con el sistema.
#[cfg(windows)]
pub fn set_auto_start(enabled: bool) -> Result<(), String> {
    use windows::Win32::Foundation::WIN32_ERROR;
    use windows::Win32::System::Registry::{
        HKEY_CURRENT_USER, KEY_SET_VALUE, REG_SZ, RegCloseKey, RegDeleteValueW, RegOpenKeyExW,
        RegSetValueExW,
    };
    use windows::core::PCWSTR;

    let subkey: Vec<u16> = RUN_KEY.encode_utf16().chain(std::iter::once(0)).collect();
    let value_name: Vec<u16> = RUN_VALUE.encode_utf16().chain(std::iter::once(0)).collect();
    let mut hkey = windows::Win32::System::Registry::HKEY::default();
    // SAFETY: rutas wide terminadas en NUL; `hkey` es salida de la apertura.
    let status = unsafe {
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(subkey.as_ptr()),
            None,
            KEY_SET_VALUE,
            &mut hkey,
        )
    };
    if status != WIN32_ERROR(0) {
        return Err(format!("no se pudo abrir la clave de inicio: {status:?}"));
    }

    let result = if enabled {
        let exe = std::env::current_exe()
            .map_err(|e| format!("no se pudo localizar el ejecutable: {e}"))?;
        let data: Vec<u16> = format!("\"{}\"", exe.display())
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect();
        let bytes =
            unsafe { std::slice::from_raw_parts(data.as_ptr().cast::<u8>(), data.len() * 2) };
        // SAFETY: `bytes` vive durante la llamada síncrona a RegSetValueExW.
        let status =
            unsafe { RegSetValueExW(hkey, PCWSTR(value_name.as_ptr()), None, REG_SZ, Some(bytes)) };
        if status == WIN32_ERROR(0) {
            Ok(())
        } else {
            Err(format!(
                "no se pudo escribir el inicio automático: {status:?}"
            ))
        }
    } else {
        // SAFETY: nombre de valor wide terminado en NUL.
        let status = unsafe { RegDeleteValueW(hkey, PCWSTR(value_name.as_ptr())) };
        if status == WIN32_ERROR(0) {
            Ok(())
        } else {
            Err(format!(
                "no se pudo quitar el inicio automático: {status:?}"
            ))
        }
    };
    let _ = unsafe { RegCloseKey(hkey) };
    result
}

/// Ruta del artefacto de inicio automático en Unix (LaunchAgent / .desktop).
#[cfg(not(windows))]
fn auto_start_path() -> Option<std::path::PathBuf> {
    #[cfg(target_os = "macos")]
    {
        dirs::home_dir().map(|home| home.join("Library/LaunchAgents/com.rustysnip.app.plist"))
    }
    #[cfg(not(target_os = "macos"))]
    {
        dirs::config_dir().map(|config| config.join("autostart/rustysnip.desktop"))
    }
}

#[cfg(not(windows))]
pub fn set_auto_start(enabled: bool) -> Result<(), String> {
    let Some(path) = auto_start_path() else {
        return Err("no se pudo localizar la carpeta de inicio del usuario".to_string());
    };
    if enabled {
        let exe = std::env::current_exe()
            .map_err(|e| format!("no se pudo localizar el ejecutable: {e}"))?;
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|e| format!("no se pudo crear la carpeta de inicio: {e}"))?;
        }
        #[cfg(target_os = "macos")]
        let content = format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n<plist version=\"1.0\">\n<dict>\n<key>Label</key><string>com.rustysnip.app</string>\n<key>ProgramArguments</key>\n<array><string>{}</string></array>\n<key>RunAtLoad</key><true/>\n</dict>\n</plist>\n",
            exe.display()
        );
        #[cfg(not(target_os = "macos"))]
        let content = format!(
            "[Desktop Entry]\nType=Application\nName=RustySnip\nComment=Capturas de pantalla con RustySnip\nExec=\"{}\"\nX-GNOME-Autostart-enabled=true\nHidden=false\nNoDisplay=false\n",
            exe.display()
        );
        std::fs::write(&path, content)
            .map_err(|e| format!("no se pudo escribir el inicio automático: {e}"))?;
        // Best effort: registrar el agente en launchd (macOS).
        #[cfg(target_os = "macos")]
        {
            let _ = std::process::Command::new("launchctl")
                .arg("load")
                .arg(&path)
                .status();
        }
        Ok(())
    } else {
        #[cfg(target_os = "macos")]
        {
            let _ = std::process::Command::new("launchctl")
                .arg("unload")
                .arg(&path)
                .status();
        }
        match std::fs::remove_file(&path) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(format!("no se pudo quitar el inicio automático: {e}")),
        }
    }
}

/// Excluye (o readmite) una ventana de la captura de pantalla con
/// `SetWindowDisplayAffinity(WDA_EXCLUDEFROMCAPTURE)`: la barra de
/// grabación no debe aparecer en el vídeo aunque se solape con la región.
/// Solo Windows; en otros sistemas es un no-op.
#[cfg(windows)]
pub fn set_exclude_from_capture(hwnd: isize, exclude: bool) {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::WindowsAndMessaging::{
        SetWindowDisplayAffinity, WDA_EXCLUDEFROMCAPTURE, WDA_NONE,
    };

    let affinity = if exclude {
        WDA_EXCLUDEFROMCAPTURE
    } else {
        WDA_NONE
    };
    // SAFETY: `hwnd` lo aporta la ventana raíz de eframe, viva durante la llamada.
    let _ = unsafe { SetWindowDisplayAffinity(HWND(hwnd as *mut std::ffi::c_void), affinity) };
}

#[cfg(not(windows))]
pub fn set_exclude_from_capture(_hwnd: isize, _exclude: bool) {}
