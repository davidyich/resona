//! Atomic first install and update of a Resona bundle. No paths arrive via argv.
use std::{
    env,
    ffi::{CStr, CString},
    fs::{self, File, Metadata},
    io,
    os::{
        fd::AsRawFd,
        unix::{ffi::OsStrExt, fs::MetadataExt},
    },
    path::{Path, PathBuf},
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Product {
    Stable,
    Test,
}

impl Product {
    pub fn bundle(self) -> &'static str {
        match self {
            Self::Stable => "Resona.app",
            Self::Test => "Resona Test GPUI.app",
        }
    }

    pub fn program(self) -> &'static str {
        match self {
            Self::Stable => "Resona",
            Self::Test => "Resona Test GPUI",
        }
    }

    fn component(self) -> &'static CStr {
        match self {
            Self::Stable => c"Resona.app",
            Self::Test => c"Resona Test GPUI.app",
        }
    }

    pub fn executable(self, app: &Path) -> PathBuf {
        app.join("Contents/MacOS").join(self.program())
    }
}

/// Another copy may appear while ditto is running. The initial install must
/// never replace it, even when the destination is still an empty directory.
pub fn install_new(staged: &Path, destination: &Path) -> io::Result<()> {
    let from = CString::new(staged.as_os_str().as_bytes())?;
    let to = CString::new(destination.as_os_str().as_bytes())?;
    // SAFETY: both owned paths remain NUL-terminated for the entire call.
    if unsafe { libc::renamex_np(from.as_ptr(), to.as_ptr(), libc::RENAME_EXCL) } != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

fn reject() -> io::Error {
    io::Error::other("Unsupported Resona installation")
}

fn directory(path: &Path) -> io::Result<Metadata> {
    let m = path.symlink_metadata()?;
    if !m.is_dir() || path.canonicalize()? != path {
        return Err(reject());
    }
    Ok(m)
}

fn writable(path: &Path) -> io::Result<()> {
    let name = CString::new(path.as_os_str().as_bytes())?;
    // SAFETY: name is a live NUL-terminated path.
    if unsafe { libc::access(name.as_ptr(), libc::W_OK) } != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

pub struct Installation {
    product: Product,
    app: PathBuf,
    applications: PathBuf,
}

impl Installation {
    pub fn current(product: Product) -> io::Result<Self> {
        let exe = env::current_exe()?;
        let app = exe.ancestors().nth(3).ok_or_else(reject)?;
        let applications = app.parent().ok_or_else(reject)?;
        if exe != product.executable(app)
            || exe.canonicalize()? != exe
            || app != applications.join(product.bundle())
            || !(applications == Path::new("/Applications")
                || env::home_dir().is_some_and(|home| {
                    home.is_absolute() && home.join("Applications") == applications
                }))
        {
            return Err(reject());
        }
        for path in [app, applications] {
            directory(path)?;
            writable(path)?;
        }
        Ok(Self {
            product,
            app: app.into(),
            applications: applications.into(),
        })
    }

    pub fn path(&self) -> &Path {
        &self.app
    }

    // Only the same running Resona binary can hand off an update. A random
    // process starting the executable with a worker switch is not sufficient.
    pub fn verify_parent(&self) -> io::Result<Parent> {
        // SAFETY: process IDs are returned by value. proc_pidpath writes at most
        // buffer.len() bytes to our initialized, properly sized array.
        let pid = unsafe { libc::getppid() };
        let mut buffer = [0u8; libc::PROC_PIDPATHINFO_MAXSIZE as usize];
        if pid <= 1
            || unsafe { libc::proc_pidpath(pid, buffer.as_mut_ptr().cast(), buffer.len() as u32) }
                <= 0
        {
            return Err(reject());
        }
        let exe = CStr::from_bytes_until_nul(&buffer).map_err(|_| reject())?;
        let parent = Parent(pid);
        if self.product.executable(self.path()).as_os_str().as_bytes() != exe.to_bytes()
            || parent.exited()
        {
            return Err(reject());
        }
        Ok(parent)
    }

    pub fn transaction(&self, token: &str) -> io::Result<Exchange> {
        if token.len() != 32 || !token.bytes().all(|x| x.is_ascii_hexdigit()) {
            return Err(reject());
        }
        let stage = self.applications.join(format!(".resona-upgrade-{token}"));
        let private = directory(&stage)?;
        // SAFETY: geteuid returns the calling user's ID by value.
        if private.mode() & 0o777 != 0o700
            || private.uid() != unsafe { libc::geteuid() }
            || fs::read_dir(&stage)?.count() != 1
        {
            return Err(reject());
        }
        let installed = Bundle::new(&self.applications, self.product)?;
        let candidate = Bundle::new(&stage, self.product)?;
        if installed.identity.0 != candidate.identity.0 || installed.identity == candidate.identity
        {
            return Err(reject());
        }
        let pair = Exchange {
            installed,
            candidate,
            exchanged: false,
        };
        pair.validate()?;
        Ok(pair)
    }
}

pub struct Parent(libc::pid_t);
impl Parent {
    pub fn exited(&self) -> bool {
        // SAFETY: getppid has no arguments.
        unsafe { libc::getppid() != self.0 }
    }
}

struct Bundle {
    product: Product,
    parent: PathBuf,
    fd: File,
    identity: (u64, u64),
}

fn file_id(m: &Metadata) -> (u64, u64) {
    (m.dev(), m.ino())
}

impl Bundle {
    fn new(parent: &Path, product: Product) -> io::Result<Self> {
        let fd = File::open(parent)?;
        let identity = file_id(&directory(&parent.join(product.bundle()))?);
        Ok(Self {
            product,
            parent: parent.into(),
            fd,
            identity,
        })
    }

    fn validate(&self) -> io::Result<()> {
        if file_id(&directory(&self.parent)?) != file_id(&self.fd.metadata()?)
            || file_id(&directory(&self.parent.join(self.product.bundle()))?) != self.identity
        {
            return Err(reject());
        }
        Ok(())
    }
}

pub struct Exchange {
    installed: Bundle,
    candidate: Bundle,
    exchanged: bool,
}

impl Exchange {
    pub fn staged(&self) -> PathBuf {
        self.candidate.parent.join(self.candidate.product.bundle())
    }

    pub fn validate(&self) -> io::Result<()> {
        self.installed.validate()?;
        self.candidate.validate()
    }

    // No fallback to a pair of renames. A volume without swap support leaves
    // the original bundle in place. The same operation serves as rollback.
    pub fn swap(&mut self) -> io::Result<()> {
        self.validate()?;
        // SAFETY: both owned directory descriptors are live, and both names
        // are static single components terminated by NUL.
        let status = unsafe {
            libc::renameatx_np(
                self.installed.fd.as_raw_fd(),
                self.installed.product.component().as_ptr(),
                self.candidate.fd.as_raw_fd(),
                self.candidate.product.component().as_ptr(),
                libc::RENAME_SWAP,
            )
        };
        if status != 0 {
            return Err(io::Error::last_os_error());
        }
        std::mem::swap(&mut self.installed.identity, &mut self.candidate.identity);
        self.exchanged = !self.exchanged;
        Ok(())
    }

    /// The caller verifies the old signature again before relinquishing it.
    pub fn discard_backup(self) -> io::Result<()> {
        if !self.exchanged {
            return Err(reject());
        }
        self.validate()?;
        fs::remove_dir_all(self.staged())?;
        fs::remove_dir(self.candidate.parent)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::DirBuilderExt;

    #[test]
    fn swapping_and_rolling_back_never_touches_the_other_channel() -> io::Result<()> {
        check_exchange(Product::Stable, Product::Test)?;
        check_exchange(Product::Test, Product::Stable)
    }

    fn check_exchange(product: Product, other: Product) -> io::Result<()> {
        let root = env::temp_dir()
            .canonicalize()?
            .join(format!("resona-swap-{}", std::process::id()));
        fs::DirBuilder::new().mode(0o700).create(&root)?;
        let token = "1234567890abcdef1234567890abcdef";
        let stage = root.join(format!(".resona-upgrade-{token}"));
        let app = root.join(product.bundle());
        let next = stage.join(product.bundle());
        fs::DirBuilder::new().mode(0o700).create(&stage)?;
        let untouched = root.join(other.bundle());
        for (dir, data) in [(&app, "old"), (&next, "new"), (&untouched, "other")] {
            fs::create_dir(dir)?;
            fs::write(dir.join("version"), data)?;
        }
        let installed = Installation {
            app: app.clone(),
            applications: root.clone(),
            product,
        };
        assert!(installed.transaction("../other").is_err());
        let mut pair = installed.transaction(token)?;
        pair.swap()?;
        assert_eq!(fs::read_to_string(app.join("version"))?, "new");
        assert_eq!(fs::read_to_string(next.join("version"))?, "old");
        pair.swap()?;
        assert_eq!(fs::read_to_string(app.join("version"))?, "old");
        pair.swap()?;
        pair.discard_backup()?;
        assert!(!stage.exists());
        assert_eq!(fs::read_to_string(untouched.join("version"))?, "other");
        assert_eq!(fs::read_to_string(app.join("version"))?, "new");
        fs::remove_dir_all(root)
    }
}
