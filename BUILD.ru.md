# Сборка Resona 0.3.8

[English](BUILD.md) · [Установка](INSTALL.ru.md) · [Изменения](releases/v0.3.8.md#русский)

Используйте тег `rust-v0.3.8`, Rust 1.100.1 или новее, Node.js 24 или новее, npm и Git. Запускайте команды из корня репозитория. Node подготавливает вспомогательные программы, значки и закреплённые версии речевых библиотек. Готовое приложение работает без Node и Electron.

На обеих платформах Stable использует [сервис обновлений](update-service/README.md) по адресу `https://devos.run/resona`. Чтобы сменить базовый адрес, задайте `RESONA_UPDATE_ORIGIN` при сборке. Сборка Windows в GitHub Actions читает одноимённую переменную репозитория. При пустом значении сохраняется адрес по умолчанию. Клиент добавляет к нему `/v1/latest`. Для прямой проверки через GitHub задайте `RESONA_DISABLE_UPDATE_STATS=1` перед запуском.

## macOS на Apple Silicon

Установите Xcode с инструментами командной строки. Откройте терминал в режиме arm64.

```sh
npm ci --ignore-scripts
npm run native
cargo test --manifest-path rust/Cargo.toml --locked --workspace --features gpui_platform/runtime_shaders
cargo test --manifest-path rust/crates/audio/Cargo.toml --locked
node rust/tools/package-mac.mjs Stable
```

Последняя команда выведет путь к Resona.app с подписью ad hoc. В опубликованную сборку встроены исходники шейдеров Metal. Приложение подписано сертификатом Resona и не проходило нотарификацию Apple.

## Windows x64

Установите Visual Studio Build Tools с C++, Windows SDK 10.0.22621 или новее, PowerShell 7 и NSIS. Запустите PowerShell 7 из x64 Native Tools Command Prompt для Visual Studio.

```powershell
npm ci --ignore-scripts
npm run native
./rust/tools/stage.ps1 -Channel Stable
./rust/tools/package.ps1 -Channel Stable -Verify
```

В папке сборки появятся установщик, ZIP и контрольные суммы. Сценарий проверяет установку и запуск распакованного клиента на временном рабочем столе. Ручная сборка Desktop на GitHub выполняет те же шаги.

## Локальная разработка

Для локальной диктовки поместите `resona-tinyasr` рядом с исполняемым файлом Resona. Выполните `cargo build --manifest-path rust/Cargo.toml --locked -p resona-tinyasr` с тем же профилем сборки, что и у приложения. Оба сценария упаковки уже включают этот шаг. Веса модели загружаются отдельно в настройках голоса.

Оба сценария сборки пакетов применяют патчи к локальным копиям GPUI и включают профиль установленного приложения. При тестировании задайте для приложения и CLI переменную `RESONA_PROFILE` с абсолютным путём к пустой временной папке. Обычная сборка Cargo по умолчанию использует отдельный профиль. Храните все файлы пакета вместе. См. [сторонние компоненты](THIRD_PARTY_NOTICES.ru.md) и [лицензии Rust](RUST-NOTICES.txt).

[Исходники и инструкция по сборке версии на Electron](https://github.com/davidyich/resona/blob/v0.2.5/BUILD.ru.md) доступны по прежнему тегу.
