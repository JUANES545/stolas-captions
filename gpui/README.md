# Stolas Captions

The `stolas-captions` crate builds the official `StolasCaptions.exe`. It is the root workspace's default member. The older NWG frontend is a separate `stolas-captions-nwg` package and is not included in the product installer.

On Windows x64 with PowerShell 7, Python 3.11+, Git, Rust's `x86_64-pc-windows-gnu` toolchain and Inno Setup 6, run `.\Build-Setup.ps1` from the repository root. This checks the pinned public GPUI references and portable LLVM tools, fetches locked dependencies, builds the app and prepares the offline runtime. To reuse verified runtime assets, pass `-Runtime <portable-streaming directory>`. The packager rejects missing or mismatched runtime inputs. No build step installs or starts the product by default.

* `.\Build-ReleaseBinary.ps1`: `target\release\StolasCaptions.exe`.
* `.\Build-Portable.ps1`: `portable-streaming\StolasCaptions.exe`, models, runtimes and notices.
* `.\Build-Setup.ps1`: `dist\StolasCaptions-0.18.0-Setup.exe`.

The new interface uses the same capture, inference and dictation modules. `--native-captions` selects the optional native caption strip; it does not switch the main frontend. [Input and accessibility evidence](input-accessibility.md) records the verified scope, including the limits on physical hotkey testing. The [preview ledger](preview-history.md) describes earlier experimental builds, not the current installation contract.
