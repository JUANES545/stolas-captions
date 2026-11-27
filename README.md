# Window Transcriber

Select a window to transcribe its app's Spanish audio on your PC. The Windows WASAPI process-loopback stream includes the selected process and its children. It does not open a microphone, capture the screen, or switch to desktop audio. In Chrome, tabs and windows can share the same process tree: selecting one window does **not** isolate one tab.

## Open the app

Use Windows x64 build 20348 or later (including Windows 11), with the .NET 10 Desktop Runtime and a CPU supported by the [Whisper.net CPU runtime](https://github.com/sandrohanea/whisper.net#runtimes). In the prepared checkout, open:

```
bin\Release\net10.0-windows10.0.19041.0\win-x64\WindowTranscriber.exe
```

1. Open the app that will play the Spanish audio. In Window Transcriber, choose its window; use **Refresh** if needed.
2. Select **Start**, then play the audio. Text arrives in batches of about five seconds plus processing time. Selecting or copying text does not pause capture.
3. Use **Copy selection**, **Copy all**, or select text and press **Ctrl+C**. Select **Stop** to end capture and finish queued speech. The text stays available until you close the app or start another capture.

The app runs offline after setup. It keeps audio and text in memory, with no recording files or transcript history. Text you copy goes to the Windows clipboard; your clipboard history or sync settings can retain it.

## Build from source

Install the .NET 10 SDK. From this directory in PowerShell:

```powershell
.\Get-Model.ps1
dotnet restore --locked-mode
dotnet build -c Release --no-restore
```

The script downloads the multilingual whisper.cpp `ggml-base.bin` model (148 MB), verifies its SHA-256, and places it in the ignored `models` directory. The build copies it beside the executable. If the bundled model is missing, **Start** lets you choose a trusted multilingual GGML model. Do not select an English-only `.en.bin` model.

## Limits and manual acceptance

- Whisper transcribes Spanish speech; it does not translate. Noise, overlapping voices, or a word crossing a batch boundary can affect the result. A silent app or audio rendered by a separate process outside its tree may yield no text.
- In an authorized session, use two independent player processes and synthetic Spanish clips with distinct phrases. Select only one player. Check that its phrase appears and the other's does not. Select a phrase while new text arrives, copy it, then use **Stop** and copy the final text. Do not use a real meeting for this check.
