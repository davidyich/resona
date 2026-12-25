use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::io;

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Panel {
    pub width: i32,
    pub height: i32,
    pub pinned: bool,
    pub taskbar: bool,
    /// Which edge of the previous window holds the collapsed recorder.
    pub below: bool,
}

// Measure from the recorder, even when the previous frame also contained
// a menu or a progress pill. All distances are in the same display units.
fn anchored_top(
    top: f64,
    bottom: f64,
    previously_below: bool,
    area: f64,
    bar: f64,
    height: f64,
) -> (f64, bool) {
    let anchor = if previously_below { top } else { bottom - bar };
    let above = anchor;
    let below = area - anchor - bar;
    let extend_down = above < height - bar && below > above;
    let origin = if extend_down {
        anchor
    } else {
        anchor + bar - height
    };
    (origin.clamp(0., (area - height).max(0.)), extend_down)
}

#[cfg(windows)]
use windows_sys::Win32::{
    Foundation::{HWND, RECT},
    Graphics::Gdi::*,
    UI::{HiDpi::GetDpiForWindow, WindowsAndMessaging::*},
};
#[cfg(windows)]
fn native(window: &impl HasWindowHandle) -> io::Result<HWND> {
    match window.window_handle().map_err(io::Error::other)?.as_raw() {
        RawWindowHandle::Win32(win) => Ok(win.hwnd.get() as _),
        _ => Err(io::Error::other("expected HWND")),
    }
}
#[cfg(windows)]
pub fn visible(window: &impl HasWindowHandle) -> bool {
    // SAFETY: Query only while the platform handle is borrowed.
    native(window).is_ok_and(|hwnd| unsafe { IsWindowVisible(hwnd) != 0 && IsIconic(hwnd) == 0 })
}

/// Use Windows' restoration bounds, including the correct monitor and work
/// area. GPUI 0.3's zoom() always maximizes an already visible HWND.
#[cfg(windows)]
pub fn toggle_maximize(window: &impl HasWindowHandle) {
    let Ok(hwnd) = native(window) else { return };
    // SAFETY: The live GPUI window owns this HWND. Queue the system command
    // so synchronous WM_SIZE callbacks cannot re-enter the click handler.
    unsafe {
        let command = if IsZoomed(hwnd) != 0 {
            SC_RESTORE
        } else {
            SC_MAXIMIZE
        };
        PostMessageW(hwnd, WM_SYSCOMMAND, command as usize, 0);
    }
}

#[cfg(windows)]
pub fn present_inactive(window: &impl HasWindowHandle) -> io::Result<()> {
    let hwnd = native(window)?;
    // SAFETY: GPUI owns the live popup, which must not steal keyboard input.
    unsafe {
        ShowWindowAsync(hwnd, SW_SHOWNOACTIVATE);
    }
    Ok(())
}

#[cfg(windows)]
pub fn present(window: &impl HasWindowHandle, show: bool) -> io::Result<()> {
    let hwnd = native(window)?;
    // SAFETY: Avoid re-entering the GPUI window while handling a tray command.
    unsafe {
        let mode = if !show {
            SW_HIDE
        } else if IsIconic(hwnd) != 0 {
            SW_RESTORE
        } else {
            SW_SHOW
        };
        ShowWindowAsync(hwnd, mode);
    }
    Ok(())
}

#[cfg(windows)]
pub fn resize_panel(window: &impl HasWindowHandle, width: f64, height: f64) -> io::Result<()> {
    let hwnd = native(window)?;
    // SAFETY: Resize only the caller's borderless popup. Keep its origin and
    // z-order unchanged; all dimensions use its current DPI.
    unsafe {
        let scale = f64::from(GetDpiForWindow(hwnd)) / 96.;
        if SetWindowPos(
            hwnd,
            std::ptr::null_mut(),
            0,
            0,
            (width * scale).round() as i32,
            (height * scale).round() as i32,
            SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE,
        ) == 0
        {
            return Err(io::Error::last_os_error());
        }
    }
    Ok(())
}

