# Stolas Captions

![Turn app audio into English or Spanish captions.](docs/media/app-audio-header.png)

Keep the original words above your windows, add a translation underneath, or press F8 to dictate into a text field. Everything runs on your PC, without an account or microphone.

<a href="https://github.com/JUANES545/stolas-captions/releases/download/v0.17.0/StolasCaptions-0.17.0-Setup.exe"><img src="docs/media/download-windows.png" width="181" height="44" alt="Download the Windows x64 installer"></a>
<a href="https://github.com/JUANES545/stolas-captions/releases/tag/v0.17.0"><img src="docs/media/release-notes.png" width="147" height="44" alt="Release notes and installer checksum"></a>

https://github.com/user-attachments/assets/7f428441-7580-40ff-8f07-39b90f81148f

This branch builds **Stolas Captions 0.18.0**. The download above remains the published 0.17.0 release; it is not a download for an unpublished build.

## Get captions

1. Select **Choose source** and pick the app playing the audio. Window capture includes its child processes; a browser window is not a single-tab filter. **Entire PC audio** can include notifications and other apps.
2. Press **Start**, then play the audio. **Show captions** opens the floating strip without starting capture. In **Settings**, enable **Translation**, select the target language and place the translation above or below the original.
3. Use a paragraph's copy icon, or place the caret in the text and choose **Copy paragraph**. The latest paragraph's icon remains available when you scroll back. **Ctrl+C** copies the editor selection or the focused paragraph icon's text. **Copy all** copies the confirmed transcript.
4. **Stop** finishes the remaining speech. Starting again keeps confirmed text and begins a new paragraph. **Clear transcript** clears the app immediately without changing the clipboard or interrupting capture.

## Dictate into another app

Choose a playback source and focus an editable, non-password field with no selection. In **Hold**, hold F8 to dictate and release it to finish. In **Toggle**, tap F8, release it and tap again to finish. Existing shortcuts are preserved; change yours in **Settings → Dictation**.

Already transcribing when someone starts speaking? **Include phrase start** can recover up to two seconds from the same playback source when you press the shortcut late. It is off by default and does not listen while the app is idle.

Compatible RichEdit fields can show a revisable draft. Supported Chromium editors receive confirmed phrases during Toggle, or after release in Hold. Keep the caret in place: losing focus cancels pending delivery. Dictation never presses Enter or uses the clipboard.

## Requirements and limits

- **Windows x64, build 20348 or later** (including Windows 11) and the [Visual C++ x64 Redistributable](https://learn.microsoft.com/en-us/cpp/windows/latest-supported-vc-redist). No Rust, Node installation or cloud key is needed.
- The installer includes the models and runtimes. Offline recognition uses a compatible NVIDIA device when available and can run on CPU. Speed depends on the hardware and audio.
- Only playback is captured. For a call, this means the other participants, not your microphone. Protected or silent playback may yield no captions. The app does not widen a selected source if its window closes.
- Short words, overlapping voices and rapid language changes can be misrecognized. For a single-language session, set **Spoken language** explicitly. Unsupported editors can still use the transcript and manual copy.

[Installation and troubleshooting](docs/install.md) · [Build and recognition behavior](docs/technical.md) · [Third-party notices and artwork credit](docs/third-party.md)
