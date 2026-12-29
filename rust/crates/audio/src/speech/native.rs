//! C ABI of transcribe.cpp 0.6.0 (header bbf5386cbd965136).
//! Keep all foreign handles and native-owned strings inside this module.
use super::{Backend, Decoder, Prediction, Result, Span, SpeechError};
use crate::PER_MS;
#[cfg(all(windows, target_arch = "x86_64"))]
mod memory;
use libloading::Library;
use std::{
    ffi::{CStr, CString, c_char, c_void},
    mem::{align_of, size_of},
    ops::Range,
    path::Path,
    ptr,
    sync::atomic::{AtomicBool, Ordering},
};

type Handle = *mut c_void;
type Text = *const c_char;
type Free = unsafe extern "C" fn(Handle);
type Logger = extern "C" fn(i32, Text, Handle);
type Abort = extern "C" fn(Handle) -> bool;
type SetAbort = unsafe extern "C" fn(Handle, Option<Abort>, Handle);

extern "C" fn should_abort(data: Handle) -> bool {
    // SAFETY: the synchronous decode below keeps the flag borrowed until
    // the callback is cleared and all native computations have returned.
    unsafe { (*data.cast::<AtomicBool>()).load(Ordering::Acquire) }
}

struct ClearAbort {
    session: Handle,
    clear: SetAbort,
}

impl Drop for ClearAbort {
    fn drop(&mut self) {
        // SAFETY: this guard never outlives the session, even on an error.
        unsafe {
            (self.clear)(self.session, None, ptr::null_mut());
        }
    }
}

// Keep libggml diagnostics (including absolute model paths) off stdout/stderr.
extern "C" fn discard_log(_: i32, _: Text, _: Handle) {}

macro_rules! layouts {
    ($($name:ident ($id:literal, $size:literal) { $($field:ident : $ty:ty),* })*) => {
        $(
            #[derive(Default)]
            #[repr(C)]
            struct $name { size: u64, $($field: $ty,)* }
            const _: () = assert!(size_of::<$name>() == $size && align_of::<$name>() == 8);
        )*
        const LAYOUTS: &[(i32, u64)] = &[$(($id, $size),)*];
    };
}

layouts! {
    Load(0, 32) { backend: i32, device: Handle, no_mmap: bool, metadata_only: bool }
    SessionParams(1, 24) { n_threads: i32, kv_type: i32, n_ctx: i32 }
    Run(2, 112) { task: i32, timestamps: i32, pnc: i32, itn: i32, diarize: i32,
        language: Text, target_language: Text, keep_tags: bool, family: Handle,
        k_drafts: i32, vocabulary: Handle, n_vocab: i32, prompt: Text, prefix: Text, style: i32 }
    Capabilities(4, 56) { rate: i32, n_lang: i32, languages: Handle, timestamps: i32,
        detect: bool, translate: bool, streaming: bool, speculate: bool, max_ms: i64,
        n_targets: i32, targets: Handle }
    Timing(5, 24) { load: f32, mel: f32, encode: f32, decode: f32 }
    NativeSegment(6, 56) { start: i64, end: i64, first_word: i32, n_words: i32,
        first_token: i32, n_tokens: i32, text: Text, speaker: i32 }
    Token(8, 48) { id: i32, p: f32, start: i64, end: i64, segment: i32, word: i32, text: Text }
    Limits(11, 32) { ctx: i32, max_ms: i64, max_kv: i64 }
    DeviceInfo(13, 72) { name: Text, description: Text, kind: Text, device_id: Text,
        memory_total: u64, memory_free: u64, device_type: i32, uuid: Text }
    Speaker(14, 32) { start: i64, end: i64, id: i32, p: f32 }
    BackendInit(15, 24) { artifact_dir: Text, allowed_backends: u32 }
    DiarizeSession(17, 16) { threads: i32 }
    Diarize(18, 16) { family: Handle }
    VadSession(25, 16) { threads: i32 }
    Vad(26, 40) { threshold: f64, neg_threshold: f64, speech: i32, silence: i32, pad: i32, max_speech: i32 }
    VadResult(27, 32) { n_probs: i32, first_frame: i64, n_segments: i32 }
    VadSegment(28, 24) { start: i64, end: i64 }
}

