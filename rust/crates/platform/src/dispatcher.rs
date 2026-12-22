//! Keep the WinRT queue alive through teardown of the last floating window.
//! The material DLL reuses the current thread's queue if one exists.
use std::{
    cell::RefCell,
    time::{Duration, Instant},
};
use windows::{
    System::{DispatcherQueue, DispatcherQueueController},
    Win32::System::{
        Ole::{OleInitialize, OleUninitialize},
        WinRT::*,
    },
};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

thread_local! {
    static OWNED: RefCell<Option<DispatcherQueueController>> = const {RefCell::new(None)};
}

pub(super) fn ensure_queue() -> bool {
    if OWNED.with_borrow(Option::is_some) || DispatcherQueue::GetForCurrentThread().is_ok() {
        return true;
    }
    // SAFETY: Called on GPUI's main STA. Acquire our own OLE reference so
    // GPUI can drop its own before the composition queue finishes draining.
    unsafe {
        if OleInitialize(None).is_err() {
            return false;
        }
        let options = DispatcherQueueOptions {
            dwSize: size_of::<DispatcherQueueOptions>() as u32,
            threadType: DQTYPE_THREAD_CURRENT,
            apartmentType: DQTAT_COM_STA,
        };
        match CreateDispatcherQueueController(options) {
            Ok(queue) => {
                OWNED.set(Some(queue));
                true
            }
            Err(_) => {
                OleUninitialize();
                false
            }
        }
    }
}

/// Call on the same thread once GPUI's message loop and window teardown finish.
/// Dispatch pending shutdown callbacks before the DLL or COM apartment unloads.
pub fn shutdown_materials() {
    let Some(queue) = OWNED.take() else { return };
    if let Ok(shutdown) = queue.ShutdownQueueAsync() {
        let deadline = Instant::now() + Duration::from_secs(2);
        // SAFETY: We own the queue and pump its thread's messages. The
        // window event loop has already consumed WM_QUIT.
        unsafe {
            let mut msg: MSG = std::mem::zeroed();
            while shutdown.Status().is_ok_and(|status| status.0 == 0) && Instant::now() < deadline {
                if PeekMessageW(&mut msg, std::ptr::null_mut(), 0, 0, PM_REMOVE) != 0 {
                    DispatchMessageW(&msg);
                } else {
                    MsgWaitForMultipleObjectsEx(
                        0,
                        std::ptr::null(),
                        5,
                        QS_ALLINPUT,
                        MWMO_INPUTAVAILABLE,
                    );
                }
            }
        }
        let _ = shutdown.GetResults();
    }
    drop(queue);
    // SAFETY: Only our own queue holds an extra OLE reference.
    unsafe { OleUninitialize() }
}
