# Локальная подпись macOS

[English](local-signing.md) · [Все подробности о подписи](signing.ru.md)

Короткая инструкция по самоподписанному сертификату `Resona Local Signing`. Он сохраняет разрешения конфиденциальности macOS (экран и системный звук, микрофон, универсальный доступ) между обновлениями без Apple Developer ID. Он не делает приложение доверенным для Gatekeeper и не включает встроенное обновление.

## Сборка

Обе команды используют сертификат из связки ключей для входа. Без него `npm run pack` может собрать распакованное приложение ad hoc для разработки. По умолчанию `npm run dist` требует сертификат. При упаковке приложения и создании DMG проверяется отпечаток стандартного сертификата у Resona и её вспомогательных программ.

```sh
npm run dist
node scripts/mac-dmg.mjs
```

| Переменная | Действие |
| --- | --- |
| `RESONA_SIGN_MAC_LOCAL=1` | Требовать самоподписанный идентификатор; сборка упадёт, если его нет |
| `RESONA_SIGN_MAC_LOCAL=0` | Отключить локальную подпись; собрать ad hoc |
| `CSC_NAME` | Использовать другое имя сертификата вместо `Resona Local Signing` |
| `CSC_KEYCHAIN` | Искать идентификатор в указанном файле связки ключей |

Не сочетайте локальную подпись с `RESONA_SIGN_MAC=1` или `RESONA_NOTARIZE=1`.

## Сертификат и резервная копия

Храните файлы вне репозитория, например в `~/Library/Application Support/Resona Signing/`:

- `ResonaLocalSigning.p12` — сертификат и закрытый ключ под паролем.
- `ResonaLocalSigning.password` — пароль от `.p12`.
- `ResonaLocalSigning.crt` — открытый сертификат.

Скопируйте `.p12` и пароль в менеджер паролей или офлайн-резерв. Никогда не коммитьте их.

Используйте один сертификат и ключ для всех выпусков. Не пересоздавайте его и не заводите другой идентификатор для того же приложения: macOS привязывает разрешения к сертификату, и после замены всем пользователям придётся выдать доступы заново.

Сертификат действует 10 лет. Продление создаёт новый идентификатор и тоже сбрасывает разрешения.

## Новый Mac для сборки

Импортируйте сертификат в связку ключей для входа (сначала разблокируйте её):

```sh
SIGN_DIR="$HOME/Library/Application Support/Resona Signing"
security import "$SIGN_DIR/ResonaLocalSigning.p12" \
  -k "$HOME/Library/Keychains/login.keychain-db" \
  -P "$(cat "$SIGN_DIR/ResonaLocalSigning.password")" \
  -T /usr/bin/codesign
```

Настройки доверия не нужны. Проверьте, что идентификатор виден; предупреждение ожидаемо:

```sh
security find-identity -p codesigning "$HOME/Library/Keychains/login.keychain-db"
```

Ожидаемая строка:

```text
"Resona Local Signing" (CSSMERR_TP_NOT_TRUSTED)
```

Для отдельной связки ключей импортируйте туда и задайте её путь в `CSC_KEYCHAIN`. Во время сборки связка должна быть разблокирована.

## GitHub Actions

Workflow `Desktop` читает два секрета репозитория:

- `RESONA_SIGNING_P12` — `.p12` в base64.
- `RESONA_SIGNING_P12_PASSWORD` — пароль от `.p12`.

Задайте их из резервных файлов:

```sh
base64 < "$SIGN_DIR/ResonaLocalSigning.p12" | gh secret set RESONA_SIGNING_P12 -R owner/repo
gh secret set RESONA_SIGNING_P12_PASSWORD -R owner/repo < "$SIGN_DIR/ResonaLocalSigning.password"
```

Workflow импортирует идентификатор во временную связку ключей, подписывает приложение и удаляет связку при завершении runner. Если отсутствует хотя бы один секрет, сборка macOS остановится.

Workflow подписывает как `Resona Local Signing`. Если сертификат назван иначе, измените строку `CSC_NAME` в workflow.

## Проверка подписанной сборки

```sh
APP=release/mac.noindex/mac-arm64/Resona.app
codesign --verify --deep --strict "$APP"
codesign -dv --verbose=4 "$APP" 2>&1 | grep -E 'Identifier=|Authority='
codesign -d -r- "$APP"
codesign -dv --verbose=4 "$APP/Contents/Resources/bin/capture" 2>&1 | grep 'Authority='
```

Ожидается `Authority=Resona Local Signing` у приложения и helper-бинарников. Requirement должен содержать тот же отпечаток сертификата во всех выпусках:

```text
designated => identifier "run.devos.resona" and certificate leaf = H"…"
```

Отпечаток стандартного сертификата должен совпадать с публичным отпечатком в `scripts/local-signing.cjs`. Сертификат с тем же именем и другим отпечатком проверку не пройдёт.

## Ограничения

- Пользователи один раз выдают разрешения первой самоподписанной сборке; следующие сборки с тем же сертификатом их сохраняют.
- При переходе с текущей ad hoc сборки на самоподписанную нужно ещё раз выдать разрешения.
- Gatekeeper по-прежнему пишет о неизвестном разработчике; используется **Open Anyway**.
- Кнопка **Обновить и перезапустить** всё ещё требует Developer ID и нотарификации. Обновление идёт вручную через DMG.
- Самоподписанную сборку нельзя нотарифицировать. Hardened Runtime и timestamp для этого пути отключены: у сертификата нет Team ID и его выпустила не Apple.
- Пользователям не нужно устанавливать сертификат.

## Если что-то не работает

| Симптом | Что проверить |
| --- | --- |
| Сборка неожиданно ad hoc | Выполните `security find-identity -p codesigning`; для отдельной связки задайте `CSC_KEYCHAIN`; проверьте `CSC_NAME`; с `RESONA_SIGN_MAC_LOCAL=1` отсутствие идентификатора станет ошибкой |
| `No "Resona Local Signing" code signing identity found` | Импортируйте `.p12`, проверьте, что связка разблокирована и имя совпадает |
| Пользователи снова видят запросы разрешений после обновления | Сравните requirement сборок; обе должны быть подписаны одним сертификатом, а не ad hoc |
| Ошибка нотарификации | Самоподписанный сертификат нотарифицировать нельзя; нужен Developer ID |
| CI сообщает об отсутствии секретов подписи | Проверьте оба секрета и что изменение workflow отправлено в собираемую ветку |

Реализация: [local-signing.cjs](../scripts/local-signing.cjs), [sign-config.cjs](../scripts/sign-config.cjs), [sign.cjs](../scripts/sign.cjs), [desktop.yml](../.github/workflows/desktop.yml).
