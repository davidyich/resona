//! Inspect the test process's own floating window without a second window
//! behind it. The optional DWM comparison retains only an in-memory digest
//! of isolated points in transparent margins. It never saves screen images.
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::io;
use windows_sys::Win32::{
    Foundation::{HWND, POINT, RECT},
    Graphics::Gdi::*,
    UI::{HiDpi::GetDpiForWindow, WindowsAndMessaging::*},
};

fn id(window: &impl HasWindowHandle) -> io::Result<isize> {
    match window.window_handle().map_err(io::Error::other)?.as_raw() {
        RawWindowHandle::Win32(win) => Ok(win.hwnd.get()),
        _ => Err(io::Error::other("expected HWND")),
    }
}

/// Validate the final DWM result too. A native region and the D3D alpha
/// channel cannot by themselves catch a separate compositor backing layer.
pub struct MarginSample {
    points: Vec<(i32, i32)>,
    hash: std::collections::hash_map::RandomState,
    before: u64,
}

impl MarginSample {
    pub fn read(window: &impl HasWindowHandle, gap_from_bottom: Option<i32>) -> io::Result<Self> {
        let popup = id(window)? as HWND;
        check_single_popup(popup)?;
        // SAFETY: Coordinates come only from the live test popup. Skip the
        // inside of the panel and reject any point owned by the popup.
        unsafe {
            let mut r: RECT = std::mem::zeroed();
            if GetWindowRect(popup, &mut r) == 0 {
                return Err(io::Error::last_os_error());
            }
            let dpi = GetDpiForWindow(popup) as i32;
            let inset = (dpi * 3 + 48) / 96;
            let mut rows = vec![r.top + inset, r.bottom - inset];
            if let Some(gap) = gap_from_bottom {
                rows.push(r.bottom - (gap * dpi + 48) / 96);
            }
            let mut points = Vec::new();
            for y in rows {
                for x in [r.left + inset, (r.left + r.right) / 2, r.right - inset] {
                    if WindowFromPoint(POINT { x, y }) == popup {
                        return Err(io::Error::other("popup extends into clear margin"));
                    }
                    points.push((x, y));
                }
            }
            let mut sample = Self {
                points,
                hash: Default::default(),
                before: 0,
            };
            sample.before = sample.digest()?;
            // A live background can change independently of this process.
            // Diagnose that before showing the window. Keep the actual
            // before/after comparison strict even when the desktop moves.
            if IsWindowVisible(popup) == 0 {
                std::thread::sleep(std::time::Duration::from_millis(125));
                if sample.digest()? != sample.before {
                    return Err(io::Error::other(
                        "desktop changed at the margin points while the popup was still hidden",
                    ));
                }
            }
            Ok(sample)
        }
    }

    fn digest(&self) -> io::Result<u64> {
        use std::hash::{BuildHasher, Hasher};
        // SAFETY: Each successful acquisition is paired with ReleaseDC. Only
        // the six margin points and three optional menu-gap points are read.
        unsafe {
            let result = windows_sys::Win32::Graphics::Dwm::DwmFlush();
            if result < 0 {
                return Err(io::Error::other(format!("DwmFlush failed: {result:#x}")));
            }
            let dc = GetDC(std::ptr::null_mut());
            if dc.is_null() {
                return Err(io::Error::last_os_error());
            }
            let mut h = self.hash.build_hasher();
            let mut ok = true;
            for &(x, y) in &self.points {
                let pixel = GetPixel(dc, x, y);
                ok &= pixel != u32::MAX;
                h.write_u32(pixel);
            }
            ReleaseDC(std::ptr::null_mut(), dc);
            if !ok {
                return Err(io::Error::other("could not check DWM margin pixels"));
            }
            Ok(h.finish())
        }
    }

    fn verify_shown(self, popup: HWND) -> io::Result<()> {
        check_single_popup(popup)?;
        // SAFETY: The first visible frame must cover the same coordinates
        // as the clipped, pre-rendered scene whose margins we sampled.
        unsafe {
            let mut r: RECT = std::mem::zeroed();
            let mut pid = 0;
            GetWindowThreadProcessId(popup, &mut pid);
            if pid != std::process::id() || GetWindowRect(popup, &mut r) == 0 {
                return Err(io::Error::other("popup was not shown"));
            }
            let inset = (GetDpiForWindow(popup) as i32 * 3 + 48) / 96;
            if self.points[0] != (r.left + inset, r.top + inset)
                || self.points[5] != (r.right - inset, r.bottom - inset)
            {
                return Err(io::Error::other("popup moved on first presentation"));
            }
        }
        if self.digest()? != self.before {
            return Err(io::Error::other(
                "desktop changed in clear margins on first presentation",
            ));
        }
        Ok(())
    }

