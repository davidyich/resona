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

Первая сборка загружает зависимости Rust и подходящий двоичный файл FFmpeg 8.1.2 с проверкой SHA-256. После изменений в нативном коде заново выполните `npm run native`. Для получения пакета своей платформы запустите `npm run dist`. Результат появится в `release`. Ручная сборка также доступна в GitHub Actions через **Desktop → Run workflow**.

Для проверки распознавания в GitHub Actions включите опцию **Check local ASR in the packaged app**. Resona откроет временную библиотеку и загрузит около 2,8 ГБ моделей. Проверка запускает GigaAM v4, Parakeet Ultra и Sortformer на синтетической речи, затем импортирует две фразы с паузой и проверяет текст и таймкоды Whisper Large v3. После завершения временная библиотека удаляется. Для проверки своего микрофона и системного звука используйте «Настройки → Клавиши и доступ» на компьютере, где будете записывать встречи.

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