macro_rules! api {
    ($($name:ident ($($ty:ty),*) $(-> $ret:ty)?;)*) => {
        pub struct Runtime {
            $($name: unsafe extern "C" fn($($ty),*) $(-> $ret)?,)*
            pub(super) bundle: std::path::PathBuf,
            _library: Library,
            _dependencies: Vec<Library>,
            #[cfg(all(windows,target_arch="x86_64"))]
            gpu_memory:std::sync::OnceLock<Option<memory::Driver>>,
        }

        impl Runtime {
            unsafe fn bind(lib: Library, deps: Vec<Library>, dir: &Path) -> Result<Self> {
                // SAFETY: the caller provided a trusted 0.6.0 distribution. The
                // owner keeps all libraries loaded until after the last Session.
                unsafe {
                    Ok(Self {
                        $($name: *lib.get(concat!("transcribe_", stringify!($name), "\0").as_bytes())?,)*
                        bundle: dir.to_owned(),
                        _library: lib,
                        _dependencies: deps,
                        #[cfg(all(windows,target_arch="x86_64"))]
                        gpu_memory:std::sync::OnceLock::new(),
                    })
                }
            }
        }
    };
}

api! {
    log_set(Logger, Handle);
    abi_struct_size(i32) -> u64;
    abi_struct_align(i32) -> u64;
    init_backends(Text) -> i32;
    backend_init_params_init(*mut BackendInit);
    init_backends_ex(*const BackendInit) -> i32;
    device_count() -> i32;
    device_get(i32) -> Handle;
    device_info_init(*mut DeviceInfo);
    device_get_info(Handle, *mut DeviceInfo) -> i32;
    model_load_params_init(*mut Load);
    model_load_file(Text, *const Load, *mut Handle) -> i32;
    model_free(Handle);
    model_device(Handle) -> Handle;
    model_backend(Handle) -> Text;
    capabilities_init(*mut Capabilities);
    model_get_capabilities(Handle, *mut Capabilities) -> i32;
    session_params_init(*mut SessionParams);
    session_init(Handle, *const SessionParams, *mut Handle) -> i32;
    session_free(Handle);
    session_limits_init(*mut Limits);
    session_get_limits(Handle, *mut Limits) -> i32;
    run_params_init(*mut Run);
    set_abort_callback(Handle, Option<Abort>, Handle);
    run(Handle, *const f32, i32, *const Run) -> i32;
    was_aborted(Handle) -> bool;
    was_truncated(Handle) -> bool;
    n_segments(Handle) -> i32;
    segment_init(*mut NativeSegment);
    get_segment(Handle, i32, *mut NativeSegment) -> i32;
    full_text(Handle) -> Text;
    n_tokens(Handle) -> i32;
    token_init(*mut Token);
    get_token(Handle, i32, *mut Token) -> i32;
    timings_init(*mut Timing);
    get_timings(Handle, *mut Timing) -> i32;
    vad_session_params_init(*mut VadSession);
    vad_session_init(Handle, *const VadSession, *mut Handle) -> i32;
    vad_session_free(Handle);
    vad_params_init(*mut Vad);
    vad_run(Handle, *const f32, i32, *const Vad) -> i32;
    vad_result_init(*mut VadResult);
    vad_get_result(Handle, *mut VadResult) -> i32;
    vad_segment_init(*mut VadSegment);
    vad_get_segment(Handle, i32, *mut VadSegment) -> i32;
    diarize_session_params_init(*mut DiarizeSession);
    diarize_session_init(Handle, *const DiarizeSession, *mut Handle) -> i32;
    diarize_session_free(Handle);
    diarize_params_init(*mut Diarize);
    diarize_run(Handle, *const f32, i32, *const Diarize) -> i32;
    diarize_n_segments(Handle) -> i32;
    speaker_segment_init(*mut Speaker);
    diarize_get_segment(Handle, i32, *mut Speaker) -> i32;
}

