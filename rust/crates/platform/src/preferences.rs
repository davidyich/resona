//! OS accessibility overrides. Keep the saved appearance preference intact:
//! disabling a material in the OS must not also turn off the user's switch.
use std::sync::{
    Arc, Weak,
    atomic::{AtomicU8, Ordering},
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Preferences {
    pub reduce_transparency: bool,
    pub reduce_motion: bool,
}

impl Preferences {
    fn bits(self) -> u8 {
        // Bit 2 distinguishes a cached pair of false values from an empty cache.
        4 | u8::from(self.reduce_transparency) | (u8::from(self.reduce_motion) << 1)
    }
    fn from_bits(bits: u8) -> Self {
        Self {
            reduce_transparency: bits & 1 != 0,
            reduce_motion: bits & 2 != 0,
        }
    }
}

static CACHE: AtomicU8 = AtomicU8::new(0);

/// Initialize on the UI thread. Subsequent reads, including those from
/// overlay and animation code, cost a single atomic load.
pub fn current() -> Preferences {
    cached(&CACHE, platform::read)
}

fn cached(cache: &AtomicU8, read: impl FnOnce() -> Preferences) -> Preferences {
    let bits = cache.load(Ordering::Acquire);
    if bits != 0 {
        return Preferences::from_bits(bits);
    }
    let initial = read();
    // An OS notification may have already published a newer snapshot.
    match cache.compare_exchange(0, initial.bits(), Ordering::AcqRel, Ordering::Acquire) {
        Ok(_) => initial,
        Err(newer) => Preferences::from_bits(newer),
    }
}

struct Listener {
    previous: AtomicU8,
    changed: Box<dyn Fn() + Send + Sync>,
}

impl Listener {
    fn update(&self, cache: &AtomicU8, prefs: Preferences) {
        let bits = prefs.bits();
        cache.store(bits, Ordering::Release);
        if self.previous.swap(bits, Ordering::AcqRel) != bits {
            (self.changed)();
        }
    }
}

#[must_use = "Keep the observer alive for the lifetime of the UI"]
pub struct Watch {
    listener: Arc<Listener>,
    _subscription: platform::Subscription,
}

impl Watch {
    /// Optional fallback on app activation, e.g. after resuming from sleep
    /// on Windows versions without both UISettings change notifications.
    pub fn refresh(&self) {
        self.listener.update(&CACHE, platform::read());
    }
}

/// Register once on the GPUI thread. The callback may run on a WinRT thread.
/// Signal the UI with a nonblocking channel and read current() on receipt.
pub fn watch(changed: impl Fn() + Send + Sync + 'static) -> Watch {
    let listener = Arc::new(Listener {
        previous: AtomicU8::new(current().bits()),
        changed: Box::new(changed),
    });
    let watch = Watch {
        _subscription: platform::subscribe(Arc::downgrade(&listener)),
        listener,
    };
    // Cover a change between initial window creation and subscription.
    watch.refresh();
    watch
}

#[cfg(windows)]
mod platform {
    use super::*;
    use windows::{
        Foundation::TypedEventHandler,
        UI::ViewManagement::{UISettings, UISettingsAnimationsEnabledChangedEventArgs},
        core::IInspectable,
    };
    use windows_sys::Win32::{
        System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RegGetValueW},
        UI::WindowsAndMessaging::{SPI_GETCLIENTAREAANIMATION, SystemParametersInfoW},
    };

    // Prefer the compositor's effective preference (which may also suppress
    // transparency under power or accessibility policies). Win32 queries are
    // fallbacks for unavailable WinRT interfaces, never part of a draw call.
    fn read_from(settings: Option<&UISettings>) -> Preferences {
        let glass = settings
            .and_then(|s| s.AdvancedEffectsEnabled().ok())
            .unwrap_or_else(|| {
                let key = windows_sys::w!(
                    r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize"
                );
                let name = windows_sys::w!("EnableTransparency");
                let mut value = 1u32;
                let mut bytes = size_of::<u32>() as u32;
                // SAFETY: Both strings are static UTF-16. The output is a DWORD.
                let status = unsafe {
                    RegGetValueW(
                        HKEY_CURRENT_USER,
                        key,
                        name,
                        RRF_RT_REG_DWORD,
                        std::ptr::null_mut(),
                        std::ptr::from_mut(&mut value).cast(),
                        &mut bytes,
                    )
                };
                status != 0 || value != 0
            });
        let motion = settings
            .and_then(|s| s.AnimationsEnabled().ok())
            .unwrap_or_else(|| {
                let mut value = 1i32;
                // SAFETY: GETCLIENTAREAANIMATION writes a BOOL, without changing settings.
                let status = unsafe {
                    SystemParametersInfoW(
                        SPI_GETCLIENTAREAANIMATION,
                        0,
                        std::ptr::from_mut(&mut value).cast(),
                        0,
                    )
                };
                status == 0 || value != 0
            });
        Preferences {
            reduce_transparency: !glass,
            reduce_motion: !motion,
        }
    }

    pub(super) fn read() -> Preferences {
        read_from(UISettings::new().ok().as_ref())
    }

    pub(super) struct Subscription {
        settings: Option<UISettings>,
        glass: Option<i64>,
        motion: Option<i64>,
    }

    pub(super) fn subscribe(listener: Weak<Listener>) -> Subscription {
        let settings = UISettings::new().ok();
        let other = listener.clone();
        let glass = settings.as_ref().and_then(|s| {
            let handler = TypedEventHandler::<UISettings, IInspectable>::new(move |source, _| {
                if let Some(listener) = other.upgrade() {
                    listener.update(&CACHE, read_from(source.as_ref()));
                }
                Ok(())
            });
            s.AdvancedEffectsEnabledChanged(&handler).ok()
        });
        let motion = settings.as_ref().and_then(|s| {
            let handler = TypedEventHandler::<
                UISettings,
                UISettingsAnimationsEnabledChangedEventArgs,
            >::new(move |source, _| {
                if let Some(listener) = listener.upgrade() {
                    listener.update(&CACHE, read_from(source.as_ref()));
                }
                Ok(())
            });
            s.AnimationsEnabledChanged(&handler).ok()
        });
        Subscription {
            settings,
            glass,
            motion,
        }
    }

    impl Drop for Subscription {
        fn drop(&mut self) {
            let Some(s) = &self.settings else { return };
            if let Some(token) = self.glass {
                let _ = s.RemoveAdvancedEffectsEnabledChanged(token);
            }
            if let Some(token) = self.motion {
                let _ = s.RemoveAnimationsEnabledChanged(token);
            }
        }
    }

    #[test]
    #[ignore = "read-only registration probe on Windows with both WinRT events"]
    fn winrt_observers_read_the_effective_settings_and_unregister() -> windows::core::Result<()> {
        use windows::Win32::System::WinRT::{RO_INIT_SINGLETHREADED, RoInitialize, RoUninitialize};
        struct Apartment;
        impl Drop for Apartment {
            fn drop(&mut self) {
                // SAFETY: Balanced with the successful initialization below.
                unsafe { RoUninitialize() };
            }
        }
        // SAFETY: This test acquires a reference on its own STA thread.
        unsafe { RoInitialize(RO_INIT_SINGLETHREADED)? };
        let _apartment = Apartment;
        let expected = UISettings::new()?;
        for _ in 0..2 {
            let watch = watch(|| {});
            assert!(watch._subscription.glass.is_some());
            assert!(watch._subscription.motion.is_some());
            watch.refresh();
            let prefs = current();
            assert_eq!(
                prefs.reduce_transparency,
                !expected.AdvancedEffectsEnabled()?
            );
            assert_eq!(prefs.reduce_motion, !expected.AnimationsEnabled()?);
            let weak = Arc::downgrade(&watch.listener);
            drop(watch);
            assert!(weak.upgrade().is_none());
        }
        Ok(())
    }
}

