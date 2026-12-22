# Speech model benchmarks

**English** · [Русский](speech-benchmarks.ru.md)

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
2. Run each model on the same complete clips in filename order. Decode to 16 kHz mono signed 16-bit PCM, divide by 32,768 and use one transcribe-cpp 0.6.0 session per model and language with [these weights](../rust/crates/audio/src/speech/models.json). Request segment timestamps, specify ru or en and omit the language for GigaAM v3. Use valid timestamped segments joined with spaces or the full text if absent. Disable silence filtering and speaker separation.
3. Apply NFKC, lowercase both texts, replace ё with е, remove straight and curly apostrophes and split into runs of Unicode letters or numbers. Keep numbers as written. Sum word-level Levenshtein edits across clips and divide by the total number of reference words. All runs returned results for all 100 clips.
4. Calculate the letter grade from unrounded WER in percent. The exclusive upper bounds for A+, A, A−, B+, B, B−, C+, C, C− and D are 3.16, 3.97, 5, 6.3, 7.94, 10, 12.6, 15.85, 20 and 30. Higher rates receive F. Cloud models have no local score.
5. For speed, divide audio duration by total elapsed recognition time. Scores start at 1/5 and increase by one at 8×, 16×, 32× and 64× real time. Times cover inference on Apple M5 with Metal, excluding file conversion, model loading and disk writes. Other work was running concurrently. Hardware, load and recording length affect speed.