fn status(code: i32) -> Result<()> {
    match code {
        0 => Ok(()),
        13 => Err(SpeechError::Canceled),
        18 => Err(SpeechError::Truncated),
        _ => Err(SpeechError::Native(code)),
    }
}

fn path_string(path: &Path) -> Result<CString> {
    CString::new(path.to_str().ok_or(SpeechError::Path)?).map_err(|_| SpeechError::Path)
}

unsafe fn string(text: Text) -> String {
    if text.is_null() {
        return String::new();
    }
    // SAFETY: caller copies the native string while its owner is alive and idle.
    unsafe { CStr::from_ptr(text).to_string_lossy().into_owned() }
}

#[derive(Debug, Clone)]
pub struct Device {
    pub kind: String,
    pub name: String,
    pub dedicated: bool,
    pub gpu: bool,
    pub free: u64,
    pub total: u64,
}

impl Device {
    pub fn engine_label(&self) -> &str {
        match self.kind.to_ascii_lowercase().as_str() {
            _ if !self.gpu => "CPU",
            "cuda" => "CUDA",
            "vulkan" => "Vulkan",
            "metal" => "Metal",
            _ => self.kind.as_str(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    Speech,
    Silero,
    Sortformer,
}

impl Runtime {
    /// Load from the platform bundle or the verified CUDA pack.
    ///
    /// # Safety
    /// The directory and its plugins must be trusted, unmodified transcribe.cpp
    /// 0.6.0 binaries for the current host. Use a separate process per bundle.
    pub(super) unsafe fn open(dir: &Path, cpu_only: bool) -> Result<Self> {
        if !dir.is_absolute() {
            return Err(SpeechError::Path);
        }
        let manifest = std::fs::read(dir.join("contract.json")).map_err(crate::Error::Io)?;
        let contract: serde_json::Value =
            serde_json::from_slice(&manifest).map_err(|_| SpeechError::Abi)?;
        if contract["header_hash"] != "bbf5386cbd965136" || contract["version"] != "0.6.0" {
            return Err(SpeechError::Abi);
        }
        let path = path_string(dir)?;
        // SAFETY: only load trusted binaries from the supplied directory. The
        // layouts of all C structures are checked before any is passed to C.
        unsafe {
            #[cfg(windows)]
            let api = {
                use libloading::os::windows::{
                    LOAD_LIBRARY_SEARCH_DEFAULT_DIRS, LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR,
                    Library as Dll,
                };
                let load = |name| {
                    Dll::load_with_flags(
                        dir.join(name),
                        LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR | LOAD_LIBRARY_SEARCH_DEFAULT_DIRS,
                    )
                    .map(Library::from)
                };
                let mut deps = Vec::new();
                if dir.join("ggml-cuda.dll").is_file() {
                    for name in ["cudart64_12.dll", "cublasLt64_12.dll", "cublas64_12.dll"] {
                        deps.push(load(name)?);
                    }
                }
                deps.push(load("ggml-base.dll")?);
                deps.push(load("ggml.dll")?);
                Self::bind(load("transcribe.dll")?, deps, dir)?
            };
            #[cfg(not(windows))]
            let api = {
                let name = if cfg!(target_os = "macos") {
                    "libtranscribe.dylib"
                } else {
                    "libtranscribe.so"
                };
                Self::bind(Library::new(dir.join(name))?, vec![], dir)?
            };
            for &(id, size) in LAYOUTS {
                if (api.abi_struct_size)(id) != size || (api.abi_struct_align)(id) != 8 {
                    return Err(SpeechError::Abi);
                }
            }
            (api.log_set)(discard_log, ptr::null_mut());
            // The Windows CPU dictation worker never needs to enumerate
            // graphics adapters. Retain the ordinary initializer as a fallback.
            let initialized = cpu_only && {
                let mut init = BackendInit::default();
                (api.backend_init_params_init)(&mut init);
                init.artifact_dir = path.as_ptr();
                init.allowed_backends = 1; // TRANSCRIBE_BACKEND_MASK_CPU
                (api.init_backends_ex)(&init) == 0 && (api.device_count)() > 0
            };
            if !initialized {
                status((api.init_backends)(path.as_ptr()))?;
            }
            if (api.device_count)() <= 0 {
                return Err(SpeechError::Unavailable);
            }
            Ok(api)
        }
    }

    fn device(&self, handle: Handle) -> Result<Device> {
        if handle.is_null() {
            return Err(SpeechError::Unavailable);
        }
        let mut info = DeviceInfo::default();
        // SAFETY: handles are obtained from this same initialized runtime.
        unsafe {
            (self.device_info_init)(&mut info);
            status((self.device_get_info)(handle, &mut info))?;
            let description = string(info.description);
            let kind = string(info.kind);
            #[cfg(all(windows, target_arch = "x86_64"))]
            if kind.eq_ignore_ascii_case("cuda")
                && let Some(nvml) = self.gpu_memory.get_or_init(memory::Driver::open)
                && let Some(free) = nvml.free(&string(info.uuid))
            {
                info.memory_free = info.memory_free.min(free);
            }
            Ok(Device {
                name: if description.is_empty() {
                    string(info.name)
                } else {
                    description
                },
                kind,
                dedicated: info.device_type == 1,
                gpu: matches!(info.device_type, 1 | 2),
                free: info.memory_free,
                total: info.memory_total,
            })
        }
    }

    fn registry(&self) -> Result<Vec<(Handle, Device)>> {
        // SAFETY: enumerate only the indices reported by this runtime.
        unsafe {
            (0..(self.device_count)())
                .map(|i| {
                    let handle = (self.device_get)(i);
                    Ok((handle, self.device(handle)?))
                })
                .collect()
        }
    }

    pub fn devices(&self) -> Result<Vec<Device>> {
        Ok(self.registry()?.into_iter().map(|(_, d)| d).collect())
    }

    pub fn load(
        &self,
        path: &Path,
        role: Role,
        backend: Backend,
        threads: Option<i32>,
    ) -> Result<Session<'_>> {
        let path = path_string(path)?;
        let mut params = Load::default();
        // SAFETY: checked C layouts and writable output buffers. Model/session
        // handles stay owned together, including on an intermediate error.
        unsafe {
            (self.model_load_params_init)(&mut params);
            let name = match backend {
                Backend::Cuda => Some("cuda"),
                Backend::Vulkan => Some("vulkan"),
                Backend::Cpu => {
                    params.backend = 1;
                    None
                }
                Backend::Auto => None,
            };
            if let Some(name) = name {
                params.device = self
                    .registry()?
                    .into_iter()
                    .filter(|(_, d)| d.gpu && d.kind.eq_ignore_ascii_case(name))
                    .max_by_key(|(_, d)| (d.dedicated, d.free, d.total))
                    .ok_or(SpeechError::Unavailable)?
                    .0;
            }
            let mut model = ptr::null_mut();
            status((self.model_load_file)(path.as_ptr(), &params, &mut model))?;
            if model.is_null() {
                return Err(SpeechError::Unavailable);
            }
            let mut session = Session {
                api: self,
                model,
                role,
                handle: ptr::null_mut(),
                free: self.session_free,
                max_ms: 0,
                device: None,
                language: None,
                time_words: false,
                encode_ms: 0.0,
                decode_ms: 0.0,
            };
            let device = self.device((self.model_device)(model))?;
            if name.is_some_and(|s| !device.kind.eq_ignore_ascii_case(s)) {
                return Err(SpeechError::Unavailable);
            }
            session.device = Some(device);
            let handle = &mut session.handle;
            match role {
                Role::Speech => {
                    let mut p = SessionParams::default();
                    (self.session_params_init)(&mut p);
                    if let Some(n) = threads {
                        p.n_threads = n;
                    }
                    status((self.session_init)(model, &p, handle))?;
                }
                Role::Silero => {
                    session.free = self.vad_session_free;
                    let mut p = VadSession::default();
                    (self.vad_session_params_init)(&mut p);
                    p.threads = threads.unwrap_or(1);
                    status((self.vad_session_init)(model, &p, handle))?;
                }
                Role::Sortformer => {
                    session.free = self.diarize_session_free;
                    let mut p = DiarizeSession::default();
                    (self.diarize_session_params_init)(&mut p);
                    p.threads = threads.unwrap_or(4);
                    status((self.diarize_session_init)(model, &p, handle))?;
                }
            }
            if handle.is_null() {
                return Err(SpeechError::Unavailable);
            }
            if role == Role::Speech {
                let mut limits = Limits::default();
                (self.session_limits_init)(&mut limits);
                status((self.session_get_limits)(*handle, &mut limits))?;
                if limits.max_ms == 0 {
                    let mut caps = Capabilities::default();
                    (self.capabilities_init)(&mut caps);
                    status((self.model_get_capabilities)(model, &mut caps))?;
                    limits.max_ms = caps.max_ms;
                }
                session.max_ms = limits.max_ms.max(0) as usize;
            }
            Ok(session)
        }
    }
}

pub struct Session<'a> {
    api: &'a Runtime,
    model: Handle,
    role: Role,
    handle: Handle,
    free: Free,
    max_ms: usize,
    device: Option<Device>,
    language: Option<CString>,
    time_words: bool,
    pub encode_ms: f64,
    pub decode_ms: f64,
}

// SAFETY: transcribe.cpp sessions support sequential use on different worker
// threads. This value owns the model exclusively. No handle is shared or cloned.
unsafe impl Send for Session<'_> {}

impl Drop for Session<'_> {
    fn drop(&mut self) {
        // SAFETY: exactly one matching destructor per handle, session first.
        unsafe {
            if !self.handle.is_null() {
                (self.free)(self.handle);
            }
            (self.api.model_free)(self.model);
        }
    }
}

