# Stolas Captions

Transcribe English or Spanish playback from a window or from **Entire PC audio**. The first launch has no source. Later launches restore your explicit choice only if it is still valid. Closing a window never switches capture to the entire PC. Window audio includes that process and its children, not just one Chrome tab.

**Choose source** opens a gallery. Pick a window or **Entire PC audio**. Press **Start** for continuous captions or use the dictation shortcut. Selecting a source does not open capture. Neither mode uses the microphone.

Window thumbnails are local, live compositions provided by Windows DWM: the app never reads, saves or transmits their pixels. The gallery registers only its current page and releases previews when closed or minimized. Minimized windows or unavailable previews keep their title and window icon; Windows may mask protected content. High contrast uses native text buttons instead. The interaction follows the [application vs. entire-screen choice](https://support.discord.com/hc/en-us/articles/360040816151-Go-Live-and-Screen-Share), but selects audio, not a screen-sharing session.

**Entire PC audio** uses [Windows process loopback](https://learn.microsoft.com/en-us/samples/microsoft/windows-classic-samples/applicationloopbackaudio-sample/) across output devices and excludes the transcriber's own process tree. Notifications and other apps may be included. Protected playback may be unavailable.

## Open the app

**Upgrading from Window Transcriber:** close the previous app and run Stolas Captions Setup. Setup reuses the per-user installation ID and previous install folder. On an upgrade it keeps `WindowTranscriber.exe` as a forwarding entry point for old pins and launch scripts. To update the pin's label, unpin the old entry and pin **Stolas Captions** from Start. Setup does not edit taskbar pins.

Stolas Captions reads existing preferences, including the shortcut and personal icon, in place from `%LOCALAPPDATA%\WindowTranscriber`. New profiles use `%LOCALAPPDATA%\StolasCaptions`. If both contain preferences, the Stolas Captions profile takes precedence. Setup and uninstall do not copy, merge or delete either profile.

For a call, **Entire PC audio** listens to playback (the other participants), not your microphone. If no caption appears, check the status while the other person speaks: **No playback packets** means Windows hasn't supplied frames; **silent or too quiet** means frames arrived without signal above the capture threshold. **No voice detected** means audio reached the speech detector; **no words recognized** means it reached the recognizer. These states use no transcript logs. If there are no packets or only silence, check that playback is audible and verify the call application's speaker output. The app does not switch devices or turn on the microphone.

Use Windows x64 build 20348 or later (including Windows 11). The native Rust app needs neither .NET nor Rust installed to run. The whisper.cpp engine needs the [Microsoft Visual C++ x64 Redistributable](https://learn.microsoft.com/en-us/cpp/windows/latest-supported-vc-redist). In the prepared checkout, open:

```
portable-streaming\StolasCaptions.exe
```

For a per-user installation, run `dist\StolasCaptions-0.16.2-Setup.exe`. The installer includes the models, runtimes and third-party notices, creates a Start menu entry and supports removal through Windows Settings. It neither installs a driver nor enables listening at login. For portable use, keep `ggml-base.bin`, `ggml-silero-v6.2.0.bin`, `engine` and `translation` beside the executable.

**Settings → Spoken language** cycles through Auto, Spanish and English. The choice is saved on this PC and applies to captions and hold-to-type, independently of the translation target. Auto keeps the previous language when a new estimate is uncertain.

Characters split between decoder segments are reassembled. If a passage still contains unreadable bytes, captions mark them with `�` and keep the readable text. That passage is not translated, typed or used as a prompt. Capture continues.

The local [Silero v6.2 speech detector](https://huggingface.co/ggml-org/whisper-vad) (MIT, 885,098 bytes) loads once before capture. It skips a decode only when no frame reaches a low speech-probability threshold; it never cuts up the audio passed to Whisper. Captions keep up to 200 ms of preceding packets and the existing final buffer. Hold-to-type keeps its original key-down/up sample boundaries. Whisper's exact `[BLANK_AUDIO]` marker is removed before the result is used anywhere.

In **Settings**, turn on **Translation**, select **Target: ES** or **Target: EN**, and choose **Above** or **Below**. Translation starts off. The floating strip shows only the original when it already matches the target. Copies, exports and keyboard delivery keep the original text. Neither speech nor subtitles leave the PC.

Translation uses the unmodified [Bergamot Spanish–English and English–Spanish tiny11 v1 models](https://data.statmt.org/bergamot/models/esen/) (curator: Roman Grundkiewicz, [CC BY-SA 4.0](https://creativecommons.org/licenses/by-sa/4.0/)), the [Bergamot WASM engine](https://github.com/browsermt/bergamot-translator/tree/4917c1124e394acd8deb78100b7c81a69999ffe8) (MPL 2.0), and a bundled Node.js runtime. Model catalog entries and license texts ship with the app. Inference uses the CPU and loads one direction at a time; the first line can take longer. No model downloads occur at runtime.

1. Select **Choose source**. Use **Refresh** for newly opened windows or **Back** to keep your current source.
2. Select **Start**, then play the audio. **Live draft** revises recent audio as words arrive. After about half a second of quiet, or at most 20 seconds of continuous speech, the app decodes the passage and appends it to the transcript. A pause of two seconds or more before new speech starts a new paragraph.
3. Use **Copy selection** or **Copy all** in the confirmed transcript. You can also select text and press **Ctrl+C**. Selecting or copying does not pause capture. **Stop** finishes the remaining speech, including phrases too short for a draft.

**Clear transcript** clears confirmed text, the live draft and floating captions immediately, without confirmation. If capture is running, it continues from that point with the same source. Clearing does not change the clipboard or text already typed into another app.

The app runs offline after setup. It keeps audio and text in memory, with no recording files or transcript history. Text you copy goes to the Windows clipboard; your clipboard history or sync settings can retain it.

In Auto, the first language estimate waits for about 1.2 seconds of audio. On CUDA a draft can reuse a confident previous estimate after about 0.6 seconds. Auto checks again on the final passage; fixed Spanish or English skips detection entirely. Switching between turns is more reliable than mixing languages within one turn.

**0.9.0 file replay:** `Test-SpeechQuality.ps1` compares the actual 0.8.0 decoder, the language/marker changes alone and the full release. Two passes per configuration used the same Whisper base model, RTX 5070 Ti, ten short synthetic speech clips and three non-speech clips (silence, chime, noise). All three scored 4 word errors over 108 reference words with no omissions; the repeated Spanish *sí* lost its written accents. Non-speech word counts (final/draft, including repeated drafts) were 8/18, 4/10 and 0/0 respectively. Median/p95 time to a correct first word from clip start was 626/2316, 623/2321 and 627/2318 ms. Final latency after clip end was 1158/1165, 1154/1163 and 1161/1176 ms. These are warm decoder timings on a simulated 600 ms draft schedule with the 1100 ms final quiet period, not capture-to-screen measurements or a guarantee for other voices or hardware.

**Dictation:** F8 is the default unless you saved another shortcut or disabled it. To switch an existing profile, choose **Settings → Dictation → Use F8**. In **Mode: Hold** (default), hold the shortcut to dictate and release it to stop. Click the mode button for **Mode: Toggle**: tap once to start and again to stop. Either mode works with your chosen shortcut while the app is open or minimized. The click-through wave marks the dictation interval. The first tone marks capture readiness; the second marks the end of capture, not insertion. Changing focus cancels pending delivery. Toggle also cancels after five minutes. Independent continuous captions keep running.

Use **Change** to record a binding, then **Save**. **Delete** followed by **Save** disables the shortcut until you choose another. Choose F8 or F13–F24 alone, or combine Ctrl or Alt with a letter, digit, main-keyboard hyphen or F1–F11; Shift is optional. Occupied combinations are rejected. The target must have a caret with no selected text. In **Toggle**, release the shortcut and its modifiers after the first press. Supported Chromium editors then receive confirmed speech after a pause (about half a second) or about four seconds of continuous speech, plus recognition time. Press again to finish the last fragment. In **Hold**, Chromium still receives text after release. Keep the caret in place until the final words arrive. Password fields, read-only fields and unverified targets are rejected. External typing does not use or replace the clipboard.

## Build from source

The hold indicator sits at the bottom center of the focused field's monitor, above the taskbar. Its coral wave follows the level of the held playback audio, not the microphone. Silence settles to a flat line. **Settings → Dictation → Wave: off** keeps the panel static; reduced motion and high contrast also suppress animation. **Move indicator** lets you drag the panel or use the arrow keys on **Save position**. Save to reuse the relative position on the active monitor, or select **Reset to auto** to return to bottom center. Placement does not start capture.

The curve envelope is adapted from [SiriWave ClassicCurve](https://github.com/kopiro/siriwave/blob/744cb00235b7900733efff25dc73b4d1ab77c92d/src/classic-curve.ts) by Flavio Maria De Stefano (MIT, `licenses\SiriWave-MIT.txt`). Rendering is native Windows GDI.

**Live draft while holding:** Stolas takes provisional snapshots of the held audio when the decoder is free. In compatible Windows RichEdit fields exposing the Text Object Model, it revises only the range it created. If the caret, selection or text changes, it stops rather than replacing other text. An interrupted draft may remain in the field; review it before dictating again.

Plain Edit and embedded Chromium editors receive confirmed chunks rather than revisable drafts. Neither runs provisional recognition. The wave never displays dictated words, even in its accessible name. Dictation uses only audio inside the shortcut interval. Auto language may use the previous confirmed segment from that same interval, never another interval or the caption panel. Dictation does not use a text prompt. Captions and dictation can still differ at a clipped word or when four-second dictation chunks split a longer caption passage.

**No shortcut sound:** choose **Settings → Dictation → Test sound** to hear the start and end tones in order without capturing or typing. **Shortcut sounds** mutes both. If you hear nothing, check the output device and Stolas Captions in the Windows volume mixer. A rejected editor produces no tones.

**Editor compatibility:** Stolas checks the focused editor and caret before starting a hold. In Chromium-based apps, an editable chat composer can expose a writable text range rather than a standard text box. Stolas checks whether the expected text appeared at the caret and does not send Enter or retry unconfirmed input.

If delivery fails after decoding, check the target draft before using **Settings → Recover text**. This appends the most recent unconfirmed browser fragment to the local transcript without touching the clipboard. Select and copy only what is missing. If the editor could not be verified at the start, there is no recorded fragment: use **Start** in Stolas Captions and copy from its transcript instead.

### Stolas Captions workspace

**Settings → App icon → Choose image** sets a private PNG or ICO for the
header, window and running app icon where Windows supports it. Images up to
4 MiB and 2048 × 2048 are accepted; non-square images are fitted without
cropping. The app copies the chosen file to `personal-icon.bin` in the active profile;
it never uploads it or changes the executable, installer or pinned shortcut.
**Use default** removes the local copy. Missing or unreadable preferences do
not prevent startup. Importing or resetting a picture does not start listening.

The Start menu shortcut uses a separate copy of the bundled icon, named by its artwork hash. If a taskbar pin still shows the old black cat after upgrading, unpin **Stolas Captions** and pin it again **from Start**. Setup does not edit existing taskbar pins.

The Pigment theme pairs charcoal and graphite with chalk-colored text. Coral
marks the primary action and active controls; a pale focus ring identifies
the keyboard target. Native high-contrast rendering takes precedence.
The functional line icons are drawn for this application. The executable and
installer show the cat in warm chalk white with a charcoal outline against the red pentagram. The same
profile appears in the header and App icon settings. The navigation watermark
pairs it with the red pentagram and circle.

**Captions** opens an always-on-top strip without starting capture. Drag it to
place it over another app. **Settings** lets you select one or two lines
or enable click-through. Use **Hide strip** in the header to close it. Restore the main window and choose
**Unlock strip** to move it again. The strip stays visible while the main
window is minimized. Drafts are replaced, not duplicated; stopping capture
clears the strip. Opening the app does not open the strip automatically.

Open **Settings → Subtitle style** to preview a sample without listening.
Choose text and outline colors, outline width, shadow, and type size from
12 to 36 pt. Changes apply to the open captions and are saved for your Windows
user. **Restore defaults** brings back light lettering with a dark outline.
The transcript's text size is independent.

The **Window opacity** slider affects the entire main window (including its
Windows frame), not the separate strip. It previews 70–100%, remembers the
last choice locally, and has a **Reset to 100%** button. High contrast takes
precedence and uses an opaque main window. The standard Windows title bar
retains its native caption buttons, system menu, dragging and resize behavior.
On Windows 11 its dark caption and border colors are set explicitly.

The rail, cards and caption-strip interaction reference
[FeatherPlay v0.7.0](https://github.com/candygoogy/featherplay/tree/8dc958c120a32c7c3276123a14148d4307c3b2f1).
No FeatherPlay assets or code are included. The cat silhouette was supplied
for use as the app's logo; this does not grant a separate license to the artwork.
Manrope is embedded for headings under the SIL OFL
(`licenses\Manrope-OFL.txt`); body copy uses Windows' Segoe UI Variable Text.

The dark reading workspace uses Segoe UI and a separate draft area. **A−** and
**A+** adjust transcript and draft text without changing Windows settings.
**Reading view** hides the source controls; **Audio settings** brings
them back. At narrow widths, **Show transcript** switches from setup to reading.
Start and Stop stay visible. Choose a source to enable Start. The transcript toolbar stays visible even when empty. Windows high-contrast mode takes
precedence over the app palette. Confirmed text scrolls to the latest line
without taking focus. Scroll up or select text to pause following. Clear the
selection and scroll back to the bottom to resume.

Install stable Rust for Windows x64. With the GNU toolchain, put `llvm-dlltool.exe` and its dependencies on `PATH` or in `%LOCALAPPDATA%\StolasCaptions\build-tools`. The build pairs it with Rust's bundled LLVM linker. From this directory in PowerShell:

```powershell
.\Build-Portable.ps1
```

With Inno Setup 6 installed, `.\Build-Setup.ps1` builds the offline per-user installer. The local build has no code-signing certificate.

Installer verification uses the same executable with `/VERIFYISOLATED`. It
uses a separate uninstall ID, creates no shortcuts and accepts only a new
`%LOCALAPPDATA%\Temp\StolasCaptions-verify-070` directory. Run the test app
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
