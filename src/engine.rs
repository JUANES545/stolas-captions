use anyhow::{Context, Result, ensure};
use libloading::os::windows::Library;
use std::{
    ffi::{CStr, CString, c_char, c_int, c_void},
    path::Path,
    ptr::NonNull,
    sync::atomic::{AtomicBool, Ordering},
};

// By-value C layouts from whisper.cpp b5907/include/whisper.h. Keep the
// package checksum and version guard in sync before changing this ABI.
type Ptr = *mut c_void;
#[repr(C)]
#[derive(Clone, Copy)]
struct ContextParams {
    gpu: bool,
    flash: bool,
    device: i32,
    dtw: bool,
    preset: i32,
    top: i32,
    head_count: usize,
    heads: Ptr,
    memory: usize,
}
#[repr(C)]
struct Params {
    strategy: i32,
    threads: i32,
    max_ctx: i32,
    offset: i32,
    duration: i32,
    translate: bool,
    no_context: bool,
    no_times: bool,
    single: bool,
    special: bool,
    progress: bool,
    realtime: bool,
    timestamps: bool,
    token_times: bool,
    pt: f32,
    ptsum: f32,
    max_len: i32,
    split: bool,
    max_tokens: i32,
    debug: bool,
    audio_ctx: i32,
    diarize: bool,
    suppress: Ptr,
    initial: Ptr,
    carry: bool,
    tokens: Ptr,
    token_count: i32,
    language: *const c_char,
    detect: bool,
    blank: bool,
    non_speech: bool,
    temperature: f32,
    max_initial: f32,
    penalty: f32,
    temp_inc: f32,
    entropy: f32,
    logprob: f32,
    no_speech: f32,
    best_of: i32,
    beam_size: i32,
    patience: f32,
    callbacks_and_userdata: [Ptr; 10],
    rules: Ptr,
    rule_count: usize,
    start_rule: usize,
    grammar_penalty: f32,
    vad: bool,
    vad_path: Ptr,
    vad_threshold: f32,
    min_speech: i32,
    min_silence: i32,
    max_speech: f32,
    pad: i32,
    overlap: f32,
}

pub struct Engine {
    pub language_confident: bool,
    pub backend: String,
    ctx: NonNull<c_void>,
    params: unsafe extern "C" fn(c_int) -> Params,
    full: unsafe extern "C" fn(Ptr, Params, *const f32, c_int) -> c_int,
    count: unsafe extern "C" fn(Ptr) -> c_int,
    text: unsafe extern "C" fn(Ptr, c_int) -> *const c_char,
    free: unsafe extern "C" fn(Ptr),
    _whisper: Library,
    _ggml: Library,
    _cuda: Option<Library>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Language {
    English,
    Spanish,
}

impl Language {
    pub fn label(self) -> &'static str {
        match self {
            Self::English => "English",
            Self::Spanish => "Spanish",
        }
    }
    fn code(self) -> &'static CStr {
        match self {
            Self::English => c"en",
            Self::Spanish => c"es",
        }
    }
}

static USING_CUDA: AtomicBool = AtomicBool::new(false);
unsafe extern "C" fn engine_log(_: c_int, text: *const c_char, _: Ptr) {
    if text.is_null() {
        return;
    }
    let message = unsafe { CStr::from_ptr(text) }.to_bytes();
    if message.starts_with(b"whisper_backend_init_gpu: using CUDA") {
        USING_CUDA.store(true, Ordering::Relaxed);
    } else if message.starts_with(b"whisper_backend_init_gpu: failed to initialize") {
        USING_CUDA.store(false, Ordering::Relaxed);
    }
}
impl Engine {
    pub fn load(root: &Path) -> Result<Self> {
        let dir = root.join("engine");
        let model = CString::new(
            root.join("ggml-base.bin")
                .to_str()
                .context("Invalid model path")?,
        )?;
        let backend_dir = CString::new(dir.to_str().context("Invalid engine path")?)?;
        unsafe {
            // Only search the engine directory and System32 for dependent DLLs.
            let ggml = Library::load_with_flags(dir.join("ggml.dll"), 0x900)?;
            let base = Library::load_with_flags(dir.join("ggml-base.dll"), 0x900)?;
            let description_of = base.get::<unsafe extern "C" fn(Ptr) -> *const c_char>(
                b"ggml_backend_dev_description",
            )?;
            let gpu_by_name = ggml
                .get::<unsafe extern "C" fn(*const c_char) -> Ptr>(b"ggml_backend_dev_by_name")?;
            let lib = Library::load_with_flags(dir.join("whisper.dll"), 0x900)?;
            let version = lib.get::<unsafe extern "C" fn() -> *const c_char>(b"whisper_version")?();
            ensure!(
                !version.is_null() && CStr::from_ptr(version).to_bytes() == b"1.9.6",
                "Expected whisper.cpp b5907. Restore the packaged engine folder."
            );
            let cpu = std::env::args().any(|a| a == "--cpu");
            let cuda = if cpu {
                None
            } else {
                Library::load_with_flags(dir.join("ggml-cuda.dll"), 0x900).ok()
            };
            USING_CUDA.store(false, Ordering::Relaxed);
            lib.get::<unsafe extern "C" fn(unsafe extern "C" fn(c_int, *const c_char, Ptr), Ptr)>(
                b"whisper_log_set",
            )?(engine_log, std::ptr::null_mut());
            ggml.get::<unsafe extern "C" fn(*const c_char)>(b"ggml_backend_load_all_from_path")?(
                backend_dir.as_ptr(),
            );
            let params = *lib.get(b"whisper_full_default_params")?;
            let full = *lib.get(b"whisper_full")?;
            let count = *lib.get(b"whisper_full_n_segments")?;
            let text = *lib.get(b"whisper_full_get_segment_text")?;
            let free = *lib.get(b"whisper_free")?;
            let mut options = lib.get::<unsafe extern "C" fn() -> ContextParams>(
                b"whisper_context_default_params",
            )?();
            options.gpu = cuda.is_some();
            let open = lib.get::<unsafe extern "C" fn(*const c_char, ContextParams) -> Ptr>(
                b"whisper_init_from_file_with_params",
            )?;
            let ctx = NonNull::new(open(model.as_ptr(), options)).or_else(|| {
                if !options.gpu { return None; }
                options.gpu = false;
                USING_CUDA.store(false, Ordering::Relaxed);
                NonNull::new(open(model.as_ptr(), options))
            }).context("Could not initialize the model on a compatible backend. Restore the engine folder.")?;
            let backend = if USING_CUDA.load(Ordering::Relaxed) {
                let device = gpu_by_name(c"CUDA0".as_ptr());
                let name = if device.is_null() {
                    std::ptr::null()
                } else {
                    description_of(device)
                };
                let description = if name.is_null() {
                    c"CUDA0".as_ptr()
                } else {
                    name
                };
                format!("CUDA: {}", CStr::from_ptr(description).to_string_lossy())
            } else if cpu {
                "CPU (requested)".into()
            } else {
                "CPU (CUDA unavailable)".into()
            };
            Ok(Self {
                language_confident: false,
                backend,
                ctx,
                params,
                full,
                count,
                text,
                free,
                _whisper: lib,
                _ggml: ggml,
                _cuda: cuda,
            })
        }
    }

