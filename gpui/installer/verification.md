# Local preview verification

The approved installer was built without running it. It is not a replacement or upgrade of the NWG release.

| Artifact | Bytes | SHA-256 |
|---|---:|---|
| `dist/StolasCaptions-GPUI-0.18.0-preview.1-Setup.exe` | 867064596 | `a163e87a2e7c5cc8200ffd8ec1f2efa946f2fc21e8a62af1d75a29c877f81751` |
| `StolasTranscript.exe` inside the installation | 49149440 | `48f38e92e72dc70b40b4360886a28ba4077dc14308741b99efe67bb884a3efd2` |

`prepare.py` hashed the original runtime allowlist, resolved Windows dependency notices and supplied a closed list of 284 installation file entries. `verify_payload.py` independently decompressed the completed Setup, accounting for optional Inno executable instruction filtering, and found all 281 distinct SHA-256 values for those entries, including the payload manifest. Source-to-destination mappings were checked from the compiler input; the content verifier is not a general Inno installer or an uninstall simulation. The release executable's version, manifest, icon, and absence of the tested fixture/home markers were checked separately.

The preview AppId is `{2435E9F1-B944-41E2-8CA3-FD241B8B8BAE}`. It uses its own fixed installation folder, shortcuts, registry uninstall entry and preference directory. The old installer, application, preferences and default NWG build were not changed. The setup does not run either application. This record does not claim that a real install/uninstall, physical F8, real-device capture or Narrator was exercised.

The final private `high-water` fixture delayed consumption, submitted 1,200 required finals plus interleaved status/draft messages, observed the overload stop, then read all 1,200 finals once and in order including the tail. This is a soft admission cutoff plus lossless drain; it is not a claim that the queue can never temporarily exceed 1,024 entries. The live-contrast fixture persisted 85%, entered simulated high contrast (disabled slider at 100%), then exited (enabled slider at 85%). Generic setting notifications do not reset an in-progress drag. The shortcut path now reports a lost source instead of silently abandoning a pending rearm.
