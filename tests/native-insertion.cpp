// Native Windows recipient; no text is ever sent to an existing application.
#include <windows.h>
#include <atomic>
std::atomic<int> clipboardWriteBudget{-1};
HANDLE WINAPI fixtureSetClipboardData(UINT format, HANDLE data) {
    if (clipboardWriteBudget == 0) {
        clipboardWriteBudget = -1;
        SetLastError(ERROR_NOT_ENOUGH_MEMORY);
        return nullptr;
    }
    if (clipboardWriteBudget > 0) --clipboardWriteBudget;
    return SetClipboardData(format, data);
}
#define SetClipboardData fixtureSetClipboardData
#include "../native/keys/Insertion.h"
#undef SetClipboardData
#include <iostream>
#include <stdexcept>
#include <algorithm>

namespace {
int edits = 0, ticks = 0;
LRESULT CALLBACK receive(HWND window, UINT message, WPARAM w, LPARAM l) {
    if (message == WM_COMMAND && HIWORD(w) == EN_CHANGE) ++edits;
    if (message == WM_TIMER) ++ticks;
    return DefWindowProcW(window, message, w, l);
}
void require(bool condition, const char* message) { if (!condition) throw std::runtime_error(message); }
template<class Predicate> void until(Predicate predicate, unsigned timeout = 4000) {
    const auto end = GetTickCount64() + timeout;
    for (;;) {
        MSG message{};
        while (PeekMessageW(&message, nullptr, 0, 0, PM_REMOVE)) {
            TranslateMessage(&message); DispatchMessageW(&message);
        }
        if (predicate()) return;
        require(GetTickCount64() < end, "Native insertion timed out");
        Sleep(5);
    }
}
std::wstring contents(HWND field) {
    std::wstring text(GetWindowTextLengthW(field) + 1, L'\0');
    const auto length = GetWindowTextW(field, text.data(), static_cast<int>(text.size()));
    text.resize(length);
    return text;
}
std::wstring clipboardText(HWND owner) {
    require(OpenClipboard(owner), "Cannot read fixture clipboard");
    const auto handle = GetClipboardData(CF_UNICODETEXT);
    const auto bytes = GlobalSize(handle);
    const auto data = static_cast<const wchar_t*>(GlobalLock(handle));
    std::wstring text = data ? std::wstring(data, wcsnlen(data, bytes / sizeof(wchar_t))) : L"";
    if (data) GlobalUnlock(handle);
    CloseClipboard();
    return text;
}
void sentinel(HWND owner, const std::wstring& text, UINT marker) {
    require(ClipboardData::text(text)->publish(owner), "Cannot publish fixture clipboard");
    require(OpenClipboard(owner), "Cannot open fixture clipboard");
    HGLOBAL data = GlobalAlloc(GMEM_MOVEABLE, sizeof(DWORD));
    *static_cast<DWORD*>(GlobalLock(data)) = 0x1234abcd;
    GlobalUnlock(data);
    const DWORD pixels[4] = {0xff112233, 0xff224466, 0xff335577, 0xff446688};
    HBITMAP bitmap = CreateBitmap(2, 2, 1, 32, pixels);
    const bool saved = SetClipboardData(marker, data) && SetClipboardData(CF_BITMAP, bitmap);
    CloseClipboard();
    require(saved, "Cannot seed rich clipboard formats");
}
}

