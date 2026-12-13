# Аудиобиблиотека Resona

[English](README.md) · **Русский**

Запустите `node native/audio/build.mjs`, чтобы собрать release-библиотеку для текущей платформы. Результат — `native/bin/libresona_audio.dylib` на macOS arm64 или `native/bin/resona_audio.dll` на Windows x64. Сборка использует стабильный Rust toolchain из `.artifacts/rust/cargo`, если он доступен, иначе Cargo из системного PATH. Cargo разрешает зависимости по lockfile из репозитория. Во время работы библиотека использует память, предоставленную вызывающей стороной, и не требует отдельного процесса или доступа к сети.

Для кросс-сборки Windows x64 на macOS установите Rust target `x86_64-pc-windows-gnullvm` и разместите LLVM MinGW в `.artifacts/rust/llvm` либо задайте `CARGO_TARGET_X86_64_PC_WINDOWS_GNULLVM_LINKER`, указав путь к `x86_64-w64-mingw32-clang`. Запустите `node native/audio/build.mjs --target x86_64-pc-windows-gnullvm`, чтобы получить `native/bin/win/resona_audio.dll`.

## C ABI

```c
int32_t resona_encode(const uint8_t *pcm, uint32_t byte_len, uint8_t *out, uint32_t capacity);
int32_t resona_decode(const uint8_t *flac, uint32_t byte_len, uint8_t *out, uint32_t capacity);
int32_t resona_mix(uint8_t *target, const uint8_t *pcm, uint32_t byte_len);
int32_t resona_peak(const uint8_t *pcm, uint32_t byte_len);
```

Формат PCM — знаковый 16-битный little-endian mono, 16 kHz. Encode и decode возвращают число записанных байтов. Для кодирования 30 секунд FLAC выделяйте размер PCM плюс 64 KiB; для декодирования используйте сохранённое число PCM samples, умноженное на два. Если заголовок FLAC не содержит общего числа samples, decode читает поток до EOF. Входной и выходной буферы encode и decode не должны пересекаться.

Mix складывает samples с содержимым `target`, ограничивает результат диапазоном знакового 16-битного числа и возвращает 0. Оба буфера mix должны иметь одинаковый размер. Peak возвращает число от 0 до 32768. Mix и peak принимают пустой PCM и возвращают 0.

Отрицательный результат означает некорректные аргументы (`-1`), недостаточную ёмкость (`-2`), повреждённый или несовместимый FLAC (`-3`) либо внутреннюю ошибку кодека (`-4`). При ошибке отбросьте содержимое выходного буфера.
