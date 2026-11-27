# Window Transcriber

Select a window to transcribe its app's Spanish audio on your PC. The Windows WASAPI process-loopback stream includes the selected process and its children. It does not open a microphone, capture the screen, or switch to desktop audio. In Chrome, tabs and windows can share the same process tree: selecting one window does **not** isolate one tab.

## Open the app

Use Windows x64 build 20348 or later (including Windows 11). The native Rust app needs neither .NET nor Rust installed to run. The whisper.cpp engine needs the [Microsoft Visual C++ x64 Redistributable](https://learn.microsoft.com/en-us/cpp/windows/latest-supported-vc-redist). In the prepared checkout, open:

```
portable\WindowTranscriber.exe
```

Keep `ggml-base.bin` and the entire `engine` folder beside the executable. To move the app, copy the whole `portable` folder.

1. Open the app that will play the Spanish audio. Select its title from the visible list (scroll for more). Use **Refresh** after opening a new window. **Start** stays disabled until you choose a window.
2. Select **Start**, then play the audio. The status distinguishes waiting for app audio, receiving a signal, and transcribing. Text arrives in batches of about five seconds plus processing time. Selecting or copying text does not pause capture.
3. Use **Copy selection**, **Copy all**, or select text and press **Ctrl+C**. Select **Stop** to end capture and finish queued speech. The text stays available until you close the app or start another capture.

The app runs offline after setup. It keeps audio and text in memory, with no recording files or transcript history. Text you copy goes to the Windows clipboard; your clipboard history or sync settings can retain it.

## Build from source

Install stable Rust for Windows x64. With the GNU toolchain, put `llvm-dlltool.exe` and its dependencies on `PATH` or in `%LOCALAPPDATA%\WindowTranscriber\build-tools`. The build pairs it with Rust's bundled LLVM linker. From this directory in PowerShell:

```powershell
.\Build-Portable.ps1
```

On an interactive Windows desktop, add `-VerifyStartup` to check that the packaged executable opens a responsive main window and closes normally. This check does not select a window or start audio capture.

The build reuses the verified multilingual base model (148 MB), or downloads it if missing. It verifies the SHA-256 of both the model and the official whisper.cpp v1.9.2 Windows CPU archive. The app captures the selected process tree from Rust, then sends short PCM blocks to the local engine through an anonymous pipe. It starts the engine for each block, so slow disks and CPUs can add latency. If transcription falls behind, the app stops and reports the error rather than queueing audio indefinitely.

## Limits and manual acceptance

- Whisper transcribes Spanish speech; it does not translate. Noise, overlapping voices, or a word crossing a batch boundary can affect the result. A silent app or audio rendered by a separate process outside its tree may yield no text.
- In an authorized session, use two independent player processes and synthetic Spanish clips with distinct phrases. Select only one player. Check that its phrase appears and the other's does not. Select a phrase while new text arrives, copy it, then use **Stop** and copy the final text. Do not use a real meeting for this check.
