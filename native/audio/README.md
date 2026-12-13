# Resona audio library

**English** · [Русский](README.ru.md)

Run `node native/audio/build.mjs` to build the release library for the current platform. It writes `native/bin/libresona_audio.dylib` on macOS arm64 or `native/bin/resona_audio.dll` on Windows x64. The build uses a stable Rust toolchain from `.artifacts/rust/cargo` if present, or Cargo on the system PATH. Cargo resolves dependencies from the checked-in lockfile. Runtime operations use caller-owned memory and require neither a subprocess nor network access.

For a Windows x64 cross-build on macOS, install the `x86_64-pc-windows-gnullvm` Rust target and put LLVM MinGW under `.artifacts/rust/llvm`, or set `CARGO_TARGET_X86_64_PC_WINDOWS_GNULLVM_LINKER` to its `x86_64-w64-mingw32-clang`. Run `node native/audio/build.mjs --target x86_64-pc-windows-gnullvm` to write `native/bin/win/resona_audio.dll`.

## C ABI

```c
int32_t resona_encode(const uint8_t *pcm, uint32_t byte_len, uint8_t *out, uint32_t capacity);
int32_t resona_decode(const uint8_t *flac, uint32_t byte_len, uint8_t *out, uint32_t capacity);
int32_t resona_mix(uint8_t *target, const uint8_t *pcm, uint32_t byte_len);
int32_t resona_peak(const uint8_t *pcm, uint32_t byte_len);
```

PCM is signed 16-bit little-endian mono at 16 kHz. Encode and decode return the number of bytes written. Allocate PCM length plus 64 KiB for 30-second FLAC encoding and use the persisted PCM sample count times two as the decoding capacity. Decode streams to EOF when the FLAC header has an unknown total sample count. Encode and decode require non-overlapping input and output buffers.

Mix adds the samples into `target` with saturation at the signed 16-bit limits and returns 0. Both mix buffers must have equal lengths. Peak returns a number from 0 to 32768. Empty PCM is accepted by mix and peak and returns 0.

Negative results indicate invalid arguments (`-1`), insufficient capacity (`-2`), malformed or incompatible FLAC (`-3`), or an internal codec failure (`-4`). Discard output on error.
