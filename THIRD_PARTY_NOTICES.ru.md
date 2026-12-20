# Компоненты сторонних разработчиков

[English](THIRD_PARTY_NOTICES.md)

Здесь указаны происхождение и лицензии компонентов, используемых Resona. Тексты лицензий приложены в [assets/licenses](assets/licenses). Лицензии движка Electron и его компонентов также поставляются в файлах `LICENSE` и `LICENSES.chromium.html` из дистрибутива Electron.

## FFmpeg

Resona использует FFmpeg как отдельный исполняемый файл для импорта аудио и видео. В выпуски для macOS arm64 и Windows x64 включается FFmpeg 8.1.2 из релиза [mt-mograph/ffmpeg-lgpl 8.1.2](https://github.com/mt-mograph/ffmpeg-lgpl/releases/tag/8.1.2). Версия и параметры конфигурации сверены с упаковываемыми бинарниками. Mac сообщает `LGPL-2.1-or-later` в выводе `ffmpeg -L`. Windows содержит версию FFmpeg 8.1.2 и параметры своей сборки в бинарнике. Обе платформы используют конфигурацию без `--enable-gpl`, `--enable-nonfree` и `--enable-version3`.

| Платформа | Архив бинарника | SHA-256 распакованного файла |
| --- | --- | --- |
| macOS arm64 | [ffmpeg-darwin-arm64.gz](https://github.com/mt-mograph/ffmpeg-lgpl/releases/download/8.1.2/ffmpeg-darwin-arm64.gz) | `6213cab45ea996b2ffbdfde43c6976d00301f16cc5c15ddaf726f3f32b49c8b6` |
| Windows x64 | [ffmpeg-win32-x64.gz](https://github.com/mt-mograph/ffmpeg-lgpl/releases/download/8.1.2/ffmpeg-win32-x64.gz) | `bcae5acc89127af78a14714a2c18027e9d3315de6770d0a9dfe9b5fad40b703d` |

Исходный архив `ffmpeg-8.1.2.tar.xz` прилагается к релизу Resona отдельным файлом. SHA-256 архива — `464beb5e7bf0c311e68b45ae2f04e9cc2af88851abb4082231742a74d97b524c`. Его копии и параметры сборки доступны у разработчиков FFmpeg и сборщика бинарников. [Исходники FFmpeg 8.1.2](https://ffmpeg.org/releases/ffmpeg-8.1.2.tar.xz) · [Исходный архив сборщика](https://github.com/mt-mograph/ffmpeg-lgpl/releases/download/8.1.2/ffmpeg-8.1.2.tar.xz) · [Конфигурация сборки](https://github.com/mt-mograph/ffmpeg-lgpl/blob/8.1.2/.github/workflows/build.yml) · [Лицензия FFmpeg](assets/licenses/FFmpeg-LICENSE.md) · [Текст GNU LGPL 2.1](assets/licenses/FFmpeg-COPYING.LGPLv2.1)

Сборка включает поддержку zlib. macOS использует системные VideoToolbox и AudioToolbox, а Windows собран для MinGW x64. Рядом с Windows FFmpeg поставляется `zlib1.dll` из пакета [MSYS2 zlib 1.4-3](https://packages.msys2.org/packages/mingw-w64-x86_64-zlib). SHA-256 исходного бинарного пакета `mingw-w64-x86_64-zlib-1.4-3-any.pkg.tar.zst` — `5b9d8501886814d21a621635c28855737218c21dac97701a71b66e4ae8cd5e7e`. [Исходники пакета](https://mirror.msys2.org/mingw/sources/mingw-w64-zlib-1.4-3.src.tar.zst) · [Лицензия zlib](assets/licenses/zlib-LICENSE.txt)

## Приложение и нативные библиотеки

| Компонент | Версия и лицензия | Источники |
| --- | --- | --- |
| Electron, включая Node.js и Chromium | Electron 45.7.0, MIT. Лицензии входящих компонентов опубликованы в дистрибутиве Electron. | [Релиз и исходники](https://github.com/electron/electron/releases/tag/v45.7.0), [текст MIT](assets/licenses/Electron-MIT.txt) |
| Koffi, включая платформенные пакеты `@koromix/koffi-darwin-arm64` и `@koromix/koffi-win32-x64` | 3.5.0, MIT | [Исходники](https://github.com/Koromix/koffi), [текст MIT](assets/licenses/Koffi-MIT.txt) |
| transcribe.cpp и обёртка `transcribe-cpp` | 0.6.0, MIT. Native пакеты `@transcribe-cpp/darwin-arm64-metal` и `@transcribe-cpp/win32-x64-cpu-vulkan` поставляют Metal/CPU и Vulkan/CPU соответственно. | [Релиз и исходники](https://github.com/handy-computer/transcribe.cpp/releases/tag/v0.6.0), [текст MIT](assets/licenses/transcribe.cpp-MIT.txt) |
| ggml и miniz | Поставляются в сборках transcribe.cpp 0.6.0. Лицензии взяты из этих платформенных пакетов. | [ggml в исходниках transcribe.cpp 0.6.0](https://github.com/handy-computer/transcribe.cpp/tree/v0.6.0/ggml), [лицензия ggml](assets/licenses/ggml-LICENSE.txt), [miniz в исходниках transcribe.cpp 0.6.0](https://github.com/handy-computer/transcribe.cpp/tree/v0.6.0/src/third_party/miniz), [лицензия miniz](assets/licenses/miniz-LICENSE.txt) |
| flacenc и Claxon | `flacenc` 0.5.1 и `claxon` 0.4.3, Apache-2.0. Эти Rust-библиотеки кодируют и декодируют FLAC внутри `resona_audio`. | [Исходники flacenc](https://docs.rs/crate/flacenc/0.5.1/source/), [исходники Claxon](https://docs.rs/crate/claxon/0.4.3/source/), [лицензии crates](assets/licenses/rust-crates) |
| Стандартная библиотека Rust | Rust 1.100.1 использовался для сборки нативной аудиобиблиотеки. Rust публикует тексты Apache-2.0, MIT и отдельные сведения о компонентах стандартной библиотеки. | [Исходники](https://github.com/rust-lang/rust/tree/1.100.1/library), [лицензии и авторство стандартной библиотеки](assets/licenses/rust-stdlib/COPYRIGHT-library.html) |
| React и React DOM | 19.3.1, MIT | [Исходники](https://github.com/facebook/react), [React MIT](assets/licenses/React-MIT.txt), [React DOM MIT](assets/licenses/ReactDOM-MIT.txt) |
| Markdown | react-markdown, unified, remark-parse, remark-stringify и remark-gfm, MIT | [Исходники remark](https://github.com/remarkjs/remark). Лицензии библиотек включены в `dist/ui/licenses.md` внутри приложения. |
| Визуальный редактор Markdown | ProseMirror и ProseMirror Tables, MIT | [Исходники ProseMirror](https://github.com/ProseMirror/prosemirror), [ProseMirror Tables](https://github.com/ProseMirror/prosemirror-tables). Лицензии редактора и зависимостей включены в `dist/ui/licenses.md`. |
| Граф объектов | d3-force 3.0.1 и зависимости D3, ISC | [Исходники d3-force](https://github.com/d3/d3-force). Лицензии включены в `dist/ui/licenses.md`. |
| Medeo Sans | Обычное и курсивное начертания, SIL Open Font License 1.1 | [Проект Medeo](https://github.com/DNFDEVS/medeo-font), [авторство и лицензия](assets/licenses/Medeo-OFL.txt) |
| Lucide React и Feather | Lucide React 0.562.0, ISC. Унаследованные части Feather Cole Bemis распространяются под MIT. | [Lucide](https://github.com/lucide-icons/lucide), [Feather](https://github.com/feathericons/feather), [тексты ISC и MIT](assets/licenses/Lucide-LICENSE.txt) |

Нативные библиотеки распознавания для Windows используют Microsoft Visual C++ v14 Runtime x64. Vulkan-загрузчик `vulkan-1.dll` поставляется в Windows-дистрибутиве Electron. [Microsoft Visual C++ v14 Redistributable](https://learn.microsoft.com/en-us/cpp/windows/latest-supported-vc-redist/)

Полные версии crates указаны в [Cargo.lock](native/audio/Cargo.lock). Исходный код инструментов захвата, работы с горячими клавишами и Rust ABI находится в [native/](native/). Захват использует системные ScreenCaptureKit, Core Audio и AVFoundation на macOS, WASAPI на Windows.

Приложение включает Medeo Sans по лицензии SIL OFL. Для системных подстановок, в том числе на Windows, используются установленные на устройстве шрифты. Значки приложения и трея генерируются из собственных векторных форм. Интерфейс Resona реализован самостоятельно. [Генератор значков](scripts/icons.mjs) · [Стили и шрифты](ui/base.css)

## Модели речи

[Silero VAD v6.2 F32](https://huggingface.co/handy-computer/silero-vad-v6.2-gguf/tree/97bbd75179f535e4708bccdf61e9278b8b60dfc7) загружается по выбору пользователя. Модель создана Silero Team и распространяется по MIT. Handy Computer конвертировал исходную модель `snakers4/silero-vad` на коммите `5cd7945` в GGUF для transcribe.cpp. Конвертация перепаковывает веса и меняет имена и расположение тензоров. Веса при этом не переобучались. [Silero VAD](https://github.com/snakers4/silero-vad/tree/5cd7945) · [Лицензия](assets/silero/LICENSE) · [Сведения о конвертации](assets/silero/NOTICE)

Следующие модели загружаются отдельно из Hugging Face. Файлы GGUF подготовлены Handy Computer для transcribe.cpp. Версии, размеры и SHA-256 зафиксированы в [каталоге моделей](speech/models.ts).

| Модель | Лицензия по карточке GGUF | Файл и исходная модель |
| --- | --- | --- |
| NVIDIA Streaming Sortformer 4spk v2.1, Q8_0 | NVIDIA Open Model License | [GGUF](https://huggingface.co/handy-computer/diar_streaming_sortformer_4spk-v2.1-gguf/tree/60ebab3ef7cae9869be0abcde13360347e96ba03), [исходная модель NVIDIA](https://huggingface.co/nvidia/diar_streaming_sortformer_4spk-v2.1), [лицензия и атрибуция](assets/licenses/models/diar_streaming_sortformer_4spk-v2.1-gguf) |
| OpenAI Whisper large-v3, Q8_0 | Apache-2.0 | [GGUF](https://huggingface.co/handy-computer/whisper-large-v3-gguf/tree/e3e29bee6389c7da4a141406f07bb80ddac5337c), [исходная модель OpenAI](https://huggingface.co/openai/whisper-large-v3) |
| OpenAI Whisper large-v3-turbo, Q5_K_M | MIT | [GGUF](https://huggingface.co/handy-computer/whisper-large-v3-turbo-gguf/tree/18ada752005f5fddef499256f9a458d0b37a203a), [исходная модель OpenAI](https://huggingface.co/openai/whisper-large-v3-turbo) |
| OpenAI Whisper small, Q8_0 | Apache-2.0 | [GGUF](https://huggingface.co/handy-computer/whisper-small-gguf/tree/4afdc7942ecf1997f359deae48a63506b062eac4), [исходная модель OpenAI](https://huggingface.co/openai/whisper-small) |
| Moondream Parakeet Ultra, Q8_0 | CC BY 4.0 | [GGUF](https://huggingface.co/handy-computer/parakeet-ultra-gguf/tree/39eeb55181f0d354fd934f06e92fd8d5037fed8e), [исходная модель Moondream](https://huggingface.co/moondream/parakeet-ultra), [NVIDIA Parakeet-TDT 0.6B v3](https://huggingface.co/nvidia/parakeet-tdt-0.6b-v3), [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/) |
| GigaAM v3 E2E RNNT, Q8_0 | MIT | [GGUF](https://huggingface.co/handy-computer/gigaam-v3-e2e-rnnt-gguf/tree/f719d70812344f4d0fb8c11c0887b190501a7465), [исходная модель AI Sage](https://huggingface.co/ai-sage/GigaAM-v3) |
| GigaAM v4 E2E RNNT, Q8_0 | MIT | [GGUF](https://huggingface.co/handy-computer/gigaam-v4-e2e-rnnt-gguf/tree/442d9ac7b0e71f6db48ad8021600a51bf48509c8), [исходная модель AI Sage](https://huggingface.co/ai-sage/GigaAM-v4) |

## Инструменты сборки и проверки

- **MIT** — [electron-builder](https://github.com/electron-userland/electron-builder), [Vite](https://github.com/vitejs/vite), [esbuild](https://github.com/evanw/esbuild), [tsx](https://github.com/privatenumber/tsx), [Prettier](https://github.com/prettier/prettier), [png-to-ico](https://github.com/steambap/png-to-ico), [resedit](https://github.com/jet2jet/resedit-js), [DefinitelyTyped](https://github.com/DefinitelyTyped/DefinitelyTyped).
- **Apache-2.0** — [TypeScript](https://github.com/microsoft/TypeScript), [Playwright](https://github.com/microsoft/playwright).
- **MPL-2.0** — [resvg-js](https://github.com/yisibl/resvg-js).
- **Windows x64, кросс-сборка** — LLVM MinGW 20261202 использован для `capture.exe`, `keys.exe` и сборки Rust DLL с целью `x86_64-pc-windows-gnullvm`. LLVM распространяется по Apache-2.0 с исключениями LLVM. Для mingw-w64 действуют лицензии соответствующих компонентов. [Релиз LLVM MinGW](https://github.com/mstorsjo/llvm-mingw/releases/tag/20261202) · [текст лицензии LLVM](assets/licenses/LLVM-MinGW-LICENSE.txt) · [лицензии mingw-w64](https://www.mingw-w64.org/about/license/).
- **Нативная сборка** — системные SDK и инструменты [Apple Xcode Command Line Tools](https://developer.apple.com/xcode/resources/) и [Microsoft Visual C++ Build Tools](https://visualstudio.microsoft.com/downloads/#build-tools-for-visual-studio). Rust устанавливается из официального [rustup](https://github.com/rust-lang/rustup), лицензированного по MIT или Apache-2.0.
