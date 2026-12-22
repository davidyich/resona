//! Only a confirmed dead owner may be reclaimed. Access denied, invalid data
//! and transient OS errors never authorize removal of a live writer marker.

#[cfg(windows)]
pub fn owner_exited(pid: u32) -> bool {
    use windows_sys::Win32::{
        Foundation::{CloseHandle, ERROR_INVALID_PARAMETER, GetLastError, STILL_ACTIVE},
        System::Threading::{GetExitCodeProcess, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION},
    };
    if pid == 0 {
        return false;
    }
    // SAFETY: the PID is numeric. No handle is inherited and a successful
    // OpenProcess is always paired with CloseHandle. This is query-only.
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if handle.is_null() {
            return GetLastError() == ERROR_INVALID_PARAMETER;
        }
        let mut code = 0;
        let known = GetExitCodeProcess(handle, &mut code) != 0;
        CloseHandle(handle);
        known && code != STILL_ACTIVE as u32
    }
}

#[cfg(target_os = "macos")]
pub fn owner_exited(pid: u32) -> bool {
    let Ok(pid) = i32::try_from(pid) else {
        return false;
    };
    if pid <= 0 {
        return false;
    }
    // SAFETY: signal zero only checks existence of a single positive PID.
    unsafe {
        libc::kill(pid, 0) != 0
            && std::io::Error::last_os_error().raw_os_error() == Some(libc::ESRCH)
    }
}

#[cfg(not(any(windows, target_os = "macos")))]
pub fn owner_exited(_: u32) -> bool {
    false
}

#[cfg(test)]
mod tests {
    #[test]
    fn current_process_is_not_stale() {
        assert!(!super::owner_exited(0));
        assert!(!super::owner_exited(std::process::id()));
    }
}
