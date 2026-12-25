//! Native composition and window ownership for GPUI overlays.
#![deny(unsafe_op_in_unsafe_fn)]

use raw_window_handle::HasWindowHandle;
use std::{io, sync::OnceLock};
#[cfg(target_os = "macos")]
mod backdrop;
#[cfg(target_os = "macos")]
pub use backdrop::LibraryBackdrop;
mod clipboard;
pub use clipboard::clipboard_html;
mod placement;
#[cfg(windows)]
mod toast;
#[cfg(windows)]
pub use toast::Reminder;
#[cfg(target_os = "macos")]
mod notification;
#[cfg(target_os = "macos")]
pub use notification::Reminder;
#[cfg(target_os = "macos")]
pub mod mac_update;
mod owner;
#[cfg(target_os = "macos")]
pub mod permissions;
pub mod preferences;
#[cfg(windows)]
pub mod shell_link;
pub mod startup;
pub use owner::owner_exited;
#[cfg(windows)]
pub use placement::toggle_maximize;
pub use placement::{Panel, place, present, present_inactive, resize_panel, visible};
#[cfg(all(target_os = "macos", feature = "pixel-probe"))]
pub use placement::{floating_frame_probe, position_floating_probe};
#[cfg(windows)]
mod dispatcher;
#[cfg(all(windows, feature = "pixel-probe"))]
pub mod probe;
#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub use dispatcher::shutdown_materials;
#[cfg(windows)]
pub use windows::start_update_installer;

/// The main window uses a system backdrop. Never set these attributes on
/// clipped popups, which have a separate composition target per surface.
#[cfg(windows)]
pub fn library_backdrop(window: &impl HasWindowHandle, enabled: bool, dark: bool) -> bool {
    use windows_sys::Win32::Graphics::Dwm::*;
    let Ok(handle) = window.window_handle() else {
        return false;
    };
    let raw_window_handle::RawWindowHandle::Win32(raw) = handle.as_raw() else {
        return false;
    };
    let hwnd = raw.hwnd.get() as _;
    let mode = if enabled {
        DWMSBT_TRANSIENTWINDOW
    } else {
        DWMSBT_NONE
    };
    // SAFETY: GPUI keeps the HWND alive through both synchronous calls. All
    // attributes below use the same four-byte layout as a Win32 BOOL or enum.
    unsafe {
        let set = |attribute: i32, value: i32| {
            DwmSetWindowAttribute(
                hwnd,
                attribute as u32,
                std::ptr::from_ref(&value).cast(),
                size_of::<i32>() as u32,
            ) >= 0
        };
        set(DWMWA_USE_IMMERSIVE_DARK_MODE, i32::from(dark));
        if !set(DWMWA_SYSTEMBACKDROP_TYPE, mode) || !enabled {
            return false;
        }
        let mut current = DWMSBT_NONE;
        DwmGetWindowAttribute(
            hwnd,
            DWMWA_SYSTEMBACKDROP_TYPE as u32,
            std::ptr::from_mut(&mut current).cast(),
            size_of::<i32>() as u32,
        ) >= 0
            && current == mode
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Island {
    pub left: f64,
    pub top: f64,
    pub width: f64,
    pub height: f64,
    pub radius: f64,
    pub opacity: f64,
}

fn materials() -> Option<&'static libloading::Library> {
    static BRUSH: OnceLock<Option<libloading::Library>> = OnceLock::new();
    BRUSH
        .get_or_init(|| {
            let exe = std::env::current_exe().ok()?;
            let base = exe.parent()?;
            let path = if cfg!(windows) {
                base.join("bin/resona_window.dll")
            } else {
                base.parent()?.join("Resources/bin/libresona_window.dylib")
            };
            // SAFETY: Load only the application's bundled native material helper.
            // Its exports and initialization are defined in native/window.
            unsafe { libloading::Library::new(path).ok() }
        })
        .as_ref()
}

#[derive(Default)]
pub struct Surface {
    #[cfg(windows)]
    state: windows::State,
}

impl Surface {
    /// Apply geometry before showing a floating window. A native region is
    /// required on Windows even when the requested material is unavailable.
    pub fn apply(
        &mut self,
        window: &impl HasWindowHandle,
        rects: &[Island],
        glass: bool,
    ) -> io::Result<bool> {
        if rects.len() > 16
            || rects.iter().any(|r| {
                [r.left, r.top, r.width, r.height, r.radius]
                    .iter()
                    .any(|v| !v.is_finite() || v.abs() > 2048.)
                    || r.width < 0.
                    || r.height < 0.
                    || r.radius < 0.
                    || !(0.0..=1.0).contains(&r.opacity)
            })
        {
            return Err(io::Error::other("Invalid overlay bounds"));
        }
        let handle = window.window_handle().map_err(io::Error::other)?;
        #[cfg(windows)]
        if let raw_window_handle::RawWindowHandle::Win32(win) = handle.as_raw() {
            return self.state.apply(win.hwnd.get(), rects, glass);
        }
        #[cfg(target_os = "macos")]
        if let raw_window_handle::RawWindowHandle::AppKit(view) = handle.as_raw() {
            type Paint = unsafe extern "C" fn(usize, i32, f64, f64, f64, f64, f64, f64);
            // This must run even in solid mode or without the blur helper.
            // Otherwise AppKit paints a second rounded window around the UI.
            placement::prepare_floating(window)?;
            let Some(lib) = materials() else {
                return Ok(false);
            };
            // SAFETY: GPUI owns a Metal view inside the NSWindow content
            // view. Underlay slots must be siblings behind Metal, never
            // subviews on top of it. Both views live through this call.
            unsafe {
                use objc2::{msg_send, runtime::AnyObject};
                let metal = view.ns_view.as_ptr() as *mut AnyObject;
                let host: *mut AnyObject = msg_send![metal, superview];
                if host.is_null() {
                    return Ok(false);
                }
                let paint = lib
                    .get::<Paint>(b"resona_material\0")
                    .map_err(io::Error::other)?;
                for slot in 0..16 {
                    if let Some(r) = rects.get(slot).filter(|_| glass) {
                        paint(
                            host as usize,
                            slot as i32,
                            r.left,
                            r.top,
                            r.width,
                            r.height,
                            r.radius,
                            r.opacity,
                        );
                    } else {
                        paint(host as usize, slot as i32, 0., 0., 0., 0., 0., 0.);
                    }
                }
            }
            return Ok(glass);
        }
        Err(io::Error::other("Unsupported window handle"))
    }

    #[cfg(windows)]
    pub fn place_indicator(
        &mut self,
        window: &impl HasWindowHandle,
        display: Option<u64>,
    ) -> io::Result<()> {
        let handle = window.window_handle().map_err(io::Error::other)?;
        if let raw_window_handle::RawWindowHandle::Win32(win) = handle.as_raw() {
            return windows::place_indicator(win.hwnd.get(), display);
        }
        Err(io::Error::other("Expected a Windows popup"))
    }
}