    pub fn verify_closed(self) -> io::Result<()> {
        let closed = self.digest()?;
        if closed != self.before {
            std::thread::sleep(std::time::Duration::from_millis(125));
            if self.digest()? != closed {
                return Err(io::Error::other(
                    "desktop changed again at the margin points after the popup was removed",
                ));
            }
            return Err(io::Error::other(
                "desktop changed under transparent margins after closing the popup",
            ));
        }
        Ok(())
    }
}
// The indicator and compact recorder tests each own exactly one visible window.
// A second backdrop is a failure even if its color happens to match the desktop.
fn check_single_popup(popup: HWND) -> io::Result<()> {
    struct Inspection {
        popup: HWND,
        extra: bool,
    }
    unsafe extern "system" fn inspect(window: HWND, data: isize) -> i32 {
        // SAFETY: EnumWindows runs synchronously. Inspect only visibility and
        // process identity, never the text or pixels of other applications.
        unsafe {
            let inspection = &mut *(data as *mut Inspection);
            let mut pid = 0;
            GetWindowThreadProcessId(window, &mut pid);
            if pid == std::process::id()
                && window != inspection.popup
                && IsWindowVisible(window) != 0
            {
                inspection.extra = true;
                return 0;
            }
        }
        1
    }
    let mut inspection = Inspection {
        popup,
        extra: false,
    };
    // SAFETY: The stack allocation lives through the synchronous enumeration.
    let ok = unsafe { EnumWindows(Some(inspect), std::ptr::from_mut(&mut inspection) as isize) };
    if inspection.extra {
        Err(io::Error::other(
            "unexpected extra visible window behind the floating surface",
        ))
    } else if ok == 0 {
        Err(io::Error::other(format!(
            "cannot enumerate visible popup windows: {}",
            io::Error::last_os_error()
        )))
    } else {
        Ok(())
    }
}

pub fn verify_indicator(
    window: &impl HasWindowHandle,
    width: i32,
    pixels: &[u8],
) -> io::Result<()> {
    let left = (252 - width) / 2;
    let right = 252 - left;
    let panel = crate::Island {
        left: left as f64,
        top: 12.,
        width: width as f64,
        height: 48.,
        radius: 24.,
        opacity: 1.,
    };
    verify_pixels(
        window,
        (252, 72),
        pixels,
        &[panel],
        true,
        &[
            (2, 2, false),
            (249, 69, false),
            (126, 6, false),
            (126, 65, false),
            (left + 2, 14, false),
            (right - 2, 14, false),
            (left + 2, 58, false),
            (right - 2, 58, false),
            (left - 3, 36, false),
            (right + 3, 36, false),
            (126, 16, true),
            (126, 54, true),
            (left + 9, 36, true),
            (right - 9, 36, true),
        ],
    )
}

/// The middle of the visible recorder in physical screen coordinates.
/// Check the visible surface, not the changing outer bounds of the HWND.
pub fn recorder_center(
    window: &impl HasWindowHandle,
    panel: &crate::Island,
) -> io::Result<(i32, i32)> {
    let hwnd = id(window)? as HWND;
    // SAFETY: GPUI keeps the popup alive while this handle is borrowed.
    unsafe {
        let mut bounds: RECT = std::mem::zeroed();
        if GetWindowRect(hwnd, &mut bounds) == 0 {
            return Err(io::Error::last_os_error());
        }
        let scale = f64::from(GetDpiForWindow(hwnd)) / 96.;
        Ok((
            bounds.left + ((panel.left + panel.width / 2.) * scale).round() as i32,
            bounds.top + ((panel.top + panel.height / 2.) * scale).round() as i32,
        ))
    }
}

pub struct FirstPresentation(std::thread::JoinHandle<io::Result<()>>);

impl FirstPresentation {
    pub fn check(self) -> io::Result<()> {
        self.0
            .join()
            .map_err(|_| io::Error::other("DWM observer panicked"))?
    }
}

