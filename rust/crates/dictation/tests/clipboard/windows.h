#pragma once
// Test-only Win32 ABI. This directory precedes every SDK include path.
// Missing operations must fail to compile instead of reaching a real clipboard.
#include <cstdint>
#include <cstdlib>
#include <map>
#include <memory>
#include <string>
#include <vector>

using DWORD = uint32_t;
using UINT = unsigned;
using SIZE_T = size_t;
using CLIPFORMAT = uint16_t;
using Bytes = std::vector<uint8_t>;
using HANDLE = Bytes*;
using HGLOBAL = HANDLE;
using HENHMETAFILE = HANDLE;
using HWND = void*;
struct METAFILEPICT { HANDLE hMF; };
struct BITMAP { int bmWidthBytes, bmHeight; };
constexpr UINT CF_BITMAP = 2, CF_DSPBITMAP = 130, CF_PALETTE = 9,
    CF_ENHMETAFILE = 14, CF_DSPENHMETAFILE = 142, CF_METAFILEPICT = 3,
    CF_DSPMETAFILEPICT = 131, CF_OWNERDISPLAY = 128, CF_PRIVATEFIRST = 512,
    CF_PRIVATELAST = 767, CF_GDIOBJFIRST = 768, CF_GDIOBJLAST = 1023,
    CF_UNICODETEXT = 13, GMEM_MOVEABLE = 2, ERROR_SUCCESS = 0;
constexpr UINT history = 0xc001, cloud = 0xc002, html = 0xc003;

struct Board {
    HWND owner = nullptr, opened = nullptr;
    DWORD sequence = 1, error = 0;
    bool changed = false;
    UINT refuse = 0;
    UINT busyOnPublish = 0, busy = 0;
    std::map<UINT, std::unique_ptr<Bytes>> items;
};
inline Board board;

inline void SetLastError(DWORD error) { board.error = error; }
inline DWORD GetLastError() { return board.error; }
inline DWORD GetClipboardSequenceNumber() { return board.sequence; }
inline HWND GetClipboardOwner() { return board.owner; }
inline bool OpenClipboard(HWND owner) {
    if (board.busy) { --board.busy; return false; }
    if (board.opened) return false;
    board.opened = owner;
    return true;
}
inline void CloseClipboard() {
    if (board.changed && board.items.count(history)) board.busy=board.busyOnPublish;
    // Conversions on close can advance the sequence again.
    if (board.changed && board.items.count(CF_UNICODETEXT)) ++board.sequence;
    board.changed = false;
    board.opened = nullptr;
}
inline bool EmptyClipboard() {
    if (!board.opened) return false;
    board.owner = board.opened;
    board.items.clear();
    board.changed = true;
    ++board.sequence;
    return true;
}
inline HANDLE SetClipboardData(UINT format, HANDLE data) {
    if (!board.opened || board.refuse == format) return nullptr;
    board.items[format].reset(data);
    ++board.sequence;
    return data;
}
inline UINT EnumClipboardFormats(UINT previous) {
    auto item = board.items.upper_bound(previous);
    return item == board.items.end() ? 0 : item->first;
}
inline HANDLE GetClipboardData(UINT format) { return board.items.at(format).get(); }
inline UINT RegisterClipboardFormatW(const wchar_t* name) {
    const std::wstring value(name);
    if (value == L"CanIncludeInClipboardHistory") return history;
    if (value == L"CanUploadToCloudClipboard") return cloud;
    return 0;
}
inline HANDLE GlobalAlloc(UINT, SIZE_T n) { return new Bytes(n); }
inline void* GlobalLock(HANDLE h) { return h->data(); }
inline SIZE_T GlobalSize(HANDLE h) { return h->size(); }
inline void GlobalUnlock(HANDLE) {}
inline void GlobalFree(HANDLE h) { delete h; }
inline void DeleteObject(HANDLE h) { delete h; }
inline void DeleteEnhMetaFile(HANDLE h) { delete h; }
inline void DeleteMetaFile(HANDLE h) { delete h; }
inline bool GetObject(HANDLE, int, BITMAP*) { return false; }
inline HANDLE CopyEnhMetaFileW(HANDLE h, void*) { return new Bytes(*h); }
