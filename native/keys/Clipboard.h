#pragma once
#include <windows.h>
#include <ole2.h>
#include <memory>
#include <optional>
#include <vector>
#include <string>
#include <cstring>
#include <chrono>
#include <thread>
#pragma comment(lib, "ole32.lib")
#pragma comment(lib, "gdi32.lib")

// Snapshot rendered handles, including rich text, images and registered formats.
// Restoration checks the sequence while holding the clipboard lock, so another
// application's copy cannot be overwritten between the check and EmptyClipboard.
class ClipboardData {
    struct Item { UINT format; HANDLE handle; };
    std::vector<Item> items;
    static void free(Item item) {
        switch (item.format) {
        case CF_BITMAP: case CF_DSPBITMAP: case CF_PALETTE:
            DeleteObject(item.handle); break;
        case CF_ENHMETAFILE: case CF_DSPENHMETAFILE:
            DeleteEnhMetaFile(static_cast<HENHMETAFILE>(item.handle)); break;
        case CF_METAFILEPICT: case CF_DSPMETAFILEPICT: {
            auto picture = static_cast<METAFILEPICT*>(GlobalLock(item.handle));
            if (picture) { DeleteMetaFile(picture->hMF); GlobalUnlock(item.handle); }
            GlobalFree(item.handle); break;
        }
        default: GlobalFree(item.handle);
        }
    }
    static HANDLE copy(Item item) {
        if (item.format == CF_ENHMETAFILE || item.format == CF_DSPENHMETAFILE)
            return CopyEnhMetaFileW(static_cast<HENHMETAFILE>(item.handle), nullptr);
        const auto format = item.format == CF_DSPBITMAP ? CF_BITMAP :
            item.format == CF_DSPMETAFILEPICT ? CF_METAFILEPICT : item.format;
        return OleDuplicateData(item.handle, static_cast<CLIPFORMAT>(format), 0);
    }
public:
    struct Publication { bool changed = false; DWORD sequence = 0; };
    DWORD sequence = 0;
    ~ClipboardData() { for (const auto& item : items) free(item); }
    static std::unique_ptr<ClipboardData> capture(HWND owner) {
        if (!OpenClipboard(owner)) return {};
        auto saved = std::make_unique<ClipboardData>();
        UINT format = 0;
        SIZE_T bytes = 0;
        bool complete = true;
        SetLastError(ERROR_SUCCESS);
        while ((format = EnumClipboardFormats(format)) != 0) {
            const HANDLE source = GetClipboardData(format);
            // Owner-display/private handles have no portable ownership contract.
            if (!source || format == CF_OWNERDISPLAY || (format >= CF_PRIVATEFIRST && format <= CF_PRIVATELAST) ||
                (format >= CF_GDIOBJFIRST && format <= CF_GDIOBJLAST)) {
                complete = false; break;
            }
            if (format == CF_BITMAP || format == CF_DSPBITMAP) {
                BITMAP bitmap{};
                if (!GetObject(source, sizeof(bitmap), &bitmap)) { complete = false; break; }
                bytes += static_cast<SIZE_T>(bitmap.bmWidthBytes) * std::abs(bitmap.bmHeight);
            } else if (format != CF_PALETTE && format != CF_ENHMETAFILE && format != CF_DSPENHMETAFILE) {
                bytes += GlobalSize(source);
            }
            const HANDLE cloned = bytes <= 128 * 1024 * 1024 && saved->items.size() < 256 ? copy({format, source}) : nullptr;
            if (!cloned) { complete = false; break; }
            saved->items.push_back({format, cloned});
            SetLastError(ERROR_SUCCESS);
        }
        if (GetLastError() != ERROR_SUCCESS) complete = false;
        saved->sequence = GetClipboardSequenceNumber();
        CloseClipboard();
        return complete ? std::move(saved) : nullptr;
    }
    static std::unique_ptr<ClipboardData> text(const std::wstring& text) {
        auto data = std::make_unique<ClipboardData>();
        auto add = [&](UINT format, const void* value, SIZE_T size) {
            HGLOBAL memory = GlobalAlloc(GMEM_MOVEABLE, size);
            if (!memory) return false;
            void* target = GlobalLock(memory);
            if (!target) { GlobalFree(memory); return false; }
            memcpy(target, value, size);
            GlobalUnlock(memory);
            data->items.push_back({format, memory});
            return true;
        };
        if (!add(CF_UNICODETEXT, text.c_str(), (text.size() + 1) * sizeof(wchar_t))) return {};
        const DWORD no = 0;
        if (!add(RegisterClipboardFormatW(L"CanIncludeInClipboardHistory"), &no, sizeof(no)) ||
            !add(RegisterClipboardFormatW(L"CanUploadToCloudClipboard"), &no, sizeof(no))) return {};
        return data;
    }
    bool publish(HWND owner, std::optional<DWORD> expected = std::nullopt, Publication* result = nullptr, HWND expectedOwner = nullptr) const {
        std::vector<Item> prepared;
        for (const auto& item : items) {
            const HANDLE handle = copy(item);
            if (!handle) { for (const auto& ready : prepared) free(ready); return false; }
            prepared.push_back({item.format, handle});
        }
        bool success = false;
        if (OpenClipboard(owner)) {
            if ((!expected || *expected == GetClipboardSequenceNumber()) &&
                (!expectedOwner || GetClipboardOwner() == expectedOwner) && EmptyClipboard()) {
                if (result) result->changed = true;
                success = true;
                for (auto& item : prepared) {
                    if (SetClipboardData(item.format, item.handle)) item.handle = nullptr;
                    else success = false;
                }
            }
            CloseClipboard();
            // Closing a newly published Unicode clipboard can synthesize ANSI,
            // OEM and locale formats and advance its sequence. Read the final
            // sequence under a fresh lock, only while this window still owns it.
            if (result && result->changed) {
                // Clipboard listeners often open it on WM_CLIPBOARDUPDATE.
                // Retry only the ownership check, never the paste itself.
                bool locked = OpenClipboard(owner);
                for (int i = 0; !locked && i < 12 && GetClipboardOwner() == owner; ++i) {
                    std::this_thread::sleep_for(std::chrono::milliseconds(10));
                    locked = OpenClipboard(owner);
                }
                if (locked) {
                    if (GetClipboardOwner() == owner) result->sequence = GetClipboardSequenceNumber();
                    else success = false;
                    CloseClipboard();
                } else success = false;
            }
        }
        for (const auto& item : prepared) if (item.handle) free(item);
        return success;
    }
    bool restore(HWND owner, Publication publication) const {
        if (!publication.changed) return true;
        return publish(owner, publication.sequence ? std::optional<DWORD>(publication.sequence) : std::nullopt, nullptr, owner);
    }
};
