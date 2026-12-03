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
    vad: Option<Vad>,
    _whisper: Library,
    _ggml: Library,
    _cuda: Option<Library>,
}

#[repr(C)]
struct VadParams {
    threads: c_int,
    gpu: bool,
    device: c_int,
}
struct Vad {
    ctx: NonNull<c_void>,
    detect: unsafe extern "C" fn(Ptr, *const f32, c_int) -> bool,
    count: unsafe extern "C" fn(Ptr) -> c_int,
    probs: unsafe extern "C" fn(Ptr) -> *const f32,
    free: unsafe extern "C" fn(Ptr),
}
impl Drop for Vad {
    fn drop(&mut self) {
        unsafe { (self.free)(self.ctx.as_ptr()) }
    }
}
impl Vad {
    fn load(lib: &Library, path: &Path) -> Result<Self> {
        let path = CString::new(path.to_str().context("Invalid speech detector path")?)?;
        unsafe {
            let open = lib.get::<unsafe extern "C" fn(*const c_char, VadParams) -> Ptr>(
                b"whisper_vad_init_from_file_with_params",
            )?;
            let detect = *lib.get(b"whisper_vad_detect_speech")?;
            let count = *lib.get(b"whisper_vad_n_probs")?;
            let probs = *lib.get(b"whisper_vad_probs")?;
            let free = *lib.get(b"whisper_vad_free")?;
            let ctx = NonNull::new(open(
                path.as_ptr(),
                VadParams {
                    threads: 1,
                    gpu: false,
                    device: 0,
                },
            ))
            .context("Cannot load the packaged Silero speech detector")?;
            Ok(Self {
                ctx,
                detect,
                count,
                probs,
                free,
            })
        }
    }
    fn has_voice(&self, samples: &[f32]) -> Result<bool> {
        unsafe {
            let ctx = self.ctx.as_ptr();
            ensure!(
                (self.detect)(ctx, samples.as_ptr(), samples.len().try_into()?),
                "Local speech detector failed"
            );
            let n = (self.count)(ctx);
            let p = (self.probs)(ctx);
            ensure!(
                n > 0 && n as usize <= samples.len() && !p.is_null(),
                "Invalid speech detector output"
            );
            Ok(std::slice::from_raw_parts(p, n as usize)
                .iter()
                .any(|&v| v >= 0.15))
        }
    }
}

fn clean_segments(raw: &str) -> String {
    if !raw.contains("[BLANK_AUDIO]") {
        return raw.trim().to_owned();
    }
    let mut parts = raw.split("[BLANK_AUDIO]");
    let mut out = parts.next().unwrap().to_owned();
    for next in parts.filter(|s| !s.is_empty()) {
        let next = if out.ends_with(char::is_whitespace) {
            next.trim_start()
        } else {
            next
        };
        if out.ends_with(char::is_alphanumeric) && next.starts_with(char::is_alphanumeric) {
            out.push(' ');
        }
        out.push_str(next);
    }
    out.trim().to_owned()
}

pub enum Passage {
    NoVoice,
    Clean(String),
    DisplayOnly(String),
}
impl Passage {
    // Validation tools should fail, not score or deliver a damaged result.
    #[allow(dead_code)]
    pub fn require_clean(self) -> Result<String> {
        match self {
            Self::NoVoice => Ok(String::new()),
            Self::Clean(text) => Ok(text),
            Self::DisplayOnly(_) => anyhow::bail!("Incomplete decoder text"),
        }
    }
}

pub(crate) fn read_segments<'a>(
    count: c_int,
    mut segment: impl FnMut(c_int) -> Result<&'a [u8]>,
) -> Result<Passage> {
    ensure!(count >= 0, "Invalid Whisper segment count.");
    let mut bytes = Vec::new();
    for i in 0..count {
        bytes.extend_from_slice(segment(i)?);
    }
    // A code point can straddle Whisper segments, but never carry bytes across decodes.
    match std::str::from_utf8(&bytes) {
        Ok(text) => Ok(Passage::Clean(clean_segments(text))),
        Err(_) => Ok(Passage::DisplayOnly(clean_segments(
            &String::from_utf8_lossy(&bytes),
        ))),
    }
}

