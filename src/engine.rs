use anyhow::{Context, Result, ensure};
use libloading::os::windows::Library;
use std::{
    ffi::{CStr, CString, c_char, c_int, c_void},
    path::Path,
    ptr::NonNull,
};

// By-value C layouts from whisper.cpp v1.9.2/include/whisper.h. Keep the
// package checksum and version guard in sync before changing this ABI.
type Ptr = *mut c_void;
#[repr(C)]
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
    ctx: NonNull<c_void>,
    params: unsafe extern "C" fn(c_int) -> Params,
    full: unsafe extern "C" fn(Ptr, Params, *const f32, c_int) -> c_int,
    count: unsafe extern "C" fn(Ptr) -> c_int,
    text: unsafe extern "C" fn(Ptr, c_int) -> *const c_char,
    free: unsafe extern "C" fn(Ptr),
    _whisper: Library,
    _ggml: Library,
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
            let lib = Library::load_with_flags(dir.join("whisper.dll"), 0x900)?;
            let version = lib.get::<unsafe extern "C" fn() -> *const c_char>(b"whisper_version")?();
            ensure!(
                !version.is_null() && CStr::from_ptr(version).to_bytes() == b"1.9.2",
                "Expected whisper.cpp 1.9.2. Restore the packaged engine folder."
            );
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
            options.gpu = false;
            let open = lib.get::<unsafe extern "C" fn(*const c_char, ContextParams) -> Ptr>(
                b"whisper_init_from_file_with_params",
            )?;
            let ctx = NonNull::new(open(model.as_ptr(), options))
                .context("Could not load the multilingual model and CPU backend")?;
            Ok(Self {
                ctx,
                params,
                full,
                count,
                text,
                free,
                _whisper: lib,
                _ggml: ggml,
            })
        }
    }

    pub fn decode(&mut self, pcm: &[u8]) -> Result<String> {
        let mut samples: Vec<_> = pcm
            .chunks_exact(2)
            .map(|p| i16::from_le_bytes([p[0], p[1]]) as f32 / 32768.)
            .collect();
        samples.resize(samples.len().max(17600), 0.);
        unsafe {
            let mut p = (self.params)(0); // greedy
            p.language = c"es".as_ptr();
            p.no_context = true;
            p.no_times = true;
            p.progress = false;
            p.realtime = false;
            p.timestamps = false;
            p.best_of = 1;
            let ctx = self.ctx.as_ptr();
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
            Ok(result.trim().to_owned())
        }
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        unsafe { (self.free)(self.ctx.as_ptr()) }
    }
}
