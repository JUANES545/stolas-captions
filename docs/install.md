# Install and use Stolas Captions

Download `StolasCaptions-0.17.0-Setup.exe` from the [release](https://github.com/JUANES545/stolas-captions/releases/tag/v0.17.0). Before running it, compare `Get-FileHash .\StolasCaptions-0.17.0-Setup.exe -Algorithm SHA256` with the release checksum. The build is unsigned; a checksum verifies the bytes, not a publisher signature.

Close the app before upgrading. Setup installs per user, creates a Start menu entry and keeps existing preferences, including explicitly disabled shortcuts. It does not install a driver or start listening at login. Remove it through Windows Settings. If upgrading from *Window Transcriber*, a previous taskbar pin may keep its old label; unpin it and pin Stolas Captions from Start. Setup does not edit personal pins.

**Portable use:** keep the executable, `ggml-base.bin`, `ggml-silero-v6.2.0.bin`, `engine`, `translation` and license notices together. Language, caption style and shortcut preferences are local to the Windows profile.

**Next version (not 0.17.0):** The app will always use its bundled icon. An old icon file still counts when choosing between the Stolas Captions and Window Transcriber profiles, so upgrading does not change which shortcuts or settings apply. The app checks only whether the file exists; it does not open, display or delete it. The published 0.17.0 release still supports custom icons.

| Symptom | What to check |
|---|---|
| No captions | Select the playing app and press **Start**. “No playback packets” means Windows supplied no frames. “Silent or too quiet” means frames arrived without a usable signal. |
| Wrong language | Select **Settings → Spoken language**. This changes recognition, not the translation target. |
| No translation | Enable **Translation**, choose the other language and check Settings for a missing-model error. Matching languages are not duplicated. |
| Shortcut silent | Use **Settings → Dictation → Test sound**. Check the app in the Windows volume mixer. A rejected field does not produce a success cue. |
| Editor refused text | Use a writable field without a selection. If insertion could not be confirmed, inspect the destination before using **Settings → Recover text**, when offered. Recovery adds the fragment to the transcript, not the editor. |

Use the app only with audio you are entitled to capture. **Entire PC audio** is broader than a single window.

**0.18.0 candidate:** Move the dictation indicator under **Settings → Dictation → Move indicator**. Drag it or use the arrow keys on **Save position**. **Cancel move** discards the change; **Automatic position** restores the default. Neither changes **Wave: on/off**. High contrast uses system caption colors and an opaque window without overwriting saved appearance preferences. **Review error** shows the full message and lets you dismiss it; saving an unrelated preference does not clear it.
