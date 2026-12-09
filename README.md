# Stolas Captions

Read English or Spanish playback as captions on Windows. Choose one app, keep its captions above your other windows, or send its speech to a focused text field with F8. Recognition and optional Spanish ↔ English translation run on your PC. No account or microphone is required.

**[Download the Windows x64 installer](https://github.com/JUANES545/stolas-captions/releases/download/v0.16.2/StolasCaptions-0.16.2-Setup.exe)** · [Release notes and checksum](https://github.com/JUANES545/stolas-captions/releases/tag/v0.16.2)

[![A local station broadcast captioned in English and translated into Spanish. Watch the 42-second product film.](docs/media/stolas-captions-poster.jpg)](https://github.com/JUANES545/stolas-captions/releases/download/v0.16.2/StolasCaptions-product-film.mp4)

[Watch or download the 42-second film (MP4)](https://github.com/JUANES545/stolas-captions/releases/download/v0.16.2/StolasCaptions-product-film.mp4). It shows the source picker, bilingual captions and dictation into a Windows editor, using synthetic speech.

## Get captions

1. Select **Choose source** and pick the app playing the audio. Window capture includes its child processes; a browser window is not a single-tab filter. **Entire PC audio** can include notifications and other apps.
2. Press **Start**, then play the audio. Open **Captions** for the floating strip. In **Settings**, enable **Translation**, select the target language and place the translation above or below the original.
3. Use **Copy selection** or **Copy all** on the confirmed transcript. **Stop** finishes the remaining speech. **Clear transcript** clears the app immediately without changing the clipboard or interrupting capture.

## Dictate into another app

Choose a playback source and focus an editable, non-password field with no selection. In **Hold**, hold F8 to dictate and release it to finish. In **Toggle**, tap F8, release it and tap again to finish. Existing shortcuts are preserved; change yours in **Settings → Dictation**.

Compatible RichEdit fields can show a revisable draft. Supported Chromium editors receive confirmed phrases during Toggle, or after release in Hold. Keep the caret in place: losing focus cancels pending delivery. Dictation never presses Enter or uses the clipboard.

## Requirements and limits

- **Windows x64, build 20348 or later** (including Windows 11) and the [Visual C++ x64 Redistributable](https://learn.microsoft.com/en-us/cpp/windows/latest-supported-vc-redist). No Rust, Node installation or cloud key is needed.
- The installer includes the models and runtimes. Offline recognition uses a compatible NVIDIA device when available and can run on CPU. Speed depends on the hardware and audio.
- Only playback is captured. For a call, this means the other participants, not your microphone. Protected or silent playback may yield no captions. The app does not widen a selected source if its window closes.
- Short words, overlapping voices and rapid language changes can be misrecognized. For a single-language session, set **Spoken language** explicitly. Unsupported editors can still use the transcript and manual copy.

[Installation and troubleshooting](docs/install.md) · [Build and recognition behavior](docs/technical.md) · [Third-party notices and artwork credit](docs/third-party.md)
