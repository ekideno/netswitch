use std::ffi::c_void;
use std::os::windows::ffi::OsStrExt;

use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::Security::{GetTokenInformation, TOKEN_ELEVATION, TOKEN_QUERY, TokenElevation};
use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
use windows::core::{PCWSTR, w};

use crate::i18n::{Language, tr};

/// Returns whether the current process runs with an elevated (administrator)
/// token.
///
/// The ICS COM API (`INetSharingManager`) answers `E_ACCESSDENIED` to
/// non-elevated callers, so the UI uses this to explain the limitation instead
/// of reporting a broken ICS installation.
pub fn is_elevated() -> bool {
    unsafe {
        let mut token = HANDLE::default();

        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token).is_err() {
            return false;
        }

        let mut elevation = TOKEN_ELEVATION::default();
        let mut returned = 0u32;

        let result = GetTokenInformation(
            token,
            TokenElevation,
            Some(&mut elevation as *mut _ as *mut c_void),
            std::mem::size_of::<TOKEN_ELEVATION>() as u32,
            &mut returned,
        );

        let _ = CloseHandle(token);

        result.is_ok() && elevation.TokenIsElevated != 0
    }
}

/// Restarts the current executable through the UAC `runas` verb.
///
/// The caller is expected to exit the current process once this returns `Ok`,
/// otherwise two instances would stay alive.
pub fn relaunch_elevated(lang: Language) -> Result<(), String> {
    let executable = std::env::current_exe().map_err(|error| {
        format!(
            "{}: {error}",
            tr(
                lang,
                "Failed to determine the program path",
                "Не удалось определить путь к программе"
            )
        )
    })?;

    let wide: Vec<u16> = executable
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();

    let result = unsafe {
        ShellExecuteW(
            None,
            w!("runas"),
            PCWSTR(wide.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        )
    };

    // `ShellExecuteW` returns a value greater than 32 on success.
    if result.0 as isize <= 32 {
        Err(tr(
            lang,
            "Failed to run the program as administrator",
            "Не удалось запустить программу от имени администратора",
        )
        .to_owned())
    } else {
        Ok(())
    }
}
