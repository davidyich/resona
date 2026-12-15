# Speech model benchmarks / Сравнение моделей речи

## English

Resona shows these results only in the open model picker. The selected speech language determines the sample. With auto-detection enabled, the picker uses the interface language. Automatic language detection itself was not tested. No personal recordings were used to score accuracy.

Each cell gives the number of word errors, word error rate (WER) and total recognition time in seconds. A lower WER is better. The Russian sample has 1,984 words in 1,208.46 seconds and the US English sample has 2,177 words in 993.94 seconds.

| Local model | Russian | English |
| --- | ---: | ---: |
| Whisper Large v3 Q8_0 | 71 · 3.58% · 238.54 s | 113 · 5.19% · 194.26 s |
| GigaAM v4 E2E RNNT Q8_0 | 73 · 3.68% · 10.41 s | 125 · 5.74% · 9.02 s |
| Whisper Large v3 Turbo Q5_K_M | 75 · 3.78% · 109.63 s | 118 · 5.42% · 90.38 s |
| GigaAM v3 E2E RNNT Q8_0 | 84 · 4.23% · 10.21 s | Russian only |
| Parakeet Ultra Q8_0 | 86 · 4.33% · 27.53 s | 115 · 5.28% · 19.57 s |
| Whisper Small Q8_0 | 211 · 10.64% · 64.78 s | 164 · 7.53% · 50.73 s |

For Russian, GigaAM v4 had two more word errors than Large v3 and a much shorter recognition time. For English meetings, Turbo had five more errors than Large v3 and took about half as long. Parakeet Ultra is available for dictation. These are small samples of read speech. Close results may change order on a different sample. Noise, overlapping speakers and terminology can change meeting results.

### How to reproduce the scores

1. Use the [FLEURS test split](https://huggingface.co/datasets/google/fleurs) for ru_ru and en_us. In each test.tsv sort by the SHA-256 digest of the UTF-8 audio filename. Take the first 50 MALE then the first 50 FEMALE clips, skipping sentence IDs already selected in that language. Use the third column as reference text.
2. Run each model on the same complete clips in filename order. Decode to 16 kHz mono signed 16-bit PCM, divide by 32,768 and use one transcribe-cpp 0.6.0 session per model and language with [these weights](../speech/models.ts). Request segment timestamps, specify ru or en and omit the language for GigaAM v3. Use valid timestamped segments joined with spaces or the full text if absent. Disable silence filtering and speaker separation.
3. Apply NFKC, lowercase both texts, replace ё with е, remove straight and curly apostrophes and split into runs of Unicode letters or numbers. Keep numbers as written. Sum word-level Levenshtein edits across clips and divide by the total number of reference words. All runs returned results for all 100 clips.
4. Calculate the letter grade from unrounded WER in percent. The exclusive upper bounds for A+, A, A−, B+, B, B−, C+, C, C− and D are 3.16, 3.97, 5, 6.3, 7.94, 10, 12.6, 15.85, 20 and 30. Higher rates receive F. Cloud models have no local score.
5. For speed, divide audio duration by total elapsed recognition time. Scores start at 1/5 and increase by one at 8×, 16×, 32× and 64× real time. Times cover inference on Apple M5 with Metal, excluding file conversion, model loading and disk writes. Other work was running concurrently. Hardware, load and recording length affect speed.

## Русский

Resona показывает оценки только в раскрытом списке моделей. Выборка зависит от языка речи. При автоопределении для оценок используется язык интерфейса. Само автоопределение языка не проверялось. Для оценки точности личные записи не использовались.

В каждой ячейке указаны число ошибок в словах, доля ошибок (WER) и общее время распознавания в секундах. Чем ниже WER, тем лучше. В русской выборке 1 984 слова за 1 208,46 секунды, в английской (США) 2 177 слов за 993,94 секунды.

| Локальная модель | Русский | Английский |
| --- | ---: | ---: |
| Whisper Large v3 Q8_0 | 71 · 3,58% · 238,54 с | 113 · 5,19% · 194,26 с |
| GigaAM v4 E2E RNNT Q8_0 | 73 · 3,68% · 10,41 с | 125 · 5,74% · 9,02 с |
| Whisper Large v3 Turbo Q5_K_M | 75 · 3,78% · 109,63 с | 118 · 5,42% · 90,38 с |
| GigaAM v3 E2E RNNT Q8_0 | 84 · 4,23% · 10,21 с | Только русский |
| Parakeet Ultra Q8_0 | 86 · 4,33% · 27,53 с | 115 · 5,28% · 19,57 с |
| Whisper Small Q8_0 | 211 · 10,64% · 64,78 с | 164 · 7,53% · 50,73 с |

На русском GigaAM v4 допустила на две ошибки больше, чем Large v3, и справилась значительно быстрее. Для английских встреч Turbo допустила на пять ошибок больше, чем Large v3, и потратила примерно вдвое меньше времени. Parakeet Ultra доступна для диктовки. Выборки небольшие и состоят из фраз, прочитанных вслух. На другой выборке близкие результаты могут поменяться местами. На встречах влияют шум, одновременная речь и терминология.

### Как повторить сравнение

1. Возьмите [тестовые данные FLEURS](https://huggingface.co/datasets/google/fleurs) для ru_ru и en_us. Отсортируйте каждую таблицу test.tsv по SHA-256 имени аудиофайла в UTF-8. Выберите первые 50 записей MALE, затем первые 50 FEMALE, пропуская уже выбранные в этом языке идентификаторы предложений. Эталонный текст находится в третьем столбце.
2. Подайте на каждую модель одни и те же целые записи в порядке имён файлов. Преобразуйте звук в моно PCM 16 кГц со знаком, 16 бит, разделите значения на 32 768. Для каждой пары модели и языка используйте одну сессию transcribe-cpp 0.6.0 с [этими весами](../speech/models.ts). Запросите временные метки сегментов, задайте ru или en, для GigaAM v3 оставьте язык пустым. Склейте пробелами сегменты с корректными метками или возьмите полный текст, если таких сегментов нет. Отключите пропуск тишины и разделение голосов.
3. Примените NFKC, приведите оба текста к нижнему регистру, замените ё на е, удалите прямые и фигурные апострофы. Считайте словом последовательность букв или цифр Unicode. Сохраните запись чисел. Сложите расстояния Левенштейна по словам для всех фраз и разделите сумму на общее число эталонных слов. Во всех запусках получены результаты для всех 100 фраз.
4. Для буквенной оценки используйте WER в процентах до округления. Верхние границы для A+, A, A−, B+, B, B−, C+, C, C− и D равны 3,16, 3,97, 5, 6,3, 7,94, 10, 12,6, 15,85, 20 и 30 соответственно. Сама граница относится к следующей оценке. При 30% и выше ставится F. У облачных моделей нет локальной оценки.
5. Для скорости разделите длительность звука на суммарное время распознавания. Начальная оценка 1/5 увеличивается на балл при достижении 8×, 16×, 32× и 64× реального времени. На Apple M5 с Metal измерялось только распознавание без преобразования звука, загрузки модели и записи на диск. Параллельно выполнялись другие задачи. Скорость зависит от устройства, нагрузки и длины записи.
