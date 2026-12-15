//! Plataforma Windows aislada (spec §4.3): instancia única, mensajes,
//! tema claro/oscuro de la barra de tareas y hora local.
//! Todo el `unsafe` de Win32 de la app vive aquí, con comentarios.

use windows::Win32::Foundation::HANDLE;

use crate::storage::DateTimeParts;

/// Guarda del mutex de instancia única: mientras viva, no hay otra copia.
pub struct SingleInstanceGuard {
    handle: HANDLE,
}

impl Drop for SingleInstanceGuard {
    fn drop(&mut self) {
        // Cerrar el handle libera el mutex al salir (también al terminar el proceso).
        let _ = unsafe { windows::Win32::Foundation::CloseHandle(self.handle) };
    }
}

pub enum InstanceState {
    First(SingleInstanceGuard),
    AlreadyRunning,
}

/// Mutex con nombre en el espacio de sesión (`Local\...`).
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

/// Mensaje nativo sencillo (para "ya hay una instancia" y errores al arrancar).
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

/// ¿La barra de tareas/tema de apps de Windows está en modo claro?
/// Lee `AppsUseLightTheme` de HKCU\...\Themes\Personalize. `None` si falla.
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

/// Hora local actual (para el nombre de archivo). UTC como respaldo.
pub fn local_now_parts() -> DateTimeParts {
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

/// Abre un archivo con la aplicación asociada de Windows (ShellExecute).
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

/// Abre el Explorador con el archivo seleccionado.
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

/// Clave de inicio automático de Windows (usuario actual, sin admin).
const RUN_KEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
const RUN_VALUE: &str = "RustySnip";

/// ¿Está RustySnip en el inicio automático de Windows (HKCU\...\Run)?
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

/// Activa o desactiva el inicio automático con Windows escribiendo en
/// `HKCU\...\Run` (sin administrador, por usuario).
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

/// Excluye (o readmite) una ventana de la captura de pantalla con
/// `SetWindowDisplayAffinity(WDA_EXCLUDEFROMCAPTURE)`: la barra de
/// grabación no debe aparecer en el vídeo aunque se solape con la región.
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
