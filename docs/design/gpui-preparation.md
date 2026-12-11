# GPUI feasibility for Stolas Captions 0.18.0

Keep the NWG release. This branch prepares a decision; it does not switch the UI, target, installer or dependencies. Baseline: `bb5c68f51f4481c8a059923c76e6d38b1536ff98`.

## What to pin

First ignore `/.ai-refs/`, then clone `zed-industries/gpui` and `longbridge/gpui-kit` there with `git clone --depth 1`. Both clones reported `--is-shallow-repository=true`. The application does not depend on these directories. Source locations below refer to these revisions:

| Reference | Revision | Relationship |
|---|---|---|
| `.ai-refs/gpui` | `cb549019fb2982acbfc92f86cf8db6347cf2a188` | API reference checkout. Do not equate its HEAD with the published crate. |
| `.ai-refs/gpui-kit` | `5e6fdb4bd721185b574735f66b1cba4386707f07` | `Cargo.toml:52–80` uses local Kit components and official registry `gpui` and `gpui_platform` **`=0.3.0`**. The feature still says `gpui-pre`; the macro helper still uses `gpui-pre-macros =0.3.16`. The optional Fast engine is a different backend, not a way to combine runtime types. |
| Published `gpui-kit =0.13.0` | `24bbe05a8345e463355792e6d070f2269aec2e7a` in `.cargo_vcs_info.json` | Its **published** `Cargo.toml:299–302, 360ff` uses `gpui-pre =0.3.16` and its matching platform. Adding direct official `gpui =0.3.0` resolves two different engines. Use the Kit re-exports if deliberately choosing the published pre family instead. |

Use the pinned **Kit Git revision plus official registry GPUI** for an official-engine evaluation, not the two version labels alone. Kit's `examples/ai_recipes/src/bootstrap.rs:7–20` and `crates/kit/src/lib.rs:195–212` show the asset provider, `init`, and asynchronous `open_window`, which wraps the entity in `Root`. Keep or detach-and-log the returned task. Do not assume the stock GPUI launcher and Kit launcher have the same signature.

## What changes sides

| Stolas seam at baseline | Keep or replace |
|---|---|
| `src/main.rs:3–25,1029`, `appearance.rs:24`, `caption_settings`, `translation_settings`, `feedback`, `glyph`, `palette` | The experimental pilot may replace NWG views and notice delivery. Reuse preferences, palette decisions, local Manrope and product copy. |
| `src/audio.rs:172,213,299,490`, `engine.rs:367`, `preview.rs:1–14`, `translation.rs:69,109,117` | Keep WASAPI, native model loading, decoding, shared ASR preview policy and the translation worker unchanged. Adapt typed updates; do not make a view own a capture callback. |
| `src/picker.rs:97,111,211,319`, `targets.rs:33,39`, `transcript_view`, `paragraph_copy` | Keep HWND/PID identity, DWM previews, selection, scroll and Clear boundaries. Replacing the native edit control needs keyboard and accessibility evidence. |
| `src/floating_captions.rs:83`, `hold_to_type/indicator.rs:35`, `dictation_recovery.rs:49,168` | Keep overlays, target checks and recovery native until a replacement preserves activation, click-through, ordered recovery, and close/Stop behavior. |

For future views follow `CLAUDE.md`. GPUI `crates/gpui/src/app/context.rs:225` passes `WeakEntity<T>` and `&mut AsyncApp` to `Context::spawn`; `app/entity_map.rs:550,886` shows downgrade and fallible weak updates. `element.rs:189` defines `RenderOnce`; Kit `examples/ai_recipes/src/settings.rs:15–43` retains the subscription alongside its input entity. Distinguish cancellation on teardown from a lost terminal event.

GPUI `crates/gpui/src/elements/canvas.rs:10`, `path_builder.rs:126`, and `window.rs:3425,5537,5649` cover canvas, stroked paths, next-frame requests and painting. `platform.rs:2843–2859` documents inactive/power/thermal frame intervals. `text_system.rs:366` accepts `Vec<Cow<'static, [u8]>>` and returns `Result<()>`; handle registration failure. Do not ship Windows font bytes.

**Overlay trap:** `platform.rs:2806–2823,3047,3107` defines the options, popup kind and transparent background. Windows `crates/gpui_platform_windows/src/window.rs:490–529,625–642` hides titlebar content for `None`, adds caption/edge styles even on the popup path, suppresses the DWM popup border and chooses `SW_SHOWNA` only when `show && !focus`. A hidden popup has a different pending show command. Do not call a generic show/activate path after configuring a hidden window. Given `window: &Window`, use `raw_window_handle::HasWindowHandle::window_handle(window)` (GPUI `window.rs:8700`); the inherent `window.window_handle()` at line 3058 returns a GPUI handle, **not an HWND**. Verify applied styles, nonactivating show and real hit testing on an isolated desktop before replacing the native overlay.

## Build boundary

