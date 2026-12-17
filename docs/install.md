# Install and use Stolas Captions

Download `StolasCaptions-0.18.3-Setup.exe` from the [release](https://github.com/JUANES545/stolas-captions/releases/tag/v0.18.3). Before running it, compare `Get-FileHash .\StolasCaptions-0.18.3-Setup.exe -Algorithm SHA256` with the release checksum. The build is unsigned; a checksum verifies the bytes, not a publisher signature.

Close the app before upgrading. Setup installs per user, creates a Start menu entry and keeps existing preferences, including explicitly disabled shortcuts. It does not install a driver or start listening at login. Remove it through Windows Settings. If upgrading from *Window Transcriber*, a previous taskbar pin may keep its old label; unpin it and pin Stolas Captions from Start. Setup does not edit personal pins.

**Portable use:** keep the executable, `ggml-base.bin`, `ggml-silero-v6.2.0.bin`, `engine`, `translation` and license notices together. Language, caption style and shortcut preferences are local to the Windows profile.

**Local 0.18.5 installer revision 2:** If Setup says Stolas is in use, save your transcript, close Stolas manually, then choose **Retry** in the wizard. Cancel leaves the existing installation alone. Setup never closes or restarts apps. Inno writes its diagnostic log to `%TEMP%\Setup Log*.txt`; if the update fails, look for `Stolas preflight` and the Windows error code. Do not share the whole log without removing personal paths.

**Paste latest paragraph (0.18.5):** Focus a supported editable field with an empty selection, then press and release **Ctrl+Alt+V** or your saved shortcut. Only the confirmed portion of the latest paragraph is inserted. Stolas does not start capture or press Enter. Native fields and F8 dictation keep their existing delivery paths.

For Chromium/Electron fields, Stolas sends one normal **Ctrl+V** instead of typing individual characters. Keep the editor focused until the text appears: Windows cannot atomically lock the destination of a keyboard shortcut. Stolas checks the field and caret before dispatch and waits for the full insertion at the expected position before reporting success. It never retries a paste. A stalled editor can read the clipboard late; if delivery is unconfirmed, check the text before pressing the shortcut again.

Only this browser command temporarily uses the clipboard. Stolas keeps supported formats in memory (plain text, HTML, RTF, PNG, DIB images and file lists), requests exclusion from Windows clipboard history and cloud sync, then restores the previous contents unless a new copy superseded them. A custom object, unsupported format, unreadable item or backup over 128 MiB cancels the command before replacement. If Windows refuses restoration or the clipboard remains locked, Stolas reports it. Third-party clipboard monitors are not controlled by the app.

Under **Settings → Paste latest paragraph**, type a different binding (for example `F14`) and select **Save paste shortcut**. Save an empty field to turn it off. This setting is independent of the F8 dictation binding. If another application owns the combination, Stolas reports the conflict rather than taking it.

**Choose source** opens a window picker over your transcript. Choose a window to capture its audio and that of its child processes. **Entire PC audio** includes all apps and notifications. Choosing a source does not start capture. Escape cancels without changing the saved source.

**Reading view** uses the transcript in the main window. Press Enter on **Reading view** to focus the text, and Escape to return. Settings has no secondary reader.

**Upgrades:** Setup checks the registration, install location and executable hash for known builds, including 0.18.0, 0.18.1 and 0.18.2. It refuses unknown installations. It keeps existing `StolasCaptions` preferences and fills missing settings from the registered legacy profile first, then from the registered preview. An explicitly empty shortcut stays disabled. Setup never imports personal icons or deletes source profiles.

Registered installations in `%LOCALAPPDATA%\Programs\Window Transcriber` upgrade in place. If `WindowTranscriber.exe` is present and matches the recognized product executable, Setup updates that alias too, so existing shortcuts still work. A different alias blocks the upgrade. Saved caption style is imported; translation on/off, target and position were session-only in the preview.

Setup removes only the verified preview **launch** shortcut. The separately named **Stolas Captions GPUI Preview** entry in Installed apps and its uninstall shortcut stay available so you can remove its offline models or keep it for rollback. Uninstalling Stolas Captions removes only the official installation; it does not remove the preview or either settings profile. Setup never executes the preview uninstaller or edits personal pins.

| Symptom | What to check |
|---|---|
| No captions | Select the playing app and press **Start**. “No playback packets” means Windows supplied no frames. “Silent or too quiet” means frames arrived without a usable signal. |
| Wrong language | Select **Settings → Spoken language**. This changes recognition, not the translation target. |
| No translation | Enable **Translation**, choose the other language and check Settings for a missing-model error. Matching languages are not duplicated. |
| Shortcut silent | Use **Settings → Dictation → Test sound**. Check the app in the Windows volume mixer. A rejected field does not produce a success cue. |
| Editor refused text | Use a writable field without a selection. If insertion could not be confirmed, check the editor before using the recovery action in Settings. |

**Review dictation:** Open **Review dictation (n)** from Home or Settings to inspect the oldest pending fragment. **Final text was not sent** means Stolas had already recognized the final before the editor changed or the shortcut stopped. An **unconfirmed** write may already be in the editor. If a live RichEdit revision failed before a final was available, Review identifies the **partial draft**. A protected field rejected before capture produces no fragment.

Choose **Add to Transcript** or **Discard fragment**. An appended partial is labeled `Partial draft:` in Transcript. A provisional revision stopped before writing is not saved; an earlier draft may remain in the editor. Recovery does not resend text or use the clipboard. Clear empties Transcript but keeps pending fragments, including one that did not fit.

Stolas has eight in-memory slots for fragments of up to 32 KiB each. Queued and in-progress deliveries reserve slots. If delivery is busy, release the shortcut and wait. If recovery is full, add or discard a fragment before dictating again. Oversized or invalid fragments are refused, not truncated. On exit, Stolas finishes the delivery monitor and asks before discarding pending fragments. Audio that has not produced text by shutdown cannot be recovered. A crash or forced exit loses the queue.

Use the app only with audio you are entitled to capture. **Entire PC audio** is broader than a single window.

Move the dictation indicator under **Settings → Dictation → Move indicator**. Drag it or use the arrow keys on **Save position**. **Cancel move** discards the change; **Automatic position** restores the default. Neither changes **Wave: on/off**. High contrast uses system caption colors and an opaque window without overwriting saved appearance preferences. You can dismiss a translation or dictation issue without stopping capture.
