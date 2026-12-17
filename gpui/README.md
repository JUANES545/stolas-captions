# Stolas Captions

The `stolas-captions` crate builds the official `StolasCaptions.exe`. It is the root workspace's default member. The older NWG frontend is a separate `stolas-captions-nwg` package and is not included in the product installer.

On Windows x64 with PowerShell 7, Python 3.11+, Git, Rust's `x86_64-pc-windows-gnu` toolchain and Inno Setup 6, run `.\Build-Setup.ps1` from the repository root. This checks the pinned public GPUI references and portable LLVM tools, fetches locked dependencies, builds the app and prepares the offline runtime. To reuse verified runtime assets, pass `-Runtime <portable-streaming directory>`. The packager rejects missing or mismatched runtime inputs. No build step installs or starts the product by default.

* `.\Build-ReleaseBinary.ps1`: `target\release\StolasCaptions.exe`.
* `.\Build-Portable.ps1`: `portable-streaming\StolasCaptions.exe`, models, runtimes and notices.
* `.\Build-Setup.ps1`: `dist\StolasCaptions-0.18.5-Setup-r2.exe` (revised installer, same application).

The local 0.18.5 candidate uses a single clipboard paste for **Paste latest paragraph** in Chromium/Electron. This does not change F8 dictation. Use **Settings** to save its shortcut or disable it; `paste-latest-shortcut.txt` is an app-owned preference in the current user's `StolasCaptions` profile. A missing file selects `Ctrl+Alt+V`; an empty file disables the action. See [clipboard behavior and limits](../docs/install.md).

**Review pending dictation.** When there is text to review, Home and Settings show **Review dictation (n)**. Opening it shows one fragment at a time: an unsent final, a write the editor did not confirm, or an unfinished draft. Use **Next excerpt** to read longer fragments. Adding text changes only Transcript. If Transcript cannot confirm the append, the fragment stays in Review. **Discard fragment** removes only the displayed item. Closing the window does not reveal the text; Back or Esc keeps it in this session.

The new interface uses the same capture, inference and dictation modules. `--native-captions` selects the optional native caption strip; it does not switch the main frontend. [Input and accessibility evidence](input-accessibility.md) records the verified scope, including the limits on physical hotkey testing. The [preview ledger](preview-history.md) describes earlier experimental builds, not the current installation contract.
