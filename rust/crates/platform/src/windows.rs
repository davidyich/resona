use super::{Island, materials};
use std::io;
use windows_sys::Win32::{
    Foundation::{HWND, POINT, RECT},
    Graphics::Gdi::*,
    UI::{HiDpi::*, WindowsAndMessaging::*},
};

/// Keep Windows' normal download and publisher checks. Wait for the shell
/// to launch the installer before the caller releases the application.
pub fn start_update_installer(
    installer: &std::path::Path,
    directory: &std::path::Path,
) -> io::Result<()> {
    use std::{ffi::OsStr, os::windows::ffi::OsStrExt};
    use windows_sys::Win32::{
        Foundation::{CloseHandle, ERROR_CANCELLED, WAIT_TIMEOUT},
        System::Threading::WaitForSingleObject,
        UI::Input::KeyboardAndMouse::GetActiveWindow,
        UI::Shell::{
            SEE_MASK_NOASYNC, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW, ShellExecuteExW,
        },
    };
    if !installer.is_absolute()
        || !directory.is_absolute()
        || installer.extension() != Some(OsStr::new("exe"))
    {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let file: Vec<_> = installer.as_os_str().encode_wide().chain([0]).collect();
    // NSIS requires /D to be the final argument, unquoted even with spaces.
    let params: Vec<_> = "/UPDATE /D="
        .encode_utf16()
        .chain(directory.as_os_str().encode_wide())
        .chain([0])
        .collect();
    // SAFETY: the structure is zero-initialized, both strings are terminated
    // and live throughout the call. We own the returned process handle.
    unsafe {
        let mut info: SHELLEXECUTEINFOW = std::mem::zeroed();
        info.cbSize = std::mem::size_of_val(&info) as u32;
        // The active window on this GUI thread is the library, checked by
        // ready_to_open. Own any Windows download prompt so it stays in front.
        info.hwnd = GetActiveWindow();
        if info.hwnd.is_null() {
            return Err(io::Error::other("No active library window"));
        }
        info.fMask = SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC;
        info.lpFile = file.as_ptr();
        info.lpParameters = params.as_ptr();
        info.nShow = SW_SHOWNORMAL;
        if ShellExecuteExW(&mut info) == 0 {
            let error = io::Error::last_os_error();
            return Err(if error.raw_os_error() == Some(ERROR_CANCELLED as i32) {
                io::ErrorKind::Interrupted.into()
            } else {
                error
            });
        }
        let process = info.hProcess;
        if process.is_null() {
            return Err(io::Error::other("No installer process"));
        }
        let running = WaitForSingleObject(process, 0) == WAIT_TIMEOUT;
        CloseHandle(process);
        if !running {
            return Err(io::Error::other("Installer exited before handoff"));
        }
    }
    Ok(())
}

struct Region(HRGN);
impl Region {
    fn new(raw: HRGN) -> io::Result<Self> {
        if raw.is_null() {
            Err(io::Error::last_os_error())
        } else {
            Ok(Self(raw))
        }
    }

    // A GDI round rect rasterizes its own ellipse, cutting individual pixels
    // out of the D3D coverage ramp. Build the binary guard from physical pixel
    // centres instead. The extra pixel is never painted by GPUI or Composition.
    fn include(&self, panel: &Island, scale: f64, dx: i32, dy: i32) -> io::Result<()> {
        let left = panel.left * scale;
        let top = panel.top * scale;
        let right = left + panel.width * scale;
        let bottom = top + panel.height * scale;
        let radius = panel.radius.min(panel.width / 2.).min(panel.height / 2.) * scale;
        let outer = radius + 1.;
        let from = (top - 1.5).ceil() as i32;
        let until = (bottom + 0.5).floor() as i32 + 1;
        // SAFETY: Both GDI handles belong to this thread. CombineRgn copies
        // the band before we reuse it. Only a change of geometry runs this loop.
        unsafe {
            let band = Region::new(CreateRectRgn(0, 0, 0, 0))?;
            let mut first = from;
            while first < until {
                let center = f64::from(first) + 0.5;
                let distance = (top + radius - center)
                    .max(center - bottom + radius)
                    .max(0.);
                let half = (outer * outer - distance * distance).max(0.).sqrt();
                let x0 = (left + radius - half - 0.5).ceil() as i32;
                let x1 = (right - radius + half - 0.5).floor() as i32 + 1;
                let end = if distance == 0. {
                    // The straight middle of the window is a single rectangle.
                    (bottom - radius + 0.5).floor() as i32
                } else {
                    first + 1
                };
                if SetRectRgn(band.0, dx + x0, dy + first, dx + x1, dy + end) == 0
                    || CombineRgn(self.0, self.0, band.0, RGN_OR) == RGN_ERROR
                {
                    return Err(io::Error::last_os_error());
                }
                first = end;
            }
        }
        Ok(())
    }
}

impl Drop for Region {
    fn drop(&mut self) {
        // SAFETY: Owned GDI handle. SetWindowRgn takes ownership on success.
        unsafe {
            DeleteObject(self.0);
        }
    }
}

#[derive(Default)]
pub(super) struct State {
    material: Option<isize>,
    last: Option<(isize, u32, Vec<Island>, bool)>,
}

impl State {
    fn clear(&mut self) {
        if let Some(handle) = self.material.take()
            && let Some(lib) = materials()
        {
            type Release = unsafe extern "C" fn(usize);
            // SAFETY: release erases a key from the helper's per-HWND map.
            unsafe {
                if let Ok(release) = lib.get::<Release>(b"resona_material_release\0") {
                    release(handle as usize);
                }
            }
        }
    }

    pub(super) fn apply(&mut self, id: isize, rects: &[Island], glass: bool) -> io::Result<bool> {
        let hwnd = id as HWND;
        // SAFETY: GPUI supplies a live HWND for the current thread. The region,
        // POINT and RECT out parameters are local, correctly aligned objects.
        unsafe {
            let dpi = GetDpiForWindow(hwnd);
            if dpi == 0 {
                return Err(io::Error::last_os_error());
            }
            // A frame-style change can clear the HRGN on resize, even
            // when the final animated rectangle equals the previous one.
            let mut bounds: RECT = std::mem::zeroed();
            if let Some((old, scale, previous, enabled)) = &self.last
                && *old == id
                && *scale == dpi
                && *enabled == glass
                && previous == rects
                && GetWindowRgnBox(hwnd, &mut bounds) != RGN_ERROR
            {
                return Ok(self.material.is_some());
            }
            let scale = f64::from(dpi) / 96.;
            let mut origin = POINT { x: 0, y: 0 };
            if GetWindowRect(hwnd, &mut bounds) == 0 || ClientToScreen(hwnd, &mut origin) == 0 {
                return Err(io::Error::last_os_error());
            }
            let dx = origin.x - bounds.left;
            let dy = origin.y - bounds.top;
            let union = Region::new(CreateRectRgn(0, 0, 0, 0))?;
            let mut data = Vec::with_capacity(rects.len() * 6);
            for r in rects
                .iter()
                .filter(|r| r.width > 0. && r.height > 0. && r.opacity > 0.)
            {
                union.include(r, scale, dx, dy)?;
                data.extend_from_slice(&[
                    r.left * scale,
                    r.top * scale,
                    r.width * scale,
                    r.height * scale,
                    r.radius * scale,
                    r.opacity,
                ]);
            }
            let old = Region::new(CreateRectRgn(0, 0, 0, 0))?;
            if GetWindowRgn(hwnd, old.0) == RGN_ERROR || EqualRgn(old.0, union.0) == 0 {
                if SetWindowRgn(hwnd, union.0, 1) == 0 {
                    return Err(io::Error::last_os_error());
                }
                std::mem::forget(union);
            }
            if self.material != Some(id) {
                self.clear();
            }
            type Paint = unsafe extern "C" fn(usize, *const f64, i32) -> i32;
            // Each surface contributes exactly six doubles. The native helper
            // copies the geometry synchronously before this vector is dropped.
            if glass
                && !data.is_empty()
                && let Some(lib) = materials()
                && super::dispatcher::ensure_queue()
                && let Ok(paint) = lib.get::<Paint>(b"resona_material\0")
                && paint(id as usize, data.as_ptr(), (data.len() / 6) as i32) != 0
            {
                self.material = Some(id);
            } else {
                self.clear();
            }
            self.last = Some((id, dpi, rects.to_vec(), glass));
            Ok(self.material.is_some())
        }
    }
}

impl Drop for State {
    fn drop(&mut self) {
        self.clear();
    }
}

pub(super) fn place_indicator(id: isize, display: Option<u64>) -> io::Result<()> {
    let hwnd = id as HWND;
    // SAFETY: The UI thread owns the live popup. GetMonitorInfoW validates
    // the display ID before we use the work area.
    unsafe {
        let monitor = if let Some(display) = display {
            display as HMONITOR
        } else {
            let mut cursor = POINT { x: 0, y: 0 };
            if GetCursorPos(&mut cursor) == 0 {
                return Err(io::Error::last_os_error());
            }
            MonitorFromPoint(cursor, MONITOR_DEFAULTTONEAREST)
        };
        let mut info = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..std::mem::zeroed()
        };
        if GetMonitorInfoW(monitor, &mut info) == 0 {
            return Err(io::Error::last_os_error());
        }
        let rect = info.rcWork;
        let mut dpi = 0;
        let mut dy = 0;
        if GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi, &mut dy) < 0 {
            dpi = GetDpiForWindow(hwnd);
        }
        let scaled = |v: i32| (v * dpi as i32 + 48) / 96;
        let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
        SetWindowLongPtrW(
            hwnd,
            GWL_EXSTYLE,
            ex | (WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE) as isize,
        );
        let style = GetWindowLongPtrW(hwnd, GWL_STYLE);
        SetWindowLongPtrW(
            hwnd,
            GWL_STYLE,
            (style & !((WS_CAPTION | WS_THICKFRAME) as isize)) | WS_POPUP as isize,
        );
        let x = (rect.left + rect.right - scaled(252)) / 2;
        let y = rect.bottom - scaled(80);
        // A cross-monitor move can synchronously resize the popup from the
        // WM_DPICHANGED suggested rect. Finish that move before setting the
        // final physical size, while the first frame is still hidden.
        if GetDpiForWindow(hwnd) != dpi
            && MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST) != monitor
            && SetWindowPos(
                hwnd,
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
        if SetWindowPos(
            hwnd,
            HWND_TOPMOST,
            x,
            y,
            scaled(252),
            scaled(72),
            SWP_FRAMECHANGED | SWP_NOACTIVATE,
        ) == 0
        {
            return Err(io::Error::last_os_error());
        }
    }
    Ok(())
}

