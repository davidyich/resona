use std::{io, path::Path};

/// Move an already authorized cleanup directory to the system Trash.
/// The application owns the channel, model and library location checks.
pub fn recycle_directory(path: &Path) -> io::Result<()> {
    recycle_checked(path, recycle)
}

fn recycle_checked(
    path: &Path,
    move_to_trash: impl FnOnce(&Path) -> io::Result<()>,
) -> io::Result<()> {
    if !path.is_absolute()
        || path.parent().is_none()
        || path.file_name().is_none()
        || path
            .components()
            .any(|c| matches!(c, std::path::Component::ParentDir))
    {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let info = path.symlink_metadata()?;
    if !info.is_dir() || info.is_symlink() {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if info.file_attributes() & 0x400 != 0 {
            return Err(io::ErrorKind::InvalidInput.into());
        }
    }
    move_to_trash(path)
}

#[cfg(windows)]
pub(super) fn recycle(path: &Path) -> io::Result<()> {
    use windows::{
        Win32::{
            System::Com::{
                CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
                CoUninitialize,
            },
            UI::Shell::{
                FOF_NO_UI, FOFX_EARLYFAILURE, FOFX_RECYCLEONDELETE, FileOperation, IFileOperation,
                IShellItem, SHCreateItemFromParsingName,
            },
        },
        core::HSTRING,
    };
    // Shell operations require an STA. Never change GPUI's apartment, and
    // balance COM initialization on the same thread on all return paths.
    let path = HSTRING::from(path.as_os_str());
    std::thread::spawn(move || -> windows::core::Result<bool> {
        struct Com;
        impl Drop for Com {
            fn drop(&mut self) {
                // SAFETY: constructed only after successful CoInitializeEx.
                unsafe { CoUninitialize() }
            }
        }
        // SAFETY: the string outlives item construction, COM interfaces stay
        // on this new STA and are released before its apartment guard.
        unsafe {
            CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
            let _com = Com;
            let item: IShellItem = SHCreateItemFromParsingName(&path, None)?;
            let operation: IFileOperation =
                CoCreateInstance(&FileOperation, None, CLSCTX_INPROC_SERVER)?;
            operation.SetOperationFlags(FOF_NO_UI | FOFX_RECYCLEONDELETE | FOFX_EARLYFAILURE)?;
            operation.DeleteItem(&item, None)?;
            operation.PerformOperations()?;
            Ok(!operation.GetAnyOperationsAborted()?.as_bool())
        }
    })
    .join()
    .map_err(|_| io::Error::other("Trash operation interrupted"))?
    .map_err(io::Error::other)?
    .then_some(())
    .ok_or_else(|| io::ErrorKind::Interrupted.into())
}

#[cfg(target_os = "macos")]
pub(super) fn recycle(path: &Path) -> io::Result<()> {
    use objc2_foundation::{NSFileManager, NSURL};
    let url = NSURL::from_file_path(path).ok_or(io::ErrorKind::InvalidInput)?;
    NSFileManager::defaultManager()
        .trashItemAtURL_resultingItemURL_error(&url, None)
        .map_err(|_| io::Error::other("Cannot move model to Trash"))
}

#[cfg(not(any(windows, target_os = "macos")))]
pub(super) fn recycle(_: &Path) -> io::Result<()> {
    Err(io::ErrorKind::Unsupported.into())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cleanup_requires_a_real_absolute_directory_without_traversal() -> io::Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        let models = root.join("models");
        std::fs::create_dir(&models)?;
        let file = models.join("model.bin");
        std::fs::write(&file, b"mock")?;
        for invalid in [
            Path::new("models"),
            &file,
            &models.join("..").join("models"),
            root.ancestors().last().unwrap(),
        ] {
            assert!(recycle_checked(invalid, |_| panic!("unexpected trash call")).is_err());
        }
        recycle_checked(&models, |path| std::fs::rename(path, root.join("mock-bin")))?;
        assert_eq!(std::fs::read(root.join("mock-bin/model.bin"))?, b"mock");
        Ok(())
    }
}
