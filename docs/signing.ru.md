# Подпись сборок

[English](signing.md) · **Русский**

Обычные `npm run pack` и `npm run dist` по-прежнему создают macOS-приложение с локальной ad-hoc подписью и Windows-приложение без подписи. Наличие сертификата в Keychain или переменных `CSC_*` само по себе этот режим не меняет. Подпись существующим сертификатом включается отдельным конфигом `scripts/sign-config.cjs` и явным флагом платформы.

Сертификаты, закрытые ключи, PFX/P12, пароли и Apple API keys передаются через защищённые переменные окружения и файлы вне репозитория. В примерах ниже используются имена-заглушки, а расположение сертификатов передаётся извне; реальные секреты не нужно вставлять в команды, файлы проекта или логи. Настройка не выпускает сертификаты и не изменяет Keychain. Проверка конфига работает без сети. Сама подписанная сборка обращается к timestamp-сервисам, а включённая notarization — к Apple.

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

## Notarization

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
codesign --verify --deep --strict release/mac-arm64/Resona.app
codesign --display --verbose=4 release/mac-arm64/Resona.app
xcrun stapler validate release/mac-arm64/Resona.app
spctl --assess --type execute --verbose=4 release/mac-arm64/Resona.app
```

`stapler` и Gatekeeper-проверка относятся к notarized-сборке. Проверки подписи не доказывают работу приложения на другом компьютере.

## Windows: имеющийся PFX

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
