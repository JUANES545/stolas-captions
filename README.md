# Window Transcriber

Select a window to transcribe its app's Spanish audio on your PC. The Windows WASAPI process-loopback stream includes the selected process and its children. It does not open a microphone, capture the screen, or switch to desktop audio. In Chrome, tabs and windows can share the same process tree: selecting one window does **not** isolate one tab.

## Open the app

Use Windows x64 build 20348 or later (including Windows 11). The native Rust app needs neither .NET nor Rust installed to run. The whisper.cpp engine needs the [Microsoft Visual C++ x64 Redistributable](https://learn.microsoft.com/en-us/cpp/windows/latest-supported-vc-redist). In the prepared checkout, open:

```
portable-live\WindowTranscriber.exe
```

Keep `ggml-base.bin` and the entire `engine` folder beside the executable. To move the app, copy the whole `portable-live` folder. This build leaves the previous `portable` folder untouched.

1. Open the app that will play the Spanish audio. Select its title from the visible list (scroll for more). Use **Refresh** after opening a new window. **Start** stays disabled until you choose a window.
2. Select **Start**, then play the audio. **Live draft** shows an estimate as you speak; words can change as more of the phrase arrives. At a pause or the five-second limit, the app decodes the phrase once more, clears the draft and adds the result to **Spanish transcript**.
3. Use **Copy selection** or **Copy all confirmed** in the transcript. You can also select text and press **Ctrl+C**. Selecting or copying does not pause capture. **Stop** finishes the remaining speech, including phrases too short for a draft.

The app runs offline after setup. It keeps audio and text in memory, with no recording files or transcript history. Text you copy goes to the Windows clipboard; your clipboard history or sync settings can retain it.

## Build from source

Install stable Rust for Windows x64. With the GNU toolchain, put `llvm-dlltool.exe` and its dependencies on `PATH` or in `%LOCALAPPDATA%\WindowTranscriber\build-tools`. The build pairs it with Rust's bundled LLVM linker. From this directory in PowerShell:

```powershell
.\Build-Portable.ps1
```

On an interactive Windows desktop, add `-VerifyStartup` to check that the packaged executable opens a responsive main window and closes normally. This check does not select a window or start audio capture.

The build verifies the SHA-256 of the multilingual base model (148 MB) and the official whisper.cpp v1.9.2 Windows CPU archive. The app loads the model once per capture and decodes in memory. It requests a draft after about 1.2 seconds of audio, reusing the current phrase as context. It skips preview work if the decoder is busy. About 550 ms of quiet ends a phrase; continuous speech is split at five seconds. A full queue stops capture with an error instead of accumulating unbounded audio. The app does not use a GPU or a local web server.

## Limits and manual acceptance

- On a Ryzen 7 5700X, the median time from Chrome's playback event to the first visible words fell from 5.02 s to 2.20 s across three runs per build with the same synthetic Spanish clip and base model. The first sentence was confirmed at 4.14 s; the entire two-sentence clip was confirmed at 5.59 s, versus 5.02 s previously. These are warm-session CPU measurements, not cold-start or YouTube benchmarks.
- Whisper transcribes Spanish speech; it does not translate. Noise, overlapping voices, or a word crossing a batch boundary can affect the result. A silent app or audio rendered by a separate process outside its tree may yield no text.
- In an authorized session, use two independent player processes and synthetic Spanish clips with distinct phrases. Select only one player. Check that its phrase appears and the other's does not. Select a phrase while new text arrives, copy it, then use **Stop** and copy the final text. Do not use a real meeting for this check.
