<p align="center">
  <img src="assets/icon.png" width="92" height="92" alt="">
</p>
<h1 align="center">Resona</h1>
<p align="center">
  <strong>Записывайте встречи без бота. Превращайте речь в заметки с поиском прямо на компьютере.</strong><br>
  Диктуйте в текстовых полях, следите за проектом от встречи к встрече и синхронизируйте библиотеку через свой аккаунт.
</p>
<p align="center">
  <a href="README.md"><img src="assets/read-in-english.svg" height="32" alt="Read in English"></a>
</p>

<p align="center">
  <a href="https://github.com/davidyich/resona/releases/download/rust-v0.3.0/Resona-0.3.0-mac-arm64.dmg"><img src="assets/download-macos.png" width="230" alt="Скачать для macOS на Apple Silicon"></a>
  &nbsp;
  <a href="https://github.com/davidyich/resona/releases/download/rust-v0.3.0/Resona-Setup-0.3.0-win-x64.exe"><img src="assets/download-windows.png" width="230" alt="Скачать для Windows x64"></a>
</p>
<p align="center">
  <a href="https://github.com/davidyich/resona/releases/tag/rust-v0.3.0"><b>Resona 0.3.0</b></a> ·
  <a href="https://github.com/davidyich/resona/releases/download/rust-v0.3.0/Resona-0.3.0-mac-arm64.zip">macOS ZIP</a> ·
  <a href="https://github.com/davidyich/resona/releases/download/rust-v0.3.0/Resona-0.3.0-win-x64.zip">Переносная версия Windows</a> ·
  <a href="https://github.com/davidyich/resona/releases/download/rust-v0.3.0/SHA256SUMS.txt">SHA-256</a>
</p>
<p align="center">
  <a href="INSTALL.ru.md">Установка и обновление</a> ·
  <a href="GUIDE.ru.md">Руководство</a> ·
  <a href="releases/v0.3.0.md#русский">Что нового</a> ·
  <a href="#архив-electron">Архив Electron</a> ·
  <a href="#документация">Вся документация</a>
</p>