Host Rust/Cargo: **1.100.1**, only `x86_64-pc-windows-gnu` installed. GPUI's `rust-toolchain.toml:2` pins contributor Rust **1.100.0**, not a declared MSRV. Neither inspected root manifest nor the GPUI/Kit package manifests declare `rust-version`. Passing dependency resolution is not proof of compiler or linker compatibility. Upstream `docs/src/platforms/windows.md:17–43,47–62` documents **MSVC C++ tools, a Windows SDK and the MSVC Rust host**, not GNU. Default debug does not need `fxc.exe` at build time; native release normally uses SDK FXC. D3D11/DirectWrite operation is a separate runtime gate.

The scratch project lives in `.ai-refs/probe`, outside the product workspace. The initial published-Kit graph was rejected before linking because it included two runtime families. The corrected probe points `gpui-kit` at the pinned checkout's `crates/kit`, enables `gpui-pre,component,assets` without defaults, and pins direct `gpui = "=0.3.0"`. Its entry point constructs a minimal Kit root. Build only: `cargo build -j 4 --target x86_64-pc-windows-gnu` from the probe. Do **not** use `cargo run`.

**Observed GNU result:** resolution produced one official `gpui` and `gpui_platform` at 0.3.0, local Kit 0.13.0, no `gpui-pre` runtime. Scratch lock SHA-256: `8971dc05d7af99370a8cd4625daacfca46e1f90dd280703714bd6a1b00cc2f38`. The latest build passed `windows-sys` and stopped in GPUI's Windows manifest build, before application linkage:

1. Stock environment: `error calling dlltool 'dlltool.exe': program not found` (`official-build.log`, exit 101).
2. The release script's expected `%LOCALAPPDATA%\StolasCaptions\build-tools\llvm-dlltool.exe` was absent. The Rust sysroot did contain GNU `dlltool.exe` and `rust-lld.exe`. With the sysroot's `bin\self-contained` and `bin` on the process PATH and `-C dlltool=dlltool.exe -C linker=rust-lld.exe -C linker-flavor=ld.lld`, `cargo build --offline --locked --target x86_64-pc-windows-gnu -j 4` reached import-library creation for `kernel32.dll` and failed with `dlltool.exe: CreateProcess` (`official-bundled-build.log`, exit 101). No `as.exe` or target-prefixed assembler was on PATH. The diagnostic does not identify the failed child by name.
3. **Working import tools:** put `%LOCALAPPDATA%\WindowTranscriber\build-tools` and the Rust GNU sysroot's `lib\rustlib\x86_64-pc-windows-gnu\bin` on the build process's PATH. Use `-C dlltool=llvm-dlltool.exe -C linker=rust-lld.exe -C linker-flavor=ld.lld` for host and target, then `cargo build --offline --locked -j 4` (native GNU host, no explicit target). This cleared the earlier failure. GPUI 0.3.0 `build.rs:44–46` then failed with `NotAttempted("windres")` (`official-historical-build.log`, exit 101).

**Next GNU prerequisite:** a working Windows resource compiler for x64 COFF, including its preprocessor where required. `cargo tree -i gpui -e features` confirms `default -> windows-manifest`; `resources/windows/gpui.rc` embeds manifest ID 1, type 24. On native x64 GNU, `embed-resource 3.0.12/src/windows_not_msvc.rs:49–78` selects `windres` and requests COFF output. The historical LLVM directory supplies import/archive tools, not `windres`. Neither GNU/LLVM windres nor SDK `rc.exe` was found on PATH or in the checked Program Files trees on C:, E: and F:, Rust toolchains, Android SDK, or user package/tool directories. No alternate resource compiler was verified. Do not remove the manifest or replace it with an empty resource to obtain a passing build: it declares DPI awareness, common controls and execution level. A complete existing MinGW build host is a narrower next trial than changing the project's default to MSVC.

Logs and lock are under `.ai-refs/probe`. This is a native-tool failure, not a Rust type error, evidence that the two APIs compile together, or a proof that GNU can never work. Switching Kit versions does not supply the missing native tools. Prefer rerunning the locked probe on an existing, complete build host. The documented MSVC route needs x64 MSVC C++ build tools, the matching Rust MSVC toolchain and a Windows 10/11 SDK with FXC for the normal release path. Download/disk sizes depend on the selected versions and shared components; no size was measured and no installer was started. No binary, window, runtime accessibility or frame-rate result exists.

## Migration gates (in order)

1. **Build and link a scratch executable.** Keep one runtime, record its Cargo.lock and native tools, then separately prove debug and release linkage in an approved environment. Decide whether to retain GNU or support a separate MSVC build. No toolchain change to the shipping project.
2. **Pilot one ordinary window.** Use synthetic events and a bounded receiver for Settings/transcript. In isolation, verify keyboard, UIA, high contrast, DPI, selection, rapid drafts, ordered finals/errors, Clear/Stop and shutdown. Keep the existing UI as fallback.
3. **Decide on overlays and release.** Compare native overlays with the candidate on an isolated desktop: foreground HWND unchanged, input passes through except in placement mode, waveform sleeps when idle, translation revisions and recovery survive teardown. Measure CPU/frame timing, accessibility and installed payload before a separate release decision. If activation or delivery differs, keep the native implementation.
