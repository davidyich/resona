//! OS login launch for this application. No launch arguments, general command
//! registration, or automatic restoration of revoked approval are supported.
use std::io;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Disabled,
    Enabled,
    Blocked,
    RequiresApproval,
}

impl Status {
    pub fn registered(self) -> bool {
        self != Self::Disabled
    }
}

#[derive(Clone, Copy)]
pub enum Channel {
    Stable,
    Test,
}

#[cfg(windows)]
mod native {
    use super::*;
    use std::{os::windows::ffi::OsStrExt, path::Path, ptr};
    use windows_sys::Win32::{
        Foundation::{ERROR_FILE_NOT_FOUND, ERROR_PATH_NOT_FOUND, ERROR_SUCCESS},
        System::Registry::{
            HKEY_CURRENT_USER, REG_SZ, RRF_RT_REG_BINARY, RRF_RT_REG_SZ, RegDeleteKeyValueW,
            RegGetValueW, RegSetKeyValueW,
        },
    };

    const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
    const CONSENT: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run";
    const STABLE: &str = "Resona";
    const TEST: &str = "Resona Test";

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain([0]).collect()
    }
    fn read(path: &str, name: &str, flag: u32) -> io::Result<Option<Vec<u16>>> {
        let path = wide(path);
        let name = wide(name);
        let mut size = 0;
        // SAFETY: Both strings are NUL-terminated UTF-16. The first call
        // obtains the byte count without reading into a caller buffer.
        let code = unsafe {
            RegGetValueW(
                HKEY_CURRENT_USER,
                path.as_ptr(),
                name.as_ptr(),
                flag,
                ptr::null_mut(),
                ptr::null_mut(),
                &mut size,
            )
        };
        if matches!(code, ERROR_FILE_NOT_FOUND | ERROR_PATH_NOT_FOUND) {
            return Ok(None);
        }
        if code != ERROR_SUCCESS {
            return Err(io::Error::from_raw_os_error(code as i32));
        }
        if size > 65536 || size == 0 || size % 2 != 0 {
            return Err(io::Error::from(io::ErrorKind::InvalidData));
        }
        let mut words = vec![0u16; size as usize / 2];
        // SAFETY: The buffer is sized in bytes, aligned for UTF-16, and
        // remains borrowed through the call. A concurrent growth is an error.
        let code = unsafe {
            RegGetValueW(
                HKEY_CURRENT_USER,
                path.as_ptr(),
                name.as_ptr(),
                flag,
                ptr::null_mut(),
                words.as_mut_ptr().cast(),
                &mut size,
            )
        };
        if code != ERROR_SUCCESS {
            return Err(io::Error::from_raw_os_error(code as i32));
        }
        words.truncate(size as usize / 2);
        Ok(Some(words))
    }

    fn command(exe: &Path) -> Vec<u16> {
        let quote = u16::from(b'"');
        std::iter::once(quote)
            .chain(exe.as_os_str().encode_wide())
            .chain([quote, 0])
            .collect()
    }

    fn same_app(raw: &[u16], exe: &Path) -> bool {
        let Ok(line) = String::from_utf16(raw.strip_suffix(&[0]).unwrap_or(raw)) else {
            return false;
        };
        let line = line.trim();
        let own = exe.as_os_str().to_string_lossy();
        let plain = line
            .strip_prefix('"')
            .and_then(|v| v.strip_suffix('"'))
            .unwrap_or(line);
        plain.eq_ignore_ascii_case(&own)
    }

    enum Slot {
        Empty,
        Own,
        Other,
    }
    fn slot(name: &str, exe: &Path) -> io::Result<Slot> {
        Ok(match read(RUN, name, RRF_RT_REG_SZ)? {
            Some(data) if same_app(&data, exe) => Slot::Own,
            Some(_) => Slot::Other,
            None => Slot::Empty,
        })
    }

    fn named(channel: Channel, exe: &Path) -> io::Result<(&'static str, Slot)> {
        match channel {
            Channel::Stable => Ok((STABLE, slot(STABLE, exe)?)),
            Channel::Test => {
                let test = slot(TEST, exe)?;
                // Older Test builds also used "Resona". Only claim that
                // legacy slot if its complete command matches this executable.
                if matches!(test, Slot::Empty) && matches!(slot(STABLE, exe)?, Slot::Own) {
                    Ok((STABLE, Slot::Own))
                } else {
                    Ok((TEST, test))
                }
            }
        }
    }

    fn consent(data: Option<&[u16]>) -> io::Result<Status> {
        // Respect Startup Apps. A missing consent record is the default.
        // Never write StartupApproved, including when a user toggles Run.
        match data.and_then(|v| v.first()).map(|v| v & 0xff) {
            None if data.is_none() => Ok(Status::Enabled),
            Some(2 | 6) => Ok(Status::Enabled),
            Some(3 | 7) => Ok(Status::Blocked),
            _ => Err(io::Error::from(io::ErrorKind::InvalidData)),
        }
    }
    pub(super) fn status(channel: Channel) -> io::Result<Status> {
        let (name, value) = named(channel, &std::env::current_exe()?)?;
        if !matches!(value, Slot::Own) {
            return Ok(Status::Disabled);
        }
        consent(read(CONSENT, name, RRF_RT_REG_BINARY)?.as_deref())
    }
    pub(super) fn change(channel: Channel, enabled: bool) -> io::Result<()> {
        let exe = std::env::current_exe()?;
        let (name, slot) = named(channel, &exe)?;
        let path = wide(RUN);
        let name = wide(name);
        let code = match (enabled, slot) {
            (true, Slot::Other) => return Err(io::Error::from(io::ErrorKind::AlreadyExists)),
            (true, Slot::Empty) => {
                let line = command(&exe);
                let bytes = (line.len() * 2).try_into().map_err(io::Error::other)?;
                // SAFETY: Only this executable's quoted path, with no
                // arguments, can be stored in this application's user slot.
                unsafe {
                    RegSetKeyValueW(
                        HKEY_CURRENT_USER,
                        path.as_ptr(),
                        name.as_ptr(),
                        REG_SZ,
                        line.as_ptr().cast(),
                        bytes,
                    )
                }
            }
            (false, Slot::Own) => {
                // SAFETY: Both strings are valid through the call. Above we
                // matched the full value against this application's path.
                unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, path.as_ptr(), name.as_ptr()) }
            }
            _ => return Ok(()),
        };
        if code == ERROR_SUCCESS {
            Ok(())
        } else {
            Err(io::Error::from_raw_os_error(code as i32))
        }
    }

    #[cfg(test)]
    mod tests {
        use super::{Path, Status, command, consent, same_app, wide};

        #[test]
        fn current_executable_only_and_no_launch_arguments() {
            let path = Path::new(r"C:\Program Files\Resona Test\Resona.exe");
            assert!(same_app(&command(path), path));
            assert!(same_app(
                &wide(r#""C:\program files\Resona Test\resona.exe""#),
                path
            ));
            assert!(!same_app(
                &wide(r#""C:\Program Files\Resona Test\Resona.exe" --user-data-dir=other"#),
                path
            ));
            assert!(!same_app(
                &wide(r#""C:\Program Files\Resona\Resona.exe""#),
                path
            ));
        }
        #[test]
        fn windows_denial_and_unknown_status_survive_query() {
            assert_eq!(consent(None).unwrap(), Status::Enabled);
            assert_eq!(consent(Some(&[3, 0, 1, 2, 3, 4])).unwrap(), Status::Blocked);
            assert_eq!(consent(Some(&[2, 0, 0, 0, 0, 0])).unwrap(), Status::Enabled);
            assert!(consent(Some(&[19])).is_err());
        }
    }
}

#[cfg(target_os = "macos")]
mod native {
    use super::*;
    use objc2::{
        msg_send,
        rc::Retained,
        runtime::{AnyClass, AnyObject},
    };
    #[link(name = "ServiceManagement", kind = "framework")]
    unsafe extern "C" {}

    fn service() -> io::Result<Retained<AnyObject>> {
        let class = AnyClass::get(c"SMAppService").ok_or(io::ErrorKind::Unsupported)?;
        // SAFETY: +mainAppService returns the ServiceManagement singleton
        // for the running application bundle on macOS 13 and later.
        let service: Option<Retained<AnyObject>> = unsafe { msg_send![class, mainAppService] };
        service.ok_or_else(|| io::Error::from(io::ErrorKind::NotFound))
    }
    pub(super) fn status(_: Channel) -> io::Result<Status> {
        let service = service()?;
        // SAFETY: SMAppServiceStatus is an NSInteger.
        let status: isize = unsafe { msg_send![&*service, status] };
        match status {
            0 => Ok(Status::Disabled),
            1 => Ok(Status::Enabled),
            2 => Ok(Status::RequiresApproval),
            _ => Err(io::Error::from(io::ErrorKind::NotFound)),
        }
    }
    pub(super) fn change(_: Channel, enabled: bool) -> io::Result<()> {
        let service = service()?;
        let error = std::ptr::null_mut::<*mut AnyObject>();
        // SAFETY: These synchronous selectors take an optional NSError**
        // and return BOOL. Registration is always checked by reading status.
        let applied: bool = unsafe {
            if enabled {
                msg_send![&*service,registerAndReturnError:error]
            } else {
                msg_send![&*service,unregisterAndReturnError:error]
            }
        };
        if applied {
            Ok(())
        } else {
            Err(io::Error::other("Could not change login launch"))
        }
    }
}

#[cfg(not(any(windows, target_os = "macos")))]
mod native {
    use super::*;
    pub(super) fn status(_: Channel) -> io::Result<Status> {
        Err(io::Error::from(io::ErrorKind::Unsupported))
    }
    pub(super) fn change(_: Channel, _: bool) -> io::Result<()> {
        Err(io::Error::from(io::ErrorKind::Unsupported))
    }
}

impl Channel {
    pub fn status(self) -> io::Result<Status> {
        native::status(self)
    }
    /// Call only from an explicit change or installation reset. A successful
    /// return must be followed by status(), since user approval may be pending.
    pub fn change(self, enabled: bool) -> io::Result<()> {
        native::change(self, enabled)
    }
}