#[cfg(windows)]
pub fn place(window: &impl HasWindowHandle, layout: Panel) -> io::Result<bool> {
    let hwnd = native(window)?;
    // SAFETY: The caller owns this popup. Work-area coordinates are in the
    // window's per-monitor DPI context. No global desktop state is changed.
    unsafe {
        let mut current: RECT = std::mem::zeroed();
        let monitor = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
        let mut info = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..std::mem::zeroed()
        };
        if GetMonitorInfoW(monitor, &mut info) == 0 || GetWindowRect(hwnd, &mut current) == 0 {
            return Err(io::Error::last_os_error());
        }
        let area = info.rcWork;
        let dpi = GetDpiForWindow(hwnd) as i32;
        let px = |v: i32| (v * dpi + 48) / 96;
        let w = px(layout.width).min(area.right - area.left);
        let h = px(layout.height).min(area.bottom - area.top);
        let x = ((current.left + current.right - w) / 2).clamp(area.left, area.right - w);
        // Pinning and taskbar changes must not re-anchor a recorder that
        // the user has just resized. Preserve its origin when size is stable.
        let (offset, below) =
            if w == current.right - current.left && h == current.bottom - current.top {
                (
                    f64::from((current.top - area.top).clamp(0, area.bottom - area.top - h)),
                    layout.below,
                )
            } else {
                anchored_top(
                    (current.top - area.top).into(),
                    (current.bottom - area.top).into(),
                    layout.below,
                    (area.bottom - area.top).into(),
                    px(76).into(),
                    h.into(),
                )
            };
        let y = area.top + offset as i32;
        let style = GetWindowLongPtrW(hwnd, GWL_STYLE);
        let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
        let group = if layout.taskbar {
            WS_EX_APPWINDOW
        } else {
            WS_EX_TOOLWINDOW
        };
        SetWindowLongPtrW(
            hwnd,
            GWL_EXSTYLE,
            (ex & !((WS_EX_TOOLWINDOW | WS_EX_APPWINDOW | WS_EX_NOACTIVATE) as isize))
                | group as isize,
        );
        SetWindowLongPtrW(
            hwnd,
            GWL_STYLE,
            (style & !((WS_CAPTION | WS_THICKFRAME) as isize)) | WS_POPUP as isize,
        );
        if SetWindowPos(
            hwnd,
            if layout.pinned {
                HWND_TOPMOST
            } else {
                HWND_NOTOPMOST
            },
            x,
            y,
            w,
            h,
            SWP_FRAMECHANGED | SWP_NOACTIVATE,
        ) == 0
        {
            return Err(io::Error::last_os_error());
        }
        Ok(below)
    }
}

#[cfg(target_os = "macos")]
use objc2::{msg_send, runtime::AnyObject};

#[cfg(target_os = "macos")]
fn native(window: &impl HasWindowHandle) -> io::Result<*mut AnyObject> {
    let RawWindowHandle::AppKit(raw) = window.window_handle().map_err(io::Error::other)?.as_raw()
    else {
        return Err(io::Error::other("expected NSView"));
    };
    // SAFETY: Called synchronously on the GPUI main thread with its live NSView.
    let ns: *mut AnyObject = unsafe { msg_send![raw.ns_view.as_ptr() as *mut AnyObject, window] };
    if ns.is_null() {
        return Err(io::Error::other("NSView has no window"));
    }
    Ok(ns)
}

/// GPUI uses a titled NSPanel even when `titlebar` is None. A transparent
/// Metal layer does not remove AppKit's theme frame or its full-window shadow.
/// Every detached overlay must clear that frame independently of its material.
#[cfg(target_os = "macos")]
pub(crate) fn prepare_floating(window: &impl HasWindowHandle) -> io::Result<()> {
    use objc2::class;
    use objc2_foundation::NSRect;
    let ns = native(window)?;
    // SAFETY: GPUI owns the live borderless popup. These synchronous AppKit
    // calls run on its main thread before the first presentation and after
    // any OS-driven style change. Keep the existing frame and event behavior.
    unsafe {
        const NONACTIVATING_PANEL: usize = 1 << 7;
        let style: usize = msg_send![ns, styleMask];
        if style != NONACTIVATING_PANEL {
            let frame: NSRect = msg_send![ns, frame];
            let _: () = msg_send![ns, setStyleMask: NONACTIVATING_PANEL];
            let _: () = msg_send![ns, setFrame:frame, display:false];
        }
        let clear: *mut AnyObject = msg_send![class!(NSColor), clearColor];
        let _: () = msg_send![ns, setOpaque:false];
        let _: () = msg_send![ns, setHasShadow:false];
        let _: () = msg_send![ns, setBackgroundColor:clear];
    }
    Ok(())
}

#[cfg(all(target_os = "macos", feature = "pixel-probe"))]
pub fn position_floating_probe(window: &impl HasWindowHandle) -> io::Result<()> {
    use objc2_foundation::{NSPoint, NSRect};
    let ns = native(window)?;
    // SAFETY: Reposition only the probe's own window. Never activate or move
    // another application's window or create a synthetic backing surface.
    unsafe {
        let screen: *mut AnyObject = msg_send![ns, screen];
        if screen.is_null() {
            return Err(io::Error::other("probe window has no screen"));
        }
        let area: NSRect = msg_send![screen, visibleFrame];
        let frame: NSRect = msg_send![ns, frame];
        let point = NSPoint::new(
            area.origin.x + (area.size.width - frame.size.width) * 0.5,
            area.origin.y + area.size.height - frame.size.height - 80.,
        );
        let _: () = msg_send![ns, setFrameOrigin:point];
    }
    Ok(())
}

