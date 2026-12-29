#pragma once
#include "Clipboard.h"
#include <atomic>
#include <chrono>
#include <cstdint>
#include <cwchar>
#include <functional>
#include <mutex>
#include <optional>
#include <thread>

struct Target {
    HWND window, field;
    DWORD pid, thread;
    DWORD fieldPid = pid, fieldThread = thread;
    uint64_t focusDeadline = 0;
    bool suspended = false;
    bool sameWindow(const Target& other) const {
        return window && window == other.window && pid == other.pid && thread == other.thread;
    }
    bool sameField(const Target& other) const {
        return field && field == other.field && fieldPid == other.fieldPid &&
            fieldThread == other.fieldThread && sameWindow(other);
    }
    bool same(const Target& other) const {
        return !other.suspended && sameField(other);
    }
    bool waitingForFocus(const Target& other) const {
        return (!other.field && sameWindow(other)) || (other.suspended && sameField(other));
    }
};
inline Target current() {
    HWND hwnd = GetForegroundWindow();
    DWORD pid = 0;
    const DWORD thread = GetWindowThreadProcessId(hwnd, &pid);
    GUITHREADINFO info{sizeof(info)};
    if (!thread) return {};
    // The foreground can switch before its input queue catches up. Preserve
    // only the foreground identity while the old window still owns focus.
    const Target windowOnly{hwnd, nullptr, pid, thread};
    if (!GetGUIThreadInfo(thread, &info) || !info.hwndFocus ||
        GetAncestor(info.hwndFocus, GA_ROOT) != hwnd) return windowOnly;
    DWORD owner = 0;
    // An embedded editor can share the input queue but have a different UI
    // thread or process. Pin both identities and the parent/child relationship.
    const DWORD fieldThread = GetWindowThreadProcessId(info.hwndFocus, &owner);
    if (!fieldThread || !owner) return windowOnly;
    // Pin an already identifiable editor even during Alt menu activation.
    // It cannot receive text until the same field reports active again.
    const bool suspended = info.hwndActive != hwnd ||
        (info.flags & (GUI_INMENUMODE | GUI_SYSTEMMENUMODE | GUI_POPUPMENUMODE));
    return {hwnd, info.hwndFocus, pid, thread, owner, fieldThread, 0, suspended};
}
inline bool modifiersHeld() {
    for (const int key : {VK_SHIFT, VK_CONTROL, VK_MENU, VK_LWIN, VK_RWIN})
        if (GetAsyncKeyState(key) & 0x8000) return true;
    return false;
}

