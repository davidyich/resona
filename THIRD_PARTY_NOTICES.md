# Resona · Rust / GPUI

## Application

[RUST-NOTICES.txt](RUST-NOTICES.txt) lists Rust dependencies, versions, sources, authors and license texts. GPUI 0.3.0 includes Resona changes to rendering and layout.

Rust standard library · [Apache 2.0](assets/licenses/rust-stdlib/Apache-2.0.txt), [MIT](assets/licenses/rust-stdlib/MIT.txt), [credits](assets/licenses/rust-stdlib/COPYRIGHT-library.html).

[Onest](rust/desktop/fonts/OFL.txt) uses the SIL OFL 1.1. [Lucide and Feather icons](rust/desktop/art/Lucide-LICENSE) use the ISC and MIT licenses.

## Speech recognition

[transcribe.cpp 0.6.0](https://github.com/handy-computer/transcribe.cpp/releases/tag/v0.6.0) · [MIT](assets/licenses/transcribe.cpp-MIT.txt), [ggml](assets/licenses/ggml-LICENSE.txt), [miniz](assets/licenses/miniz-LICENSE.txt).

The standalone `resona-tinyasr` executable uses [tinyasr 0.1.0](https://crates.io/crates/tinyasr/0.1.0) under GPL-3.0-or-later. See [RUST-NOTICES.txt](RUST-NOTICES.txt) for the license text and dependency sources. The matching Resona source tree includes the helper in `rust/crates/tinyasr`, with its build instructions in BUILD.md and pinned dependencies in `rust/Cargo.lock`.

The optional [Telegram TinyASR package](https://huggingface.co/TelegramMessenger/TinyASR/tree/7a22af6ecb5b28aab96afb92be6b528b079a4d7d/models) contains the English/Russian/Ukrainian model and TinyLID ([GPL-3.0-or-later](https://github.com/dkaraush/tinyasr#license)) and [Silero VAD](https://github.com/snakers4/silero-vad) ([MIT](assets/silero/LICENSE)). The original gzip files are downloaded on request and stored together.

The two built-in TinyASR test clips use [Google FLEURS](https://huggingface.co/datasets/google/fleurs) test sentence 1908, files `ru_ru/15430310936563381460.wav` and `en_us/10969774925516121312.wav`, converted to 16-bit mono FLAC at 16 kHz. Alexis Conneau et al., [FLEURS, Few-shot Learning Evaluation of Universal Representations of Speech](https://arxiv.org/abs/2205.12446), 2022. [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/).

## FFmpeg

Resona runs FFmpeg as a separate process to import audio and video. Both macOS arm64 and Windows x64 include FFmpeg 8.1.2 from [mt-mograph/ffmpeg-lgpl 8.1.2](https://github.com/mt-mograph/ffmpeg-lgpl/releases/tag/8.1.2). We checked the version and configuration against the packaged binaries. On macOS, `ffmpeg -L` reports `LGPL-2.1-or-later`. The Windows binary contains the version and build options. Both configurations omit `--enable-gpl`, `--enable-nonfree` and `--enable-version3`.

| Platform | Binary archive | SHA-256 of the extracted executable |
| --- | --- | --- |
| macOS arm64 | [ffmpeg-darwin-arm64.gz](https://github.com/mt-mograph/ffmpeg-lgpl/releases/download/8.1.2/ffmpeg-darwin-arm64.gz) | `6213cab45ea996b2ffbdfde43c6976d00301f16cc5c15ddaf726f3f32b49c8b6` |
| Windows x64 | [ffmpeg-win32-x64.gz](https://github.com/mt-mograph/ffmpeg-lgpl/releases/download/8.1.2/ffmpeg-win32-x64.gz) | `bcae5acc89127af78a14714a2c18027e9d3315de6770d0a9dfe9b5fad40b703d` |

Each Resona release includes the source archive `ffmpeg-8.1.2.tar.xz` with SHA-256 `464beb5e7bf0c311e68b45ae2f04e9cc2af88851abb4082231742a74d97b524c`. The upstream project and binary distributor provide copies and build details. [FFmpeg 8.1.2 source](https://ffmpeg.org/releases/ffmpeg-8.1.2.tar.xz) · [Distributor’s source archive](https://github.com/mt-mograph/ffmpeg-lgpl/releases/download/8.1.2/ffmpeg-8.1.2.tar.xz) · [Build configuration](https://github.com/mt-mograph/ffmpeg-lgpl/blob/8.1.2/.github/workflows/build.yml) · [FFmpeg license](assets/licenses/FFmpeg-LICENSE.md) · [GNU LGPL 2.1](assets/licenses/FFmpeg-COPYING.LGPLv2.1)

The build includes zlib. macOS uses the system VideoToolbox and AudioToolbox frameworks. Windows targets MinGW x64 and includes `zlib1.dll` from [MSYS2 zlib 1.4-3](https://packages.msys2.org/packages/mingw-w64-x86_64-zlib) alongside FFmpeg. The SHA-256 of `mingw-w64-x86_64-zlib-1.4-3-any.pkg.tar.zst` is `5b9d8501886814d21a621635c28855737218c21dac97701a71b66e4ae8cd5e7e`. [Package sources](https://mirror.msys2.org/mingw/sources/mingw-w64-zlib-1.4-3.src.tar.zst) · [zlib license](assets/licenses/zlib-LICENSE.txt)

## Speech models

[Silero VAD v6.2 F32](https://huggingface.co/handy-computer/silero-vad-v6.2-gguf/tree/97bbd75179f535e4708bccdf61e9278b8b60dfc7) is an optional download. The Silero Team released the model under MIT. Handy Computer converted `snakers4/silero-vad` at commit `5cd7945` to GGUF for transcribe.cpp, repacking the weights and changing tensor names and layout without retraining. [Silero VAD](https://github.com/snakers4/silero-vad/tree/5cd7945) · [License](assets/silero/LICENSE) · [Conversion notes](assets/silero/NOTICE)

The following models download separately from Hugging Face. Handy Computer prepared the GGUF files for transcribe.cpp. The model catalog records revisions, sizes and SHA-256 values.

| Model | License on GGUF model card | File and original model |
| --- | --- | --- |
| NVIDIA Streaming Sortformer 4spk v2.1, Q8_0 | NVIDIA Open Model License | [GGUF](https://huggingface.co/handy-computer/diar_streaming_sortformer_4spk-v2.1-gguf/tree/60ebab3ef7cae9869be0abcde13360347e96ba03), [Original model from NVIDIA](https://huggingface.co/nvidia/diar_streaming_sortformer_4spk-v2.1), [License](assets/licenses/models/diar_streaming_sortformer_4spk-v2.1-gguf/LICENSE), [attribution](assets/licenses/models/diar_streaming_sortformer_4spk-v2.1-gguf/NOTICE) |
| OpenAI Whisper large-v3, Q8_0 | Apache-2.0 | [GGUF](https://huggingface.co/handy-computer/whisper-large-v3-gguf/tree/e3e29bee6389c7da4a141406f07bb80ddac5337c), [Original model from OpenAI](https://huggingface.co/openai/whisper-large-v3) |
| OpenAI Whisper large-v3-turbo, Q5_K_M | MIT | [GGUF](https://huggingface.co/handy-computer/whisper-large-v3-turbo-gguf/tree/18ada752005f5fddef499256f9a458d0b37a203a), [Original model from OpenAI](https://huggingface.co/openai/whisper-large-v3-turbo) |
| OpenAI Whisper small, Q8_0 | Apache-2.0 | [GGUF](https://huggingface.co/handy-computer/whisper-small-gguf/tree/4afdc7942ecf1997f359deae48a63506b062eac4), [Original model from OpenAI](https://huggingface.co/openai/whisper-small) |
| Moondream Parakeet Ultra, Q8_0 | CC BY 4.0 | [GGUF](https://huggingface.co/handy-computer/parakeet-ultra-gguf/tree/39eeb55181f0d354fd934f06e92fd8d5037fed8e), [Original model from Moondream](https://huggingface.co/moondream/parakeet-ultra), [NVIDIA Parakeet-TDT 0.6B v3](https://huggingface.co/nvidia/parakeet-tdt-0.6b-v3), [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/) |
| GigaAM v3 E2E RNNT, Q8_0 | MIT | [GGUF](https://huggingface.co/handy-computer/gigaam-v3-e2e-rnnt-gguf/tree/f719d70812344f4d0fb8c11c0887b190501a7465), [Original model from AI Sage](https://huggingface.co/ai-sage/GigaAM-v3) |
| GigaAM v4 E2E RNNT, Q8_0 | MIT | [GGUF](https://huggingface.co/handy-computer/gigaam-v4-e2e-rnnt-gguf/tree/442d9ac7b0e71f6db48ad8021600a51bf48509c8), [Original model from AI Sage](https://huggingface.co/ai-sage/GigaAM-v4) |
| Cohere Transcribe 2 Nano, Q8_0 | Apache-2.0 | [GGUF](https://huggingface.co/handy-computer/cohere-transcribe-2.0-nano-gguf/tree/e964315c3683c5c767418452ccce0819f455ac11) |

Reference speech measurements from [Handy Computer Models 0.5.0](https://github.com/handy-computer/models/tree/13e860924a8283d497e7aa472591f594bfcf777a) (MIT). The [model catalog and ranking policy](https://github.com/pingdotgg/t3code/tree/v0.1.18) from T3 Code were adapted to the local model list and reference hardware.

~~~
MIT License

Copyright (c) 2026 T3 Tools Inc.

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
~~~