int main() {
    const HWND previousWindow = GetForegroundWindow();
    OleInitialize(nullptr);
    WNDCLASSW cls{};
    cls.lpfnWndProc = receive;
    cls.hInstance = GetModuleHandleW(nullptr);
    cls.lpszClassName = L"ResonaInsertionFixture";
    RegisterClassW(&cls);
    const HWND window = CreateWindowExW(0, cls.lpszClassName, L"Resona isolated insertion test", WS_OVERLAPPEDWINDOW,
        150, 150, 620, 320, nullptr, nullptr, cls.hInstance, nullptr);
    const HWND first = CreateWindowExW(0, L"EDIT", L"", WS_CHILD | WS_VISIBLE | ES_MULTILINE | ES_AUTOVSCROLL,
        10, 10, 580, 110, window, nullptr, cls.hInstance, nullptr);
    const HWND second = CreateWindowExW(0, L"EDIT", L"", WS_CHILD | WS_VISIBLE | ES_MULTILINE,
        10, 140, 580, 100, window, nullptr, cls.hInstance, nullptr);
    SendMessage(first, EM_SETLIMITTEXT, 1000000, 0);
    auto original = ClipboardData::capture(window);
    if (!original) { DestroyWindow(window); OleUninitialize(); std::cerr << "Cannot preserve current clipboard; test skipped safely\n"; return 2; }
    const std::wstring prefix = L"Resona fixture " + std::to_wstring(GetTickCount64()) + L": ";
    const auto marker = RegisterClipboardFormatW(L"Resona isolated insertion sentinel");
    std::atomic<int> result{-1};
    auto insertion = std::make_unique<Insertion>([&](bool success) { result = success ? 1 : 0; });
    int status = 0;
    try {
        ShowWindow(window, SW_SHOWNORMAL);
        const DWORD foregroundThread = GetWindowThreadProcessId(GetForegroundWindow(), nullptr);
        const BOOL attached = AttachThreadInput(GetCurrentThreadId(), foregroundThread, TRUE);
        SetForegroundWindow(window); SetFocus(first);
        if (attached) AttachThreadInput(GetCurrentThreadId(), foregroundThread, FALSE);
        until([&] { return current().window == window && current().field == first; });
        SetTimer(window, 1, 20, nullptr);
        sentinel(window, prefix + L"original", marker);
        std::wstring payload = prefix;
        for (int i = 0; i < 2000; ++i) payload += L"Hello \u041f\u0440\u0438\u0432\u0435\u0442 \U0001f642 ";
        edits = 0;
        const auto started = GetTickCount64();
        insertion->submit(current(), payload, false);
        until([&] { return contents(first) == payload || result >= 0; });
        require(result != 0, "Instant native insertion returned miss");
        require(contents(first) == payload, "Instant payload differs in native receiver");
        const auto elapsed = GetTickCount64() - started;
        require(edits == 1, "Instant insertion emitted per-letter edit notifications");
        until([&] { return result >= 0; });
        require(result == 1, "Instant insertion failed");
        require(clipboardText(window) == prefix + L"original", "Text clipboard was not restored");
        require(IsClipboardFormatAvailable(marker) && IsClipboardFormatAvailable(CF_BITMAP), "Rich clipboard formats were lost");
        require(OpenClipboard(window), "Cannot verify restored formats");
        const HANDLE saved = GetClipboardData(marker);
        const auto savedValue = static_cast<DWORD*>(GlobalLock(saved));
        const bool markerMatches = savedValue && *savedValue == 0x1234abcd;
        if (savedValue) GlobalUnlock(saved);
        BITMAP bitmap{};
        const auto bitmapSize = GetObject(GetClipboardData(CF_BITMAP), sizeof(bitmap), &bitmap);
        CloseClipboard();
        require(markerMatches && bitmapSize && bitmap.bmWidth == 2 && bitmap.bmHeight == 2, "Rich clipboard payload changed");
        std::cout << "Instant: " << payload.size() << " UTF-16 units, one edit, " << elapsed << " ms; text/custom/bitmap restored\n";

        SetWindowTextW(first, L""); result = -1;
        insertion->submit(current(), prefix + L"new paste", false);
        until([&] { return !contents(first).empty() || result >= 0; });
        require(result != 0, "Second instant insertion was rejected");
        sentinel(window, prefix + L"newer copy", marker);
        until([&] { return result >= 0; });
        require(clipboardText(window) == prefix + L"newer copy", "Restoration overwrote a newer clipboard copy");

        SetWindowTextW(first, L""); result = -1;
        clipboardWriteBudget = 1;
        insertion->submit(current(), prefix + L"partial publish", false);
        until([&] { return result >= 0; });
        require(result == 0 && contents(first).empty() && clipboardText(window) == prefix + L"newer copy" &&
            IsClipboardFormatAvailable(marker) && IsClipboardFormatAvailable(CF_BITMAP), "Partial clipboard publication was not rolled back");

        SetWindowTextW(first, L""); result = -1;
        const auto target = current();
        SetFocus(second);
        const auto sequence = GetClipboardSequenceNumber();
        insertion->submit(target, prefix + L"wrong target", false);
        until([&] { return result >= 0; });
        require(result == 0 && contents(first).empty() && contents(second).empty() && sequence == GetClipboardSequenceNumber(), "Focus mismatch altered input or clipboard");

        SetFocus(first); result = -1; edits = 0;
        const std::wstring shortText = L"Hello \U0001f642\r\n\u041f\u0440\u0438\u0432\u0435\u0442.";
        const int beforeTicks = ticks;
        insertion->submit(current(), shortText, true);
        until([&] { return !contents(first).empty(); });
        require(contents(first).size() < shortText.size(), "Animated insertion was not gradual");
        until([&] { return result >= 0; });
        require(result == 1 && contents(first) == shortText && edits > 3 && ticks > beforeTicks + 2, "Unicode animation or responsive message loop failed");
        require(clipboardText(window) == prefix + L"newer copy", "Animation changed clipboard");

        SetWindowTextW(first, L""); result = -1;
        insertion->submit(current(), std::wstring(300, L'x'), true);
        until([&] { return contents(first).size() >= 3; });
        SetFocus(second);
        until([&] { return result >= 0; });
        require(result == 0 && contents(first).size() < 300 && contents(second).empty(), "Animation continued into a changed field");

        SetFocus(first); SetWindowTextW(first, L""); result = -1;
        insertion->submit(current(), std::wstring(300, L'x'), true);
        until([&] { return contents(first).size() >= 3; });
        insertion->cancel();
        until([&] { return result >= 0; });
        require(result == 0 && contents(first).size() < 300, "Animation cancellation failed");
        std::cout << "Newer clipboard, wrong target, Unicode/newline animation, focus change and cancellation passed\n";
    } catch (const std::exception& error) {
        std::cerr << error.what() << '\n'; status = 1;
    }
    insertion.reset();
    // Only our synthetic clipboard may be replaced during fixture cleanup.
    try {
        const auto sequence = GetClipboardSequenceNumber();
        const auto text = clipboardText(window);
        if (text.rfind(prefix, 0) == 0) require(original->publish(window, sequence), "Could not restore pre-test clipboard");
    } catch (const std::exception& error) { std::cerr << error.what() << '\n'; status = 1; }
    const bool returnFocus = GetForegroundWindow() == window;
    DestroyWindow(window);
    if (returnFocus && IsWindow(previousWindow)) SetForegroundWindow(previousWindow);
    original.reset();
    OleUninitialize();
    return status;
}
