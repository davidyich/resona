//! Keep AppKit's tint and saturation for the main window only. GPUI's
//! general-purpose blurred view strips these from the backdrop layer.
use objc2::{MainThreadMarker, MainThreadOnly, rc::Retained};
use objc2_app_kit::{
    NSAppearance, NSAppearanceCustomization, NSAppearanceNameAqua, NSAppearanceNameDarkAqua,
    NSAutoresizingMaskOptions, NSView, NSVisualEffectBlendingMode, NSVisualEffectMaterial,
    NSVisualEffectState, NSVisualEffectView, NSWindowOrderingMode,
};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};

#[derive(Default)]
pub struct LibraryBackdrop(Option<Retained<NSVisualEffectView>>);

impl LibraryBackdrop {
    pub fn update(&mut self, window: &impl HasWindowHandle, enabled: bool, dark: bool) -> bool {
        if let Some(view) = self.0.take() {
            view.removeFromSuperview();
        }
        if !enabled {
            return false;
        }
        let Some(main) = MainThreadMarker::new() else {
            return false;
        };
        let Ok(handle) = window.window_handle() else {
            return false;
        };
        let RawWindowHandle::AppKit(raw) = handle.as_raw() else {
            return false;
        };
        // SAFETY: GPUI's handle borrows its live Metal NSView. AppKit view
        // hierarchy access is confined to this synchronous main thread call.
        let metal = unsafe { raw.ns_view.cast::<NSView>().as_ref() };
        let Some(host) = (unsafe { metal.superview() }) else {
            return false;
        };
        let view =
            NSVisualEffectView::initWithFrame(NSVisualEffectView::alloc(main), host.bounds());
        view.setMaterial(NSVisualEffectMaterial::UnderWindowBackground);
        view.setBlendingMode(NSVisualEffectBlendingMode::BehindWindow);
        view.setState(NSVisualEffectState::Active);
        view.setAutoresizingMask(
            NSAutoresizingMaskOptions::ViewWidthSizable
                | NSAutoresizingMaskOptions::ViewHeightSizable,
        );
        // SAFETY: The names are immutable AppKit framework constants.
        let name = unsafe {
            if dark {
                NSAppearanceNameDarkAqua
            } else {
                NSAppearanceNameAqua
            }
        };
        let appearance = NSAppearance::appearanceNamed(name);
        view.setAppearance(appearance.as_deref());
        host.addSubview_positioned_relativeTo(&view, NSWindowOrderingMode::Below, Some(metal));
        self.0 = Some(view);
        true
    }
}
