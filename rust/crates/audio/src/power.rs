//! One scoped system power assertion. This does not hold the display awake,
//! change power-plan settings, or prevent explicit sleep.
#[must_use]
pub struct SleepBlocker(Option<Box<dyn FnOnce()>>);

impl Drop for SleepBlocker {
    fn drop(&mut self) {
        if let Some(release) = self.0.take() {
            release();
        }
    }
}

impl SleepBlocker {
    #[cfg(windows)]
    pub fn acquire() -> std::io::Result<Self> {
        use windows::{
            Win32::{
                Foundation::CloseHandle,
                System::{
                    Power::{
                        PowerClearRequest, PowerCreateRequest, PowerRequestSystemRequired,
                        PowerSetRequest,
                    },
                    Threading::{
                        POWER_REQUEST_CONTEXT_SIMPLE_STRING, REASON_CONTEXT, REASON_CONTEXT_0,
                    },
                },
            },
            core::PWSTR,
        };
        let mut reason: Vec<_> = "Resona audio processing\0".encode_utf16().collect();
        let context = REASON_CONTEXT {
            Version: 0,
            Flags: POWER_REQUEST_CONTEXT_SIMPLE_STRING,
            Reason: REASON_CONTEXT_0 {
                SimpleReasonString: PWSTR(reason.as_mut_ptr()),
            },
        };
        // SAFETY: the simple-string union matches Flags; the terminated buffer
        // lives across PowerCreateRequest, which copies the reason string.
        let handle = unsafe { PowerCreateRequest(&context) }.map_err(std::io::Error::other)?;
        // SAFETY: handle is exclusively owned by this guard. A failed
        // request closes the handle without clearing a nonexistent assertion.
        if let Err(e) = unsafe { PowerSetRequest(handle, PowerRequestSystemRequired) } {
            unsafe {
                let _ = CloseHandle(handle);
            }
            return Err(std::io::Error::other(e));
        }
        Ok(Self(Some(Box::new(move || {
            // SAFETY: exactly one successful SetRequest and no other owner.
            unsafe {
                let _ = PowerClearRequest(handle, PowerRequestSystemRequired);
                let _ = CloseHandle(handle);
            }
        }))))
    }

    #[cfg(target_os = "macos")]
    pub fn acquire() -> std::io::Result<Self> {
        use objc2_foundation::{NSActivityOptions, NSProcessInfo, NSString};
        let process = NSProcessInfo::processInfo();
        let activity = process.beginActivityWithOptions_reason(
            NSActivityOptions::UserInitiated,
            &NSString::from_str("Resona audio processing"),
        );
        Ok(Self(Some(Box::new(move || {
            // SAFETY: the exact retained token created by this NSProcessInfo
            // has not been handed out, and Drop ends it once.
            unsafe {
                process.endActivity(&activity);
            }
        }))))
    }

    #[cfg(any(test, feature = "test-output"))]
    pub fn simulated(release: impl FnOnce() + 'static) -> Self {
        Self(Some(Box::new(release)))
    }
}
