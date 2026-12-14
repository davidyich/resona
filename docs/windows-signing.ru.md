# Подпись для Windows

[English](windows-signing.md) · [Все подробности о подписи](signing.ru.md)

Windows не привязывает разрешения на микрофон и ввод к подписи приложения так, как это делает macOS TCC. Подпись влияет на SmartScreen и имя издателя в Windows, но не на то, сохранит ли Resona разрешения после обновления.

## Нужно ли подписывать

- Чтобы сохранить доступ к микрофону и вводу между обновлениями: **нет**. Настольные приложения Windows используют общий системный переключатель конфиденциальности, и текущий неподписанный пакет уже работает после обновлений.
- Чтобы убрать предупреждение SmartScreen: **только доверенным публичным сертификатом**. Самоподписанный сертификат даёт то же предупреждение SmartScreen, что и неподписанный файл ([документация Microsoft](https://learn.microsoft.com/windows/apps/package-and-deploy/smartscreen-reputation)), а пользователям пришлось бы устанавливать ваш корневой сертификат. Не используйте самоподписанный сертификат для публичных выпусков.

Варианты доверенного сертификата:

- [SignPath Foundation](https://signpath.org/) — бесплатная подпись для подходящих open-source проектов. Нужны отсутствие проприетарных компонентов, активная поддержка, публичный репозиторий и сборка в поддерживаемой CI-системе. Заявка подаётся на [signpath.org/apply](https://signpath.org/apply); её заполняет и подтверждает сопровождающий проекта.
- Платный сертификат OV/EV или платный сервис Microsoft Artifact Signing (ранее Trusted Signing). EV-сертификаты быстрее улучшают репутацию SmartScreen, обычные набирают её со временем.

## Подпись имеющимся PFX

Сборка поддерживает существующий PFX через `scripts/sign-config.cjs`. На Windows задайте:

```powershell
$env:RESONA_SIGN_WIN = '1'
$env:WIN_CSC_LINK = 'C:\secure\resona-codesign.pfx'
$env:WIN_CSC_KEY_PASSWORD = 'injected by the secret manager'
npm run build
npx electron-builder --config scripts/sign-config.cjs --win nsis --x64 --publish never
```

`WIN_CSC_LINK` также принимает PFX в base64. Пустой пароль допустим только при явном задании:

```powershell
$env:WIN_CSC_KEY_PASSWORD = ''
```

Overlay подписывает основной исполняемый файл, дополнительные `.dll`/`.node`, helper-программы и установщик NSIS и останавливает сборку при ошибке подписи.

## GitHub Actions

Workflow `Desktop` читает два необязательных секрета репозитория:

- `WIN_CSC_LINK` — `.pfx` в base64.
- `WIN_CSC_KEY_PASSWORD` — пароль от `.pfx`.

Задайте их из файлов сертификата:

```sh
base64 < resona-codesign.pfx | gh secret set WIN_CSC_LINK -R owner/repo
gh secret set WIN_CSC_KEY_PASSWORD -R owner/repo < resona-codesign-password.txt
```

Если `WIN_CSC_LINK` задан, workflow подписывает распакованное приложение, установщик и исполняемые файлы в переносном ZIP. Без него получаются неподписанные пакеты, как сейчас.

## Проверка подписи

На Windows:

```powershell
Get-AuthenticodeSignature 'release\win-unpacked\Resona.exe' | Format-List Status,StatusMessage,SignerCertificate
Get-ChildItem 'release\win-unpacked\resources\bin\*.exe' | Get-AuthenticodeSignature | Format-List Path,Status,SignerCertificate
Get-ChildItem release -Filter 'Resona-Setup-*.exe' | Get-AuthenticodeSignature | Format-List Path,Status,SignerCertificate
```

Ожидается `Status` со значением `Valid` и `SignerCertificate` с именем издателя. Без доверенного сертификата `Status` будет некорректным или SmartScreen продолжит предупреждать.

Не коммитьте PFX и пароли. Храните резервные копии вне репозитория и в секретах репозитория для выпусков.
