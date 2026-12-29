# Speech model benchmarks

**English** · [Русский](speech-benchmarks.ru.md)

## Reading the model picker

Resona includes [reference measurements](../rust/desktop/src/speech/benchmarks.json) from this repository. You can compare models before downloading them. Opening the picker runs no benchmark and uses no personal recordings. Lower word error rate (WER) means fewer mistakes. A shorter time per minute of speech means faster recognition. **Compare times only for the same hardware, sample language and detection mode.**

Resona tests used 100 Russian clips (RU) or 100 US English clips (EN) from [FLEURS](https://huggingface.co/datasets/google/fleurs). With **Auto-detect**, the picker uses the interface language. With several languages checked, it shows a single sample from the selection, preferring the interface language when measured. The language code identifies that sample. No aggregate score is shown for mixed-language speech.

- **Win i7** uses Windows results for GigaAM v4, Parakeet Ultra and Telegram TinyASR. The picker shows **fixed** for a single language and **auto** for automatic detection or multiple languages. TinyASR's automatic reference covers detection among all three supported languages. We did not time individual language pairs.
- **M5** uses Apple M5 measurements with a **fixed** language. These include the meeting scores and the reference times for Whisper Turbo and Whisper Small in the dictation picker. For one minute of Russian speech the two Whisper references are about 5.44 s and 3.22 s respectively. For English they are 5.46 s and 3.06 s. These results do not measure automatic detection or Windows dictation performance. Whisper Large v3 is offered for meetings and notes only.

- **Handy 4750U** uses the [Handy Models](https://github.com/handy-computer/models) FLEURS test data from the [T3 Code 0.1.18 catalog](https://github.com/pingdotgg/t3code/blob/v0.1.18/apps/server/src/speech/catalog.json). The time is twice the reference time per 30 seconds on an AMD Ryzen 4750U CPU. Error rates are language-specific, with character errors for Chinese. This is a separate test series. A missing measurement stays blank or is marked “Not tested”. For example, Whisper Turbo Q5 cannot inherit Q8 results.

## Updating the recommendation data

Run `python scripts/update-speech-catalog.py` to refresh [the embedded measurements](../rust/crates/audio/src/speech/models/handy.json). Pass a downloaded catalog path and `--check` to verify it offline. The importer checks the pinned catalog digest and matches exact file sizes and SHA-256 values against the [Resona manifest](../rust/crates/audio/src/speech/models.json). No data is fetched when the picker opens.

Russian and English keep their existing recommendations. For other dictation languages the [ranking](../rust/crates/audio/src/speech/models/reference.rs) adapts [T3’s policy](https://github.com/pingdotgg/t3code/blob/v0.1.18/packages/shared/src/speechRecommendationPolicy.json). Every checked language must be supported and measured. We balance the geometric mean error with the highest error and consider speed on one common CPU. Candidates below 20% error on each language have priority within 5 seconds per 30 seconds of speech, then 10 seconds, then by speed. If none qualify, Resona falls back to a compatible Parakeet Ultra or Whisper Turbo. This ranking applies to dictation only.

## Dictation on Windows

| Model | Download | Language | Errors | WER | Fixed language | Auto |
| --- | ---: | --- | ---: | ---: | ---: | ---: |
| GigaAM v4 E2E RNNT Q8_0 | 255 MB | Russian | 72 | **3.63%** | 37.771 s | 37.656 s |
| Parakeet Ultra Q8_0 | 740 MB | Russian | 86 | 4.33% | 63.747 s | 63.492 s |
| Telegram TinyASR INT4 | 39 MB | Russian | 97 | 4.89% | **10.721 s** | **19.544 s** |
| Parakeet Ultra Q8_0 | 740 MB | English | 114 | **5.24%** | 51.355 s | 50.391 s |
| GigaAM v4 E2E RNNT Q8_0 | 255 MB | English | 125 | 5.74% | 30.398 s | 32.224 s |
| Telegram TinyASR INT4 | 39 MB | English | 190 | 8.73% | **8.696 s** | **15.771 s** |

GigaAM v4 was the most accurate for Russian. TinyASR used 6.5 times less space and processed the Russian sample 3.5 times faster with a fixed language and 1.9 times faster with automatic detection. It made 25 more errors across 1,984 words. Parakeet Ultra was the most accurate for English. For short phrases in one language, setting the language explicitly in TinyASR saves time and reduces the risk of misidentification. We did not test Ukrainian.

The last two columns give total recognition time for all 100 clips. The Russian sample contains 1,208.46 seconds of audio and the English sample contains 993.94 seconds and 2,177 words. Each of the 12 runs returned 100 nonempty results. For each model and language, both modes produced the same total error count.

We used release builds on Windows x64, an Intel Core i7-14700KF and four CPU threads. Timing includes communication with the TinyASR process. It excludes model loading, disk reads, audio conversion, microphone capture, text insertion and the UI. Results on other CPUs or with GPU acceleration may differ.

## Meeting models and earlier Apple M5 measurements

Each cell gives the error count, WER and total recognition time. These measurements used the same samples, an Apple M5 with Metal and a fixed language.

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
2. Run each model on the same complete clips in filename order. Decode to 16 kHz mono signed 16-bit PCM, divide by 32,768 and use one session per run with [these weights](../rust/crates/audio/src/speech/models.json). For GGUF use transcribe-cpp 0.6.0 with segment timestamps and ru or en. Omit the language for automatic detection and GigaAM v3. For [TinyASR](https://github.com/dkaraush/tinyasr) use tinyasr 0.1.0 with built-in Silero VAD and beam width 4. In Auto mode TinyLID Fast identifies speech as en, ru or uk. Use valid timestamped segments joined with spaces or the full text if absent. Disable Resona's additional silence filtering and speaker separation.
3. Apply NFKC, lowercase both texts, replace ё with е, remove straight and curly apostrophes and split into runs of Unicode letters or numbers. Keep numbers as written. Sum word-level Levenshtein edits across clips and divide by the total number of reference words. All runs returned results for all 100 clips.
4. For meetings, calculate the letter grade from unrounded WER in percent. The exclusive upper bounds for A+, A, A−, B+, B, B−, C+, C, C− and D are 3.16, 3.97, 5, 6.3, 7.94, 10, 12.6, 15.85, 20 and 30. Higher rates receive F. Cloud models have no local score.
5. The dictation picker estimates seconds per minute of speech by multiplying total recognition time in seconds by 60, dividing by audio duration in seconds and rounding to two decimal places. Shorter is faster. For meetings, divide audio duration by recognition time. Meeting scores start at 1/5 and increase by one at 8×, 16×, 32× and 64× real time. Times on Apple M5 with Metal cover inference, excluding file conversion, model loading and disk writes. Other work was running concurrently. Hardware, load and recording length affect speed.

### Dictation benchmark tools

These are maintainer tools. When adding results, record the language, number of clips, reference words, audio duration, hardware, language mode, word errors and elapsed seconds in the [benchmark file](../rust/desktop/src/speech/benchmarks.json). Keep the SHA-256 of the measured weights in sync with [the model catalog](../rust/crates/audio/src/speech/models.json). If the weights change, collect new measurements before updating the hash. Resona withholds scores when the hashes differ.

Run `python rust/crates/audio/examples/score_fleurs.py test.tsv` to list the 100 filenames. Save each clip as `<name>.wav.pcm` in a separate directory for each language using FFmpeg with `-ac 1 -ar 16000 -f s16le`.

Build the [example](../rust/crates/audio/examples/fleurs.rs) and [TinyASR helper](../rust/crates/tinyasr) with the commands below. Copy `resona-tinyasr` from `rust/target/release` next to `fleurs` in `rust/crates/audio/target/release/examples`. Both files have an `.exe` extension on Windows. Supply the directories containing the installed models, speech libraries and PCM files. Choose `tinyasr`, `gigaam4` or `parakeet` and `ru`, `en` or `auto`. Save the output in UTF-8.

```sh
cargo build --manifest-path rust/Cargo.toml --locked --release -p resona-tinyasr
cargo build --manifest-path rust/crates/audio/Cargo.toml --locked --release --example fleurs
fleurs MODEL_DIR SPEECH_BUNDLE PCM_DIR tinyasr ru > results.jsonl
python rust/crates/audio/examples/score_fleurs.py test.tsv results.jsonl
```
