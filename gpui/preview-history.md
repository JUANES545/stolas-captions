# Historical GPUI preview development ledger

# Alternate Windows transcript

This is the first product migration slice, not the white `experiments/gpui-pilot` spike or a replacement for Stolas Captions 0.18.0. The NWG executable and installer remain the default. The separate `StolasTranscript` binary compiles the existing audio, decoding, ASR preview, language and window-identity modules. Its normal startup does not capture audio or register a shortcut. Start requires an explicitly selected or restored source. It uses the same local `engine` folder and `ggml-base.bin` beside its executable for real recognition.

Use the pinned references and portable toolchain described in `docs/design/gpui-preparation.md`. From the migration worktree:

```powershell
python gpui\prepare_refs.py
cargo fetch --locked --target x86_64-pc-windows-gnu --manifest-path gpui\Cargo.toml
pwsh -NoProfile -File experiments\gpui-pilot\Build-Pilot.ps1 -Transcript -Profile release
pwsh -NoProfile -File experiments\gpui-pilot\Build-Pilot.ps1 -Transcript -Fixtures
```

The first command builds `.ai-refs\probe\target\release\StolasTranscript.exe`. The second builds the **separate debug fixture**. Only a fixture-enabled build accepts the synthetic input path, buffer sink and range-selection control. To repeat the private checks, run the following in a fresh PowerShell process. The fixture uses addressed messages and UI Automation on a new non-input desktop, temporary preferences and synthetic windows. The picker check uses the release binary, never starts capture and closes it normally.

```powershell
$env:STOLAS_FIXTURE_VIEW = 'review' # or 'load'
python gpui\private_transcript.py .ai-refs\probe\target\debug\StolasTranscript.exe .ai-refs\transcript-review
$env:STOLAS_FIXTURE_VIEW = 'picker'
python gpui\private_transcript.py .ai-refs\probe\target\release\StolasTranscript.exe .ai-refs\transcript-picker
```

| Phase 1 gate | Evidence / limit |
|---|---|
| Native paint and type | Real private-window pixels at 800×570, Umbral surfaces; process-local Manrope registration for the heading, installed Segoe UI Variable Text/Segoe UI family lookup for body text. The screenshot does not establish glyph-by-glyph fallback. |
| Worker delivery | Normal mode calls `audio::run`; the bounded receiver batches adjacent same-boundary drafts and keeps confirmed text separate. Stop drains finals; Clear advances the same timestamp boundary used by the engine. A synthetic delayed final did not restore cleared content. No real device, global capture or model inference was exercised. |
| Reading under load | 80,135 characters over the real editor bridge. The screenshot showed paragraph 299 at the tail. A pointer drag addressed to the private HWND selected text. Selection at offset 68,122, established through the editor fixture, survived an append; a text-bearing viewport crop had identical pixel hashes before and after. Copy selection and copy paragraph wrote the expected text only to the fixture sink. |
| Paragraph affordances | Start and Stop both remained visible; the inactive action was disabled. The latest-paragraph icon copied paragraph 2. Hovering paragraph 1 exposed its own icon, which copied only paragraph 1. The release executable contains no range-setup control or test-buffer message. |
| Source and settings | The release picker distinguished two same-process, same-title HWNDs, persisted the selected one, removed it after destruction, and did not silently select its twin or Entire PC. Spoken-language changes use the existing preferences writer. Settings and source picking are partial: no full 0.18 settings suite or DWM thumbnail parity. |
| Accessibility | UIA read the transcript and invoked named controls. `TextRange.Select()` did **not** apply the requested range; `GetVisibleRanges()` returned no usable viewport. Pointer selection and pixel comparison are separate evidence, not a pass for those APIs. Narrator, full keyboard flow, live high-contrast changes and multi-DPI behavior remain unverified. |
| Release | The x64 GNU build linked with the genuine Win32 manifest. The release picker ran in isolation; no installer was produced. The fixture strings checked and local Windows home path were absent from the candidate. |

Keep the NWG fallback for dictation targeting/recovery, translation, floating captions, and unmet accessibility and settings contracts. This slice does not approve an overlay, 60–120 fps performance claim, or shipping switch.

### Subsequent parity evidence

The picker now pages three cards at a time and shares the original DWM source-shape, aspect-fit and registration code. Four synthetic HWNDs on an isolated desktop produced successful native registrations at the measured card coordinates. This proves native registration and positioning, not that every source application permits composition.

Settings now applies and persists opacity, subtitle size/outline/shadow/color, the spoken language and source. The existing native floating window supports lines, click-through and optional local translation. In a private test, 85% opacity persisted and reset to 100%; the native renderer translated `Next stop: Central.` into `Siguiente parada: Central.` and moved the translation above the original. No color chooser was opened on the user's desktop. The PCM fixture uses `Engine::load`, Silero and the bundled base model directly: silence returned `NoVoice`, and generated Spanish and English speech became two ordered GPUI paragraphs. Playback/WASAPI was deliberately not opened.

**Accessible transcript** in Settings opens an owned, read-only Windows RichEdit control. It receives new confirmed text, preserves its selection, closes on Escape or Clear, and never captures input from another app. UIA `TextRange.Select("Central")` and `GetVisibleRanges()` (one range) worked there; this is an alternate reader, not new support in GPUI's editor. In pinned `accesskit_windows 0.34.0`, `node.rs:1444` returns null for visible ranges. [AccessKit HEAD f01bd07](https://github.com/AccessKit/accesskit/blob/f01bd07c9155eb85a1f2191af244ef32a2f5ffb4/adapters/windows/src/node.rs) does the same; `0.35.3` also requires a different AccessKit core family. Pinned Kit (also the public HEAD examined) registers Focus and editable SetValue but no SetTextSelection on its input node (`crates/base/src/input/base/state.rs:6218–6236`). Public handlers on a parent do not receive the child's action or its private synthetic run-to-grapheme mapping. No system or framework patch was applied.