pub(crate) mod taskbar {
    use crate::Surface;
    use std::{
        cell::{Cell, RefCell},
        ffi::c_void,
        io,
        path::Path,
        ptr::null_mut,
        rc::Rc,
    };
    use windows::core::{GUID, HRESULT, HSTRING, IUnknown, IUnknown_Vtbl, Interface, PCWSTR, w};
    use windows_sys::Win32::{
        Foundation::{HWND, LPARAM, LRESULT, WPARAM},
        System::Threading::GetCurrentThreadId,
        UI::WindowsAndMessaging::*,
    };

    const APP_MODEL: GUID = GUID::from_u128(0x9f4c2855_9f79_4b39_a8d0_e1d42de1d5f3);
    const PROPERTY_STORE: GUID = GUID::from_u128(0x886d8eeb_8cf2_4446_8d02_cdba1dbdcf99);
    const TASKBAR_LIST: GUID = GUID::from_u128(0x56fdf344_fd6d_11d0_958a_006097c9a090);
    const TASKBAR_LIST_3: GUID = GUID::from_u128(0xea1afb91_9e28_4b86_90e9_9e9f8a5eeafa);
    const RELAUNCH_COMMAND: u32 = 2;
    const RELAUNCH_ICON: u32 = 3;
    const RELAUNCH_NAME: u32 = 4;
    const APP_ID: u32 = 5;
    const READY: PCWSTR = w!("Resona.TaskbarButtonReady");

