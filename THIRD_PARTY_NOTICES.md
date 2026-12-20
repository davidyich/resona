# Third-party notices

[Русский](THIRD_PARTY_NOTICES.ru.md)

Resona includes the following components. See [assets/licenses](assets/licenses) for license texts. Electron also ships its own `LICENSE` and `LICENSES.chromium.html`.

## FFmpeg

Resona runs FFmpeg as a separate process to import audio and video. Both macOS arm64 and Windows x64 include FFmpeg 8.1.2 from [mt-mograph/ffmpeg-lgpl 8.1.2](https://github.com/mt-mograph/ffmpeg-lgpl/releases/tag/8.1.2). We checked the version and configuration against the packaged binaries. On macOS, `ffmpeg -L` reports `LGPL-2.1-or-later`. The Windows binary contains the version and build options. Both configurations omit `--enable-gpl`, `--enable-nonfree` and `--enable-version3`.

| Platform | Binary archive | SHA-256 of the extracted executable |
| --- | --- | --- |
| macOS arm64 | [ffmpeg-darwin-arm64.gz](https://github.com/mt-mograph/ffmpeg-lgpl/releases/download/8.1.2/ffmpeg-darwin-arm64.gz) | `6213cab45ea996b2ffbdfde43c6976d00301f16cc5c15ddaf726f3f32b49c8b6` |
| Windows x64 | [ffmpeg-win32-x64.gz](https://github.com/mt-mograph/ffmpeg-lgpl/releases/download/8.1.2/ffmpeg-win32-x64.gz) | `bcae5acc89127af78a14714a2c18027e9d3315de6770d0a9dfe9b5fad40b703d` |

Each Resona release includes the source archive `ffmpeg-8.1.2.tar.xz` with SHA-256 `464beb5e7bf0c311e68b45ae2f04e9cc2af88851abb4082231742a74d97b524c`. The upstream project and binary distributor provide copies and build details. [FFmpeg 8.1.2 source](https://ffmpeg.org/releases/ffmpeg-8.1.2.tar.xz) · [Distributor’s source archive](https://github.com/mt-mograph/ffmpeg-lgpl/releases/download/8.1.2/ffmpeg-8.1.2.tar.xz) · [Build configuration](https://github.com/mt-mograph/ffmpeg-lgpl/blob/8.1.2/.github/workflows/build.yml) · [FFmpeg license](assets/licenses/FFmpeg-LICENSE.md) · [GNU LGPL 2.1](assets/licenses/FFmpeg-COPYING.LGPLv2.1)

The build includes zlib. macOS uses the system VideoToolbox and AudioToolbox frameworks. Windows targets MinGW x64 and includes `zlib1.dll` from [MSYS2 zlib 1.4-3](https://packages.msys2.org/packages/mingw-w64-x86_64-zlib) alongside FFmpeg. The SHA-256 of `mingw-w64-x86_64-zlib-1.4-3-any.pkg.tar.zst` is `5b9d8501886814d21a621635c28855737218c21dac97701a71b66e4ae8cd5e7e`. [Package sources](https://mirror.msys2.org/mingw/sources/mingw-w64-zlib-1.4-3.src.tar.zst) · [zlib license](assets/licenses/zlib-LICENSE.txt)

## Application and native libraries

| Component | Version and license | Sources |
| --- | --- | --- |
| Electron, including Node.js and Chromium | Electron 45.7.0, MIT. Electron includes licenses for its bundled components. | [Release and source](https://github.com/electron/electron/releases/tag/v45.7.0) · [MIT license](assets/licenses/Electron-MIT.txt) |
| Koffi, including the platform packages `@koromix/koffi-darwin-arm64` and `@koromix/koffi-win32-x64` | 3.5.0, MIT | [Source](https://github.com/Koromix/koffi) · [MIT license](assets/licenses/Koffi-MIT.txt) |
| transcribe.cpp and the `transcribe-cpp` wrapper | 0.6.0, MIT. Native packages `@transcribe-cpp/darwin-arm64-metal` and `@transcribe-cpp/win32-x64-cpu-vulkan` provide Metal/CPU and Vulkan/CPU respectively. | [Release and source](https://github.com/handy-computer/transcribe.cpp/releases/tag/v0.6.0) · [MIT license](assets/licenses/transcribe.cpp-MIT.txt) |
| ggml and miniz | Bundled with transcribe.cpp 0.6.0. Licenses come from its platform packages. | [ggml in transcribe.cpp 0.6.0](https://github.com/handy-computer/transcribe.cpp/tree/v0.6.0/ggml) · [ggml license](assets/licenses/ggml-LICENSE.txt) · [miniz in transcribe.cpp 0.6.0](https://github.com/handy-computer/transcribe.cpp/tree/v0.6.0/src/third_party/miniz) · [miniz license](assets/licenses/miniz-LICENSE.txt) |
| flacenc and Claxon | `flacenc` 0.5.1 and `claxon` 0.4.3, Apache-2.0. These Rust crates encode and decode FLAC in `resona_audio`. | [flacenc source](https://docs.rs/crate/flacenc/0.5.1/source/) · [Claxon source](https://docs.rs/crate/claxon/0.4.3/source/) · [Crate licenses](assets/licenses/rust-crates) |
| Rust standard library | Rust 1.100.1 was used to build the native audio library. Rust publishes the Apache-2.0 and MIT texts and separate notices for the standard library. | [Source](https://github.com/rust-lang/rust/tree/1.100.1/library) · [Standard library licenses and credits](assets/licenses/rust-stdlib/COPYRIGHT-library.html) |
| React and React DOM | 19.3.1, MIT | [Source](https://github.com/facebook/react) · [React MIT](assets/licenses/React-MIT.txt) · [React DOM MIT](assets/licenses/ReactDOM-MIT.txt) |
| Markdown | react-markdown, unified, remark-parse, remark-stringify and remark-gfm, MIT. See `dist/ui/licenses.md` in the app. | [remark source](https://github.com/remarkjs/remark) |
| Visual Markdown editor | ProseMirror and ProseMirror Tables, MIT. See `dist/ui/licenses.md` for the editor and dependency licenses. | [ProseMirror source](https://github.com/ProseMirror/prosemirror) · [ProseMirror Tables](https://github.com/ProseMirror/prosemirror-tables) |
| Object graph | d3-force 3.0.1 and D3 dependencies, ISC. See `dist/ui/licenses.md`. | [d3-force source](https://github.com/d3/d3-force) |
| Medeo Sans | Regular and italic, SIL Open Font License 1.1 | [Medeo](https://github.com/DNFDEVS/medeo-font) · [Credits and license](assets/licenses/Medeo-OFL.txt) |
| Lucide React and Feather | Lucide React 0.562.0, ISC. Parts derived from Feather by Cole Bemis are under MIT. | [Lucide](https://github.com/lucide-icons/lucide) · [Feather](https://github.com/feathericons/feather) · [ISC and MIT texts](assets/licenses/Lucide-LICENSE.txt) |

Native recognition libraries on Windows require Microsoft Visual C++ v14 Runtime x64. Electron for Windows supplies the Vulkan loader `vulkan-1.dll`. [Microsoft Visual C++ v14 Redistributable](https://learn.microsoft.com/en-us/cpp/windows/latest-supported-vc-redist/)

See [Cargo.lock](native/audio/Cargo.lock) for exact crate versions and [native/](native/) for the audio capture, shortcut and Rust ABI sources. Capture uses ScreenCaptureKit, Core Audio and AVFoundation on macOS and WASAPI on Windows.

Resona includes Medeo Sans under the SIL OFL and uses installed fonts for fallback, including on Windows. The app and tray icons come from original vector shapes. Resona has its own interface. [Icon generator](scripts/icons.mjs) · [Styles and fonts](ui/base.css)

## Speech models

[Silero VAD v6.2 F32](https://huggingface.co/handy-computer/silero-vad-v6.2-gguf/tree/97bbd75179f535e4708bccdf61e9278b8b60dfc7) is an optional download. The Silero Team released the model under MIT. Handy Computer converted `snakers4/silero-vad` at commit `5cd7945` to GGUF for transcribe.cpp, repacking the weights and changing tensor names and layout without retraining. [Silero VAD](https://github.com/snakers4/silero-vad/tree/5cd7945) · [License](assets/silero/LICENSE) · [Conversion notes](assets/silero/NOTICE)

The following models download separately from Hugging Face. Handy Computer prepared the GGUF files for transcribe.cpp. The [model catalog](speech/models.ts) records revisions, sizes and SHA-256 values.

| Model | License on GGUF model card | File and original model |
| --- | --- | --- |
| NVIDIA Streaming Sortformer 4spk v2.1, Q8_0 | NVIDIA Open Model License | [GGUF](https://huggingface.co/handy-computer/diar_streaming_sortformer_4spk-v2.1-gguf/tree/60ebab3ef7cae9869be0abcde13360347e96ba03), [Original model from NVIDIA](https://huggingface.co/nvidia/diar_streaming_sortformer_4spk-v2.1), [License and attribution](assets/licenses/models/diar_streaming_sortformer_4spk-v2.1-gguf) |
| OpenAI Whisper large-v3, Q8_0 | Apache-2.0 | [GGUF](https://huggingface.co/handy-computer/whisper-large-v3-gguf/tree/e3e29bee6389c7da4a141406f07bb80ddac5337c), [Original model from OpenAI](https://huggingface.co/openai/whisper-large-v3) |
| OpenAI Whisper large-v3-turbo, Q5_K_M | MIT | [GGUF](https://huggingface.co/handy-computer/whisper-large-v3-turbo-gguf/tree/18ada752005f5fddef499256f9a458d0b37a203a), [Original model from OpenAI](https://huggingface.co/openai/whisper-large-v3-turbo) |
| OpenAI Whisper small, Q8_0 | Apache-2.0 | [GGUF](https://huggingface.co/handy-computer/whisper-small-gguf/tree/4afdc7942ecf1997f359deae48a63506b062eac4), [Original model from OpenAI](https://huggingface.co/openai/whisper-small) |
| Moondream Parakeet Ultra, Q8_0 | CC BY 4.0 | [GGUF](https://huggingface.co/handy-computer/parakeet-ultra-gguf/tree/39eeb55181f0d354fd934f06e92fd8d5037fed8e), [Original model from Moondream](https://huggingface.co/moondream/parakeet-ultra), [NVIDIA Parakeet-TDT 0.6B v3](https://huggingface.co/nvidia/parakeet-tdt-0.6b-v3), [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/) |
| GigaAM v3 E2E RNNT, Q8_0 | MIT | [GGUF](https://huggingface.co/handy-computer/gigaam-v3-e2e-rnnt-gguf/tree/f719d70812344f4d0fb8c11c0887b190501a7465), [Original model from AI Sage](https://huggingface.co/ai-sage/GigaAM-v3) |
| GigaAM v4 E2E RNNT, Q8_0 | MIT | [GGUF](https://huggingface.co/handy-computer/gigaam-v4-e2e-rnnt-gguf/tree/442d9ac7b0e71f6db48ad8021600a51bf48509c8), [Original model from AI Sage](https://huggingface.co/ai-sage/GigaAM-v4) |

## Build and verification tools

- **MIT** — [electron-builder](https://github.com/electron-userland/electron-builder), [Vite](https://github.com/vitejs/vite), [esbuild](https://github.com/evanw/esbuild), [tsx](https://github.com/privatenumber/tsx), [Prettier](https://github.com/prettier/prettier), [png-to-ico](https://github.com/steambap/png-to-ico), [resedit](https://github.com/jet2jet/resedit-js), [DefinitelyTyped](https://github.com/DefinitelyTyped/DefinitelyTyped).
- **Apache-2.0** — [TypeScript](https://github.com/microsoft/TypeScript), [Playwright](https://github.com/microsoft/playwright).
- **MPL-2.0** — [resvg-js](https://github.com/yisibl/resvg-js).
- **Windows x64 cross-compilation**. LLVM MinGW 20261202 built `capture.exe`, `keys.exe` and the Rust DLL for `x86_64-pc-windows-gnullvm`. LLVM uses Apache-2.0 with LLVM exceptions. Individual mingw-w64 component licenses apply. [LLVM MinGW release](https://github.com/mstorsjo/llvm-mingw/releases/tag/20261202) · [LLVM license](assets/licenses/LLVM-MinGW-LICENSE.txt) · [mingw-w64 licenses](https://www.mingw-w64.org/about/license/).
- **Native builds** use system SDKs and tools from [Apple Xcode Command Line Tools](https://developer.apple.com/xcode/resources/) and [Microsoft Visual C++ Build Tools](https://visualstudio.microsoft.com/downloads/#build-tools-for-visual-studio). Rust is installed through the official [rustup](https://github.com/rust-lang/rustup) distribution under MIT or Apache-2.0.
