# Preview.2 delivery

Product revision: `af5529f228e91cc80f2e8cd0e1745fd14775fa65`. The local preview installer was **not run**.

| Artifact | Bytes | SHA-256 |
|---|---:|---|
| `StolasCaptions-GPUI-0.18.0-preview.2-Setup.exe` | 867151467 | `15e1b14064438fafcec5c2cda1f10949923f8d643181cc89c426180283157af1` |
| `StolasTranscript.exe` inside Setup | 49321472 | `fd1580b53e5bfa9b9bcd12f8d31b28c1c76d254b9f7b3e93a83cd0edef10312c` |

The built PE matched its payload manifest, and an independent read-only decompression found all 284 manifest entries (281 distinct hashes). The old rejected preview.2 setup was moved out of `dist`; the preview.1 setup still matches its original SHA-256. No installed preview, NWG app, registry preference or personal profile was upgraded. The final release picker passed on three separate non-input desktops after allowing the documented next-frame focus restoration to finish before sending the next keystroke.
