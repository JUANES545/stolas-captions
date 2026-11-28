# Window Transcriber

Select a window to transcribe its app's English or Spanish audio on your PC. The Windows WASAPI process-loopback stream includes the selected process and its children. It does not open a microphone, capture the screen, or switch to desktop audio. In Chrome, tabs and windows can share the same process tree: selecting one window does **not** isolate one tab.

## Open the app

Use Windows x64 build 20348 or later (including Windows 11). The native Rust app needs neither .NET nor Rust installed to run. The whisper.cpp engine needs the [Microsoft Visual C++ x64 Redistributable](https://learn.microsoft.com/en-us/cpp/windows/latest-supported-vc-redist). In the prepared checkout, open:

```
portable-bilingual\WindowTranscriber.exe
```

For a per-user installation, run `dist\WindowTranscriber-Setup.exe`. The installer includes the model, native runtimes and third-party notices, creates a Start menu entry and supports removal through Windows Settings. It neither installs a driver nor enables listening at login. For portable use, keep `ggml-base.bin` and the entire `engine` folder beside the executable. Earlier portable builds are not replaced.

1. Open the app that will play the Spanish audio. Select its title from the visible list (scroll for more). Use **Refresh** after opening a new window. **Start** stays disabled until you choose a window.
2. Select **Start**, then play the audio. **Live draft** revises the same recent audio as words arrive. After about 1.1 seconds of quiet, or after at most 20 seconds of continuous speech, the app decodes the whole passage again and appends it to **Spanish transcript**. It separates adjacent passages with a space, not a line break. A pause of two seconds or more before new speech starts a new paragraph.
3. Use **Copy selection** or **Copy all confirmed** in the transcript. You can also select text and press **Ctrl+C**. Selecting or copying does not pause capture. **Stop** finishes the remaining speech, including phrases too short for a draft.

The app runs offline after setup. It keeps audio and text in memory, with no recording files or transcript history. Text you copy goes to the Windows clipboard; your clipboard history or sync settings can retain it.

The transcript label shows the detected language. The first estimate waits for about 1.2 seconds of audio; the final pass rechecks the whole passage, including short speech when you stop. English stays English and Spanish stays Spanish. A change of language discards the previous language's prompt. Mixing languages inside one uninterrupted passage is less reliable than switching between turns.

**Hold to type:** select the audio source, enter a shortcut such as `Ctrl+Shift+F8`, then click **Arm & listen**. This explicitly starts local listening without requiring a separate **Start**. Focus the destination text field and hold the shortcut while the **selected app plays** the words you want sent. Release it to finish the held phrase. Saving a shortcut does not arm it, and restarting the app never enables it automatically. Disarm when done. If you had already started continuous transcription, disarming only turns off external typing. This is not microphone dictation.

Choose F8, F13–F24, or Ctrl/Alt plus F1–F11 with optional Shift. Your choice is reserved while armed; occupied combinations are rejected. The target must have a caret with no selected text. Standard Windows Edit/RichEdit controls and Chromium text fields exposing a verifiable editable accessibility element are supported; password fields, read-only fields and unverified targets are rejected. Changing focus cancels pending delivery. Native fields receive confirmed chunks while held. Browser fields receive the held text after you release the shortcut and modifier keys: Chromium can discard typed characters while Ctrl or Alt is down. Keep the caret in place until the final words arrive. External typing does not use or replace the clipboard.

## Build from source

Install stable Rust for Windows x64. With the GNU toolchain, put `llvm-dlltool.exe` and its dependencies on `PATH` or in `%LOCALAPPDATA%\WindowTranscriber\build-tools`. The build pairs it with Rust's bundled LLVM linker. From this directory in PowerShell:

```powershell
.\Build-Portable.ps1
```

With Inno Setup 6 installed, `.\Build-Setup.ps1` builds the offline per-user installer. The local build has no code-signing certificate.

On an interactive Windows desktop, add `-VerifyStartup` to check that the packaged executable opens a responsive main window and closes normally. This check does not select a window or start audio capture.

The build verifies the SHA-256 of the multilingual base model (148 MB) and the official whisper.cpp b5907 Windows CUDA 12.4 archive (~736 MB download). It installs no system drivers or CUDA SDK. With a compatible NVIDIA driver, the backend label names the device Whisper initialized; otherwise it indicates CPU. Launch with `--cpu` to request CPU explicitly. A first CUDA inference on a new driver can take longer while kernels compile.

The app loads the model once per capture. Drafts overlap the entire unconfirmed passage; a new estimate replaces the previous one rather than being added to it. The model also sees up to 32 words from the last confirmed passage as a prompt within the same language and paragraph. There is no global repeated-word filter, punctuation rewrite or online editor. After the first language estimate, the app requests a revised draft per 600 ms of audio on CUDA or 1200 ms on CPU, plus inference time. Use `--draft-ms=600`, `--draft-ms=900` or `--draft-ms=1200` to compare. The app skips draft work when decoding falls behind; it does not skip final audio to keep up.

## Limits and manual acceptance

- With automatic language detection and synthetic Spanish speech in isolated Chrome, the first correct draft appeared at 1.72 s on RTX 5070 Ti and 2.69 s on Ryzen 7 5700X. The same session then transcribed an English passage and switched back to Spanish at Stop. These are individual warm-session observations, not cold-start or YouTube benchmarks.
- Noise, overlapping voices, or a word crossing a batch boundary can affect the result. A silent app or audio rendered by a separate process outside its tree may yield no text.
- In an authorized session, use two independent player processes and synthetic Spanish clips with distinct phrases. Select only one player. Check that its phrase appears and the other's does not. Select a phrase while new text arrives, copy it, then use **Stop** and copy the final text. Do not use a real meeting for this check.
