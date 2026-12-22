//! Native profiles can point at the same physical directory. Hold the
//! directory claim before recovery starts, including while moving a library.
//! The lease creates no entries in the user's library or sync inventory.

use crate::{Error, Library, Result};
use std::{fs::File, path::Path, sync::Arc};

pub(crate) struct WriteLease {
    _directory: File,
    #[cfg(windows)]
    _claim: std::os::windows::io::OwnedHandle,
}

#[cfg(unix)]
impl Drop for WriteLease {
    fn drop(&mut self) {
        // The last Arc is the last writer. A descriptor duplicated by a
        // concurrent process launch can outlive close() until exec.
        let _ = self._directory.unlock();
    }
}

#[cfg(windows)]
pub(super) fn file_info(
    file: &File,
) -> Result<windows_sys::Win32::Storage::FileSystem::BY_HANDLE_FILE_INFORMATION> {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Storage::FileSystem::{
        BY_HANDLE_FILE_INFORMATION, GetFileInformationByHandle,
    };
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    // SAFETY: the live file handle and output buffer outlive the call.
    if unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut info) } == 0 {
        return Err(std::io::Error::last_os_error().into());
    }
    Ok(info)
}

impl WriteLease {
    pub(super) fn acquire(root: &Path) -> Result<Arc<Self>> {
        if !super::directory(root, true)? {
            return Err(Error::Changed);
        }
        Ok(Arc::new(Self::claim(root)?))
    }

    #[cfg(windows)]
    pub(super) fn claim(root: &Path) -> Result<Self> {
        use std::{
            io,
            os::windows::{
                fs::OpenOptionsExt,
                io::{FromRawHandle, OwnedHandle},
            },
            ptr::null,
        };
        use windows_sys::Win32::{
            Foundation::{ERROR_ALREADY_EXISTS, GetLastError, SetLastError},
            Storage::FileSystem::{
                FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_REPARSE_POINT, FILE_FLAG_BACKUP_SEMANTICS,
                FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_READ, FILE_SHARE_WRITE,
            },
            System::Threading::CreateMutexW,
        };
        // Do not share DELETE access on the directory. Children can still be
        // atomically replaced, while moving the root cannot bypass the claim.
        let directory = File::options()
            .read(true)
            .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
            .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
            .open(root)?;
        let info = file_info(&directory)?;
        if info.dwFileAttributes & (FILE_ATTRIBUTE_REPARSE_POINT | FILE_ATTRIBUTE_DIRECTORY)
            != FILE_ATTRIBUTE_DIRECTORY
        {
            return Err(Error::Changed);
        }
        let name = format!(
            "Global\\ResonaNative.Library.{:08x}.{:08x}{:08x}\0",
            info.dwVolumeSerialNumber, info.nFileIndexHigh, info.nFileIndexLow
        );
        let name: Vec<u16> = name.encode_utf16().collect();
        // An existing object, even one in the same process, is a conflict.
        // We use the lifetime of the kernel object, not thread ownership.
        // SAFETY: name is a NUL-terminated UTF-16 string. A non-null returned
        // handle is owned exclusively here and closed by OwnedHandle.
        let claim = unsafe {
            SetLastError(0);
            let handle = CreateMutexW(null(), 0, name.as_ptr());
            if handle.is_null() {
                return Err(io::Error::last_os_error().into());
            }
            let existing = GetLastError() == ERROR_ALREADY_EXISTS;
            let claim = OwnedHandle::from_raw_handle(handle);
            if existing {
                return Err(Error::InUse);
            }
            claim
        };
        Ok(Self {
            _directory: directory,
            _claim: claim,
        })
    }

    #[cfg(unix)]
    pub(super) fn claim(root: &Path) -> Result<Self> {
        use std::fs::TryLockError;
        let directory = File::open(root)?;
        match directory.try_lock() {
            Ok(()) => Ok(Self {
                _directory: directory,
            }),
            Err(TryLockError::WouldBlock) => Err(Error::InUse),
            Err(TryLockError::Error(e)) => Err(e.into()),
        }
    }

    #[cfg(unix)]
    pub(super) fn matches(&self, root: &Path) -> Result<bool> {
        use std::os::unix::fs::MetadataExt;
        let claimed = self._directory.metadata()?;
        let current = root.metadata()?;
        Ok(claimed.ino() == current.ino() && claimed.dev() == current.dev())
    }
}

impl Library {
    /// Acquire before invoking the writer constructor. Read-only and preview
    /// opens must not claim the source directory.
    pub fn open_exclusive(root: &Path, open: impl FnOnce() -> Result<Self>) -> Result<Self> {
        let lease = WriteLease::acquire(root)?;
        let mut library = open()?;
        if !library.is_writable() || library.is_preview() || library.root() != root {
            return Err(Error::Changed);
        }
        library.storage.lease = Some(lease);
        library.storage.assert_current()?;
        Ok(library)
    }
}

#[cfg(all(test, unix))]
#[test]
fn writer_lifetime_is_independent_of_a_duplicated_descriptor() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let lease = WriteLease::acquire(temp.path())?;
    let inherited = lease._directory.try_clone()?;
    let attachment = lease.clone();
    drop(lease);
    assert!(matches!(
        WriteLease::acquire(temp.path()),
        Err(Error::InUse)
    ));
    drop(attachment);
    let _next = WriteLease::acquire(temp.path())?;
    drop(inherited);
    assert!(matches!(
        WriteLease::acquire(temp.path()),
        Err(Error::InUse)
    ));
    Ok(())
}
