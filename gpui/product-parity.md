# Product parity audit

Historical preview audit. In 0.18.2 the separate reader was removed; see the [current reading contract](input-accessibility.md#current-product-0182).

Reference: NWG `bb5c68f`, `docs/design/settings-ui.md`, private home/settings photographs. Starting point: GPUI `a2b091b`, not a new product identity.

| Workflow | NWG 0.18 | GPUI preview.1 before changes |
|---|---|---|
| Recognize application | Official header icon, title and lower-left watermark | Official PE resources, but no visible branded shell or watermark |
| Select and capture | Source rail, coral selector, scope, independent Start/Stop | Working DWM picker and identity binding; controls share a plain row with Clear; no preselection scope hint |
| Read | Separate reading mode, separate draft, zoom, stable copy/Clear toolbar | Functional textarea, draft, hover/latest copy, selection and live scroll. No reading mode or zoom; Clear in the capture row |
| Captions | Direct header control; nonactivating strip, click-through, lines, style, translation | Working controls behind Settings; native fallback and tested transparent GPUI strip |
| Settings/navigation | Branded shell, sections, version, Back to opener | Flat controls, no version footer; Settings unavailable directly from picker |
| Dictation | Field-local shortcut recording; tries saved binding at startup and reports conflicts | Binding text entry, explicit arm only, actual Hold/Toggle, persisted cues and phrase-start, ordered recovery, placement; same destination and recovery engine |
| Reading accessibility | Native EDIT | GPUI editor and optional native RichEdit reader. GPUI TextRange.Select/GetVisibleRanges remain limited; RichEdit is the explicit alternative |
| Installer | Stable identity and preferences | Separate preview identity/profile, but blocks all existing preview directories, even its own legitimate installation |

No product changes are authorized to capture personal audio, register global input during testing, inspect the user's clipboard or substitute a different source after window loss.

## Preview.2 evidence and boundaries

The official bundled mark now appears in the header, in both Windows icon slots and as a decorative lower-left watermark. The source rail has the coral source action, separate Start/Stop and the actual local backend. The header opens captions directly. Reading view reuses the same editor/selection, moves Clear to the copy bar, and exposes A−/A+ at the original bounds. At compact widths the app switches between capture controls and reading rather than squeezing both into one column. Settings has grouped caption and opacity controls, the version and the native accessible reader. The style preview uses the same style rasterization as the overlay.

The recorder handles actual key events only inside its focused control, reuses the baseline binding validator, keeps changes pending until Save, and supports Escape, Delete and ordinary Tab navigation. F8 was sent **only to the private fixture HWND**, not registered system-wide. Normal startup/selection attempts the saved nonempty shortcut after an available source exists; failure is reported without stealing another application's registration. Explicit disarm persists. Unlike baseline NWG, an unconfigured preview with no source does not reserve F8. `--no-shortcut` suppresses automatic registration for isolated runs.

Private checks covered matched local Spanish/English PCM in wide and compact views, the two real caption positions, recovery, accessible reading, the real DWM picker, second-page Settings→Back, a lost duplicate window, high-water draining, the badge and high-contrast simulation. After a delayed final, the selection and a text-bearing viewport crop remained unchanged in an 80,135-character transcript. No personal audio, clipboard, focus or profiles were used. A real screen-reader session, mixed-monitor DPI and registration conflicts with an actual competing process were not exercised. The explicit Windows reader remains the alternative where GPUI's text provider lacks range operations.

Setup keeps the preview AppId and the isolated profile. Updating requires the fixed location, matching preview uninstall registration and local uninstaller pair, a recognized prior executable hash/version and a tree with no reparse points or hard-linked files. The stable setup is not an upgrade target. The installed preview.1 registration, path and executable were read without launching or changing them. Building/verifying Setup is **not** evidence that an install or uninstall ran.

### Independent-review corrections

* The upgrade guard distinguishes `ERROR_NO_MORE_FILES` from a failed enumeration and checks attribute failures on every ancestor. `gpui/installer/test_guard.py` compiles the actual Pascal guard in a probe whose `InitializeSetup` always returns false. Synthetic tests accepted a fresh directory and a recognized prior release; they rejected a foreign directory, incorrect prior EXE, partial enumeration and denied ancestor. No registry or installation was changed.
* Settings focuses its visible Back button when opened. Addressed Enter/Escape events opened, closed and reopened Settings from the home screen and from page two of the source picker.
* Shortcut recording uses the preview HWND's key messages only while its capture control is active. Tab, Shift+Tab and focus loss release recording and restore the old binding. A successful chord restores the previous armed registration while leaving an unsaved draft; Save switches atomically at the UI boundary with error reporting, and Cancel restores the saved text. The private mock registrar verified `Ctrl+Shift+OEM_MINUS` persisted as `Ctrl+Shift+-` and a later `Ctrl+Shift+J` could be cancelled. Both installed keyboard handles reported Spanish `0x0C0A` with `-` = `0xBD` and `_` = Shift+`0xBD`; no US layout or global hotkey was installed to manufacture additional coverage.
* The final private wide and compact captures use actual monitor, play and stop glyphs. The monitor glyph is explicitly embedded from the pinned Kit distribution because its path was absent from the default icon subset. The coral selector and detached copy/Clear toolbar remain visible in the matched wide capture.

The final recorder gate also reproduced the first-Escape bug on `473b2d6`. With a pending change, the corrected first Escape cancels the draft without leaving Dictation; the second returns to Settings. For an armed shortcut replacement, the old preference is left untouched until the candidate monitor actually registers. A mock registrar failed at that point, after the availability check, once with successful restoration and once with the old binding now unavailable too. Both cases kept the original preference bytes, and the latter reported the restore failure. Saving while explicitly disarmed made no registration call.
