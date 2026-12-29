// Feed the original state machine in memory without an OS event source.
#include <cassert>
#include <cstdint>
#include <iostream>
#include <map>
#include <set>
#include <sstream>
#include <string>

#define CALLBACK
using DWORD = std::uint32_t;
using LPARAM = std::intptr_t;
using WPARAM = std::uintptr_t;
using LRESULT = std::intptr_t;
struct KBDLLHOOKSTRUCT { DWORD vkCode, scanCode, flags; };
constexpr DWORD VK_LWIN = 0x5b, VK_RWIN = 0x5c, VK_ESCAPE = 0x1b;
constexpr DWORD VK_LCONTROL = 0xa2, VK_RCONTROL = 0xa3, VK_LMENU = 0xa4, VK_RMENU = 0xa5;
constexpr DWORD VK_LSHIFT = 0xa0, VK_RSHIFT = 0xa1;
constexpr DWORD LLKHF_EXTENDED = 1, LLKHF_INJECTED = 16;
constexpr WPARAM WM_KEYDOWN = 0x100, WM_KEYUP = 0x101, WM_SYSKEYDOWN = 0x104;
constexpr int HC_ACTION = 0;

DWORD foreground = 42;
LRESULT CallNextHookEx(void *, int, WPARAM, LPARAM) { return 0; }
int GetForegroundWindow() { return 1; }
void GetWindowThreadProcessId(int, DWORD *id) { *id = foreground; }
using HWND = void*;
using UINT = unsigned;
using UINT_PTR = std::uintptr_t;
using ULONGLONG = std::uint64_t;
ULONGLONG clockMs = 0;
ULONGLONG GetTickCount64() { return clockMs; }
UINT_PTR nextTimer = 0;
UINT_PTR SetTimer(HWND, UINT_PTR, UINT, void(*)(HWND,UINT,UINT_PTR,DWORD)) {return ++nextTimer;}
void KillTimer(HWND, UINT_PTR) {}
bool missing = false;
struct Target {
    DWORD window, field;
    ULONGLONG focusDeadline = 0;
    bool sameWindow(const Target& t) const {return window && t.window == window;}
    bool same(const Target& t) const {return field && t.field == field && sameWindow(t);}
    bool waitingForFocus(const Target& t) const {return sameWindow(t) && !t.field;}
};
Target current() { return {foreground, missing ? 0 : foreground}; }
int menuMasks = 0;
void maskAltMenu() { ++menuMasks; }
struct Receiver {
    int canceled = 0;
    void cancel() { ++canceled; }
    bool blocksInjectedKey(const KBDLLHOOKSTRUCT&, WPARAM) { return false; }
} recipient;
auto insertion = &recipient;
bool insert(const std::string&) { std::abort(); }
// A hook sees the previous Windows state. A consumed down never reaches it.
std::set<DWORD> systemDown;
int GetAsyncKeyState(int vk) { return systemDown.count(vk) ? 0x8000 : 0; }

#include "shortcut.inc"

bool key(DWORD vk, DWORD scan, WPARAM action, DWORD flags = 0) {
    const KBDLLHOOKSTRUCT event{vk,scan,flags};
    const bool consumed = hook(HC_ACTION, action, reinterpret_cast<LPARAM>(&event)) == 1;
    if (!(flags & LLKHF_INJECTED)) {
        if (action == WM_KEYUP) systemDown.erase(vk);
        else if (!consumed) systemDown.insert(vk);
    }
    return consumed;
}