#[cfg(all(target_os = "macos", feature = "pixel-probe"))]
pub fn floating_frame_probe(
    window: &impl HasWindowHandle,
) -> io::Result<(isize, usize, bool, bool, f64)> {
    let ns = native(window)?;
    // SAFETY: Read only AppKit values from the caller's live window.
    unsafe {
        let number: isize = msg_send![ns, windowNumber];
        let style: usize = msg_send![ns, styleMask];
        let opaque: bool = msg_send![ns, isOpaque];
        let shadow: bool = msg_send![ns, hasShadow];
        let color: *mut AnyObject = msg_send![ns, backgroundColor];
        let alpha: f64 = msg_send![color, alphaComponent];
        Ok((number, style, opaque, shadow, alpha))
    }
}
#[cfg(target_os = "macos")]
pub fn visible(window: &impl HasWindowHandle) -> bool {
    native(window).is_ok_and(|ns| unsafe {
        let visible: bool = msg_send![ns, isVisible];
        let mini: bool = msg_send![ns, isMiniaturized];
        visible && !mini
    })
}
#[cfg(target_os = "macos")]
pub fn present_inactive(window: &impl HasWindowHandle) -> io::Result<()> {
    let ns = native(window)?;
    // SAFETY: Called on AppKit's main thread with the borrowed window.
    unsafe {
        let _: () = msg_send![ns, orderFront:std::ptr::null_mut::<AnyObject>()];
    }
    Ok(())
}

#[cfg(target_os = "macos")]
pub fn present(window: &impl HasWindowHandle, show: bool) -> io::Result<()> {
    let ns = native(window)?;
    // SAFETY: NSWindow ordering calls with nil sender, only on AppKit's main thread.
    unsafe {
        let nil = std::ptr::null_mut::<AnyObject>();
        if show {
            let mini: bool = msg_send![ns, isMiniaturized];
            if mini {
                let _: () = msg_send![ns,deminiaturize:nil];
            }
            let _: () = msg_send![ns,makeKeyAndOrderFront:nil];
        } else {
            let _: () = msg_send![ns,orderOut:nil];
        }
    }
    Ok(())
}

#[cfg(target_os = "macos")]
pub fn resize_panel(window: &impl HasWindowHandle, width: f64, height: f64) -> io::Result<()> {
    use objc2_foundation::NSRect;
    let ns = native(window)?;
    // SAFETY: A borderless popup's frame equals its content frame. Cocoa
    // uses a bottom-left origin, so compensate to keep the top-left fixed.
    unsafe {
        let mut frame: NSRect = msg_send![ns, frame];
        frame.origin.y += frame.size.height - height;
        frame.size.width = width;
        frame.size.height = height;
        let _: () = msg_send![ns, setFrame:frame, display:true];
    }
    Ok(())
}

#[cfg(target_os = "macos")]
pub fn place(window: &impl HasWindowHandle, layout: Panel) -> io::Result<bool> {
    use objc2_foundation::NSRect;
    let ns = native(window)?;
    // SAFETY: NSWindow frames and NSScreen.visibleFrame use Cocoa points,
    // with an upward y axis. Pinning uses NSFloatingWindowLevel.
    unsafe {
        let _: () = msg_send![ns,setHasShadow:false];
        let _: () = msg_send![ns,setLevel:if layout.pinned{3isize}else{0isize}];
        let mut r: NSRect = msg_send![ns, frame];
        let screen: *mut AnyObject = msg_send![ns, screen];
        if screen.is_null() {
            return Err(io::Error::other("no screen for compact window"));
        }
        let area: NSRect = msg_send![screen, visibleFrame];
        let w = f64::from(layout.width).min(area.size.width);
        let h = f64::from(layout.height).min(area.size.height);
        r.origin.x = (r.origin.x + (r.size.width - w) * 0.5)
            .clamp(area.origin.x, area.origin.x + area.size.width - w);
        let screen_top = area.origin.y + area.size.height;
        let (offset, below) = if w == r.size.width && h == r.size.height {
            (
                (screen_top - r.origin.y - h).clamp(0., area.size.height - h),
                layout.below,
            )
        } else {
            anchored_top(
                screen_top - r.origin.y - r.size.height,
                screen_top - r.origin.y,
                layout.below,
                area.size.height,
                76.,
                h,
            )
        };
        r.origin.y = screen_top - offset - h;
        r.size.width = w;
        r.size.height = h;
        let _: () = msg_send![ns,setFrame:r, display:true];
        Ok(below)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recorder_keeps_its_anchor_when_progress_and_menu_switch_sides() {
        for scale in [1.0_f64, 1.25, 1.5, 2.] {
            let px = |v: f64| (v * scale).round();
            for start in [0., 29., 30., 96., 292., 305., 322., 634.] {
                let bar = px(76.);
                let anchor = px(start);
                let mut top = anchor;
                let mut bottom = top + bar;
                let mut down = false;
                for height in [106., 398., 368., 76., 322., 106., 76.] {
                    let h = px(height);
                    (top, down) = anchored_top(top, bottom, down, px(800.), bar, h);
                    bottom = top + h;
                    assert_eq!(down, anchor < h - bar);
                    assert_eq!(if down { top } else { bottom - bar }, anchor);
                    assert!(top >= 0. && bottom <= px(800.));
                }
            }
        }
    }

    #[test]
    fn moving_to_a_shorter_screen_keeps_all_panels_visible() {
        assert_eq!(anchored_top(-6., 70., false, 430., 76., 398.), (0., true));
        assert_eq!(
            anchored_top(381., 457., true, 430., 76., 398.),
            (32., false)
        );
    }
}