    #[repr(C, packed(4))]
    struct PropertyKey {
        format: GUID,
        id: u32,
    }

    #[repr(C)]
    struct PropertyValue {
        kind: u16,
        reserved: [u16; 3],
        // PROPVARIANT also holds a pointer and a count on 64-bit Windows.
        data: [usize; 2],
    }

    #[repr(C)]
    struct PropertyStore {
        base: IUnknown_Vtbl,
        get_count: usize,
        get_at: usize,
        get_value: usize,
        set_value: unsafe extern "system" fn(
            *mut c_void,
            *const PropertyKey,
            *const PropertyValue,
        ) -> HRESULT,
    }

    #[repr(C)]
    struct TaskbarList {
        base: IUnknown_Vtbl,
        initialize: unsafe extern "system" fn(*mut c_void) -> HRESULT,
        // Remaining methods of ITaskbarList, ITaskbarList2 and the first nine of ITaskbarList3.
        methods_before_overlay: [usize; 14],
        set_overlay: unsafe extern "system" fn(*mut c_void, HWND, HICON, PCWSTR) -> HRESULT,
    }

    #[link(name = "shell32")]
    unsafe extern "system" {
        fn SHGetPropertyStoreForWindow(
            hwnd: HWND,
            iid: *const GUID,
            store: *mut *mut c_void,
        ) -> HRESULT;
    }

