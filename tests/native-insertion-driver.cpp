#include "../native/keys/Insertion.h"
#include <iostream>

int wmain(int argc, wchar_t** argv) {
    if (argc != 5) return 2;
    const HWND window = reinterpret_cast<HWND>(_wcstoui64(argv[1], nullptr, 10));
    const DWORD expectedPid = wcstoul(argv[2], nullptr, 10);
    DWORD pid = 0;
    GetWindowThreadProcessId(window, &pid);
    wchar_t title[100]{};
    GetWindowTextW(window, title, 100);
    if (!expectedPid || pid != expectedPid || std::wstring(title) != L"Resona synthetic Electron insertion") return 3;
    const HWND previous = GetForegroundWindow();
    const DWORD foregroundThread = GetWindowThreadProcessId(previous, nullptr);
    const BOOL attached = AttachThreadInput(GetCurrentThreadId(), foregroundThread, TRUE);
    const DWORD targetThread = GetWindowThreadProcessId(window, nullptr);
    const BOOL targetAttached = AttachThreadInput(GetCurrentThreadId(), targetThread, TRUE);
    SetForegroundWindow(window);
    SetActiveWindow(window);
    SetFocus(window);
    if (targetAttached) AttachThreadInput(GetCurrentThreadId(), targetThread, FALSE);
    if (attached) AttachThreadInput(GetCurrentThreadId(), foregroundThread, FALSE);
    for (unsigned attempt = 0; attempt < 50 && current().window != window; ++attempt) Sleep(10);
    const auto target = current();
    if (target.pid != expectedPid || target.window != window) {
        std::cerr << "Target activation failed expected=" << expectedPid << " actual=" << target.pid << " error=" << GetLastError() << '\n';
        return 4;
    }
    const DWORD thread = GetCurrentThreadId();
    MSG message{};
    PeekMessageW(&message, nullptr, 0, 0, PM_NOREMOVE);
    std::atomic<int> result{-1};
    {
        Insertion insertion([&](bool success) {
            result = success ? 0 : 5;
            PostThreadMessageW(thread, WM_APP, 0, 0);
        });
        insertion.submit(target, argv[4], std::wstring(argv[3]) == L"animated");
        const auto timer = SetTimer(nullptr, 0, 5000, nullptr);
        while (result < 0 && GetMessageW(&message, nullptr, 0, 0) > 0) {
            if (message.message == WM_TIMER) { result = 6; break; }
            TranslateMessage(&message); DispatchMessageW(&message);
        }
        KillTimer(nullptr, timer);
    }
    if (GetForegroundWindow() == window && IsWindow(previous)) SetForegroundWindow(previous);
    return result;
}
