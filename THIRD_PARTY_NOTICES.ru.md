# Resona · Rust / GPUI

## Приложение

Зависимости Rust, их версии, источники, авторы и тексты лицензий перечислены в [RUST-NOTICES.txt](RUST-NOTICES.txt). GPUI 0.3.0 включает изменения Resona в отрисовке и компоновке интерфейса.

Стандартная библиотека Rust · [Apache 2.0](assets/licenses/rust-stdlib/Apache-2.0.txt), [MIT](assets/licenses/rust-stdlib/MIT.txt), [авторство](assets/licenses/rust-stdlib/COPYRIGHT-library.html).

Шрифт [Onest](rust/desktop/fonts/OFL.txt) распространяется по SIL OFL 1.1. Значки [Lucide и Feather](rust/desktop/art/Lucide-LICENSE) распространяются по ISC и MIT.

## Распознавание

[transcribe.cpp 0.6.0](https://github.com/handy-computer/transcribe.cpp/releases/tag/v0.6.0) · [MIT](assets/licenses/transcribe.cpp-MIT.txt), [ggml](assets/licenses/ggml-LICENSE.txt), [miniz](assets/licenses/miniz-LICENSE.txt).

Отдельная программа `resona-tinyasr` использует [tinyasr 0.1.0](https://crates.io/crates/tinyasr/0.1.0) по лицензии GPL-3.0-or-later. Текст лицензии и источники зависимостей приведены в [RUST-NOTICES.txt](RUST-NOTICES.txt). В исходниках соответствующей версии Resona код программы находится в `rust/crates/tinyasr`, инструкции по сборке — в BUILD.ru.md, версии зависимостей — в `rust/Cargo.lock`.

В [пакет Telegram TinyASR](https://huggingface.co/TelegramMessenger/TinyASR/tree/7a22af6ecb5b28aab96afb92be6b528b079a4d7d/models) входят модель для английского, русского и украинского языков и TinyLID ([GPL-3.0-or-later](https://github.com/dkaraush/tinyasr#license)), а также [Silero VAD](https://github.com/snakers4/silero-vad) ([MIT](assets/silero/LICENSE)). Исходные файлы gzip загружаются по выбору пользователя и хранятся вместе.

Два встроенных примера для проверки TinyASR взяты из тестовой выборки [Google FLEURS](https://huggingface.co/datasets/google/fleurs). Файлы `ru_ru/15430310936563381460.wav` и `en_us/10969774925516121312.wav` с предложением 1908 преобразованы в моно FLAC, 16 бит, 16 кГц. Alexis Conneau и соавторы, [FLEURS, Few-shot Learning Evaluation of Universal Representations of Speech](https://arxiv.org/abs/2205.12446), 2022. [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/).

## FFmpeg

Resona использует FFmpeg как отдельный исполняемый файл для импорта аудио и видео. В выпуски для macOS arm64 и Windows x64 включается FFmpeg 8.1.2 из релиза [mt-mograph/ffmpeg-lgpl 8.1.2](https://github.com/mt-mograph/ffmpeg-lgpl/releases/tag/8.1.2). Версия и параметры конфигурации сверены с упаковываемыми бинарниками. Mac сообщает `LGPL-2.1-or-later` в выводе `ffmpeg -L`. Windows содержит версию FFmpeg 8.1.2 и параметры своей сборки в бинарнике. Обе платформы используют конфигурацию без `--enable-gpl`, `--enable-nonfree` и `--enable-version3`.

| Платформа | Архив бинарника | SHA-256 распакованного файла |
| --- | --- | --- |
| macOS arm64 | [ffmpeg-darwin-arm64.gz](https://github.com/mt-mograph/ffmpeg-lgpl/releases/download/8.1.2/ffmpeg-darwin-arm64.gz) | `6213cab45ea996b2ffbdfde43c6976d00301f16cc5c15ddaf726f3f32b49c8b6` |
| Windows x64 | [ffmpeg-win32-x64.gz](https://github.com/mt-mograph/ffmpeg-lgpl/releases/download/8.1.2/ffmpeg-win32-x64.gz) | `bcae5acc89127af78a14714a2c18027e9d3315de6770d0a9dfe9b5fad40b703d` |

Исходный архив `ffmpeg-8.1.2.tar.xz` доступен по ссылкам ниже. SHA-256 архива — `464beb5e7bf0c311e68b45ae2f04e9cc2af88851abb4082231742a74d97b524c`. Его копии и параметры сборки доступны у разработчиков FFmpeg и сборщика бинарников. [Исходники FFmpeg 8.1.2](https://ffmpeg.org/releases/ffmpeg-8.1.2.tar.xz) · [Исходный архив сборщика](https://github.com/mt-mograph/ffmpeg-lgpl/releases/download/8.1.2/ffmpeg-8.1.2.tar.xz) · [Конфигурация сборки](https://github.com/mt-mograph/ffmpeg-lgpl/blob/8.1.2/.github/workflows/build.yml) · [Лицензия FFmpeg](assets/licenses/FFmpeg-LICENSE.md) · [Текст GNU LGPL 2.1](assets/licenses/FFmpeg-COPYING.LGPLv2.1)

Сборка включает поддержку zlib. macOS использует системные VideoToolbox и AudioToolbox, а Windows собран для MinGW x64. Рядом с Windows FFmpeg поставляется `zlib1.dll` из пакета [MSYS2 zlib 1.4-3](https://packages.msys2.org/packages/mingw-w64-x86_64-zlib). SHA-256 исходного бинарного пакета `mingw-w64-x86_64-zlib-1.4-3-any.pkg.tar.zst` — `5b9d8501886814d21a621635c28855737218c21dac97701a71b66e4ae8cd5e7e`. [Исходники пакета](https://mirror.msys2.org/mingw/sources/mingw-w64-zlib-1.4-3.src.tar.zst) · [Лицензия zlib](assets/licenses/zlib-LICENSE.txt)

## Модели речи

[Silero VAD v6.2 F32](https://huggingface.co/handy-computer/silero-vad-v6.2-gguf/tree/97bbd75179f535e4708bccdf61e9278b8b60dfc7) загружается по выбору пользователя. Модель создана Silero Team и распространяется по MIT. Handy Computer конвертировал исходную модель `snakers4/silero-vad` на коммите `5cd7945` в GGUF для transcribe.cpp. Конвертация перепаковывает веса и меняет имена и расположение тензоров. Веса при этом не переобучались. [Silero VAD](https://github.com/snakers4/silero-vad/tree/5cd7945) · [Лицензия](assets/silero/LICENSE) · [Сведения о конвертации](assets/silero/NOTICE)

Следующие модели загружаются отдельно из Hugging Face. Файлы GGUF подготовлены Handy Computer для transcribe.cpp. Версии, размеры и SHA-256 зафиксированы в каталоге моделей.

| Модель | Лицензия по карточке GGUF | Файл и исходная модель |
| --- | --- | --- |
| NVIDIA Streaming Sortformer 4spk v2.1, Q8_0 | NVIDIA Open Model License | [GGUF](https://huggingface.co/handy-computer/diar_streaming_sortformer_4spk-v2.1-gguf/tree/60ebab3ef7cae9869be0abcde13360347e96ba03), [исходная модель NVIDIA](https://huggingface.co/nvidia/diar_streaming_sortformer_4spk-v2.1), [лицензия](assets/licenses/models/diar_streaming_sortformer_4spk-v2.1-gguf/LICENSE), [атрибуция](assets/licenses/models/diar_streaming_sortformer_4spk-v2.1-gguf/NOTICE) |
| OpenAI Whisper large-v3, Q8_0 | Apache-2.0 | [GGUF](https://huggingface.co/handy-computer/whisper-large-v3-gguf/tree/e3e29bee6389c7da4a141406f07bb80ddac5337c), [исходная модель OpenAI](https://huggingface.co/openai/whisper-large-v3) |
| OpenAI Whisper large-v3-turbo, Q5_K_M | MIT | [GGUF](https://huggingface.co/handy-computer/whisper-large-v3-turbo-gguf/tree/18ada752005f5fddef499256f9a458d0b37a203a), [исходная модель OpenAI](https://huggingface.co/openai/whisper-large-v3-turbo) |
| OpenAI Whisper small, Q8_0 | Apache-2.0 | [GGUF](https://huggingface.co/handy-computer/whisper-small-gguf/tree/4afdc7942ecf1997f359deae48a63506b062eac4), [исходная модель OpenAI](https://huggingface.co/openai/whisper-small) |
| Moondream Parakeet Ultra, Q8_0 | CC BY 4.0 | [GGUF](https://huggingface.co/handy-computer/parakeet-ultra-gguf/tree/39eeb55181f0d354fd934f06e92fd8d5037fed8e), [исходная модель Moondream](https://huggingface.co/moondream/parakeet-ultra), [NVIDIA Parakeet-TDT 0.6B v3](https://huggingface.co/nvidia/parakeet-tdt-0.6b-v3), [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/) |
| GigaAM v3 E2E RNNT, Q8_0 | MIT | [GGUF](https://huggingface.co/handy-computer/gigaam-v3-e2e-rnnt-gguf/tree/f719d70812344f4d0fb8c11c0887b190501a7465), [исходная модель AI Sage](https://huggingface.co/ai-sage/GigaAM-v3) |
| GigaAM v4 E2E RNNT, Q8_0 | MIT | [GGUF](https://huggingface.co/handy-computer/gigaam-v4-e2e-rnnt-gguf/tree/442d9ac7b0e71f6db48ad8021600a51bf48509c8), [исходная модель AI Sage](https://huggingface.co/ai-sage/GigaAM-v4) |
| Cohere Transcribe 2 Nano, Q8_0 | Apache-2.0 | [GGUF](https://huggingface.co/handy-computer/cohere-transcribe-2.0-nano-gguf/tree/e964315c3683c5c767418452ccce0819f455ac11) |

Эталонные замеры взяты из [Handy Computer Models 0.5.0](https://github.com/handy-computer/models/tree/13e860924a8283d497e7aa472591f594bfcf777a) (MIT). [Каталог моделей и правила рекомендаций](https://github.com/pingdotgg/t3code/tree/v0.1.18) T3 Code адаптированы к локальным моделям и эталонному оборудованию.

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
