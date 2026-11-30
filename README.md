# Window Transcriber

Transcribe English or Spanish speech from a selected window or from **Entire PC audio**. Window mode is the default: it includes the selected process and its children, never switches to a wider source on failure, and does not isolate a single Chrome tab. Neither mode opens the microphone or captures the screen.

To listen across apps, check **Entire PC audio**, then press **Start** (or **Arm & listen** for shortcut delivery). Checking the box alone does not capture anything. This [Windows process-loopback mode](https://learn.microsoft.com/en-us/samples/microsoft/windows-classic-samples/applicationloopbackaudio-sample/) captures playback from other process trees independently of the default output device; it excludes the transcriber's own tree. Other apps and notifications can therefore be included. Protected playback may be unavailable, and music, alerts and other non-speech sounds are not reliable captions. Stop capture before changing sources.

## Open the app

Use Windows x64 build 20348 or later (including Windows 11). The native Rust app needs neither .NET nor Rust installed to run. The whisper.cpp engine needs the [Microsoft Visual C++ x64 Redistributable](https://learn.microsoft.com/en-us/cpp/windows/latest-supported-vc-redist). In the prepared checkout, open:

```
portable-streaming\WindowTranscriber.exe
```

For a per-user installation, run `dist\WindowTranscriber-Dark-Setup.exe`. The installer includes the model, native runtimes and third-party notices, creates a Start menu entry and supports removal through Windows Settings. It neither installs a driver nor enables listening at login. For portable use, keep `ggml-base.bin` and the entire `engine` folder beside the executable.

1. For one app, select its window from the list; use **Refresh** after opening a new window. For playback across apps, check **Entire PC audio** instead. Neither source starts automatically.
2. Select **Start**, then play the audio. **Live draft** revises the same recent audio as words arrive. After about 1.1 seconds of quiet, or after at most 20 seconds of continuous speech, the app decodes the whole passage again and appends it to **Spanish transcript**. It separates adjacent passages with a space, not a line break. A pause of two seconds or more before new speech starts a new paragraph.
3. Use **Copy selection** or **Copy all confirmed** in the transcript. You can also select text and press **Ctrl+C**. Selecting or copying does not pause capture. **Stop** finishes the remaining speech, including phrases too short for a draft.

The app runs offline after setup. It keeps audio and text in memory, with no recording files or transcript history. Text you copy goes to the Windows clipboard; your clipboard history or sync settings can retain it.

The transcript label shows the detected language. At a cold start the first estimate waits for about 1.2 seconds of audio. On CUDA, after a confidently identified passage, a provisional estimate can use its language after about 0.6 seconds of new audio. This guess does not set the detected language or become final text: the next language check uses the new audio. The final pass rechecks the whole passage, including short speech when you stop. English stays English and Spanish stays Spanish. Mixing languages inside one uninterrupted passage is less reliable than switching between turns.

**Hold to type:** new profiles default to **Ctrl+Shift+-**. Use the main keyboard hyphen (the key that produces `_` with Shift), not the numeric keypad. The shortcut is off until you arm it. A saved custom shortcut or an explicitly cleared shortcut stays unchanged after an update. To change it, select the audio source, click or Tab to the shortcut field, and press the keys together. Click **Save shortcut**, then **Arm & listen**. Arming starts local listening without requiring a separate **Start**. Press **Esc** in the field to restore the saved choice, or **Delete** and **Save shortcut** to clear it. Focus the destination text field and hold the shortcut while the selected source plays the words you want sent. Release it to finish the held phrase. Saving a shortcut does not arm it, and restarting the app never enables it automatically. Disarm when done. If you had already started continuous transcription, disarming only turns off external typing. This is not microphone dictation.

Choose F8 or F13–F24 alone, or combine Ctrl or Alt with a letter, digit, main-keyboard hyphen or F1–F11; Shift is optional. Saving checks availability. A failed save keeps the previous shortcut; Windows or another app can reserve a combination before you arm it. Your choice is reserved while armed; occupied combinations are rejected. The target must have a caret with no selected text. Standard Windows Edit/RichEdit controls and Chromium text fields exposing a verifiable editable accessibility element are supported; password fields, read-only fields and unverified targets are rejected. Changing focus cancels pending delivery. Native fields receive confirmed chunks while held. Browser fields receive the held text after you release the shortcut and modifier keys: Chromium can discard typed characters while Ctrl or Alt is down. Keep the caret in place until the final words arrive. External typing does not use or replace the clipboard.

## Build from source

The dark reading workspace uses Segoe UI and a separate draft area. **A−** and
**A+** adjust transcript and draft text without changing Windows settings.
**Reading view** hides source and shortcut settings; **Audio settings** brings
them back. At narrow widths, **Show transcript** switches from setup to reading.
Start and Stop stay available in either view. Windows high-contrast mode takes
precedence over the app palette. New text does not force the selection or the
reading position back to the end when you are reviewing earlier speech.

Install stable Rust for Windows x64. With the GNU toolchain, put `llvm-dlltool.exe` and its dependencies on `PATH` or in `%LOCALAPPDATA%\WindowTranscriber\build-tools`. The build pairs it with Rust's bundled LLVM linker. From this directory in PowerShell:

```powershell
.\Build-Portable.ps1
```

With Inno Setup 6 installed, `.\Build-Setup.ps1` builds the offline per-user installer. The local build has no code-signing certificate.

Installer verification uses the same executable with `/VERIFYISOLATED`. It
uses a separate uninstall ID, creates no shortcuts and accepts only a new
`%LOCALAPPDATA%\Temp\WindowTranscriber-verify-030` directory. Run the test app
with a fresh `LOCALAPPDATA` to isolate its settings. This verifies installation
and removal of the packaged files, not an in-place upgrade of a personal copy.

On an interactive Windows desktop, add `-VerifyStartup` to check that the packaged executable opens a responsive main window and closes normally. This check does not select a window or start audio capture.

The build verifies the SHA-256 of the multilingual base model (148 MB) and the official whisper.cpp b5907 Windows CUDA 12.4 archive (~736 MB download). It installs no system drivers or CUDA SDK. With a compatible NVIDIA driver, the backend label names the device Whisper initialized; otherwise it indicates CPU. Launch with `--cpu` to request CPU explicitly. A first CUDA inference on a new driver can take longer while kernels compile.

The model stays loaded throughout capture. To shorten draft updates, the app looks for a quiet boundary in the audio. It keeps the text before that boundary only if two subsequent drafts agree with it. The next decode reuses a short stretch of silence and processes the remaining audio. With no reliable boundary, it keeps the full remaining span and refreshes less often instead of splicing guesses. Final decoding and external typing never consume the partial draft. The model sees up to 32 words from the last confirmed passage as a prompt within the same language and paragraph. Use `--draft-ms=600`, `--draft-ms=900` or `--draft-ms=1200` to compare cadences. If decoding falls behind, the app skips draft work, not final audio.

## Limits and manual acceptance

The draft agreement rule is a Rust adaptation of the approach in
[Whisper-Streaming](https://github.com/ufal/whisper_streaming/blob/6da90b44b7e50d79695e68166d2a2c7609c75abb/whisper_online.py).
Only two **later** estimates made with increasing audio can validate a cut.
For example, “sí, sí.” at an acoustic pause may become “sí, sí, por ejemplo”;
both later estimates must agree on the revised prefix, including its punctuation.
The cursor then moves to that measured pause, never to an estimated word time.
No repeated-word list or overlapping n-gram is deleted, and the final pass
still uses the full passage, not the displayed draft.

Native field delivery draws on [Handy v0.10.2's distinction between sending and receiving](https://github.com/cjpais/Handy/blob/a822741f9c697b6f6a00c557e4817bf59ae70867/src-tauri/src/paste_tx/mod.rs).
This app uses no clipboard transaction. For Edit/RichEdit it checks the available
capacity and verifies both the caret and the field length increased by the
expected number of UTF-16 units. It rejects native fields that declare case
conversion or numeric filtering. This is not a readback of the text: a custom
field could silently substitute characters of the same length. If the target changes its limit during
insertion, it may accept only part; the app reports that and does not retry,
erase or overwrite it. Chromium delivery is unchanged.

- When transcription falls behind, the app pauses optional drafts and buffers final passages and held clips in order. A **Catching up** message appears when queued audio has waited two seconds. **Stop** ends capture and drains the remaining audio; focus and cancellation checks still apply to external typing. If the waiting queue reaches 8 MiB of allocated PCM or 128 required jobs, capture stops and finishes the audio already collected. Nothing is written to disk.

- With automatic language detection and synthetic Spanish speech in isolated Chrome, the first correct draft appeared at 1.72 s on RTX 5070 Ti and 2.69 s on Ryzen 7 5700X. The same session then transcribed an English passage and switched back to Spanish at Stop. These are individual warm-session observations, not cold-start or YouTube benchmarks.
- Noise, overlapping voices, or a word crossing a batch boundary can affect the result. A silent app or audio rendered by a separate process outside its tree may yield no text.
- In an authorized session, use two independent player processes and synthetic Spanish clips with distinct phrases. Select only one player. Check that its phrase appears and the other's does not. Select a phrase while new text arrives, copy it, then use **Stop** and copy the final text. Do not use a real meeting for this check.