/// Inspect the first submitted scene before any native show request.
pub fn verify_initial(
    window: &impl HasWindowHandle,
    width: u32,
    pixels: &[u8],
    panels: &[crate::Island],
) -> io::Result<FirstPresentation> {
    let handle = id(window)?;
    let popup = handle as HWND;
    check_single_popup(popup)?;
    // SAFETY: GPUI owns the live test popup throughout this synchronous check.
    unsafe {
        if IsWindowVisible(popup) != 0 {
            return Err(io::Error::other(
                "popup shown before its first clipped scene",
            ));
        }
        // Optional second run on a different part of the same monitor.
        // Only move the still-hidden test HWND, retaining its native region,
        // DPI, size and Z order. Never create a window behind it.
        if std::env::var("RESONA_PROBE_POSITION").as_deref() == Ok("alternate") {
            let monitor = MonitorFromWindow(popup, MONITOR_DEFAULTTONEAREST);
            let mut info: MONITORINFO = std::mem::zeroed();
            info.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
            let mut rect: RECT = std::mem::zeroed();
            if GetMonitorInfoW(monitor, &mut info) == 0 || GetWindowRect(popup, &mut rect) == 0 {
                return Err(io::Error::last_os_error());
            }
            let area = info.rcWork;
            let x = area.left + (area.right - area.left - (rect.right - rect.left)) / 6;
            let y = area.top + (area.bottom - area.top - (rect.bottom - rect.top)) / 3;
            if SetWindowPos(
                popup,
                std::ptr::null_mut(),
                x,
                y,
                0,
                0,
                SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOSIZE,
            ) == 0
            {
                return Err(io::Error::last_os_error());
            }
        }
        let dpi = GetDpiForWindow(popup);
        if width == 0 || dpi == 0 || panels.is_empty() {
            return Err(io::Error::other(format!(
                "empty initial popup scene, D3D width={width}, bytes={}, DPI={dpi}",
                pixels.len()
            )));
        }
        let scale = f64::from(dpi) / 96.;
        let mut r: RECT = std::mem::zeroed();
        if GetWindowRect(popup, &mut r) == 0
            || r.right - r.left != width as i32
            || pixels.len() != width as usize * (r.bottom - r.top) as usize * 4
        {
            return Err(io::Error::other("first scene does not cover the client"));
        }
        let region = CreateRectRgn(0, 0, 0, 0);
        if region.is_null() {
            return Err(io::Error::last_os_error());
        }
        let ready = GetWindowRgn(popup, region) != RGN_ERROR
            && PtInRegion(region, 1, 1) == 0
            && panels.iter().all(|p| {
                let x = ((p.left + p.width * 0.5) * scale).round() as i32;
                let y = ((p.top + p.height * 0.5) * scale).round() as i32;
                PtInRegion(region, x, y) != 0
                    && (0..r.right - r.left).contains(&x)
                    && (0..r.bottom - r.top).contains(&y)
                    && pixels[(y as usize * width as usize + x as usize) * 4 + 3] != 0
            });
        DeleteObject(region);
        if !ready {
            return Err(io::Error::other(
                "popup has no clipped, painted surface before show",
            ));
        }
        check_margins(pixels, width as i32, scale, panels)?;
        let margins = MarginSample::read(window, None)?;
        // ShowWindowAsync requires the GPUI thread to return to its message
        // loop. Observe visibility from a worker, then flush DWM immediately.
        Ok(FirstPresentation(std::thread::spawn(move || {
            let popup = handle as HWND;
            let start = std::time::Instant::now();
            while IsWindowVisible(popup) == 0 {
                if start.elapsed() >= std::time::Duration::from_secs(2) {
                    return Err(io::Error::other("popup was not shown"));
                }
                std::thread::sleep(std::time::Duration::from_millis(1));
            }
            margins.verify_shown(popup)
        })))
    }
}

pub fn verify_panels(
    window: &impl HasWindowHandle,
    size: (i32, i32),
    panels: &[crate::Island],
    pixels: &[u8],
) -> io::Result<()> {
    let (w, h) = size;
    let mut points = vec![
        (2, 2, false),
        (w - 2, h - 2, false),
        (w / 2, 3, false),
        (w / 2, h - 3, false),
    ];
    for panel in panels {
        let (l, t) = (panel.left as i32, panel.top as i32);
        let (r, b) = (l + panel.width as i32, t + panel.height as i32);
        let (x, y) = ((l + r) / 2, (t + b) / 2);
        points.extend([
            (l + 2, t + 2, false),
            (r - 2, t + 2, false),
            (l + 2, b - 2, false),
            (r - 2, b - 2, false),
            (x, t - 2, false),
            (x, b + 2, false),
            (l - 2, y, false),
            (r + 2, y, false),
            (x, t + 5, true),
            (x, b - 5, true),
            (l + 5, y, true),
            (r - 5, y, true),
        ]);
    }
    verify_pixels(window, size, pixels, panels, false, &points)
}