// Clipboard RPC and paced input never run inside the hook/message-loop thread.
enum class InsertResult { Sent, Focus, Modifier, Clipboard, Delivery };
class Insertion {
    struct Request { Target target; std::wstring text; bool animated; unsigned generation; int id; };
    std::mutex mutex;
    HANDLE changed = CreateEventW(nullptr, TRUE, FALSE, nullptr);
    std::optional<Request> pending;
    // SendInput queues keys for the foreground application. Allow precisely
    // one paste through the keyboard hook, only while the target still matches.
    struct Paste {
        Target target;
        unsigned generation;
        DWORD sequence;
        ULONG_PTR tag;
        std::optional<bool> accepted;
    };
    const bool hasHook;
    const ULONG_PTR tagPrefix = static_cast<ULONG_PTR>(GetCurrentProcessId()) << 32;
    DWORD serial = 0;
    std::optional<Paste> paste;
    std::atomic<unsigned> generation{0};
    std::atomic<bool> stopping{false};
    std::function<void(int, InsertResult)> complete;
    InsertResult failure = InsertResult::Focus; // worker thread only
    HWND clipboardWindow = nullptr;
    std::thread worker;
    bool valid(const Request& request) const {
        return !stopping && request.generation == generation && request.target.same(current());
    }
    bool ready(Request& request) {
        const auto start = GetTickCount64();
        while (!stopping && request.generation == generation) {
            const auto focused = current();
            const auto now = GetTickCount64();
            if (!request.target.field) {
                // A fast transcript may beat the hook's focus timer. Inherit
                // its original deadline, never a new window or a later click.
                if (!request.target.sameWindow(focused) || now >= request.target.focusDeadline) return false;
                if (focused.field) request.target = focused;
            }
            if (request.target.same(focused)) {
                if (!modifiersHeld()) return true;
                if (now - start >= 2000) {
                    failure = InsertResult::Modifier;
                    return false;
                }
            } else if (!request.target.waitingForFocus(focused) || now - start >= 650) {
                return false;
            }
            wait(10);
        }
        return false;
    }
    void wait(DWORD milliseconds) {
        const auto end = GetTickCount64() + milliseconds;
        do {
            const auto now = GetTickCount64();
            const auto remaining = milliseconds == INFINITE ? INFINITE :
                static_cast<DWORD>(end > now ? end - now : 0);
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
        failure = InsertResult::Delivery;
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
    bool dispatchPaste(const Request& request, DWORD sequence) {
        wchar_t name[64]{};
        if (!GetClassNameW(request.target.field, name, 64) || !valid(request) || modifiersHeld() ||
            GetClipboardSequenceNumber() != sequence || GetClipboardOwner() != clipboardWindow)
            return false;
        failure = InsertResult::Delivery;
        if (!_wcsicmp(name, L"Edit") || !_wcsicmp(name, L"RichEdit") ||
            !_wcsicmp(name, L"RichEdit20W") || !_wcsicmp(name, L"RichEdit50W")) {
            DWORD_PTR result = 0;
            return SendMessageTimeoutW(request.target.field, WM_PASTE, 0, 0,
                SMTO_ABORTIFHUNG | SMTO_BLOCK | SMTO_ERRORONEXIT, 500, &result) != 0;
        }
        if (!hasHook) return false;
        const ULONG_PTR tag = tagPrefix | ++serial;
        {
            std::lock_guard lock(mutex);
            paste = Paste{request.target, request.generation, sequence, tag, std::nullopt};
        }
        INPUT events[4]{};
        for (auto& event : events) event.type = INPUT_KEYBOARD;
        events[0].ki.wVk = VK_CONTROL;
        events[1].ki.wVk = 'V'; events[1].ki.dwExtraInfo = tag;
        events[2].ki.wVk = 'V'; events[2].ki.dwFlags = KEYEVENTF_KEYUP;
        events[3].ki.wVk = VK_CONTROL; events[3].ki.dwFlags = KEYEVENTF_KEYUP;
        const auto count = SendInput(4, events, sizeof(INPUT));
        if (count == 2) SendInput(2, events + 2, sizeof(INPUT));
        else if (count == 1 || count == 3) SendInput(1, events + 3, sizeof(INPUT));
        // The hook can run after SendInput returns. Never keep a permit
        // alive after the clipboard has been restored.
        std::unique_lock lock(mutex);
        for (unsigned i = 0; count >= 2 && !paste->accepted && !stopping && i < 30; ++i) {
            lock.unlock();
            wait(10);
            lock.lock();
        }
        const bool sent = paste->accepted.value_or(false);
        paste.reset();
        return sent;
    }
    bool instant(const Request& request) {
        failure = InsertResult::Clipboard;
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
        bool published = text->publish(clipboardWindow, before, &publication);
        for (int i = 0; !published && !publication.changed && i < 20 &&
                before == GetClipboardSequenceNumber() && valid(request) && !modifiersHeld(); ++i) {
            wait(10);
            if (!valid(request) || modifiersHeld()) return false;
            published = text->publish(clipboardWindow, before, &publication);
        }
        const bool sent = published && dispatchPaste(request, publication.sequence);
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
            // Wait off the hook thread, before touching the clipboard. Once
            // dispatch starts never retry a paste that might have succeeded.
            failure = InsertResult::Focus;
            const bool success = SUCCEEDED(initialized) && ready(request) &&
                (request.animated ? animated(request) : clipboardWindow && instant(request));
            if (!stopping) complete(request.id, success ? InsertResult::Sent : valid(request) ? failure : InsertResult::Focus);
        }
        if (clipboardWindow) DestroyWindow(clipboardWindow);
        if (SUCCEEDED(initialized)) OleUninitialize();
    }
public:
    explicit Insertion(std::function<void(int, InsertResult)> callback, bool hasHook = false)
        : hasHook(hasHook), complete(std::move(callback)), worker([this] { run(); }) {}
    ~Insertion() {
        stopping = true;
        SetEvent(changed);
        worker.join();
        CloseHandle(changed);
    }
    void cancel() { ++generation; SetEvent(changed); }
    bool blocksInjectedKey(const KBDLLHOOKSTRUCT& key, WPARAM message) {
        if (key.vkCode != 'V' || (message != WM_KEYDOWN && message != WM_SYSKEYDOWN) ||
            (key.dwExtraInfo >> 32) != GetCurrentProcessId()) return false;
        std::lock_guard lock(mutex);
        if (!paste || paste->tag != key.dwExtraInfo || paste->accepted) return true;
        const bool allowed = !stopping && paste->generation == generation &&
            paste->target.same(current()) && GetClipboardOwner() == clipboardWindow &&
            GetClipboardSequenceNumber() == paste->sequence;
        paste->accepted = allowed;
        return !allowed;
    }
    bool submit(int id, Target target, std::wstring text, bool animated) {
        std::lock_guard lock(mutex);
        if (stopping || pending) return false;
        pending = Request{target, std::move(text), animated, generation.load(), id};
        SetEvent(changed);
        return true;
    }
};
