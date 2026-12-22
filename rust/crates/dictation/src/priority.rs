use std::path::Path;

/// Probe only the ownership marker used by the Electron release. The caller
/// also has to account for a native stable process via its own instance lock.
/// This does not read settings, recordings or library contents.
#[cfg(windows)]
pub fn regular_instance(profile: &Path) -> bool {
    use std::{os::windows::ffi::OsStrExt, ptr};
    use windows_sys::Win32::UI::WindowsAndMessaging::{FindWindowExW, HWND_MESSAGE};
    if !profile.is_absolute() {
        return false;
    }
    let class: Vec<_> = "Chrome_MessageWindow\0".encode_utf16().collect();
    let mut name: Vec<_> = profile.as_os_str().encode_wide().collect();
    if name.contains(&0) {
        return false;
    }
    name.push(0);
    // SAFETY: both UTF-16 buffers live through this synchronous lookup and
    // are NUL-terminated. HWND_MESSAGE is a documented pseudo-handle.
    unsafe {
        !FindWindowExW(HWND_MESSAGE, ptr::null_mut(), class.as_ptr(), name.as_ptr()).is_null()
    }
}

#[cfg(target_os = "macos")]
pub fn regular_instance(profile: &Path) -> bool {
    if !profile.is_absolute() {
        return false;
    }
    let Ok(target) = std::fs::read_link(profile.join("SingletonLock")) else {
        return false;
    };
    let Some(pid) = target
        .to_str()
        .and_then(|s| s.rsplit_once('-'))
        .and_then(|(_, part)| part.parse::<i32>().ok())
        .filter(|n| *n > 0)
    else {
        return false;
    };
    // SAFETY: signal zero checks existence and never signals the process.
    unsafe {
        libc::kill(pid, 0) == 0
            || std::io::Error::last_os_error().raw_os_error() == Some(libc::EPERM)
    }
}

#[cfg(not(any(windows, target_os = "macos")))]
pub fn regular_instance(_: &Path) -> bool {
    false
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PrivacyPane {
    Device,
    Privacy,
    Accessibility,
}

pub fn key_privacy_pane(version: &str) -> PrivacyPane {
    let mut parts = version.split('.');
    let major = parts.next().and_then(|s| s.parse::<u32>().ok());
    let minor = parts.next().and_then(|s| s.parse::<u32>().ok());
    match (major, minor) {
        (Some(27), Some(0..=2)) => PrivacyPane::Device,
        (Some(27..), _) => PrivacyPane::Privacy,
        _ => PrivacyPane::Accessibility,
    }
}
