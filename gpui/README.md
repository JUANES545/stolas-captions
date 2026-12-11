# Alternate Windows transcript

This is the first product migration slice, not the white `experiments/gpui-pilot` spike or a replacement for Stolas Captions 0.18.0. The NWG executable and installer remain the default. The separate `StolasTranscript` binary compiles the existing audio, decoding, ASR preview, language and window-identity modules. Its normal startup does not capture audio or register a shortcut. Start requires an explicitly selected or restored source. It uses the same local `engine` folder and `ggml-base.bin` beside its executable for real recognition.

Use the pinned references and portable toolchain described in `docs/design/gpui-preparation.md`. From the migration worktree:

```powershell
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