**macOS 13 и новее на Apple Silicon** · У приложения самоподписанный сертификат, нотарификации Apple нет. [Как открыть Resona в первый раз](INSTALL.ru.md#gatekeeper).

**Windows 11 x64** · У пакетов нет цифровой подписи. Для локальной расшифровки нужен [Visual C++ Redistributable](https://learn.microsoft.com/en-us/cpp/windows/latest-supported-vc-redist?view=msvc-170).

**Уже пользуетесь Resona 0.2.5?** Нажмите на номер версии в боковой панели и выберите **Скачать**. [Как перейти на Rust и перенести библиотеку](INSTALL.ru.md#переход-с-electron).

<!-- latest-release -->
## Последние изменения · 0.3.0

- **Переписали Resona на Rust и GPUI** для Windows и Mac с чипами Apple. [Последняя версия на Electron](https://github.com/davidyich/resona/releases/tag/v0.2.5) осталась в архиве.
- **Библиотеку из 0.2.5 можно перенести в новую версию**, даже если она защищена паролем. В копию попадут локальные аудиозаписи, вложения и история синхронизации. Оригинал останется на месте. Синхронизацию нужно подключить заново, а ключи API ввести ещё раз.
- **Пространства** помогают группировать задачи и события календаря по проектам или разделять работу и личные дела. На вкладке «Все» они видны вместе.
- **Попросите ассистента создать сразу несколько задач.** Он сохранит их в текущем пространстве без подтверждения каждой задачи. Открыть их можно прямо из чата.

[Все изменения и загрузки](https://github.com/davidyich/resona/releases/tag/rust-v0.3.0)
<!-- end-latest-release -->

## Как работать со встречами

1. **Запишите разговор.** Выберите «Встреча», укажите микрофон и запишите звук всего компьютера или отдельных приложений. Для голосовой заметки выберите «Заметка». Если запись уже есть, перетащите аудио или видео в библиотеку.
2. **Найдите решение.** Введите фразу в поиске, откройте расшифровку и нажмите на время рядом с репликой, чтобы её послушать. Имена можно исправить прямо в тексте или добавить в словарь на будущее.
3. **Свяжите заметки с проектом.** Введите `@`, чтобы упомянуть человека или проект. На графе видно, кто участвует в работе. Из карточки можно вернуться к встрече, где об этом говорили. За задачами удобно следить на доске.
4. **Подведите итоги недели.** В календаре видны записи и сводки. Если подключили ИИ, спросите ассистента, что изменилось за неделю, или сохраните рецепт, по которому он будет готовить отчёт каждую пятницу.

## Горячие клавиши диктовки

Поставьте курсор в текстовое поле другого приложения. Копия текста останется в «Диктовках». Изменить сочетания можно в разделе «Настройки → Система».

| | Windows | macOS |
| --- | --- | --- |
| Удерживать во время диктовки | <kbd>Ctrl</kbd> + <kbd>Win</kbd> | <kbd>Fn</kbd> |
| Начать без удержания | <kbd>Alt</kbd> + <kbd>D</kbd> | <kbd>Fn</kbd> + <kbd>Space</kbd> |
| Закончить без удержания | <kbd>Alt</kbd> + <kbd>D</kbd> | <kbd>Fn</kbd> |

## Где хранятся данные

**На компьютере.** Выберите модель в разделе «Настройки → Голос» и подтвердите загрузку. После этого локальное распознавание работает без интернета. Новые библиотеки по умолчанию не зашифрованы. Любой, у кого есть доступ к папке, может прочитать её содержимое, в том числе сохранённые ключи. Включите шифрование в разделе «Настройки → Данные» и сохраните пароль.

**Синхронизация по желанию.** Подключите [закрытый репозиторий GitHub](sync/README.ru.md) или [свой Cloudflare Worker с хранилищем R2](sync/cloudflare-worker/README.ru.md). Для одной библиотеки можно выбрать один способ синхронизации. Передачу аудио вы включаете отдельно. Вложения остаются на устройстве, где вы их добавили.

**Облачные сервисы по желанию.** При расшифровке через OpenAI аудио отправляется в OpenAI. Для чата, сводок и правки диктовок с помощью ИИ Resona передаёт нужные фрагменты текста выбранному провайдеру.

## Скорость и точность расшифровки

Результаты получены на Apple M5 в версии на Electron. Это замеры моделей. Время обработки всей записи в 0.3.0 может отличаться.

Время распознавания и доля ошибок в словах (WER) на Apple M5 с Metal. Для каждого языка взяли 100 отрывков, прочитанных вслух. Чем ниже WER, тем точнее результат.

| Модель | Английский · 16 мин 34 с | Русский · 20 мин 8 с |
| --- | ---: | ---: |
| GigaAM v4 | 9,02 с · 5,74% | 10,41 с · 3,68% |
| Whisper Large v3 Turbo | 90,38 с · 5,42% | 109,63 с · 3,78% |
| Whisper Large v3 | 194,26 с · 5,19% | 238,54 с · 3,58% |

Время указано без конвертации, загрузки модели и разделения голосов. На записях встреч и другом оборудовании результаты будут отличаться. [Все шесть моделей и методика сравнения](docs/speech-benchmarks.ru.md).

## Архив Electron

Последняя версия на Electron, [Resona 0.2.5](https://github.com/davidyich/resona/releases/tag/v0.2.5), осталась доступна вместе с [исходниками](https://github.com/davidyich/resona/tree/v0.2.5), установщиками и контрольными суммами. На скриншотах ниже показана эта версия. [Как перенести библиотеку в версию на Rust](INSTALL.ru.md#переход-с-electron).

<p align="center">
  <a href="assets/preview-library-ru.png"><img src="assets/preview-library-ru.png" width="49%" alt="Resona 0.2.5. Календарь на неделю, библиотека записей, компактное окно записи и выбор модели для расшифровки"></a>
  <a href="assets/preview-objects-ru.png"><img src="assets/preview-objects-ru.png" width="49%" alt="Проект «Летняя выставка» и его участники на графе объектов, список задач в блочном редакторе и результаты поиска по библиотеке"></a>
</p>

## Документация

| Тема | English | Русский |
| --- | --- | --- |
| Установка и обновление | [English](INSTALL.md) | [Русский](INSTALL.ru.md) |
| Руководство | [English](GUIDE.md) | [Русский](GUIDE.ru.md) |
| Синхронизация через GitHub | [English](sync/README.md) | [Русский](sync/README.ru.md) |
| Cloudflare Worker и R2 | [English](sync/cloudflare-worker/README.md) | [Русский](sync/cloudflare-worker/README.ru.md) |
| Сравнение моделей речи | [English](docs/speech-benchmarks.md) | [Русский](docs/speech-benchmarks.ru.md) |
| Сборка из исходников | [English](BUILD.md) | [Русский](BUILD.ru.md) |
| Захват звука | [English](native/capture/README.md) | [Русский](native/capture/README.ru.md) |
| Сторонние компоненты | [English](THIRD_PARTY_NOTICES.md) | [Русский](THIRD_PARTY_NOTICES.ru.md) |
| Изменения · 0.3.0 | [English](releases/v0.3.0.md#english) | [Русский](releases/v0.3.0.md#русский) |

Resona распространяется по [лицензии MIT](LICENSE). · [Все выпуски](https://github.com/davidyich/resona/releases)
