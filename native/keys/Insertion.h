#pragma once
#include "Clipboard.h"
#include <atomic>
#include <chrono>
#include <functional>
#include <mutex>
#include <optional>
#include <thread>

struct Target {
    HWND window, field;
    DWORD pid;
    bool same(const Target& other) const {
        return window && field && window == other.window && field == other.field && pid == other.pid;
    }
};
inline Target current() {
    HWND hwnd = GetForegroundWindow();
    DWORD pid = 0;
    const DWORD thread = GetWindowThreadProcessId(hwnd, &pid);
    GUITHREADINFO info{sizeof(info)};
    if (!thread || !GetGUIThreadInfo(thread, &info)) return {};
    return {hwnd, info.hwndFocus, pid};
}
inline bool modifiersHeld() {
    for (const int key : {VK_SHIFT, VK_CONTROL, VK_MENU, VK_LWIN, VK_RWIN})
        if (GetAsyncKeyState(key) & 0x8000) return true;
    return false;
}

// Clipboard RPC and paced input never run inside the hook/message-loop thread.
class Insertion {
    struct Request { Target target; std::wstring text; bool animated; unsigned generation; };
    std::mutex mutex;
    HANDLE changed = CreateEventW(nullptr, TRUE, FALSE, nullptr);
    std::optional<Request> pending;
    std::atomic<unsigned> generation{0};
    std::atomic<bool> stopping{false};
    std::function<void(bool)> complete;
    HWND clipboardWindow = nullptr;
    std::thread worker;
    bool valid(const Request& request) const {
        return !stopping && request.generation == generation && request.target.same(current());
    }
    void wait(DWORD milliseconds) {
        const auto end = GetTickCount64() + milliseconds;
        do {
            const auto remaining = milliseconds == INFINITE ? INFINITE :
                static_cast<DWORD>(end > GetTickCount64() ? end - GetTickCount64() : 0);
            const DWORD reason = MsgWaitForMultipleObjects(1, &changed, FALSE, remaining, QS_ALLINPUT);
            if (reason == WAIT_OBJECT_0) ResetEvent(changed);
            MSG message{};
            while (PeekMessageW(&message, nullptr, 0, 0, PM_REMOVE)) {
                TranslateMessage(&message); DispatchMessageW(&message);
            }
            if (milliseconds == INFINITE || reason == WAIT_TIMEOUT) return;
        } while (!stopping && GetTickCount64() < end);
    }
    bool animated(const Request& request) {
        for (size_t i = 0; i < request.text.size();) {
            if (!valid(request) || modifiersHeld()) return false;
            const auto code = request.text[i++];
            const unsigned units = code >= 0xd800 && code <= 0xdbff && i < request.text.size() &&
                request.text[i] >= 0xdc00 && request.text[i] <= 0xdfff ? 2 : 1;
            for (unsigned unit = 0; unit < units; ++unit) {
                wchar_t character;
                if (code == L'\r' || code == L'\n') {
                    character = L'\r';
                    if (code == L'\r' && i < request.text.size() && request.text[i] == L'\n') ++i;
                } else {
                    character = unit ? request.text[i++] : code;
                }
                // SendInput is addressed to whichever control has focus when its
                // queued event is consumed. Targeted character delivery cannot
                // leak an in-flight character into a newly focused field.
                DWORD_PTR result = 0;
                const bool newline = character == L'\r';
                const LPARAM enter = 1 | (MapVirtualKeyW(VK_RETURN, MAPVK_VK_TO_VSC) << 16);
                if (newline && !SendMessageTimeoutW(request.target.field, WM_KEYDOWN, VK_RETURN, enter,
                        SMTO_ABORTIFHUNG | SMTO_BLOCK, 100, &result)) return false;
                if (!SendMessageTimeoutW(request.target.field, WM_CHAR, character, 1,
                        SMTO_ABORTIFHUNG | SMTO_BLOCK, 100, &result)) return false;
                if (newline && !SendMessageTimeoutW(request.target.field, WM_KEYUP, VK_RETURN, enter | 0xc0000000,
                        SMTO_ABORTIFHUNG | SMTO_BLOCK, 100, &result)) return false;
            }
            wait(12);
        }
        return true;
    }
    bool instant(const Request& request) {
        auto previous = ClipboardData::capture(clipboardWindow);
        for (unsigned attempt = 0; !previous && valid(request) && attempt < 30; ++attempt) {
            wait(10);
            previous = ClipboardData::capture(clipboardWindow);
        }
        if (!previous) return false;
        const DWORD before = previous->sequence;
        auto text = ClipboardData::text(request.text);
        if (!text || !valid(request) || modifiersHeld() || before != GetClipboardSequenceNumber()) return false;
        ClipboardData::Publication publication;
        const bool published = text->publish(clipboardWindow, before, &publication);
        bool sent = false;
        if (published && valid(request) && !modifiersHeld() && publication.sequence == GetClipboardSequenceNumber()) {
            INPUT events[4]{};
            for (auto& event : events) event.type = INPUT_KEYBOARD;
            events[0].ki.wVk = VK_CONTROL;
            events[1].ki.wVk = 'V';
            events[2].ki.wVk = 'V'; events[2].ki.dwFlags = KEYEVENTF_KEYUP;
            events[3].ki.wVk = VK_CONTROL; events[3].ki.dwFlags = KEYEVENTF_KEYUP;
            sent = SendInput(4, events, sizeof(INPUT)) == 4;
            if (!sent) SendInput(2, events + 2, sizeof(INPUT));
        }
        if (sent) wait(650);
        // A copy in another application wins. Never restore over its new data.
        for (unsigned attempt = 0; publication.changed && attempt < 30; ++attempt) {
            if (previous->restore(clipboardWindow, publication) || GetClipboardOwner() != clipboardWindow ||
                (publication.sequence && publication.sequence != GetClipboardSequenceNumber())) break;
            wait(10);
        }
        return sent;
    }
    void run() {
        const HRESULT initialized = OleInitialize(nullptr);
        clipboardWindow = CreateWindowExW(0, L"STATIC", L"Resona clipboard", 0, 0, 0, 0, 0, HWND_MESSAGE, nullptr, GetModuleHandleW(nullptr), nullptr);
        for (;;) {
            if (stopping) break;
            std::unique_lock lock(mutex);
            if (!pending) { lock.unlock(); wait(INFINITE); continue; }
            auto request = std::move(*pending);
            pending.reset();
            lock.unlock();
            // Let the shortcut's physical modifiers be released without faking
            // their key-up state. Any new key-down cancels this request.
            for (unsigned attempt = 0; modifiersHeld() && valid(request) && attempt < 30; ++attempt)
                wait(10);
            const bool success = SUCCEEDED(initialized) && valid(request) && !modifiersHeld() &&
                (request.animated ? animated(request) : instant(request));
            if (!stopping) complete(success);
        }
        if (clipboardWindow) DestroyWindow(clipboardWindow);
        if (SUCCEEDED(initialized)) OleUninitialize();
    }
public:
    explicit Insertion(std::function<void(bool)> callback) : complete(std::move(callback)), worker([this] { run(); }) {}
    ~Insertion() {
        stopping = true;
        SetEvent(changed);
        worker.join();
        CloseHandle(changed);
    }
    void cancel() { ++generation; SetEvent(changed); }
    void submit(Target target, std::wstring text, bool animated) {
        std::lock_guard lock(mutex);
        pending = Request{target, std::move(text), animated, ++generation};
        SetEvent(changed);
    }
};