    #[link(name = "ole32")]
    unsafe extern "system" {
        fn CoCreateInstance(
            class: *const GUID,
            outer: *mut c_void,
            context: u32,
            iid: *const GUID,
            object: *mut *mut c_void,
        ) -> HRESULT;
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetModuleHandleW(name: PCWSTR) -> *mut c_void;
    }

    type SubclassProc =
        unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM, usize, usize) -> LRESULT;

    #[link(name = "comctl32")]
    unsafe extern "system" {
        fn SetWindowSubclass(hwnd: HWND, proc: SubclassProc, id: usize, data: usize) -> i32;
        fn RemoveWindowSubclass(hwnd: HWND, proc: SubclassProc, id: usize) -> i32;
        fn DefSubclassProc(hwnd: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT;
    }

    struct Icon(HICON);

    impl Icon {
        fn from_png(png: &[u8], size: i32) -> Self {
            let mut aligned = vec![0u32; png.len().div_ceil(4)];
            // SAFETY: The scratch buffer has at least png.len() bytes and the
            // DWORD alignment expected by CreateIconFromResourceEx.
            unsafe {
                std::ptr::copy_nonoverlapping(png.as_ptr(), aligned.as_mut_ptr().cast(), png.len());
                Self(CreateIconFromResourceEx(
                    aligned.as_ptr().cast(),
                    png.len() as u32,
                    1,
                    0x00030000,
                    size,
                    size,
                    0,
                ))
            }
        }

        fn application(fallback: &[u8]) -> Self {
            // SAFETY: Icon group 1 belongs to the current process module. Without
            // LR_SHARED the size cannot be affected by GPUI's cached class icon.
            let handle = unsafe {
                LoadImageW(
                    GetModuleHandleW(PCWSTR::null()),
                    std::ptr::without_provenance(1),
                    IMAGE_ICON,
                    32,
                    32,
                    0,
                )
            };
            if handle.is_null() {
                Self::from_png(fallback, 32)
            } else {
                Self(handle)
            }
        }
    }

    impl Drop for Icon {
        fn drop(&mut self) {
            if !self.0.is_null() {
                // SAFETY: Both constructors return an owned HICON.
                unsafe { DestroyIcon(self.0) };
            }
        }
    }

    struct Binding {
        values: [(u32, HSTRING); 4],
        icon: Icon,
        recording_icon: Icon,
        recording: Cell<Option<&'static str>>,
        button_created: u32,
    }

    thread_local! {
        static BINDING: RefCell<Option<Rc<Binding>>> = const { RefCell::new(None) };
    }

    pub struct TaskbarHook(HHOOK);

    impl Drop for TaskbarHook {
        fn drop(&mut self) {
            // SAFETY: This guard owns the UI thread's hook until the event loop returns.
            unsafe { UnhookWindowsHookEx(self.0) };
            BINDING.with_borrow_mut(|binding| *binding = None);
        }
    }

    impl Surface {
        /// Attach the native shell metadata before GPUI shows its first HWND.
        pub fn bind_taskbar(
            exe: &Path,
            app_id: &str,
            product: &str,
            fallback: &[u8],
            recording: &[u8],
        ) -> io::Result<TaskbarHook> {
            use std::os::windows::ffi::OsStrExt;
            let path: Vec<u16> = exe.as_os_str().encode_wide().collect();
            let quote = '"' as u16;
            let command = HSTRING::from_wide(&[&[quote], path.as_slice(), &[quote]].concat());
            let icon_suffix: Vec<_> = ",-1".encode_utf16().collect();
            let icon = HSTRING::from_wide(&[path.as_slice(), &icon_suffix].concat());
            let binding = Binding {
                // The shell looks up the relaunch metadata as soon as the ID is assigned.
                values: [
                    (RELAUNCH_COMMAND, command),
                    (RELAUNCH_ICON, icon),
                    (RELAUNCH_NAME, HSTRING::from(product)),
                    (APP_ID, HSTRING::from(app_id)),
                ],
                icon: Icon::application(fallback),
                recording_icon: Icon::from_png(recording, 16),
                recording: Cell::new(None),
                // SAFETY: The message name is a static UTF-16 string.
                button_created: unsafe { RegisterWindowMessageW(w!("TaskbarButtonCreated").0) },
            };
            if binding.button_created == 0
                || binding.icon.0.is_null()
                || binding.recording_icon.0.is_null()
            {
                return Err(io::Error::last_os_error());
            }
            // SAFETY: This is a local hook on the calling UI thread, not a global hook.
            let hook = unsafe {
                SetWindowsHookExW(
                    WH_CALLWNDPROCRET,
                    Some(window_message),
                    null_mut(),
                    GetCurrentThreadId(),
                )
            };
            if hook.is_null() {
                return Err(io::Error::last_os_error());
            }
            BINDING.with_borrow_mut(|slot| *slot = Some(Rc::new(binding)));
            Ok(TaskbarHook(hook))
        }

        /// A translated recording label enables the overlay. None clears it.
        pub fn set_taskbar_recording(label: Option<&'static str>) {
            if let Some(binding) = BINDING.with_borrow(Clone::clone)
                && binding.recording.replace(label) != label
            {
                // SAFETY: The synchronous enumeration only visits this UI thread's windows.
                unsafe { EnumThreadWindows(GetCurrentThreadId(), Some(refresh_overlay), 0) };
            }
        }
    }

    fn properties(hwnd: HWND, values: &[(u32, HSTRING)], clear: bool) -> windows::core::Result<()> {
        // SAFETY: The hook is running on the window thread while HWND is alive.
        // The returned interface owns one reference and the value strings live
        // until SetValue has copied them to the window's property store.
        unsafe {
            let mut store = null_mut();
            SHGetPropertyStoreForWindow(hwnd, &PROPERTY_STORE, &mut store).ok()?;
            let store = IUnknown::from_raw(store);
            write_properties(store.as_raw(), values, clear)
        }
    }

    pub(crate) fn identify_link(
        link: &windows::Win32::UI::Shell::IShellLinkW,
        id: &str,
    ) -> windows::core::Result<()> {
        let store: windows::Win32::UI::Shell::PropertiesSystem::IPropertyStore = link.cast()?;
        // SAFETY: QueryInterface supplied a live IPropertyStore for this link.
        unsafe { write_properties(store.as_raw(), &[(APP_ID, HSTRING::from(id))], false) }
    }

    unsafe fn write_properties(
        store: *mut c_void,
        values: &[(u32, HSTRING)],
        clear: bool,
    ) -> windows::core::Result<()> {
        // SAFETY: The caller owns an IPropertyStore and the UTF-16 values
        // live until SetValue has copied them.
        unsafe {
            let api = &**store.cast::<*const PropertyStore>();
            for (id, value) in values {
                let key = PropertyKey {
                    format: APP_MODEL,
                    id: *id,
                };
                let value = PropertyValue {
                    kind: if clear { 0 } else { 31 }, // VT_EMPTY or VT_LPWSTR
                    reserved: [0; 3],
                    data: [value.as_ptr() as usize, 0],
                };
                (api.set_value)(store, &key, &value).ok()?;
            }
            Ok(())
        }
    }

    fn apply_overlay(hwnd: HWND, binding: &Binding) -> windows::core::Result<()> {
        // SAFETY: GPUI has initialized OLE on this thread. Explorer copies the icon
        // and description during the call. The COM reference is released on return.
        unsafe {
            let mut taskbar = null_mut();
            CoCreateInstance(&TASKBAR_LIST, null_mut(), 1, &TASKBAR_LIST_3, &mut taskbar).ok()?;
            let taskbar = IUnknown::from_raw(taskbar);
            let api = &**taskbar.as_raw().cast::<*const TaskbarList>();
            (api.initialize)(taskbar.as_raw()).ok()?;
            let (icon, description) = binding.recording.get().map_or_else(
                || (null_mut(), HSTRING::new()),
                |label| (binding.recording_icon.0, HSTRING::from(label)),
            );
            (api.set_overlay)(taskbar.as_raw(), hwnd, icon, PCWSTR(description.as_ptr())).ok()
        }
    }

    unsafe extern "system" fn refresh_overlay(hwnd: HWND, _: LPARAM) -> i32 {
        // SAFETY: EnumThreadWindows supplies a live HWND. The marker is set only
        // once Explorer has created this window's taskbar button.
        if unsafe { !GetPropW(hwnd, READY.0).is_null() }
            && let Some(binding) = BINDING.with_borrow(Clone::clone)
        {
            let _ = apply_overlay(hwnd, &binding);
        }
        1
    }

    unsafe extern "system" fn window_message(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
        // SAFETY: WH_CALLWNDPROCRET supplies a CWPRETSTRUCT for HC_ACTION. GPUI
        // creates its HWND before showing it and may later promote the compact
        // window to a taskbar window while recording.
        unsafe {
            if code == HC_ACTION as i32 && lparam != 0 {
                let message = &*(lparam as *const CWPRETSTRUCT);
                if message.message == WM_CREATE
                    && message.lResult == 0
                    && let Some(binding) = BINDING.with_borrow(Clone::clone)
                {
                    let hwnd = message.hwnd;
                    let mut class = [0; 32];
                    let len = GetClassNameW(hwnd, class.as_mut_ptr(), class.len() as i32) as usize;
                    if class[..len]
                        .iter()
                        .copied()
                        .eq("Zed::Window".encode_utf16())
                    {
                        if SetWindowSubclass(hwnd, taskbar_window, 0, 0) != 0 {
                            if let Err(error) = properties(hwnd, &binding.values, false) {
                                eprintln!("Windows taskbar properties: {error}");
                            }
                        }
                        for size in [ICON_SMALL, ICON_BIG] {
                            SendMessageW(hwnd, WM_SETICON, size as usize, binding.icon.0 as isize);
                        }
                    }
                }
            }
            CallNextHookEx(null_mut(), code, wparam, lparam)
        }
    }

    unsafe extern "system" fn taskbar_window(
        hwnd: HWND,
        message: u32,
        wparam: WPARAM,
        lparam: LPARAM,
        id: usize,
        _: usize,
    ) -> LRESULT {
        // SAFETY: ComCtl32 calls this subclass on its owning UI thread and the
        // original GPUI procedure receives every message through DefSubclassProc.
        unsafe {
            if let Some(binding) = BINDING.with_borrow(Clone::clone) {
                if message == WM_NCDESTROY {
                    RemoveWindowSubclass(hwnd, taskbar_window, id);
                    RemovePropW(hwnd, READY.0);
                    let _ = properties(hwnd, &binding.values, true);
                } else if message == binding.button_created {
                    SetPropW(hwnd, READY.0, std::ptr::without_provenance_mut(1));
                    if binding.recording.get().is_some() {
                        let _ = apply_overlay(hwnd, &binding);
                    }
                }
            }
            DefSubclassProc(hwnd, message, wparam, lparam)
        }
    }
}
