# Сборка Resona

[English](BUILD.md) · [Подпись пакетов](docs/signing.ru.md)

Понадобятся Node.js 24 или новее, npm и Rust stable. На Mac установите Xcode Command Line Tools. На Windows нужны Visual Studio Build Tools с компонентами C++ и Windows SDK 10.0.22621 или новее. Запускайте команды в **x64 Native Tools Command Prompt for VS**. Клонируйте публичный репозиторий.

```sh
git clone https://github.com/davidyich/resona.git
cd resona
npm ci
npm run check
npm run build
npm test
npm start
```

Первая сборка загружает зависимости Rust и подходящий двоичный файл FFmpeg 8.1.2 с проверкой SHA-256. Для Windows дополнительно загружается зафиксированный пакет MSYS2 zlib; `zlib1.dll` размещается рядом с FFmpeg и включается в оба варианта Windows-пакетов. После изменений в нативном коде заново выполните `npm run native`. Для получения пакета своей платформы запустите `npm run dist`. Результат появится в `release`. Ручная сборка также доступна в GitHub Actions через **Desktop → Run workflow**.

Для проверки распознавания в GitHub Actions включите опцию **Check local ASR in the packaged app**. Resona откроет временную библиотеку и загрузит около 2,8 ГБ моделей. Проверка запускает GigaAM v4, Parakeet Ultra и Sortformer на синтетической речи, затем импортирует две фразы с паузой и проверяет текст и таймкоды Whisper Large v3. После завершения временная библиотека удаляется. Для проверки своего микрофона и системного звука используйте «Настройки → Система» на компьютере, где будете записывать встречи.

## Тестовые сборки и скорость диктовки

`npm start` и предварительные версии вроде `0.1.22-beta.1` запускаются как **Resona Test**. Чтобы упаковать тестовую копию с обычным номером версии, задайте `RESONA_TEST_BUILD=1`. На Windows выполните `set RESONA_TEST_BUILD=1` в командной строке сборки перед `npm run pack` или `npm run dist`. На Mac выполните `RESONA_TEST_BUILD=1 npm run pack`. Результат появится в `release/test.noindex`. Для скриптов DMG и переносного ZIP задайте ту же переменную. Тестовое приложение отмечено синим значком, в том числе в трее. У него отдельные профиль, библиотека и папка моделей. Когда запущены обе версии, основная Resona управляет горячими клавишами. После выхода из неё клавиши автоматически переходят к Resona Test.

Для сборки с отдельным номером задайте `RESONA_TEST_VERSION=0.1.22-beta.1` в окружении для всех шагов, от `npm run build` до упаковки. Resona Test получит этот номер и описание из `releases/v0.1.22-beta.1.md`. Версия в `package.json` останется прежней.

После `npm run build` установите GigaAM v4 и Silero в обычной версии или укажите папку с обоими файлами в `RESONA_MODELS`. Запустите одну и ту же синтетическую русскую фразу на обоих компьютерах.

```sh
npm run benchmark:dictation -- 120
npm run benchmark:dictation -- 120 --auto
npm run benchmark:dictation -- 3 --compare
npm run benchmark:dictation -- 3 --compare --auto
node --expose-gc scripts/benchmark-dictation.mjs 500 --idle
```

В Windows диктовка GigaAM v4 использует CPU, чтобы избежать задержки запуска GPU. Встречи используют Vulkan, а при установленном пакете поддержки — CUDA. Разделение говорящих тоже использует доступное Vulkan-устройство с переходом на CPU при ошибке. Параметр `--auto` включает автоматический выбор устройства, `--cpu` принудительно выбирает CPU для распознавания. Для `--compare` дополнительно нужна Whisper Large v3. Этот режим измеряет расшифровку одной и той же короткой встречи. Режим `--meeting --minutes=5 --require-backend=vulkan` проверяет более длинную синтетическую встречу и отклоняет другой backend распознавания; при установленной CUDA задайте `RESONA_GIGAAM_BACKEND=vulkan`. Для сравнения разделения говорящих на CPU задайте `RESONA_DIARIZATION_BACKEND=cpu`. Ручная проверка **Windows speech benchmark** использует временную машину Windows без ключей приложения.

Сравните фактический вычислительный модуль, число процессов, загрузку модели, поиск пауз, распознавание и время от постановки сохранённого звука в очередь до передачи текста на вставку. Первый запуск выводится отдельно от медианы и 95-го процентиля. Проверка использует временную библиотеку без ключей API. Остановка микрофона, правка с ИИ и ввод текста в целевое приложение не входят в замер. Последняя команда также показывает расход памяти и дожидается завершения процесса после минуты простоя.

## Переносной архив Windows с Mac

Сборка переносного ZIP для Windows с Mac использует `scripts/windows-portable.mjs`. Сначала выполните `npm run build` и кросс-сборку [Rust](native/audio/README.ru.md) и [захвата](native/capture/README.ru.md). Положите исполняемые файлы Windows в `native/bin/win`. Используйте LLVM MinGW для обоих помощников.

```sh
x86_64-w64-mingw32-clang++ -std=c++17 -O2 -static native/keys/Keys.cpp -o native/bin/win/keys.exe -luser32 -lcrypt32
node scripts/ffmpeg.mjs win32-x64
mkdir -p .artifacts/win
cp package.json package-lock.json .artifacts/win/
(cd .artifacts/win && npm ci --os=win32 --cpu=x64 --omit=dev --ignore-scripts)
curl -fL https://github.com/electron/electron/releases/download/v45.7.0/electron-v45.7.0-win32-x64.zip -o .artifacts/win/electron.zip
node scripts/windows-portable.mjs
node scripts/ffmpeg.mjs source
```

На macOS `npm run pack` использует один путь `release/mac.noindex/mac-arm64/Resona.app`, чтобы распакованные сборки не попадали в Spotlight. Команда `node scripts/mac-dmg.mjs` создаёт образ в `release`. Чтобы разрешения конфиденциальности сохранялись между обновлениями, подписывайте каждую сборку одним идентификатором: [Developer ID](docs/signing.ru.md) с нотарификацией или самоподписанный сертификат, который используется автоматически, если идентификатор `Resona Local Signing` есть в связке ключей. Самоподписанные сборки не нотарифицируются и по-прежнему устанавливаются вручную. Для работы без сертификата выпуска запустите `npm run pack` или явно задайте `RESONA_SIGN_MAC_LOCAL=0` для тестового ZIP или DMG. Для [сборки выпуска](docs/local-signing.ru.md) в GitHub Actions нужны оба секрета подписи macOS.

Для выпуска приложите архив исходников FFmpeg, полученный последней командой, и сохраните [сведения о сторонних компонентах](THIRD_PARTY_NOTICES.md).
