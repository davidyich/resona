//! Test-channel diagnostics stay in memory and never include audio or text.
use super::{Backend, native::Device};
use std::sync::atomic::{AtomicU64, Ordering};

#[derive(Debug)]
pub struct Measurement {
    pub devices: Vec<String>,
    pub fallback: Option<Backend>,
    pub encode_ms: f64,
    pub decode_ms: f64,
    pub parallel: usize,
    pub vad_ms: f64,
    pub separation_ms: f64,
    pub separation_backend: Option<&'static str>,
    pub recognize_ms: f64,
    requested: Backend,
    peak: AtomicU64,
}

impl Measurement {
    pub(super) fn new(requested: Backend) -> Self {
        Self {
            devices: Vec::new(),
            fallback: None,
            encode_ms: 0.,
            decode_ms: 0.,
            parallel: 0,
            vad_ms: 0.,
            separation_ms: 0.,
            separation_backend: None,
            recognize_ms: 0.,
            requested,
            peak: AtomicU64::default(),
        }
    }

    pub fn peak_rss(&self) -> u64 {
        self.peak.load(Ordering::Relaxed)
    }

    pub(super) fn sample(&self) {
        self.peak.fetch_max(resident_bytes(), Ordering::Relaxed);
    }

    pub(super) fn record(
        &mut self,
        device: &Device,
        backend: Backend,
        before: (f64, f64),
        after: (f64, f64),
    ) {
        self.encode_ms += after.0 - before.0;
        self.decode_ms += after.1 - before.1;
        let name = format!("{} · {}", device.engine_label(), device.name);
        if !self.devices.contains(&name) {
            self.devices.push(name);
        }
        if self.requested != backend {
            self.fallback.get_or_insert(self.requested);
        }
    }
}

#[cfg(windows)]
fn resident_bytes() -> u64 {
    use windows::Win32::System::{
        ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS},
        Threading::GetCurrentProcess,
    };
    let size = size_of::<PROCESS_MEMORY_COUNTERS>() as u32;
    let mut counters = PROCESS_MEMORY_COUNTERS {
        cb: size,
        ..Default::default()
    };
    // SAFETY: pseudo-handle for this process only, with an exact-sized writable buffer.
    if unsafe { K32GetProcessMemoryInfo(GetCurrentProcess(), &mut counters, size) }.as_bool() {
        counters.WorkingSetSize as u64
    } else {
        0
    }
}

#[cfg(target_os = "macos")]
fn resident_bytes() -> u64 {
    let mut info = std::mem::MaybeUninit::<libc::proc_taskinfo>::uninit();
    let size = size_of::<libc::proc_taskinfo>() as i32;
    // SAFETY: query this process only and read the struct only after a full write.
    unsafe {
        if libc::proc_pidinfo(
            libc::getpid(),
            libc::PROC_PIDTASKINFO,
            0,
            info.as_mut_ptr().cast(),
            size,
        ) == size
        {
            info.assume_init().pti_resident_size
        } else {
            0
        }
    }
}

#[cfg(not(any(windows, target_os = "macos")))]
fn resident_bytes() -> u64 {
    0
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_successful_batch_deltas_count_across_backend_changes() {
        let mut stats = Measurement::new(Backend::Cuda);
        let mut device = Device {
            name: "Synthetic".into(),
            kind: "cuda".into(),
            gpu: true,
            dedicated: true,
            free: 0,
            total: 0,
        };
        stats.record(&device, Backend::Cuda, (0., 0.), (20., 10.));
        stats.record(&device, Backend::Cuda, (20., 10.), (45., 24.));
        assert_eq!(stats.fallback, None);
        device.kind = "vulkan".into();
        stats.record(&device, Backend::Vulkan, (0., 0.), (5., 2.));
        device.gpu = false;
        stats.record(&device, Backend::Cpu, (0., 0.), (7., 1.));
        assert_eq!(
            stats.devices,
            ["CUDA · Synthetic", "Vulkan · Synthetic", "CPU · Synthetic"]
        );
        assert_eq!(stats.fallback, Some(Backend::Cuda));
        assert_eq!((stats.encode_ms, stats.decode_ms), (57., 27.));
        stats.sample();
        #[cfg(any(windows, target_os = "macos"))]
        assert!(stats.peak_rss() > 0);
    }
}
