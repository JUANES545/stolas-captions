# Stolas Captions

![Turn app audio into English or Spanish captions.](docs/media/app-audio-header.png)

Keep the original words above your windows, add a translation underneath, or press F8 to dictate into a text field. Everything runs on your PC, without an account or microphone.

<a href="https://github.com/JUANES545/stolas-captions/releases/download/v0.18.5/StolasCaptions-0.18.5-Setup-r2.exe"><img src="docs/media/download-windows.png" width="181" height="44" alt="Download the Windows x64 installer"></a>
<a href="https://github.com/JUANES545/stolas-captions/releases/tag/v0.18.5"><img src="docs/media/release-notes.png" width="147" height="44" alt="Release notes and installer checksum"></a>

https://github.com/user-attachments/assets/7ee29ff4-21c6-4d9a-bad0-918efca841d9

## Get captions

1. Select **Choose source**, then choose the window playing the audio by its preview. Escape cancels without changing the source. Window capture includes child processes; a browser window is not a single-tab filter. **Entire PC audio** includes other apps and notifications.
2. Press **Start**, then play the audio. **Show captions** opens the floating strip without starting capture. In **Settings**, enable **Translation**, select the target language and place the translation above or below the original.
3. Use a paragraph's copy icon, or place the caret in the text and choose **Copy paragraph**. When the latest paragraph is offscreen, choose **Copy latest** in the toolbar. **Reading view** keeps the text in the main window; Escape returns to the controls.
4. **Stop** finishes the remaining speech. Starting again keeps confirmed text and begins a new paragraph. **Clear** empties the transcript without changing the clipboard or interrupting capture.

## Dictate into another app

To paste what you have already transcribed, focus a supported editor with no text selected and press **Ctrl+Alt+V**. This inserts the latest paragraph as confirmed so far. Change the shortcut in **Settings → Paste latest paragraph**. In Chromium and Electron, it uses the clipboard temporarily; keep the editor focused until the text appears.

Choose a playback source and focus an editable, non-password field with no selection. In **Hold**, hold F8 to dictate and release it to finish. In **Toggle**, tap F8, release it and tap again to finish. Existing shortcuts are preserved; change yours in **Settings → Dictation**.

Already transcribing when someone starts speaking? **Include phrase start** can recover up to two seconds from the same playback source when you press the shortcut late. It is off by default and does not listen while the app is idle.

Compatible RichEdit fields can show a revisable draft. Supported Chromium editors receive confirmed phrases during Toggle, or after release in Hold. Keep the caret in place: losing focus cancels pending delivery. Dictation never presses Enter or uses the clipboard.

## Requirements and limits

- **Windows x64, build 20348 or later** (including Windows 11) and the [Visual C++ x64 Redistributable](https://learn.microsoft.com/en-us/cpp/windows/latest-supported-vc-redist). No Rust, Node installation or cloud key is needed.
- The installer includes the models and runtimes. Offline recognition uses a compatible NVIDIA device when available and can run on CPU. Speed depends on the hardware and audio.
- Only playback is captured. For a call, this means the other participants, not your microphone. Protected or silent playback may yield no captions. The app does not widen a selected source if its window closes.
- Short words, overlapping voices and rapid language changes can be misrecognized. For a single-language session, set **Spoken language** explicitly. Unsupported editors can still use the transcript and manual copy.

[Installation and troubleshooting](docs/install.md) · [Build and recognition behavior](docs/technical.md) · [Third-party notices and artwork credit](docs/third-party.md)

## License

The original source code for Stolas Captions is licensed under the [MIT License](LICENSE). Third-party software, models, runtimes, fonts and artwork retain their [respective licenses and credits](docs/third-party.md).