    pub fn decode(
        &mut self,
        pcm: &[u8],
        language: Option<Language>,
        prior: Option<Language>,
        context: &str,
    ) -> Result<(Language, String)> {
        let mut samples: Vec<_> = pcm
            .chunks_exact(2)
            .map(|p| i16::from_le_bytes([p[0], p[1]]) as f32 / 32768.)
            .collect();
        samples.resize(samples.len().max(17600), 0.);
        unsafe {
            let mut p = (self.params)(0); // greedy
            let ctx = self.ctx.as_ptr();
            let language = if let Some(known) = language {
                known
            } else {
                let mel =
                    self._whisper
                        .get::<unsafe extern "C" fn(Ptr, *const f32, c_int, c_int) -> c_int>(
                            b"whisper_pcm_to_mel",
                        )?;
                let detect =
                    self._whisper
                        .get::<unsafe extern "C" fn(Ptr, c_int, c_int, *mut f32) -> c_int>(
                            b"whisper_lang_auto_detect",
                        )?;
                let id = self
                    ._whisper
                    .get::<unsafe extern "C" fn(*const c_char) -> c_int>(b"whisper_lang_id")?;
                let max_id = self
                    ._whisper
                    .get::<unsafe extern "C" fn() -> c_int>(b"whisper_lang_max_id")?(
                );
                ensure!(
                    (1..1024).contains(&max_id),
                    "Invalid language table in the local engine."
                );
                let mut scores = vec![0f32; max_id as usize + 1];
                ensure!(
                    mel(ctx, samples.as_ptr(), samples.len().try_into()?, p.threads) == 0
                        && detect(ctx, 0, p.threads, scores.as_mut_ptr()) >= 0,
                    "Could not detect the spoken language."
                );
                let score = |lang: Language| {
                    scores
                        .get(id(lang.code().as_ptr()) as usize)
                        .copied()
                        .context("Language missing from local engine")
                };
                let es = score(Language::Spanish)?;
                let en = score(Language::English)?;
                self.language_confident = es.max(en) >= 0.75 && (es - en).abs() >= 0.5;
                if es > en {
                    Language::Spanish
                } else {
                    Language::English
                }
            };
            p.language = language.code().as_ptr();
            p.translate = false;
            let prompt = CString::new(context)?;
            if prior == Some(language) && !context.is_empty() {
                p.initial = prompt.as_ptr() as Ptr;
            }
            p.no_context = true;
            p.no_times = true;
            p.progress = false;
            p.realtime = false;
            p.timestamps = false;
            p.best_of = 1;
            ensure!(
                (self.full)(ctx, p, samples.as_ptr(), samples.len().try_into()?) == 0,
                "Local transcription failed."
            );
            let mut result = String::new();
            for idx in 0..(self.count)(ctx) {
                let raw = (self.text)(ctx, idx);
                ensure!(!raw.is_null(), "Whisper returned an invalid segment.");
                result.push_str(CStr::from_ptr(raw).to_str()?);
            }
            Ok((language, result.trim().to_owned()))
        }
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        unsafe { (self.free)(self.ctx.as_ptr()) }
    }
}