#[cfg(target_os = "macos")]
mod platform {
    use super::*;
    use block2::RcBlock;
    use objc2::{
        rc::Retained,
        runtime::{NSObjectProtocol, ProtocolObject},
    };
    use objc2_app_kit::{NSWorkspace, NSWorkspaceAccessibilityDisplayOptionsDidChangeNotification};
    use objc2_foundation::{NSNotification, NSNotificationCenter, NSOperationQueue};
    use std::ptr::NonNull;

    pub(super) fn read() -> Preferences {
        let workspace = NSWorkspace::sharedWorkspace();
        Preferences {
            reduce_transparency: workspace.accessibilityDisplayShouldReduceTransparency(),
            reduce_motion: workspace.accessibilityDisplayShouldReduceMotion(),
        }
    }

    pub(super) struct Subscription {
        center: Retained<NSNotificationCenter>,
        observer: Retained<ProtocolObject<dyn NSObjectProtocol>>,
    }

    pub(super) fn subscribe(listener: Weak<Listener>) -> Subscription {
        let center = NSWorkspace::sharedWorkspace().notificationCenter();
        let queue = NSOperationQueue::mainQueue();
        let block = RcBlock::new(move |_: NonNull<NSNotification>| {
            if let Some(listener) = listener.upgrade() {
                listener.update(&CACHE, read());
            }
        });
        // SAFETY: AppKit posts to the workspace center. The copied block owns
        // only a Send + Sync Weak reference and AppKit executes it on main.
        let observer = unsafe {
            center.addObserverForName_object_queue_usingBlock(
                Some(NSWorkspaceAccessibilityDisplayOptionsDidChangeNotification),
                None,
                Some(&queue),
                &block,
            )
        };
        Subscription { center, observer }
    }