impl Session<'_> {
    pub(super) fn transcribe(
        &mut self,
        samples: &[f32],
        trim: bool,
        turn: Option<f64>,
        cancel: &AtomicBool,
    ) -> Result<Vec<Span>> {
        self.length(Role::Speech, samples)?;
        let _guard = ClearAbort {
            session: self.handle,
            clear: self.api.set_abort_callback,
        };
        // SAFETY: exclusive session access, synchronous native calls and a
        // guard that unregisters the callback before returning to the caller.
        unsafe {
            (self.api.set_abort_callback)(
                self.handle,
                Some(should_abort),
                ptr::from_ref(cancel).cast_mut().cast(),
            );
        }
        self.time_words = turn.is_some();
        super::decode_samples(self, samples, trim, turn)
    }

    pub fn device(&self) -> &Device {
        self.device.as_ref().expect("initialized session")
    }
    pub(super) fn available_memory(&self) -> Result<u64> {
        // SAFETY: the model is live and no call is in flight on this session.
        let handle = unsafe { (self.api.model_device)(self.model) };
        Ok(self.api.device(handle)?.free)
    }
    pub fn backend(&self) -> String {
        // SAFETY: this session owns the model referenced by the returned string.
        unsafe { string((self.api.model_backend)(self.model)) }
    }

    pub fn language(&mut self, code: &str) -> Result<()> {
        self.language = match code {
            "auto" => None,
            code if super::models::SPEECH_LANGUAGES.contains(&code) => {
                Some(CString::new(code).map_err(|_| SpeechError::Language)?)
            }
            _ => return Err(SpeechError::Language),
        };
        Ok(())
    }

    fn length(&self, role: Role, samples: &[f32]) -> Result<i32> {
        if self.role != role || samples.is_empty() {
            return Err(SpeechError::Window);
        }
        samples.len().try_into().map_err(|_| SpeechError::Window)
    }

    pub fn voice(&mut self, samples: &[f32]) -> Result<Vec<Range<usize>>> {
        let len = self.length(Role::Silero, samples)?;
        let api = self.api;
        let mut params = Vad::default();
        let mut result = VadResult::default();
        let mut ranges = Vec::new();
        // SAFETY: role, sample count and session lifetime checked, no aliases.
        unsafe {
            (api.vad_params_init)(&mut params);
            params.threshold = 0.42;
            params.speech = 140;
            params.silence = 580;
            params.pad = 240;
            status((api.vad_run)(self.handle, samples.as_ptr(), len, &params))?;
            (api.vad_result_init)(&mut result);
            status((api.vad_get_result)(self.handle, &mut result))?;
            for i in 0..result.n_segments {
                let mut segment = VadSegment::default();
                (api.vad_segment_init)(&mut segment);
                status((api.vad_get_segment)(self.handle, i, &mut segment))?;
                let start = segment.start.max(0) as usize;
                let end = (segment.end.max(0) as usize).min(samples.len());
                if start < end {
                    ranges.push(start..end);
                }
            }
        }
        Ok(ranges)
    }

    pub fn turns(&mut self, samples: &[f32]) -> Result<Vec<(Range<usize>, i32)>> {
        let len = self.length(Role::Sortformer, samples)?;
        let api = self.api;
        let mut params = Diarize::default();
        let mut turns = Vec::new();
        let sample = |ms: i64| {
            (ms.max(0) as usize)
                .saturating_mul(PER_MS)
                .min(samples.len())
        };
        // SAFETY: same ownership as voice(), with the separate diarization API.
        unsafe {
            (api.diarize_params_init)(&mut params);
            status((api.diarize_run)(
                self.handle,
                samples.as_ptr(),
                len,
                &params,
            ))?;
            for i in 0..(api.diarize_n_segments)(self.handle) {
                let mut segment = Speaker::default();
                (api.speaker_segment_init)(&mut segment);
                status((api.diarize_get_segment)(self.handle, i, &mut segment))?;
                let range = sample(segment.start)..sample(segment.end);
                if !range.is_empty() {
                    turns.push((range, segment.id));
                }
            }
        }
        Ok(turns)
    }
}

