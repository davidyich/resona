# Подпись сборок

[English](signing.md) · **Русский**

Команды `npm run pack` и `npm run dist` загружают `scripts/sign-config.cjs`. На macOS автоматический переход на ad hoc возможен только для распакованной сборки разработчика. По умолчанию упаковка ZIP и DMG требует одного сертификата для Resona и всех вспомогательных программ. Windows собирается без подписи, пока подпись для платформы не включена явно. Также можно включить имеющийся сертификат Developer ID Application. Самоподписанный сертификат сохраняет разрешения конфиденциальности между обновлениями. Подпись ad hoc идентифицирует одну сборку. После обновления macOS может отклонить прежнее разрешение даже при том же bundle ID. Подробнее в [Apple TN3127](https://developer.apple.com/documentation/technotes/tn3127-inside-code-signing-requirements).

Сертификаты, закрытые ключи, PFX/P12, пароли и Apple API keys передаются через защищённые переменные окружения и файлы вне репозитория. В примерах ниже используются имена-заглушки, а расположение сертификатов передаётся извне; реальные секреты не нужно вставлять в команды, файлы проекта или логи. Настройка не выпускает сертификаты и не изменяет Keychain. Проверка конфига работает без сети. Сборка с Developer ID обращается к timestamp-сервисам, а включённая notarization — к Apple. Самоподписанный вариант отключает timestamp.

## macOS: имеющийся Developer ID Application

Сборку выполняйте на macOS. Нужен действующий `Developer ID Application` с доступным закрытым ключом. Имя можно проверить локально:

```sh
security find-identity -v -p codesigning
```

Если сертификат уже установлен в доступный Keychain, задайте `CSC_NAME` как имя владельца вместе с Team ID **без** префикса `Developer ID Application:`. Например, для `Developer ID Application: Example Company (ABCDE12345)` используйте `Example Company (ABCDE12345)`. Keychain должен быть разблокирован в окружении сборки.

```sh
export CSC_NAME='Example Company (ABCDE12345)'
export RESONA_SIGN_MAC=1
npm run build
npx electron-builder --config scripts/sign-config.cjs --mac zip --arm64 --publish never
```

Для уже имеющегося экспортированного P12 дополнительно передайте `CSC_LINK` с абсолютным путём к файлу и `CSC_KEY_PASSWORD` через менеджер секретов. `CSC_NAME` остаётся обязательным для однозначного выбора сертификата. `electron-builder` импортирует P12 во временный Keychain и использует свой штатный cleanup.

```sh
# CSC_LINK and CSC_KEY_PASSWORD are injected by the secret manager.
```

Overlay включает `distribution`, hardened runtime, существующие entitlements из `assets/entitlements.plist`, подпись вложенных native-бинарников и `forceCodeSigning`. При недоступном сертификате сборка завершится ошибкой. Локальный ad-hoc hook пропускается, окончательную подпись пакета выполняет `electron-builder`.

## macOS: самоподписанный сертификат для стабильных разрешений

Короткая инструкция по эксплуатации: [Локальная подпись macOS](local-signing.ru.md).

Если нет сертификата Developer ID Application, подписывайте каждую сборку одним самоподписанным сертификатом Code Signing. macOS связывает разрешения конфиденциальности (запись экрана и системного звука, микрофон, универсальный доступ) с designated requirement приложения. Подпись ad hoc фиксирует в requirement cdhash сборки, а он меняется при каждом выпуске. Requirement с сертификатом содержит вместо этого отпечаток сертификата, поэтому он остаётся прежним, пока используются тот же сертификат и закрытый ключ. После того как пользователи один раз выдадут разрешения первой сборке с такой подписью, дальнейшие обновления их сохранят. Доверие Gatekeeper это не включает и нативное обновление не разрешает: приложение остаётся без нотарификации, а обновление — ручным.

Создайте сертификат один раз в «Связке ключей»: **Ассистент сертификата → Создать сертификат…**, имя `Resona Local Signing`, тип идентификатора **Self Signed Root**, тип сертификата **Code Signing**, срок действия, например 3650 дней. Экспортируйте сертификат с закрытым ключом в защищённый паролем `.p12` и храните его вне репозитория. Не пересоздавайте сертификат и не заводите идентификатор с другим именем для следующих выпусков. Пользователям устанавливать сертификат не нужно.

Импортируйте `.p12` в Keychain сборки. Для локальной сборки достаточно связки ключей для входа. Настройки доверия для этого способа не нужны: hook подписи вызывает `codesign`, который может подписать закрытым ключом и с недоверенным сертификатом. Проверьте, что идентификатор есть в списке; пометка `(CSSMERR_TP_NOT_TRUSTED)` ожидаема:

```sh
security find-identity -p codesigning ~/Library/Keychains/login.keychain-db
```

Имя идентификатора по умолчанию — `Resona Local Signing`; при необходимости переопределите его через `CSC_NAME`. На macOS `npm run pack` и `npm run dist` используют этот идентификатор автоматически, если он есть в связке ключей по умолчанию или в `CSC_KEYCHAIN`. Задайте `RESONA_SIGN_MAC_LOCAL=1`, чтобы требовать его, или `RESONA_SIGN_MAC_LOCAL=0`, чтобы сохранить сборку ad hoc. Hook `afterPack` подписывает приложение и вложенный код через `@electron/osx-sign`, отключает timestamp, поскольку сертификат выпущен не Apple, и не включает hardened runtime: проверка библиотек требует общего Team ID.

```sh
export RESONA_SIGN_MAC_LOCAL=1
# export CSC_NAME='Resona Local Signing' # необязательно
npm run build
npx electron-builder --config scripts/sign-config.cjs --mac zip --arm64 --publish never
node scripts/mac-dmg.mjs
```

`RESONA_SIGN_MAC_LOCAL=1` нельзя сочетать с `RESONA_SIGN_MAC=1` или `RESONA_NOTARIZE=1`. Не включайте notarization для самоподписанного идентификатора. Для сертификата в отдельной связке ключей задайте её путь в `CSC_KEYCHAIN`.

Для сборки macOS в Desktop нужны секреты репозитория `RESONA_SIGNING_P12` (`.p12` в base64) и `RESONA_SIGNING_P12_PASSWORD`. Если они заданы, workflow импортирует идентификатор во временную связку ключей и подписывает им сборку macOS. Храните `.p12` и пароль в секретах репозитория, а не в репозитории. Задать их из экспортированных файлов через GitHub CLI можно так:

```sh
base64 < resona-local-signing.p12 | gh secret set RESONA_SIGNING_P12
gh secret set RESONA_SIGNING_P12_PASSWORD < resona-local-signing.password
```

Если отсутствует хотя бы один секрет, сборка macOS остановится. Стандартный сертификат `Resona Local Signing` должен соответствовать публичному отпечатку в `scripts/local-signing.cjs`.

После перехода с ad hoc на самоподписанный идентификатор пользователям придётся один раз выдать разрешения заново: старые выдачи привязаны к прежнему requirement. Последующие обновления, подписанные тем же сертификатом, эти разрешения сохранят. Храните `.p12` и пароль в менеджере паролей; при их утере или замене разрешения придётся выдавать заново. Для самоподписанных сборок по-прежнему нужна ручная установка, описанная в разделе об обновлении по команде пользователя.

## Notarization

Notarization требует сертификата Developer ID Application; сборки с самоподписанным идентификатором нотарифицировать нельзя.

Добавьте `RESONA_NOTARIZE=1` к подписанной macOS-сборке и используйте **один** из имеющихся способов авторизации:

- `APPLE_KEYCHAIN_PROFILE`: уже сохранённый профиль `notarytool`; `APPLE_KEYCHAIN` — необязательный путь к содержащему его Keychain.
- `APPLE_API_KEY`: абсолютный путь к существующему `.p8`; также `APPLE_API_KEY_ID` и `APPLE_API_ISSUER` для ключа App Store Connect команды.
- `APPLE_ID`, `APPLE_APP_SPECIFIC_PASSWORD`, `APPLE_TEAM_ID`: существующая учётная запись и app-specific password.

Не оставляйте переменные от других способов авторизации: установленный `electron-builder` сначала выбирает Apple ID, затем API key, затем Keychain profile. Неполный набор останавливает загрузку конфига.

Пример с уже сохранённым профилем:

```sh
export RESONA_SIGN_MAC=1
export RESONA_NOTARIZE=1
export CSC_NAME='Example Company (ABCDE12345)'
export APPLE_KEYCHAIN_PROFILE='resona-notary'
npm run build
npx electron-builder --config scripts/sign-config.cjs --mac zip --arm64 --publish never
```

`electron-builder` отправляет подписанное приложение в Apple, ожидает результат и прикрепляет ticket к `.app` перед упаковкой. `RESONA_NOTARIZE=0` или отсутствие флага оставляет notarization выключенной. Если впоследствии используется `scripts/mac-dmg.mjs`, он копирует готовое `.app` с ticket; отдельная notarization самого DMG этим конфигом не выполняется.

Проверка результата:

```sh
codesign --verify --deep --strict release/mac.noindex/mac-arm64/Resona.app
codesign --display --verbose=4 release/mac.noindex/mac-arm64/Resona.app
xcrun stapler validate release/mac.noindex/mac-arm64/Resona.app
spctl --assess --type execute --verbose=4 release/mac.noindex/mac-arm64/Resona.app
```

`stapler` и Gatekeeper-проверка относятся к notarized-сборке. Проверки подписи не доказывают работу приложения на другом компьютере.

## Обновление macOS по команде пользователя

Кнопка **Обновить и перезапустить** доступна после загрузки при действительной подписи Developer ID, оценке Gatekeeper **Notarized Developer ID**, идентификаторе `run.devos.resona`, совпадении версии приложения с запущенной и возможности записи в пакет и его папку. Для ad hoc и самоподписанных сборок, неподписанных пакетов Windows, переименованных приложений, символьных ссылок и установки с правами администратора используется ручной способ. Первую версию с Developer ID поверх ad hoc или самоподписанной сборки также устанавливают вручную.

Перед открытием DMG приложение повторно проверяет идентификатор файла GitHub, имя, размер и SHA-256. После нажатия кнопки Resona подключает образ только для чтения без Finder, проверяет подпись приложения целиком, оценку Gatekeeper, точную версию, Team ID и соответствие требованиям подписи установленной копии. Пакеты другого издателя или неожиданной версии отклоняются.

Из проверенного приложения `ditto` собирает временный ZIP. Resona сохраняет карантин загрузки, отключает образ и записывает локальный JSON с размером архива и SHA-256. Оба файла доступны через `file://`, сетевой порт не открывается. Встроенный `autoUpdater` Electron на базе Squirrel.Mac проверяет и подготавливает приложение. После завершения фоновой работы и разблокировки закрытия окон Resona вызывает `quitAndInstall()`. Заменой и восстановлением управляет Squirrel. Resona не меняет права приложения. См. [обновления Electron](https://www.electronjs.org/docs/latest/tutorial/updates) и [autoUpdater](https://www.electronjs.org/docs/latest/api/auto-updater).

Перед установкой завершите запись, диктовку, импорт, обработку, загрузку моделей, изменение шифрования, очистку и синхронизацию. Во время подготовки новые операции, включая горячие клавиши, фоновый обмен и создание выжимок, приостанавливаются. Сохраните открытые изменения, так как черновики интерфейса могут потеряться. Записи, настройки, учётные данные и модели находятся вне пакета приложения. Таймер и запуск программы не начинают установку. Squirrel подготавливает её после явного нажатия и может применить пакет при следующем обычном выходе.

Если не пройдены проверки подписи, версии или доступа либо не удаётся подключить образ или подготовить пакет, Resona оставляет загрузку и предлагает ручную установку. Программа сохраняет карантин, проверки Gatekeeper и прав, не запрашивает повышение привилегий и не заменяет приложение собственным скриптом. На Windows открывается обычный установщик или переносной архив.

Текущие пакеты macOS с локальной подписью и Windows без подписи не подходят для проверки доверенной установки. Изолированные тесты проверяют отказ при неверной версии и подписи, ручной режим, параметры подключения образа, очистку, размер и хеш ZIP, ошибки и порядок завершения процессов с имитацией нативного обновления. Для сквозного теста установки и отката нужны две нотарифицированные сборки одного издателя в отдельной среде.

## Windows: имеющийся PFX

Короткая инструкция и варианты сертификатов: [Подпись для Windows](windows-signing.ru.md). Самоподписанный сертификат даёт то же предупреждение SmartScreen, что и неподписанная сборка; для выпусков нужен доверенный публичный сертификат.

Используйте окружение Windows с доступным PFX с закрытым ключом. Передайте `WIN_CSC_LINK` и `WIN_CSC_KEY_PASSWORD` через защищённое окружение, затем включите overlay:

```powershell
$env:RESONA_SIGN_WIN = '1'
# WIN_CSC_LINK and WIN_CSC_KEY_PASSWORD are injected by the secret manager.
npm run build
npx electron-builder --config scripts/sign-config.cjs --win nsis --x64 --publish never
```

Пустой пароль допустим только при явном `WIN_CSC_KEY_PASSWORD=''` для незащищённого PFX. Конфиг включает SHA-256, подпись исполняемых файлов, дополнительных `.dll`/`.node` и установщика NSIS. Используется стандартный timestamp-сервер установленного `electron-builder`; ошибку подписи нельзя заменить unsigned-результатом благодаря `forceCodeSigning`. После сборки проверьте основной EXE и установщик:

```powershell
Get-AuthenticodeSignature 'release\win-unpacked\Resona.exe' | Format-List Status,StatusMessage,SignerCertificate
Get-ChildItem release -Filter '*Setup*.exe' | Get-AuthenticodeSignature | Format-List Path,Status,SignerCertificate
```

## Локальная проверка конфигов без подписи

Следующая команда читает и проверяет схему установленного `electron-builder`; она не запускает сборку, подпись, импорт сертификатов или сетевые запросы:

```sh
node <<'JS'
const { getConfig, validateConfiguration } = require('app-builder-lib/out/util/config/config')
const { DebugLogger } = require('builder-util')
;(async () => {
  for (const file of ['electron-builder.yml', 'scripts/sign-config.cjs']) {
    const config = await getConfig(process.cwd(), file)
    await validateConfiguration(config, new DebugLogger(false))
    console.log(file + ': valid')
  }
})().catch(error => { console.error(error.message); process.exitCode = 1 })
JS
```

Для проверки подписанного варианта задайте флаги и имена переменных перед этой командой. Схема проверяет структуру конфига; наличие закрытого ключа, доверие к цепочке сертификата и авторизацию Apple подтверждает только реальная сборка с предоставленными credentials.