    impl Drop for Subscription {
        fn drop(&mut self) {
            // SAFETY: This token came from this notification center.
            unsafe { self.center.removeObserver(AsRef::as_ref(&*self.observer)) };
        }
    }
}

#[cfg(not(any(windows, target_os = "macos")))]
mod platform {
    use super::*;
    pub(super) type Subscription = ();
    pub(super) fn read() -> Preferences {
        Preferences::default()
    }
    pub(super) fn subscribe(_: Weak<Listener>) {}
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{cell::Cell, sync::mpsc};

    #[test]
    fn repeated_frames_use_the_cache_and_changed_pairs_signal_once() {
        let cache = Arc::new(AtomicU8::new(0));
        let reads = Cell::new(0);
        let frame = || {
            cached(&cache, || {
                reads.set(reads.get() + 1);
                Preferences::default()
            })
        };
        let initial = frame();
        let (sender, receiver) = mpsc::channel();
        let active = cache.clone();
        let listener = Listener {
            previous: AtomicU8::new(initial.bits()),
            changed: Box::new(move || {
                sender.send(cached(&active, || unreachable!())).unwrap();
            }),
        };
        for (reduce_transparency, reduce_motion) in
            [(true, false), (true, true), (false, true), (false, false)]
        {
            let expected = Preferences {
                reduce_transparency,
                reduce_motion,
            };
            listener.update(&cache, expected);
            listener.update(&cache, expected);
            assert_eq!(receiver.try_recv().unwrap(), expected);
            assert!(receiver.try_recv().is_err());
            for _ in 0..1_000 {
                assert_eq!(frame(), expected);
            }
        }
        assert_eq!(reads.get(), 1);
    }

    #[test]
    fn first_frame_preserves_notification_received_during_initial_query() {
        let cache = AtomicU8::new(0);
        let latest = Preferences {
            reduce_transparency: true,
            reduce_motion: false,
        };
        let read = cached(&cache, || {
            cache.store(latest.bits(), Ordering::Release);
            Preferences::default()
        });
        assert_eq!(read, latest);
    }
}
