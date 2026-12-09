# Third-party notices

These notices describe components, not a blanket license for the application, logo or repository. See `WHISPER-NOTICES.txt` and the installed `licenses` directory for the accompanying notices.

| Component | Source and terms |
|---|---|
| Speech engine and multilingual base model | [whisper.cpp b5907](https://github.com/ggml-org/whisper.cpp/releases/tag/b5907) and [OpenAI Whisper](https://github.com/openai/whisper), MIT. |
| Voice detector | [Silero VAD v6.2](https://github.com/snakers4/silero-vad/tree/v6.2), MIT; the [converted model](https://huggingface.co/ggml-org/whisper-vad/tree/9ffd54a1e1ee413ddf265af9913beaf518d1639b) is packaged locally. |
| Translation executable code | [Bergamot Translator source](https://github.com/browsermt/bergamot-translator/tree/4917c1124e394acd8deb78100b7c81a69999ffe8), MPL 2.0. The unmodified browser worker and WASM come from [package 0.4.9](https://www.npmjs.com/package/@browsermt/bergamot-translator/v/0.4.9). See the included Marian, SentencePiece, Intgemm, Ssplit and Emscripten notices. |
| Translation models | [Spanish ↔ English tiny11 v1](https://data.statmt.org/bergamot/models/esen/), curator Roman Grundkiewicz, [CC BY-SA 4.0](https://creativecommons.org/licenses/by-sa/4.0/). Models are redistributed unmodified with their catalog entries. |
| Translation runtime | [Node.js v22.23.2](https://github.com/nodejs/node/tree/v22.23.2), with its complete bundled `Node-LICENSE.txt`. |
| GPU runtime | NVIDIA CUDA 12.4 runtime, cuBLAS and NVRTC DLLs from the whisper.cpp archive. These are proprietary redistributables subject to the [CUDA 12.4 agreement and supplement](https://docs.nvidia.com/cuda/archive/12.4.0/eula/index.html), not MIT components. |
| Typography and waveform | Manrope, SIL OFL (`Manrope-OFL.txt`); waveform envelope adapted from [SiriWave ClassicCurve](https://github.com/kopiro/siriwave/blob/744cb00235b7900733efff25dc73b4d1ab77c92d/src/classic-curve.ts) by Flavio Maria De Stefano, MIT. Segoe UI comes from Windows. |
| Rust dependencies | `Cargo.lock` identifies package revisions; the installer includes `Rust-dependencies.txt`. |

**Artwork credit:** [Rasel Hasan · Vecteezy.com](https://www.vecteezy.com/vector-art/46549078-cat-head-face-silhouette-illustration). The supplied cat profile is used in the app identity; no separate license to that artwork is granted here. The app's functional line icons are drawn for this application.

Interaction and implementation references: [Whisper-Streaming](https://github.com/ufal/whisper_streaming/tree/6da90b44b7e50d79695e68166d2a2c7609c75abb), [Handy](https://github.com/cjpais/Handy/tree/a822741f9c697b6f6a00c557e4817bf59ae70867) and [FeatherPlay](https://github.com/candygoogy/featherplay/tree/8dc958c120a32c7c3276123a14148d4307c3b2f1). No code or assets from those references are included.

The product film uses an original synthesized instrumental score and synthetic speech, without commercial music samples.
