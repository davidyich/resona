# Resona · Rust / GPUI

## Приложение

Зависимости Rust, их версии, источники, авторы и тексты лицензий перечислены в [RUST-NOTICES.txt](RUST-NOTICES.txt). GPUI 0.3.0 включает изменения Resona в отрисовке и компоновке интерфейса.

Стандартная библиотека Rust · [Apache 2.0](assets/licenses/rust-stdlib/Apache-2.0.txt), [MIT](assets/licenses/rust-stdlib/MIT.txt), [авторство](assets/licenses/rust-stdlib/COPYRIGHT-library.html).

Шрифт [Onest](rust/desktop/fonts/OFL.txt) распространяется по SIL OFL 1.1. Значки [Lucide и Feather](rust/desktop/art/Lucide-LICENSE) распространяются по ISC и MIT.

## Распознавание

[transcribe.cpp 0.6.0](https://github.com/handy-computer/transcribe.cpp/releases/tag/v0.6.0) · [MIT](assets/licenses/transcribe.cpp-MIT.txt), [ggml](assets/licenses/ggml-LICENSE.txt), [miniz](assets/licenses/miniz-LICENSE.txt).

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
