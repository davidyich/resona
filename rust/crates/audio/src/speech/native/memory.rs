//! CUDA reports a process budget under WDDM. Optional NVML limits that
//! estimate to the free physical memory on the selected NVIDIA adapter.
use libloading::os::windows::{LOAD_LIBRARY_SEARCH_SYSTEM32, Library};
use std::ffi::{CString, c_char, c_void};

type Device = *mut c_void;
type Status = i32;
type Init = unsafe extern "C" fn() -> Status;
type Count = unsafe extern "C" fn(*mut u32) -> Status;
type ByUuid = unsafe extern "C" fn(*const c_char, *mut Device) -> Status;
type ByIndex = unsafe extern "C" fn(u32, *mut Device) -> Status;
type MemoryInfo = unsafe extern "C" fn(Device, *mut Memory) -> Status;

// nvmlDeviceGetMemoryInfo (v1), not the versioned v2 structure.
#[repr(C)]
#[derive(Default)]
struct Memory {
    total: u64,
    free: u64,
    used: u64,
}

pub(super) struct Driver {
    shutdown: Init,
    count: Count,
    by_uuid: ByUuid,
    by_index: ByIndex,
    memory: MemoryInfo,
    _dll: Library,
}

impl Driver {
    pub(super) fn open() -> Option<Self> {
        let path = super::super::cuda::system().ok()?.join("nvml.dll");
        // SAFETY: resolve only the OS driver copy and its system dependencies.
        // Resolve all required v1/v2 entry points before initializing NVML.
        unsafe {
            let dll = Library::load_with_flags(path, LOAD_LIBRARY_SEARCH_SYSTEM32).ok()?;
            let init = *dll.get::<Init>(b"nvmlInit_v2\0").ok()?;
            let shutdown = *dll.get::<Init>(b"nvmlShutdown\0").ok()?;
            let count = *dll.get::<Count>(b"nvmlDeviceGetCount_v2\0").ok()?;
            let by_uuid = *dll.get::<ByUuid>(b"nvmlDeviceGetHandleByUUID\0").ok()?;
            let by_index = *dll
                .get::<ByIndex>(b"nvmlDeviceGetHandleByIndex_v2\0")
                .ok()?;
            let memory = *dll.get::<MemoryInfo>(b"nvmlDeviceGetMemoryInfo\0").ok()?;
            (init() == 0).then(|| Self {
                shutdown,
                count,
                by_uuid,
                by_index,
                memory,
                _dll: dll,
            })
        }
    }

    pub(super) fn free(&self, uuid: &str) -> Option<u64> {
        let mut handle = std::ptr::null_mut();
        let mut info = Memory::default();
        // SAFETY: the initialized library outlives each call. Strings are
        // NUL-terminated, handles are checked, output buffers use NVML's ABI.
        unsafe {
            let mut count = 0;
            if (self.count)(&mut count) != 0 || count == 0 {
                return None;
            }
            let status = if count == 1 {
                (self.by_index)(0, &mut handle)
            } else {
                // Index order may differ between CUDA and NVML.
                let id = CString::new(if uuid.starts_with("GPU-") {
                    uuid.to_owned()
                } else {
                    format!("GPU-{uuid}")
                })
                .ok()?;
                (self.by_uuid)(id.as_ptr(), &mut handle)
            };
            if status != 0 || handle.is_null() || (self.memory)(handle, &mut info) != 0 {
                return None;
            }
        }
        (info.free <= info.total && info.total != 0).then_some(info.free)
    }
}

impl Drop for Driver {
    fn drop(&mut self) {
        // SAFETY: only a successful init creates Driver. The DLL is still held.
        unsafe {
            (self.shutdown)();
        }
    }
}