impl Decoder for Session<'_> {
    fn max_audio_ms(&self) -> usize {
        self.max_ms
    }

    fn run(&mut self, samples: &[f32]) -> Result<Prediction> {
        let len = self.length(Role::Speech, samples)?;
        let api = self.api;
        let mut params = Run::default();
        let mut timing = Timing::default();
        let mut result = Prediction::default();
        // SAFETY: the call is synchronous, PCM and language remain borrowed
        // until completion. Copy text and times before reusing this session.
        unsafe {
            (api.run_params_init)(&mut params);
            params.timestamps = 2; // segment
            params.language = self
                .language
                .as_ref()
                .map_or(ptr::null(), |lang| lang.as_ptr());
            status((api.run)(self.handle, samples.as_ptr(), len, &params))?;
            if (api.was_aborted)(self.handle) {
                return Err(SpeechError::Canceled);
            }
            if (api.was_truncated)(self.handle) {
                return Err(SpeechError::Truncated);
            }
            (api.timings_init)(&mut timing);
            status((api.get_timings)(self.handle, &mut timing))?;
            self.encode_ms += f64::from(timing.encode);
            self.decode_ms += f64::from(timing.decode);
            for i in 0..(api.n_segments)(self.handle) {
                let mut segment = NativeSegment::default();
                (api.segment_init)(&mut segment);
                status((api.get_segment)(self.handle, i, &mut segment))?;
                result.segments.push(Span {
                    start: segment.start,
                    end: segment.end,
                    text: string(segment.text),
                });
            }
            if !result
                .segments
                .iter()
                .any(|s| s.start >= 0 && s.end > s.start && !s.text.trim().is_empty())
            {
                result.text = string((api.full_text)(self.handle));
                for i in 0..(api.n_tokens)(self.handle) {
                    let mut token = Token::default();
                    (api.token_init)(&mut token);
                    status((api.get_token)(self.handle, i, &mut token))?;
                    if self.time_words
                        && token.start >= 0
                        && token.end > token.start
                        && (result.word_starts.is_empty()
                            || (!token.text.is_null()
                                && CStr::from_ptr(token.text)
                                    .to_bytes()
                                    .starts_with("▁".as_bytes())))
                    {
                        result.word_starts.push(token.start);
                    }
                    result.tokens.push(token.start..token.end);
                }
            }
        }
        Ok(result)
    }
}
