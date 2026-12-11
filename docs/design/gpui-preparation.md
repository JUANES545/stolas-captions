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

Host Rust/Cargo: **1.100.1**, only `x86_64-pc-windows-gnu` installed. GPUI's `rust-toolchain.toml:2` pins contributor Rust **1.100.0**, not a declared MSRV. Neither inspected root manifest nor the GPUI/Kit package manifests declare `rust-version`. Upstream `docs/src/platforms/windows.md:17–43,47–62` documents MSVC and says default debug does not need FXC. That claim does **not** describe the published 0.3.0 renderer on a native Windows host (see below).

The scratch project lives in `.ai-refs/probe`, outside the product workspace. The initial published-Kit graph was rejected before linking because it included two runtime families. The corrected probe points `gpui-kit` at the pinned checkout's `crates/kit`, enables `gpui-pre,component,assets` without defaults, and pins direct `gpui = "=0.3.0"`. Its entry point constructs a minimal Kit root. Build only: `cargo build -j 4 --target x86_64-pc-windows-gnu` from the probe. Do **not** use `cargo run`.

**Observed GNU result:** the scratch application linked in both debug and release using one official `gpui` and `gpui_platform` at 0.3.0, local Kit 0.13.0, no `gpui-pre` runtime. Scratch lock SHA-256: `8971dc05d7af99370a8cd4625daacfca46e1f90dd280703714bd6a1b00cc2f38`. Earlier failed attempts identify which tools matter:

1. Stock environment: `error calling dlltool 'dlltool.exe': program not found` (`official-build.log`, exit 101).
2. The release script's expected `%LOCALAPPDATA%\StolasCaptions\build-tools\llvm-dlltool.exe` was absent. The Rust sysroot did contain GNU `dlltool.exe` and `rust-lld.exe`. With the sysroot's `bin\self-contained` and `bin` on the process PATH and `-C dlltool=dlltool.exe -C linker=rust-lld.exe -C linker-flavor=ld.lld`, `cargo build --offline --locked --target x86_64-pc-windows-gnu -j 4` reached import-library creation for `kernel32.dll` and failed with `dlltool.exe: CreateProcess` (`official-bundled-build.log`, exit 101). No `as.exe` or target-prefixed assembler was on PATH. The diagnostic does not identify the failed child by name.
3. **Working import tools:** put `%LOCALAPPDATA%\WindowTranscriber\build-tools` and the Rust GNU sysroot's `lib\rustlib\x86_64-pc-windows-gnu\bin` on the build process's PATH. Use `-C dlltool=llvm-dlltool.exe -C linker=rust-lld.exe -C linker-flavor=ld.lld` for host and target, then `cargo build --offline --locked -j 4` (native GNU host, no explicit target). This cleared the earlier failure. GPUI 0.3.0 `build.rs:44–46` then failed with `NotAttempted("windres")` (`official-historical-build.log`, exit 101).

