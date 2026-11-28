# Window Transcriber

Select a window to transcribe its app's Spanish audio on your PC. The Windows WASAPI process-loopback stream includes the selected process and its children. It does not open a microphone, capture the screen, or switch to desktop audio. In Chrome, tabs and windows can share the same process tree: selecting one window does **not** isolate one tab.

## Open the app

Use Windows x64 build 20348 or later (including Windows 11). The native Rust app needs neither .NET nor Rust installed to run. The whisper.cpp engine needs the [Microsoft Visual C++ x64 Redistributable](https://learn.microsoft.com/en-us/cpp/windows/latest-supported-vc-redist). In the prepared checkout, open:

```
portable-context\WindowTranscriber.exe
```

Keep `ggml-base.bin` and the entire `engine` folder beside the executable. To move the app, copy the whole `portable-context` folder. This build leaves `portable-live` untouched.

1. Open the app that will play the Spanish audio. Select its title from the visible list (scroll for more). Use **Refresh** after opening a new window. **Start** stays disabled until you choose a window.
2. Select **Start**, then play the audio. **Live draft** revises the same recent audio as words arrive. After about 1.1 seconds of quiet, or after at most 20 seconds of continuous speech, the app decodes the whole passage again and appends it to **Spanish transcript**. It separates adjacent passages with a space, not a line break. A pause of two seconds or more before new speech starts a new paragraph.
3. Use **Copy selection** or **Copy all confirmed** in the transcript. You can also select text and press **Ctrl+C**. Selecting or copying does not pause capture. **Stop** finishes the remaining speech, including phrases too short for a draft.

The app runs offline after setup. It keeps audio and text in memory, with no recording files or transcript history. Text you copy goes to the Windows clipboard; your clipboard history or sync settings can retain it.

## Build from source

Install stable Rust for Windows x64. With the GNU toolchain, put `llvm-dlltool.exe` and its dependencies on `PATH` or in `%LOCALAPPDATA%\WindowTranscriber\build-tools`. The build pairs it with Rust's bundled LLVM linker. From this directory in PowerShell:

```powershell
.\Build-Portable.ps1
```

On an interactive Windows desktop, add `-VerifyStartup` to check that the packaged executable opens a responsive main window and closes normally. This check does not select a window or start audio capture.

The build verifies the SHA-256 of the multilingual base model (148 MB) and the official whisper.cpp b5907 Windows CUDA 12.4 archive (~736 MB download). It installs no system drivers or CUDA SDK. With a compatible NVIDIA driver, the backend label names the device Whisper initialized; otherwise it indicates CPU. Launch with `--cpu` to request CPU explicitly. A first CUDA inference on a new driver can take longer while kernels compile.

The app loads the model once per capture. Drafts overlap the entire unconfirmed passage; a new estimate replaces the previous one rather than being added to it. The model also sees up to 32 words from the last confirmed passage as a prompt within the same paragraph. There is no global repeated-word filter, punctuation rewrite or online editor. The first draft target is 600 ms of audio on CUDA or 1200 ms on CPU, plus inference time. Use `--draft-ms=600`, `--draft-ms=900` or `--draft-ms=1200` to compare. The app skips draft work when decoding falls behind; it does not skip final audio to keep up.

## Limits and manual acceptance

- On the same synthetic Spanish clip in an isolated Chrome session, the first correct word appeared at 1.12 / 1.34 / 1.62 s on an RTX 5070 Ti at 600 / 900 / 1200 ms cadence respectively. With 900 ms requested on a Ryzen 7 5700X, it appeared at 1.83 s. These were individual warm-session observations, not cold-start or YouTube benchmarks. The clip's final text kept both “por ejemplo” and the intentional “muy, muy” in all four runs.
- Whisper transcribes Spanish speech; it does not translate. Noise, overlapping voices, or a word crossing a batch boundary can affect the result. A silent app or audio rendered by a separate process outside its tree may yield no text.
- In an authorized session, use two independent player processes and synthetic Spanish clips with distinct phrases. Select only one player. Check that its phrase appears and the other's does not. Select a phrase while new text arrives, copy it, then use **Stop** and copy the final text. Do not use a real meeting for this check.
