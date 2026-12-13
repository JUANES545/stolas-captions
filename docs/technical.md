# Build and behavior

Build on Windows x64 with PowerShell 7, Python 3.11+, Git, Rust/Cargo (Windows GNU) and Inno Setup 6. The default frontend is GPUI. [Build inputs and entry points](../gpui/README.md) describe the pinned Kit revision, portable LLVM tools and locked Rust dependency graph. Build preparation needs network access; the installed app does not need it for recognition or translation.

```powershell
.\Build-Portable.ps1
.\Build-Setup.ps1
```

`portable-streaming` contains the offline runtime; `dist` contains Setup. Cargo uses the committed lockfile. The downloader validates the SHA-256 of the multilingual Whisper base model, whisper.cpp CUDA archive, Silero model, Bergamot archives and Node executable. Preserve the `licenses` directory when redistributing. `Build-ReleaseBinary.ps1` remaps local compiler paths and checks the resulting executable. These are repeatable packaging steps, not a promise of byte-identical installers across toolchain versions.

The app captures 16 kHz mono playback through Windows process loopback. Silero checks for voice; whisper.cpp decodes locally on GPU or CPU. Use `--cpu` to request CPU. Continuous captions keep up to 200 ms of pre-roll and confirm after about half a second of quiet or up to 20 seconds of continuous speech. Drafts are provisional. Stop drains pending audio; Clear establishes a new transcript boundary.

By default, dictation clips audio to the shortcut interval. **Settings → Dictation → Include phrase start** can recover up to two seconds immediately before the shortcut, but only from the same source while continuous transcription is already running. It never starts capture by itself. A 200 ms quiet gap separates phrases. The shortcut falls back to its normal start when the recent signal is quiet, stale or lacks reliable timestamps. This level check is not speaker identification.

The optional buffer stays in RAM. Stop, Clear, changing source, cancelling a pending dictation on focus loss or turning the option off discards the history; a previous dictation interval is not reused. Moving into an editor before starting dictation does not erase the selected source's recent audio. No audio or text is read from the editor. Auto language may use the immediately preceding confirmed segment from the same interval, never another interval or the caption panel. Dictation passes no text prompt. Toggle delivers confirmed fragments after a pause or roughly four seconds of continuous speech, plus recognition time.

Translation uses Bergamot on CPU. The first translation may take longer while the model loads. A result is tied to its caption revision; a late translation cannot replace a newer phrase. Clipboard actions copy the original transcript.

**Demonstration methodology:** the film combines real source-picker states from a private Windows desktop, the native caption renderer fed by local ASR and translation of file-generated speech, and offscreen captures of a RichEdit fixture after verified insertions. F8 events and audio input are simulated; the editor state changes are real. The station diagram, title cards, timing and instrumental score are editorial. It is not a microphone recording, a performance benchmark or a recording of a personal chat.
