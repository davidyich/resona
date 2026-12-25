//! Inspect only the stored shortcut path. Never resolve a moved executable,
//! run a command from a shortcut, or edit the shell's pin/history databases.
use std::{
    ffi::OsString,
    os::windows::ffi::OsStringExt,
    path::{Path, PathBuf},
};
use windows::{
    Win32::{System::Com::*, UI::Shell::*},
    core::{HSTRING, Interface, Result},
};

pub struct Shell(std::marker::PhantomData<*mut ()>);
impl Shell {
    pub fn new() -> Result<Self> {
        // SAFETY: This guard stays on the calling thread, balancing even S_FALSE.
        unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()? };
        Ok(Self(std::marker::PhantomData))
    }

    pub fn programs(&self) -> Result<PathBuf> {
        // SAFETY: The shell returns an owned, NUL-terminated UTF-16 string.
        unsafe {
            let path = SHGetKnownFolderPath(&FOLDERID_Programs, KF_FLAG_DEFAULT, None)?;
            let dir = OsString::from_wide(path.as_wide());
            CoTaskMemFree(Some(path.0.cast()));
            Ok(dir.into())
        }
    }

    pub fn target(&self, file: &Path) -> Result<Option<PathBuf>> {
        // SAFETY: COM is initialized and both output slices outlive the calls.
        unsafe {
            let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
            link.cast::<IPersistFile>()?
                .Load(&HSTRING::from(file.as_os_str()), STGM_READ)?;
            let mut args = vec![0u16; 32768];
            link.GetArguments(&mut args)?;
            if args[0] != 0 {
                return Ok(None);
            }
            let mut path = vec![0u16; 32768];
            link.GetPath(&mut path, std::ptr::null_mut(), SLGP_RAWPATH.0 as u32)?;
            let end = path.iter().position(|v| *v == 0).unwrap_or(path.len());
            Ok(Some(OsString::from_wide(&path[..end]).into()))
        }
    }

    pub fn save(&self, file: &Path, exe: &Path, app_id: &str) -> Result<()> {
        // SAFETY: This creates a new shell object in the current apartment.
        unsafe {
            let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
            link.SetPath(&HSTRING::from(exe.as_os_str()))?;
            if let Some(dir) = exe.parent() {
                link.SetWorkingDirectory(&HSTRING::from(dir.as_os_str()))?;
            }
            crate::windows::taskbar::identify_link(&link, app_id)?;
            link.cast::<IPersistFile>()?
                .Save(&HSTRING::from(file.as_os_str()), true)
        }
    }
}
impl Drop for Shell {
    fn drop(&mut self) {
        // SAFETY: Each successful initialization owns one call on this thread.
        unsafe { CoUninitialize() }
    }
}

/// Delete the exact file that the caller opened exclusively and hashed.
/// A later name lookup could target a replacement file or a junction.
pub fn retire(file: &std::fs::File) -> Result<()> {
    use std::os::windows::io::AsRawHandle;
    use windows::Win32::{Foundation::HANDLE, Storage::FileSystem::*};
    let info = FILE_DISPOSITION_INFO { DeleteFile: true };
    // SAFETY: Both the borrowed handle and the disposition live through the call.
    unsafe {
        SetFileInformationByHandle(
            HANDLE(file.as_raw_handle()),
            FileDispositionInfo,
            (&raw const info).cast(),
            size_of_val(&info) as u32,
        )
    }
}

/// Only delete an empty current-user key inside the same transaction that
/// checked its complete set of values. Never recurse into another product.
pub fn remove_empty_key(tx: &windows_registry::Transaction, path: &str) -> std::io::Result<()> {
    use windows_sys::Win32::System::Registry::{HKEY_CURRENT_USER, RegDeleteKeyTransactedW};
    let key = windows_registry::CURRENT_USER
        .options()
        .transaction(tx)
        .read()
        .open(path)
        .map_err(std::io::Error::other)?;
    if key.keys().map_err(std::io::Error::other)?.next().is_some()
        || key
            .values()
            .map_err(std::io::Error::other)?
            .next()
            .is_some()
    {
        return Err(std::io::ErrorKind::DirectoryNotEmpty.into());
    }
    drop(key);
    let name: Vec<_> = path.encode_utf16().chain([0]).collect();
    // SAFETY: The NUL-terminated name and borrowed transaction stay live.
    let result = unsafe {
        RegDeleteKeyTransactedW(
            HKEY_CURRENT_USER,
            name.as_ptr(),
            0,
            0,
            tx.as_raw(),
            std::ptr::null(),
        )
    };
    if result == 0 {
        Ok(())
    } else {
        Err(std::io::Error::from_raw_os_error(result as i32))
    }
}