### Integrated preview (0.18.0-preview.1)

The preview uses its own `StolasCaptions-GPUI-preview` profile. The previous paragraphs describe the successive migration gates; the following supersedes their earlier coverage limits where noted.

| Area | Implemented and exercised | Still not established |
|---|---|---|
| Dictation | Settings exposes binding, explicit arm/disarm, Hold/Toggle, cues, phrase start, position and wave settings. Uses the 0.18 destination/receipt checks. The controller starts disarmed. Two genuine synthetic NotSent receipts stayed ordered across review/close. Add copied only A into Transcript; discarding B did not touch an editor. | Physical F8, real editor insertion, live browser targeting and sound playback were deliberately not run. |
| Indicator | Once a hold is admitted, the monitor sends **only** the validated target HWND or dismissal to GPUI. Only the confirmed hold PCM slice passed to the existing RMS meter produces level updates. A nonactivating GPUI popup paints one vector canvas; silence/static/reduced motion produce a line without animation requests. Popup failure reverts the monitor to its native indicator. | The private test injected the hold lifecycle and synthetic PCM, not a physical keypress. One observed run painted 125 active frames in 1.813 s (68.4 fps), then an unchanged one-second idle interval. Quiet line: 112 ink pixels, 2 px high, 7.00:1 contrast. This is not a hardware-independent frame-rate or CPU guarantee. |
| Captions | Default is a transparent GPUI popup displaying the shared outline/shadow/line-break/styled bilingual renderer. Initial HWND creation is hidden, then Win32 applies borderless/topmost/no-activate styles before showing. Changing line count/translation preserves width and clamps the height to the monitor. The private overlay painted text at 744×188 with translation, responded `MA_NOACTIVATE`/`HTTRANSPARENT`, retained foreground and let Windows hit-test the actual button belonging to a different process beneath it. `--native-captions` selects the original overlay/indicator; failed GPUI creation explicitly offers native captions. | The isolated window print verifies its content, not human perception over arbitrary HDR/video displays. Multi-monitor transitions, a Narrator session and a full physical input session remain manual gates. |
| Resources | Actual CPU recognition and translation used the existing Whisper 1.9.6 DLL, `ggml-base.bin`, `ggml-silero-v6.2.0.bin`, Bergamot runtime and model directories; no download or capture was needed. Debug-only fixtures never ship in the release build. | No full WASAPI speech capture; no installer was executed on the user's machine. |

Use the same private runner with `STOLAS_FIXTURE_VIEW=wave`, `static`, `recovery`, `review`, `load` or `picker`. For `pcm` set `STOLAS_FIXTURE_ENGINE` to the verified portable runtime root and `STOLAS_FIXTURE_SAMPLES` to the existing synthetic `Test-SpeechQuality.ps1` PCM set. For the bilingual `review` check, the existing `translation` directory must be beside the test executable. No fixture should run on the input desktop.

### Post-review regression gates

The old native color dialog did enter a nested message loop in the private fixture. That particular run still received its final and Done; it did not reproduce a lost event. The replacement is an in-page hex color editor with explicit Apply and Cancel. In `color-tail` the worker finished while the editor was still open and the last paragraph was present after Cancel. `close-tail` reproduced the old two-close bug and now exits after a single request. Mock registration traces in `arm-stop`, `arm-off`, and `arm-cancel` were respectively disarm/rearm, disarm only, and disarm/rearm. No physical shortcut was registered.

The worker publishes to a mailbox without waiting for UI/channel capacity. A one-slot channel only wakes the UI. Draft/activity/backlog coalesce between ordered messages. A soft high-water mark on **required** messages asks capture to stop admitting audio while the decoder finishes its existing work. The UI takes its batch inside a successful window/entity update; transient access failure leaves the batch queued. `burst` delivered 400 final paragraphs in order despite interleaved updates. Live contrast handling listens for Windows setting/theme/color messages, refreshes the theme and opacity, and includes contrast/system colors in the overlay image cache. The test switched a process-local preference and sent a setting message to the private HWND, not the user's OS.

**Preview packaging.** `python -B gpui\installer\prepare.py <verified-0.18-portable-directory>` prepares and hashes the exact payload without compiling or executing an installer. The pinned runtime manifest covers the two recognition models, inference DLLs, the Node/Bergamot distribution, both translation models and baseline notices. The collector adds license and notice documents selected from the resolved Windows normal dependency graph (including Kit, GPUI, their linked assets and the Rust standard-library notices). Proc macros or dependencies conservatively included in this graph do not imply their separate executables are installed. After independent review, `--compile` builds the separately named setup; it refuses to overwrite a previous setup. Its AppId, fixed per-user installation directory, preview preferences, uninstaller and Start menu group are distinct from the stable app. It has no launch-after-install step. Do not execute it against the personal installation.

The original waveform fixture called the level handler directly. Its replacement feeds real `Source::packet`/`drain` with synthetic PCM before admission, during a synthetic ticket and after invalidation. It never opens WASAPI or validates a real foreground editor. Only the admitted ticket produced a moving GPUI badge. The 80×44 popup returned `MA_NOACTIVATE`, preserved foreground, passed hit testing to a different process's button and disappeared on cancellation without a native fallback. One private run recorded 129 active paints over 1.831 s (69.9 fps), followed by an unchanged idle interval. These are fixture measurements, not live hardware guarantees.