int main() {
    std::ostringstream events;
    auto output = std::cout.rdbuf(events.rdbuf());
    auto expect = [&](const char* lines) {
        assert(events.str() == lines);
        events.str("");
    };
    command("listen -1 6 32 1");
    assert(!key(VK_LCONTROL, 29, WM_KEYDOWN));
    assert(key(VK_LWIN, 91, WM_KEYDOWN, LLKHF_EXTENDED));
    assert(key(VK_LWIN, 91, WM_KEYDOWN, LLKHF_EXTENDED));
    assert(!key(VK_LCONTROL, 29, WM_KEYUP, LLKHF_INJECTED));
    expect("down 1\n");
    assert(held && targets.at(1).field == 42);
    cancelTargets();
    foreground = 91;
    assert(!key(VK_LCONTROL, 29, WM_KEYUP));
    assert(key(VK_LWIN, 91, WM_KEYUP, LLKHF_EXTENDED));
    expect("up 2\n");
    assert(targets.at(2).field == 91);
    foreground = 42;
    assert(!held && swallowed.empty() && pressedKeys.empty());

    assert(!key(VK_RWIN, 92, WM_KEYDOWN, LLKHF_EXTENDED));
    assert(key(VK_RCONTROL, 29, WM_KEYDOWN, LLKHF_EXTENDED));
    assert(key(VK_RWIN, 92, WM_KEYUP, LLKHF_EXTENDED));
    assert(key(VK_RCONTROL, 29, WM_KEYUP, LLKHF_EXTENDED));
    expect("down 3\nup 4\n");
    assert(menuMasks == 0);

    assert(!key(VK_LMENU, 56, WM_SYSKEYDOWN));
    assert(key('D', 32, WM_SYSKEYDOWN));
    assert(key('D', 32, WM_SYSKEYDOWN));
    assert(key('D', 32, WM_KEYUP));
    assert(!key(VK_LMENU, 56, WM_KEYUP));
    expect("toggle 5\n");
    assert(menuMasks == 1);

    command("capture 4 42");
    readKeys("32,66", captureKeys);
    readKeys("32", typingKeys);
    readKeys("66", functionKeys);
    assert(!key(VK_LSHIFT, 42, WM_KEYDOWN));
    assert(!key('D', 32, WM_KEYDOWN));
    assert(!key('D', 32, WM_KEYUP));
    assert(!key(VK_LSHIFT, 42, WM_KEYUP));
    assert(key(0x77, 66, WM_KEYDOWN));
    assert(key(0x77, 66, WM_KEYUP));
    expect("shortcut 4 66 0\n");

    command("capture 5 42");
    assert(key(VK_ESCAPE, 1, WM_KEYDOWN));
    assert(key(VK_ESCAPE, 1, WM_KEYUP));
    expect("shortcut 5 cancel\n");

    command("capture 6 42");
    foreground = 91;
    assert(!key('D', 32, WM_KEYDOWN));
    assert(!key('D', 32, WM_KEYUP));
    expect("shortcut 6 cancel\n");

    assert(!key(VK_LCONTROL, 29, WM_KEYDOWN));
    assert(key(VK_LWIN, 91, WM_KEYDOWN, LLKHF_EXTENDED));
    command("listen off");
    assert(!key(VK_LCONTROL, 29, WM_KEYUP));
    assert(key(VK_LWIN, 91, WM_KEYUP, LLKHF_EXTENDED));
    expect("down 6\ncancel\n");
    assert(!held && swallowed.empty() && pressedKeys.empty());
    assert(targets.empty());

    command("listen 32 1 66 0");
    assert(!key(VK_LMENU, 56, WM_SYSKEYDOWN));
    assert(key('D', 32, WM_SYSKEYDOWN));
    assert(!key(VK_LMENU, 56, WM_KEYUP));
    assert(key('D', 32, WM_KEYUP));
    expect("down 7\nup 8\n");
    assert(menuMasks == 2 && !held && pressedKeys.empty());

    // An ordinary Alt release and an unrelated Alt chord remain untouched.
    assert(!key(VK_LMENU, 56, WM_SYSKEYDOWN));
    assert(!key('X', 45, WM_SYSKEYDOWN));
    assert(!key('X', 45, WM_KEYUP));
    assert(!key(VK_LMENU, 56, WM_KEYUP));
    expect("");
    assert(menuMasks == 2);

    missing=true;
    rememberTarget();
    const auto timer = focusTimer;
    assert(timer && !targets.at(serial).field);
    retryFocus(nullptr, 0, timer, 0);
    assert(focusTimer == timer);
    missing=false;
    retryFocus(nullptr, 0, timer, 0);
    assert(!focusTimer && targets.at(serial).field == foreground);
    // A user action can change the logical field without changing its HWND.
    assert(!key('X', 45, WM_KEYDOWN));
    assert(!key('X', 45, WM_KEYUP));
    assert(targets.empty());
    missing=true;
    rememberTarget();
    missing=false;
    foreground=99;
    retryFocus(nullptr, 0, focusTimer, 0);
    assert(!focusTimer && !targets.at(serial).field && !targets.at(serial).focusDeadline);
    missing=true;
    rememberTarget();
    missing=false;
    clockMs+=700;
    retryFocus(nullptr, 0, focusTimer, 0);
    assert(!focusTimer && !targets.at(serial).field);
    missing=true;
    rememberTarget();
    const auto canceled=focusTimer;
    cancelTargets();
    missing=false;
    retryFocus(nullptr, 0, canceled, 0);
    assert(!focusTimer && targets.empty());

    command("listen -1 6 32 1");
    auto toggle = [&] {
        assert(!key(VK_LMENU, 56, WM_SYSKEYDOWN));
        assert(key('D', 32, WM_SYSKEYDOWN));
        assert(key('D', 32, WM_KEYUP));
        assert(!key(VK_LMENU, 56, WM_KEYUP));
        return serial;
    };
    for (DWORD destination : {42u, 73u}) {
        foreground = 42;
        const int start = toggle();
        foreground = 91;
        assert(!key(9, 15, WM_KEYDOWN));
        assert(!key(9, 15, WM_KEYUP));
        foreground = destination;
        cancelTargets(); // Click in the destination before stopping.
        const int stop = toggle();
        assert(!targets.count(start) && targets.at(stop).field == destination);
        cancelTargets(); // Another click after stopping must still invalidate it.
        assert(!targets.count(stop));
    }
    const int start = toggle();
    const auto stop = "overlay " + std::to_string(start) + " 17";
    cancelTargets();
    foreground = 42;
    overlayClick = {17, current()};
    command(stop);
    assert(targets.at(start).field == 42);
    assert(!overlayClick.owner);
    cancelTargets();
    overlayClick = {22, current()};
    command(stop);
    assert(targets.empty());
    overlayClick = {17, current()};
    foreground = 91;
    command(stop);
    assert(targets.empty());
    overlayClick = {17, current()};
    cancelTargets();
    command(stop);
    assert(targets.empty());
    // A desktop switch can hide a key-up from the hook. The stale Shift
    // must not disable either shortcut, but a real Shift must still win.
    events.str("");
    const int last = serial;
    assert(!key(VK_LSHIFT, 42, WM_KEYDOWN));
    assert(modifierTimer);
    checkModifiers(nullptr, 0, modifierTimer, 0);
    assert(!key(VK_LMENU, 56, WM_SYSKEYDOWN));
    assert(!key('D', 32, WM_SYSKEYDOWN));
    assert(!key('D', 32, WM_KEYUP));
    assert(!key(VK_LMENU, 56, WM_KEYUP));
    expect("");
    systemDown.erase(VK_LSHIFT);
    checkModifiers(nullptr, 0, modifierTimer, 0);
    assert(!modifierTimer);
    toggle();
    assert(!key(VK_RSHIFT, 54, WM_KEYDOWN));
    systemDown.erase(VK_RSHIFT);
    checkModifiers(nullptr, 0, modifierTimer, 0);
    assert(!key(VK_LCONTROL, 29, WM_KEYDOWN));
    assert(key(VK_LWIN, 91, WM_KEYDOWN, LLKHF_EXTENDED));
    checkModifiers(nullptr, 0, modifierTimer, 0);
    assert(held);
    assert(key(VK_LWIN, 91, WM_KEYDOWN, LLKHF_EXTENDED));
    assert(key(VK_LWIN, 91, WM_KEYUP, LLKHF_EXTENDED));
    assert(!key(VK_LCONTROL, 29, WM_KEYUP));
    assert(events.str() == "toggle " + std::to_string(last + 1) +
        "\ndown " + std::to_string(last + 2) + "\nup " + std::to_string(last + 3) + "\n");
    assert(!held && swallowed.empty() && pressedKeys.empty());
    // Both releases lost during a hold. Never paste at an inferred target.
    events.str("");
    assert(!key(VK_RWIN, 92, WM_KEYDOWN, LLKHF_EXTENDED));
    assert(key(VK_RCONTROL, 29, WM_KEYDOWN, LLKHF_EXTENDED));
    checkModifiers(nullptr, 0, modifierTimer, 0);
    assert(held);
    systemDown.clear();
    checkModifiers(nullptr, 0, modifierTimer, 0);
    assert(events.str() == "down " + std::to_string(serial) + "\ncancel\n");
    assert(!held && !modifierTimer && targets.empty() && swallowed.empty() && pressedKeys.empty());
    // The first release ended the hold normally but the second was lost.
    assert(!key(VK_LCONTROL, 29, WM_KEYDOWN));
    assert(key(VK_LWIN, 91, WM_KEYDOWN, LLKHF_EXTENDED));
    assert(!key(VK_LCONTROL, 29, WM_KEYUP));
    checkModifiers(nullptr, 0, modifierTimer, 0);
    assert(!held && !modifierTimer && targets.at(serial).field == foreground);
    assert(swallowed.empty() && pressedKeys.empty());
    // A desktop change can also hide the key-up of a consumed D.
    assert(!key(VK_LMENU, 56, WM_SYSKEYDOWN));
    assert(key('D', 32, WM_SYSKEYDOWN));
    const auto staleTimer = modifierTimer;
    systemDown.clear();
    resetShortcuts();
    assert(!modifierTimer && targets.empty() && swallowed.empty() && pressedKeys.empty());
    checkModifiers(nullptr, 0, staleTimer, 0);
    toggle();
    assert(!modifierTimer);
    std::cout.rdbuf(output);
}