fn select_language(es: f32, en: f32, prior: Option<Language>) -> (Language, bool) {
    let best = if es > en {
        Language::Spanish
    } else {
        Language::English
    };
    let confident = es.max(en) >= 0.75 && (es - en).abs() >= 0.5;
    (
        if confident {
            best
        } else {
            prior.unwrap_or(best)
        },
        confident,
    )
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
        Self::load_with_detector(root, true)
    }
    pub fn load_with_detector(root: &Path, use_detector: bool) -> Result<Self> {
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
            let vad = use_detector
                .then(|| Vad::load(&lib, &root.join("ggml-silero-v6.2.0.bin")))
                .transpose()?;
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
                vad,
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
    ) -> Result<(Language, Passage)> {
        let mut samples: Vec<_> = pcm
            .chunks_exact(2)
            .map(|p| i16::from_le_bytes([p[0], p[1]]) as f32 / 32768.)
            .collect();
        samples.resize(samples.len().max(17600), 0.);
        self.language_confident = false;
        if let Some(vad) = &self.vad
            && !vad.has_voice(&samples)?
        {
            return Ok((
                language.or(prior).unwrap_or(Language::English),
                Passage::NoVoice,
            ));
        }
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
                let (selected, confident) = select_language(es, en, prior);
                self.language_confident = confident;
                selected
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
            let result = read_segments((self.count)(ctx), |idx| {
                let raw = (self.text)(ctx, idx);
                ensure!(!raw.is_null(), "Whisper returned an invalid segment.");
                Ok(CStr::from_ptr(raw).to_bytes())
            })?;
            Ok((language, result))
        }
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        unsafe { (self.free)(self.ctx.as_ptr()) }
    }
}

#[cfg(test)]
mod quality_tests {
    use super::*;
    #[test]
    fn segment_boundary_is_not_a_character_boundary() -> Result<()> {
        let parts: &[&[u8]] = &[b"caf\xc3", b"\xa9 \xf0\x9f", b"\x99\x82"];
        assert_eq!(
            read_segments(3, |i| Ok(parts[i as usize]))?.require_clean()?,
            "café 🙂"
        );
        let reported = b"012345678901234567890123456789012\xff texto";
        assert_eq!(
            std::ffi::CString::new(&reported[..])?
                .to_str()
                .unwrap_err()
                .to_string(),
            "invalid utf-8 sequence of 1 bytes from index 33"
        );
        for bytes in [
            &reported[..],
            &b"antes \xff despu\xc3\xa9s"[..],
            &b"antes \xe2\x82"[..],
        ] {
            assert!(
                matches!(read_segments(1, |_| Ok(bytes))?, Passage::DisplayOnly(text) if text == String::from_utf8_lossy(bytes))
            );
        }
        assert_eq!(
            read_segments(1, |_| Ok("Texto válido �".as_bytes()))?.require_clean()?,
            "Texto válido �"
        );
        assert!(read_segments(1, |_| anyhow::bail!("null segment")).is_err());
        assert!(read_segments(-1, |_| Ok(b"")).is_err());
        Ok(())
    }
    #[test]
    fn only_the_exact_control_marker_is_removed() {
        for (raw, expected) in [
            (" [BLANK_AUDIO][BLANK_AUDIO] ", ""),
            (
                "[BLANK_AUDIO] Sí, sí, marketing. [BLANK_AUDIO]",
                "Sí, sí, marketing.",
            ),
            ("web[BLANK_AUDIO][BLANK_AUDIO]app", "web app"),
            ("uno  dos [BLANK_AUDIO] tres", "uno  dos tres"),
            (
                "[blank_audio] [música] ¡no, no!",
                "[blank_audio] [música] ¡no, no!",
            ),
        ] {
            assert_eq!(clean_segments(raw), expected);
        }
    }
    #[test]
    fn uncertain_switch_retains_prior_but_strong_switch_wins() {
        let prev = Some(Language::Spanish);
        assert!(select_language(0.13, 0.2, prev) == (Language::Spanish, false));
        assert!(select_language(0.08, 0.88, prev) == (Language::English, true));
    }
}