// Scan the entire GPU frame, not just the native region. Permit a single
// physical pixel of rounded-edge antialiasing on fractional display scales.
fn check_margins(
    pixels: &[u8],
    width: i32,
    scale: f64,
    panels: &[crate::Island],
) -> io::Result<()> {
    for (index, rgba) in pixels.as_chunks::<4>().0.iter().enumerate() {
        if rgba[3] == 0 {
            continue;
        }
        let x = (index % width as usize) as f64 + 0.5;
        let y = (index / width as usize) as f64 + 0.5;
        let inside = panels.iter().any(|panel| {
            let r = panel.radius.min(panel.width * 0.5).min(panel.height * 0.5) * scale;
            let half_x = panel.width * scale * 0.5;
            let half_y = panel.height * scale * 0.5;
            let dx = ((x - panel.left * scale - half_x).abs() - half_x + r).max(0.);
            let dy = ((y - panel.top * scale - half_y).abs() - half_y + r).max(0.);
            dx * dx + dy * dy <= (r + 1.) * (r + 1.)
        });
        if !inside {
            return Err(io::Error::other(format!(
                "visible layer outside panel at {x},{y}, alpha={}",
                rgba[3]
            )));
        }
    }
    Ok(())
}

fn verify_pixels(
    window: &impl HasWindowHandle,
    size: (i32, i32),
    pixels: &[u8],
    panels: &[crate::Island],
    passive: bool,
    samples: &[(i32, i32, bool)],
) -> io::Result<()> {
    let popup = id(window)? as HWND;
    check_single_popup(popup)?;
    // SAFETY: The borrowed popup is live for this call and the temporary
    // region is released on both success and error.
    unsafe {
        if IsWindowVisible(popup) == 0 {
            return Err(io::Error::other("fixture window hidden"));
        }
        if GetForegroundWindow() == popup
            || (passive && GetWindowLongPtrW(popup, GWL_EXSTYLE) & WS_EX_NOACTIVATE as isize == 0)
        {
            return Err(io::Error::other("popup can take focus"));
        }
        let mut r: RECT = std::mem::zeroed();
        if GetWindowRect(popup, &mut r) == 0 {
            return Err(io::Error::other(format!(
                "cannot get popup bounds: {}",
                io::Error::last_os_error()
            )));
        }
        let dpi = GetDpiForWindow(popup) as i32;
        let scale = |v: i32| (v * dpi + 48) / 96;
        if r.right - r.left != scale(size.0) || r.bottom - r.top != scale(size.1) {
            return Err(io::Error::other(format!(
                "unexpected dimensions {} x {}",
                r.right - r.left,
                r.bottom - r.top
            )));
        }
        let (width, height) = (r.right - r.left, r.bottom - r.top);
        if pixels.len() != width as usize * height as usize * 4 {
            return Err(io::Error::other("D3D target and popup sizes differ"));
        }
        check_margins(pixels, width, f64::from(dpi) / 96., panels)?;
        let reg = CreateRectRgn(0, 0, 0, 0);
        if reg.is_null() {
            return Err(io::Error::other(format!(
                "cannot allocate inspection region: {}",
                io::Error::last_os_error()
            )));
        }
        let check = (|| {
            if GetWindowRgn(popup, reg) == RGN_ERROR {
                return Err(io::Error::other(format!(
                    "missing native popup region at {width}x{height}, dpi={dpi}: {}",
                    io::Error::last_os_error()
                )));
            }
            // A binary HRGN through the middle of the GPU coverage ramp
            // turns a smooth pill into a staircase on the actual desktop.
            for (y, row) in pixels.chunks_exact(width as usize * 4).enumerate() {
                for (x, pixel) in row.chunks_exact(4).enumerate() {
                    if pixel[3] == 0 {
                        continue;
                    }
                    if PtInRegion(reg, x as i32, y as i32) == 0 {
                        return Err(io::Error::other(format!(
                            "window clips GPU coverage at {x},{y}, alpha={}, dpi={dpi}",
                            pixel[3]
                        )));
                    }
                }
            }
            for &(u, v, inside) in samples {
                let (x, y) = (scale(u), scale(v));
                if (PtInRegion(reg, x, y) != 0) != inside {
                    return Err(io::Error::other(format!("wrong native region at {u},{v}")));
                }
                let point = POINT {
                    x: r.left + x,
                    y: r.top + y,
                };
                if (WindowFromPoint(point) == popup) != inside {
                    return Err(io::Error::other(format!("incorrect hit test at {u},{v}")));
                }
                if x < 0 || y < 0 || x >= width || y >= height {
                    return Err(io::Error::other("unexpected client size"));
                }
                let offset = (y as usize * width as usize + x as usize) * 4;
                let alpha = pixels[offset + 3];
                if (alpha > 0) != inside {
                    return Err(io::Error::other(format!(
                        "alpha={alpha} at {u},{v}, inside={inside}"
                    )));
                }
            }
            Ok(())
        })();
        DeleteObject(reg);
        check
    }
}
