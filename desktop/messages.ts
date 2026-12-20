// Service diagnostics also occur in saved records and on devices with another locale.
// Translate whole messages first. A few services compose diagnostic text from fragments.
const messages = new Map<string, string>([
  [
    'Укажите HTTPS-адрес Worker без пути, параметров и пароля',
    'Enter an HTTPS Worker origin without a path, query or password',
  ],
  [
    'Укажите ID библиотеки: a–z, 0–9, дефис или подчёркивание, до 64 символов',
    'Enter a library ID: a–z, 0–9, hyphen or underscore, up to 64 characters',
  ],
  ['Укажите токен Cloudflare Worker', 'Enter the Cloudflare Worker token'],
  ['Не удалось подключиться к Cloudflare Worker', 'Could not connect to Cloudflare Worker'],
  [
    'Cloudflare Worker отклонил токен или ID библиотеки',
    'Cloudflare Worker rejected the token or library ID',
  ],
  ['Некорректный ответ Cloudflare Worker', 'Invalid Cloudflare Worker response'],
  ['Некорректный объект Cloudflare Worker', 'Invalid Cloudflare Worker object'],
  ['Объект Cloudflare превышает 16 MiB', 'Cloudflare object exceeds 16 MiB'],
  ['Не удалось сохранить объект Cloudflare Worker', 'Could not save the Cloudflare Worker object'],
  [
    'Токен предоставляет чтение и запись этой библиотеки.',
    'The token grants read and write access to this library.',
  ],
  ['Cloudflare Worker доступен.', 'Cloudflare Worker connected.'],
  ['Подключаемся к Cloudflare Worker', 'Connecting to Cloudflare Worker'],
  ['Сравниваем локальную библиотеку с Cloudflare', 'Comparing your library with Cloudflare'],
  [
    'В библиотеке Cloudflare нет архива Resona. Проверьте ID или создайте новый архив.',
    'No Resona archive found in this Cloudflare library. Check its ID or create a new archive.',
  ],
  [
    'В библиотеке Cloudflare уже есть архив Resona. Выберите восстановление существующего архива.',
    'A Resona archive already exists in this Cloudflare library. Choose Existing archive.',
  ],
  [
    'В Cloudflare отсутствуют ранее синхронизированные записи Resona',
    'Previously synced Resona entries are missing from Cloudflare',
  ],
  ['Сохраняем изменения в Cloudflare', 'Saving changes to Cloudflare'],
  ['Загружаем аудио в Cloudflare', 'Uploading audio to Cloudflare'],
  ['Получаем аудио из Cloudflare', 'Downloading audio from Cloudflare'],
  [
    'Архив Cloudflare продолжает меняться. Запустите синхронизацию ещё раз',
    'The Cloudflare archive keeps changing. Sync again.',
  ],
  ['Заполните настройки синхронизации', 'Complete the sync settings'],
  [
    'Процесс распознавания завершился. Повторите расшифровку.',
    'The speech engine stopped. Retry transcription.',
  ],
  [
    'Не удалось сохранить звук с нужной скоростью. Запись остановлена.',
    'Recording stopped because the disk could not keep up.',
  ],
  ['Не удалось обнаружить паузу в тестовой записи.', 'No pause detected in the test recording.'],
  ['Речь и пауза распознаны.', 'Speech and a pause detected.'],
  ['Модель ', 'Model '],
  [' ответила на тестовый запрос.', ' responded to the test request.'],
  [
    'Выберите модель и укажите ключ в разделе «Анализ»',
    'Choose a model and enter your key under Analysis.',
  ],
  [
    'Провайдер отклонил API-ключ. Проверьте ключ и доступ к модели.',
    'The provider rejected your API key. Check your key and model access.',
  ],
  ['Проверьте баланс у провайдера.', 'Check your provider balance.'],
  [
    'Достигнут лимит запросов. Проверьте квоту или повторите позже.',
    'Rate limit reached. Check your quota or try again later.',
  ],
  [
    'Проверьте название модели и поддержку чата у провайдера.',
    'Check the model name and whether it supports chat.',
  ],
  ['Провайдер ИИ вернул HTTP ', 'The AI provider returned HTTP '],
  ['. Повторите позже.', '. Try again later.'],
  ['Ответ ИИ пуст или обрезан', 'The response was empty or incomplete.'],
  ['Модель вернула неполный конспект', 'The model returned an incomplete summary.'],
  ['Выберите дату', 'Select a date'],
  [
    'Для выжимки нужны расшифровки или заметки встреч',
    'Add meeting notes or transcribe a meeting to create a summary.',
  ],
  ['Недопустимый размер фрагмента', 'Invalid audio chunk size'],
  ['Ошибка обработки звука (', 'Audio processing error ('],
  ['Не удалось совместить дорожки', 'Could not mix the audio tracks'],
  ['Сначала завершите текущую запись', 'Finish the current recording first'],
  ['Выберите источник звука', 'Select an audio source'],
  [
    'Разрешите микрофон в разделе «Настройки → Система»',
    'Allow microphone access under Settings → System',
  ],
  [
    'Разрешите системный звук в разделе «Настройки → Система»',
    'Allow system audio under Settings → System',
  ],
  ['Скачайте модель диктовки в настройках голоса', 'Download a dictation model in Voice settings'],
  [
    'Фокус изменился или вставка недоступна. Текст сохранён в диктовках.',
    'Focus changed or insertion failed. Your text is saved in Dictations.',
  ],
  [
    'Горячая клавиша недоступна. Проверьте универсальный доступ.',
    'Shortcut unavailable. Check Accessibility permissions.',
  ],
  ['Импорт уже идёт', 'Import is already in progress'],
  ['Дождитесь окончания записи и обработки', 'Wait until recording and processing finish'],
  ['Подключаемся к GitHub', 'Connecting to GitHub'],
  ['Получено ', 'Received '],
  [' · отправлено ', ' · sent '],
  ['Проверка доступна после остановки записи', 'Stop the recording before checking audio'],
  ['Сначала создайте или введите ключ', 'Generate or enter a key first'],
  [
    'Дождитесь окончания записи или обработки звука.',
    'Wait for recording or audio processing to finish.',
  ],
  [
    'Сервис не ответил. Проверьте соединение и повторите попытку.',
    'No response from the service. Check your connection and try again.',
  ],
  ['Проверьте выбранные настройки', 'Check your settings'],
  [
    'Заполните промпт выжимки в разделе «Анализ» или верните исходный текст.',
    'Enter a summary prompt under Analysis or restore the default.',
  ],
  ['Для английского языка выберите Parakeet Ultra', 'Choose Parakeet Ultra for English'],
  ['Заполните настройки GitHub', 'Complete your GitHub settings'],
  ['Для автоанализа нужен ключ провайдера', 'Automatic analysis requires a provider key'],
  [
    'Дождитесь завершения синхронизации, чтобы изменить подключение.',
    'Wait for sync to finish before changing the connection.',
  ],
  [
    'Выбранная программа закрыта. Выберите источник заново.',
    'The selected application closed. Select a source again.',
  ],
  [
    'Запись обновилась на другом устройстве. Скопируйте черновик перед закрытием.',
    'This recording changed on another device. Copy your draft before closing.',
  ],
  ['Дождитесь окончания обработки', 'Wait for processing to finish'],
  ['Неизвестное окно', 'Unknown window'],
  ['Откройте настройки библиотеки', 'Open Settings in the library'],
  ['Файл завершился на неполном аудиосэмпле', 'The file ended with an incomplete audio sample'],
  ['Не удалось прочитать звуковую дорожку файла', 'Could not read the audio track from the file'],
  ['Ошибка приёма звука', 'Audio capture error'],
  [
    'Источник не передал звук или запись прервалась',
    'No audio received or the recording was interrupted',
  ],
  [
    'Получены не все дорожки. Доступный звук сохранён.',
    'A track is missing. The available audio has been saved.',
  ],
  ['Повреждён фрагмент звука', 'Damaged audio chunk'],
  ['Сначала расшифруйте запись', 'Transcribe the recording first'],
  [
    'Во время анализа запись изменилась. Запустите анализ ещё раз.',
    'The recording changed during analysis. Run the analysis again.',
  ],
  [
    'Аудио нет на этом устройстве. Включите синхронизацию звука.',
    'Audio is missing on this device. Enable audio sync.',
  ],
  ['Добавьте ключ OpenAI для расшифровки.', 'Add your OpenAI key to transcribe.'],
  [
    'Скачайте модель в настройках голоса и запустите расшифровку.',
    'Download a model in Voice settings and start transcription.',
  ],
  [
    'Речь не распознана. Проверьте уровень звука и язык.',
    'No speech detected. Check the audio level and language.',
  ],
  ['Для каждого действия выберите своё сочетание', 'Choose a different shortcut for each action'],
  ['Выберите сочетание с модификатором', 'Include a modifier key in the shortcut'],
  ['Сочетание ', 'Shortcut '],
  [' занято или недоступно', ' is already in use or unavailable'],
  ['Проверка аудио не завершилась', 'Audio check did not finish'],
  ['Неверный идентификатор записи', 'Invalid recording ID'],
  ['Повреждена дата изменения', 'Invalid modification date'],
  ['Неверный формат записи', 'Invalid recording format'],
  ['Системное хранилище ключей недоступно', 'System key storage is unavailable'],
  ['Не найден ключ существующего архива', 'The key for the existing archive is missing'],
  ['Не удалось открыть ключ архива', 'Could not unlock the archive key'],
  [
    'Работа была прервана. Сохранены доступные фрагменты.',
    'Processing was interrupted. The available audio has been saved.',
  ],
  ['Запись удалена', 'Recording deleted'],
  ['Неверное имя аудиофайла', 'Invalid audio filename'],
  [
    'Запись изменилась во время синхронизации. Повторите попытку.',
    'The recording changed during sync. Try again.',
  ],
  ['Слишком большой фрагмент аудио', 'Audio chunk too large'],
  ['Добавьте ключ OpenAI для проверки модели.', 'Add your OpenAI key to check this model.'],
  ['Сначала скачайте выбранную модель.', 'Download the selected model first.'],
  ['Файл модели разделения спикеров недоступен.', 'Speaker separation model file unavailable.'],
  [
    'Модель не разделила два голоса в тестовой записи.',
    'The model could not distinguish the two test voices.',
  ],
  [
    'Разделение спикеров работает. Тестовые голоса различены.',
    'Speaker separation works. Both test voices were detected.',
  ],
  [
    'Модель не распознала речь в тестовой записи.',
    'The model did not detect speech in the test recording.',
  ],
  ['Тестовая фраза распознана с ошибками: «', 'The test phrase contained errors. Result: “'],
  ['Распознавание работает. Тестовая запись: «', 'Recognition works. Test result: “'],
  ['Resona завершает работу', 'Resona is quitting'],
  [
    'Режим шифрования отличается от режима репозитория',
    'Encryption mode does not match the repository',
  ],
  ['Введите пароль Resona', 'Enter your Resona password'],
  ['Повреждён манифест Resona', 'Damaged Resona manifest'],
  ['Повреждён зашифрованный файл Resona', 'Damaged encrypted Resona file'],
  [
    'Неверный пароль Resona или файл Resona повреждён',
    'Incorrect Resona password or damaged Resona file',
  ],
  ['Некорректная ссылка на объект Git', 'Invalid Git object reference'],
  ['Хеш объекта Git не совпадает с его содержимым', 'Git object hash does not match its contents'],
  ['Не удалось подключиться к GitHub API', 'Could not connect to the GitHub API'],
  ['Некорректный ответ GitHub', 'Invalid response from GitHub'],
  ['Для синхронизации нужен приватный репозиторий GitHub', 'Sync requires a private GitHub repository'],
  [
    'Репозиторий или его основная ветка изменились во время синхронизации',
    'The repository or its default branch changed during sync',
  ],
  ['Репозиторий архивирован, запись недоступна.', 'This repository is archived and read-only.'],
  [
    'GitHub отключил репозиторий, запись недоступна.',
    'GitHub disabled this repository. Writes are unavailable.',
  ],
  [
    'GitHub сообщает, что у аккаунта нет права на запись.',
    'GitHub reports that this account has no write access.',
  ],
  ['GitHub вернул неполное дерево репозитория', 'GitHub returned an incomplete repository tree'],
  ['Путь манифеста Resona уже занят', 'The Resona manifest path is already in use'],
  ['Некорректная ссылка на объект GitHub', 'Invalid GitHub object reference'],
  ['Некорректный объект GitHub', 'Invalid GitHub object'],
  ['GitHub вернул неполный объект', 'GitHub returned an incomplete object'],
  [
    'Файл синхронизации превышает лимит GitHub в 100 MiB',
    'The sync file exceeds the GitHub limit of 100 MiB',
  ],
  ['Некорректная запись библиотеки Resona', 'Invalid Resona library entry'],
  ['Некорректный манифест Resona', 'Invalid Resona manifest'],
  ['Неподдерживаемый манифест Resona', 'Unsupported Resona manifest'],
  ['Некорректная ссылка на аудио в манифесте Resona', 'Invalid audio reference in the Resona manifest'],
  ['Повторяющийся идентификатор записи Resona', 'Duplicate Resona recording ID'],
  ['Некорректное имя аудиофайла Resona', 'Invalid Resona audio filename'],
  ['Некорректная контрольная сумма аудио', 'Invalid audio checksum'],
  ['Аудиофайл Resona превышает 6 MiB', 'Resona audio file exceeds 6 MiB'],
  ['Нарушена целостность аудио Resona', 'Resona audio integrity check failed'],
  ['Укажите репозиторий в формате owner/name', 'Enter the repository as owner/name'],
  ['Укажите токен GitHub', 'Enter your GitHub token'],
  [
    'Для синхронизации токену нужно право Contents: Read and write. Проверка подтвердила чтение.',
    'Sync requires read and write access to Contents. Read access confirmed.',
  ],
  ['Архив Resona ещё не создан.', 'No Resona archive yet.'],
  ['Репозиторий пока пуст.', 'The repository is empty.'],
  [
    'Пароль Resona можно проверить после первой синхронизации.',
    'Your Resona password can be checked after the first sync.',
  ],
  ['Выбран открытый режим.', 'Plaintext mode selected.'],
  [
    'Архив Resona зашифрован. Включите шифрование и введите пароль Resona.',
    'The Resona archive is encrypted. Enable encryption and enter your Resona password.',
  ],
  [
    'Архив Resona хранится в открытом виде. Для подключения выберите открытый режим.',
    'The Resona archive is unencrypted. Choose plaintext mode to connect.',
  ],
  ['Пароль Resona подошёл.', 'Resona password verified.'],
  ['Архив читается в открытом режиме.', 'The archive is readable without encryption.'],
  [
    'GitHub отклонил токен. Проверьте, действует ли он.',
    'GitHub rejected the token. Check its expiration date.',
  ],
  [
    'GitHub не дал прочитать репозиторий. Проверьте owner/name, доступ токена к репозиторию и право Contents: Read and write.',
    'GitHub denied read access. Check the repository name, token scope and permissions for Contents.',
  ],
  [
    'GitHub ограничил частоту запросов. Повторите проверку позже.',
    'GitHub rate limit reached. Try again later.',
  ],
  ['Аудиофайл отсутствует в архиве Resona', 'Audio file missing from the Resona archive'],
  ['Проверяем приватность репозитория GitHub', 'Checking repository privacy'],
  ['Сравниваем локальную библиотеку с GitHub', 'Comparing your library with GitHub'],
  [
    'В GitHub отсутствуют ранее синхронизированные записи Resona',
    'Previously synced Resona entries are missing from GitHub',
  ],
  ['Сохраняем изменения в GitHub', 'Saving changes to GitHub'],
  ['Загружаем аудио в GitHub', 'Uploading audio to GitHub'],
  [
    'Локальное аудио изменилось во время синхронизации. Запустите её ещё раз',
    'Local audio changed during sync. Sync again.',
  ],
  ['Сохраняем изменения на этом устройстве', 'Saving changes on this device'],
  ['Получаем аудио из GitHub', 'Downloading audio from GitHub'],
  [
    'Ветка GitHub продолжает меняться. Запустите синхронизацию ещё раз',
    'The GitHub branch keeps changing. Sync again.',
  ],
  ['Приватный репозиторий доступен.', 'Private repository connected.'],
  [
    'Введите пароль Resona перед первой синхронизацией.',
    'Enter your Resona password before the first sync.',
  ],
  [' · файлов: ', ' · files: '],
  ['Читаем архив Resona из GitHub', 'Reading the Resona archive from GitHub'],
  [
    'В репозитории нет архива Resona. Проверьте owner/name или создайте новый архив.',
    'No Resona archive found. Check the repository name or create a new archive.',
  ],
  [
    'В репозитории уже есть архив Resona. Выберите восстановление существующего архива.',
    'A Resona archive already exists. Choose Existing library.',
  ],
  [
    'Локальная библиотека отличается от архива Resona. Для восстановления выберите пустую библиотеку или используйте обычную синхронизацию.',
    'The local library differs from the Resona archive. Restore into an empty library or use regular sync.',
  ],
  [
    'Локальное аудио отличается от архива Resona. Для восстановления выберите пустую библиотеку или используйте обычную синхронизацию.',
    'Local audio differs from the Resona archive. Restore into an empty library or use regular sync.',
  ],
])
export function englishMessage(message: string) {
  if (!message || !/[а-яё]/i.test(message)) return message
  const restore = /^Восстанавливаем записи из (GitHub|Cloudflare) · записей: (\d+\/\d+)$/.exec(message)
  if (restore) return 'Restoring recordings from ' + restore[1] + ' · ' + restore[2]
  const exact = messages.get(message)
  if (exact) return exact
  // Only service-created fragments are eligible for translation.
  if (
    !/^(Cloudflare Worker доступен|Приватный репозиторий доступен|Получено |Загружаем аудио|Получаем аудио|Модель |Сочетание |Ошибка обработки звука |Провайдер ИИ вернул HTTP |Тестовая фраза |Распознавание работает\.)/.test(
      message,
    )
  )
    return message
  let text = message
  for (const [ru, en] of messages) {
    if (text.includes(ru)) text = text.replace(ru, en)
  }
  return text.replace(/»(?=$| · (?:GPU|CPU) · )/, '”')
}
