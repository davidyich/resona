"""Verify the shipped archives on their native runners and again before publication."""

import hashlib
import json
import plistlib
import re
import stat
import struct
import sys
import zipfile
from pathlib import Path, PurePosixPath


def require(condition, message):
    if not condition:
        raise ValueError(message)


def digest(data):
    return hashlib.sha256(data).hexdigest()


def verify_arm64_executable(app, name):
    # mach_header_64 begins with magic, cputype, cpusubtype, filetype.
    magic, cpu, subtype, kind = struct.unpack("<IIII", app.read(16))
    require((magic, cpu, kind) == (0xFEEDFACF, 0x0100000C, 2),
            f"{name}: Mach-O magic={magic:#x}, cpu={cpu:#x}, subtype={subtype:#x}, type={kind}")


def verify(version, platform, archive=None):
    require(re.fullmatch(r"\d+\.\d+\.\d+(?:-beta\.[1-9]\d*)?", version), "Unexpected GPUI version")
    test = "-beta." in version
    require(platform in ("mac-arm64", "win-x64"), "Unsupported platform")
    mac = platform == "mac-arm64"
    source = Path("releases", f"v{version}.md").read_text(encoding="utf-8")
    product = "Resona Test GPUI" if test else "Resona"
    bundle = f"{product}.app/Contents/"
    assets = bundle + "Resources/" if mac else ""
    target = "darwin-arm64-metal" if mac else "win32-x64-cpu-vulkan"
    pins = json.loads(Path("rust/crates/audio/src/speech/bundles.json").read_bytes())[target]
    prefix = "Resona-Test" if test else "Resona"
    with zipfile.ZipFile(archive or f"release/{prefix}-{version}-{platform}.zip") as z:
        seen = set()
        for item in z.infolist():
            name = item.filename
            path = PurePosixPath(name)
            require(not (path.is_absolute() or ".." in path.parts or "\\" in name
                         or ":" in name or stat.S_ISLNK(item.external_attr >> 16)), name)
            require(name.casefold() not in seen, f"Duplicate entry {name}")
            seen.add(name.casefold())
            require(not name.startswith("__MACOSX/") and not path.name.startswith("._"), name)
            if item.is_dir():
                continue
            require(not mac or name.startswith(bundle), name)
            require(not name.lower().endswith((".asar", ".node", "webview2loader.dll"))
                    and "electron framework.framework" not in name.lower(), name)
        require(z.testzip() is None, "Corrupt archive")
        notes = z.read(assets + "release-notes.md")
        require(notes.decode("utf-8").replace("\r\n", "\n") == source, "Release notes differ")
        speech = assets + "speech/"
        inventory = {name[len(speech):] for name in z.namelist()
                     if name.startswith(speech) and not name.endswith("/")}
        require(inventory == set(pins), f"Unexpected speech bundle entries: {inventory ^ set(pins)}")
        for name, pin in pins.items():
            data = z.read(assets + "speech/" + name)
            require(len(data) == pin["size"] and digest(data) == pin["sha256"], name)
        if mac:
            info = plistlib.loads(z.read(bundle + "Info.plist"))
            for key, value in {
                "CFBundleIdentifier": "run.devos.resona.test.gpui" if test else "run.devos.resona",
                "CFBundleExecutable": product,
                "CFBundleShortVersionString": version.split("-")[0],
                "ResonaVersion": version,
            }.items():
                require(info[key] == value, key)
            for name in (info["CFBundleExecutable"], "resona-cli", "resona-read", "resona-tinyasr"):
                file = bundle + "MacOS/" + name
                require(z.getinfo(file).external_attr >> 16 & 0o111, file)
                with z.open(file) as app:
                    verify_arm64_executable(app, file)
            for name in ("capture", "keys", "ffmpeg", "libresona_window.dylib"):
                require(z.getinfo(assets + "bin/" + name).file_size > 0, name)
        else:
            build = json.loads(z.read("build.json"))
            for key, value in {
                "configuration": "release", "channel": "Test" if test else "Stable", "version": version,
                "notes": digest(notes).upper(), "executable": digest(z.read("resona.exe")).upper(),
            }.items():
                require(build[key] == value, key)
            for name in ("resona.exe", "resona-cli.exe", "resona-read.exe", "resona-tinyasr.exe",
                         "bin/capture.exe", "bin/keys.exe", "bin/ffmpeg.exe", "bin/resona_window.dll"):
                with z.open(name) as app:
                    header = app.read(64)
                    require(header[:2] == b"MZ", name)
                    app.seek(struct.unpack_from("<I", header, 60)[0])
                    require(app.read(6) == b"PE\x00\x00\x64\x86", name)
        print(f"Verified Rust {version} {platform}, {len(seen)} entries")


if __name__ == "__main__":
    verify(*sys.argv[1:])