4. Verified the [official portable LLVM-MinGW UCRT archive](https://github.com/mstorsjo/llvm-mingw/releases/download/20261202/llvm-mingw-20261202-ucrt-x86_64.zip) before extraction, SHA-256 `89853ceeae5863c9e69b13576d0da910b586aff5b250a3a4c2951cd71b497158`. Checked all 9,315 paths and extracted 752,174,630 bytes under `.ai-refs/tools/llvm-mingw-20261202-ucrt-x86_64`. Native `embed-resource 3.0.12/src/windows_not_msvc.rs:21–35,49–78` invokes `windres --target pe-x86-64` via PATH; the documented target-specific `RC` override alone is not sufficient on this backend. The portable `windres.exe` and `x86_64-w64-mingw32-windres.exe` have identical hashes. `llvm-readobj --coff-resources` confirmed the linked manifest (type 24, ID 1, 1,394 bytes). No global PATH or SDK change.
5. The published `gpui_renderer_d3d11 0.3.0`, source revision `531fd5df2f7fb9c6f8406f885c5254dfa5755ba9`, `build.rs:35–64,98–151`, calls its FXC finder even in native debug unless `GPUI_SHADERS_DIR` is set. The unmodified build failed with `Failed to find the Windows SDK` (`portable-debug.log`). Its `runtime_shaders` platform feature affects Apple backends, not this D3D11 path. Used the renderer crate's actual `src/shaders.hlsl`, SHA-256 `2ad091dc17a94084f160656f1bedd7fb76dbe0691e6a2908bd952cd94695b8e2`, **not** the different HLSL in the reference checkout.

**Reproduce the pilot.** Keep the clean pinned Kit checkout at `.ai-refs/gpui-kit` and the verified portable toolchain at the path above. If the Cargo cache is empty, populate it with `cargo fetch --locked --target x86_64-pc-windows-gnu --manifest-path experiments\gpui-pilot\Cargo.toml`. From the repository root run either command in PowerShell 7; neither starts the GUI:

```powershell
pwsh -NoProfile -File experiments\gpui-pilot\Build-Pilot.ps1 -Profile debug
pwsh -NoProfile -File experiments\gpui-pilot\Build-Pilot.ps1 -Profile release
```

The script builds `compile_shaders.cpp` with the portable x64 compiler. It uses `D3DCompile` from Windows' System32 `d3dcompiler_47.dll` on the locked HLSL for `quad`, `opaque_quad`, `shadow`, `path_tile`, `underline`, `monochrome_sprite`, `subpixel_sprite`, and `polychrome_sprite`. Each `{module}_vertex` uses `vs_4_1`; each `{module}_fragment` uses `ps_4_1`. Debug uses debug information + skipped optimization, release optimization level 3. It strips debug/private metadata, saves the 16 DXBC objects under `.ai-refs/pilot-shaders/{profile}`, and sets `GPUI_SHADERS_DIR` for Cargo. No prebuilt shaders, placeholders or FXC impersonation. The native compiler emitted warnings about potentially uninitialized values and negative `pow` inputs in upstream HLSL; Stolas did not change those shaders. The two original scratch build logs are `.ai-refs/probe/{portable-debug-shaders,portable-release-shaders}.log`.

**Private window evidence.** The standalone package `experiments/gpui-pilot` links no Stolas engine, input hooks or audio. Replay drives a bounded receiver with drafts and two final paragraphs. Stop/Clear invalidate its epoch. Copy targets an in-memory test buffer only. Run the fixture with `python experiments\gpui-pilot\private_fixture.py .ai-refs\probe\target\debug\stolas-gpui-pilot.exe .ai-refs\pilot-evidence` using the existing Windows fixture dependencies. It starts the observer and app on a new non-input desktop, operates on the pilot's HWND, and never switches desktops.

Debug evidence in `.ai-refs/pilot-evidence-access`: `pilot-private.png` contains all 512 pixels of the painted 32×16 marker, not just window chrome. `pilot-evidence.json` records both paragraph names in order, copying only paragraph 2 via UIA Invoke, Stop during a draft, Clear during a draft, and replay. The resized client measured 624×441 at 96 DPI. No UIA descendant reported keyboard focus before or after a targeted Tab; that does not verify keyboard navigation or Narrator. High-contrast switching, other DPI settings, text-range selection, real ASR, scrolling a long transcript, overlay activation and idle frame pacing remain unverified. Keep NWG for those contracts; this binary is a pilot, not an installer.

## Migration gates (in order)

1. **Build and link a scratch executable.** Keep one runtime, record its Cargo.lock and native tools, then separately prove debug and release linkage in an approved environment. Decide whether to retain GNU or support a separate MSVC build. No toolchain change to the shipping project.
2. **Pilot one ordinary window.** Use synthetic events and a bounded receiver for Settings/transcript. In isolation, verify keyboard, UIA, high contrast, DPI, selection, rapid drafts, ordered finals/errors, Clear/Stop and shutdown. Keep the existing UI as fallback.
3. **Decide on overlays and release.** Compare native overlays with the candidate on an isolated desktop: foreground HWND unchanged, input passes through except in placement mode, waveform sleeps when idle, translation revisions and recovery survive teardown. Measure CPU/frame timing, accessibility and installed payload before a separate release decision. If activation or delivery differs, keep the native implementation.
