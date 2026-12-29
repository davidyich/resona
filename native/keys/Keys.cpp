#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#include <wincrypt.h>
#include <iostream>
#include <thread>
#include <map>
#include <set>
#include <sstream>
#include <vector>
#include <string>
#pragma comment(lib, "crypt32.lib")

#include "Insertion.h"
std::unique_ptr<Insertion> insertion;

// A swallowed Alt shortcut otherwise looks like a lone Alt press to the
// application, opening its menu and taking focus away from the editor.
void maskAltMenu() {
    INPUT mask[2]{};
    for (auto& event : mask) {
        event.type = INPUT_KEYBOARD;
        event.ki.wVk = 0xe8; // unassigned virtual key, no text or command
    }
    mask[1].ki.dwFlags = KEYEVENTF_KEYUP;
    if (SendInput(2, mask, sizeof(INPUT)) == 1) SendInput(1, mask + 1, sizeof(INPUT));
}

std::map<int,Target> targets;
struct OverlayClick {
    DWORD owner;
    Target field;
};
OverlayClick overlayClick{};
int serial = 0;
int trigger = -1, triggerMask = 0, handsFree = -1, handsFreeMask = 0;
bool held = false;
std::set<int> swallowed;
// A suppressed key-down is invisible to GetAsyncKeyState. Remember which
// presses we passed to Windows, independently of suppressing their key-up.
struct Press { int scan; bool suppressed = false; };
std::map<DWORD, Press> pressedKeys;
constexpr DWORD modifierKeys[] = {VK_LMENU, VK_RMENU, VK_LCONTROL, VK_RCONTROL,
    VK_LWIN, VK_RWIN, VK_LSHIFT, VK_RSHIFT};
UINT_PTR modifierTimer = 0;
std::set<int> captureKeys, functionKeys, typingKeys;
int captureSession = 0;
DWORD capturePid = 0;
UINT_PTR focusTimer = 0;

void stopFocusTimer() {
    if (focusTimer) KillTimer(nullptr, focusTimer);
    focusTimer = 0;
}

void cancelTargets() {
    stopFocusTimer();
    overlayClick = {};
    targets.clear();
    if (insertion) insertion->cancel();
}

// Retry a missing field only while the same window stays active and before
// any intervening user input. Do not block the low-level keyboard hook.
void CALLBACK retryFocus(HWND, UINT, UINT_PTR timer, DWORD) {
    if (!focusTimer || timer != focusTimer) return;
    auto it = targets.find(serial);
    if (it != targets.end() && GetTickCount64() < it->second.focusDeadline) {
        const auto now = current();
        if (it->second.waitingForFocus(now)) return;
        if (it->second.sameWindow(now)) it->second = now;
        else it->second.focusDeadline = 0;
    }
    stopFocusTimer();
}

void rememberTarget() {
    stopFocusTimer();
    overlayClick = {};
    const auto target = current();
    targets[++serial] = target;
    targets.erase(serial - 16);
    if (target.window && !target.field) {
        targets.at(serial).focusDeadline = GetTickCount64() + 650;
        focusTimer = SetTimer(nullptr, 0, 20, retryFocus);
    }
}

int modifiers() {
    const auto pressed = [](int key) { return pressedKeys.count(key) != 0; };
    int mask = 0;
    if (pressed(VK_LMENU) || pressed(VK_RMENU)) mask |= 1;
    if (pressed(VK_LCONTROL) || pressed(VK_RCONTROL)) mask |= 2;
    if (pressed(VK_LWIN) || pressed(VK_RWIN)) mask |= 4;
    if (pressed(VK_LSHIFT) || pressed(VK_RSHIFT)) mask |= 8;
    return mask;
}

void stopModifierTimer() {
    if (modifierTimer) KillTimer(nullptr, modifierTimer);
    modifierTimer = 0;
}

void resetShortcuts() {
    stopModifierTimer();
    pressedKeys.clear();
    swallowed.clear();
    cancelTargets();
    if (held) std::cout << "cancel" << std::endl;
    held = false;
}

// Another hook or a desktop switch can hide a release. Check only modifiers
// seen by this listener, outside the hook, after Windows updates their state.
void CALLBACK checkModifiers(HWND, UINT, UINT_PTR timer, DWORD) {
    if (!modifierTimer || timer != modifierTimer) return;
    for (DWORD vk : modifierKeys) {
        const auto key = pressedKeys.find(vk);
        if (key == pressedKeys.end()) continue;
        if (!key->second.suppressed) {
            if (GetAsyncKeyState(vk) & 0x8000) continue;
        } else {
            // Only Ctrl+Win consumes a modifier down. Once its partner is
            // gone, a missing release must not poison the next shortcut.
            if ((modifiers() & 6) == 6) continue;
        }
        swallowed.erase(key->second.scan);
        pressedKeys.erase(key);
    }
    const int mask = modifiers();
    if (held && (mask & triggerMask) != triggerMask) resetShortcuts();
    else if (!mask) stopModifierTimer();
}

void watchModifiers(int mask) {
    if (!mask) stopModifierTimer();
    else if (!modifierTimer) modifierTimer = SetTimer(nullptr, 0, 120, checkModifiers);
}

void finishCapture(const std::string& result) {
    std::cout << "shortcut " << captureSession << " " << result << std::endl;
    captureSession = 0;
}

LRESULT CALLBACK hook(int n, WPARAM w, LPARAM l) {
    const auto pass = [=] { return CallNextHookEx(nullptr, n, w, l); };
    if (n != HC_ACTION) return pass();
    const auto key = reinterpret_cast<const KBDLLHOOKSTRUCT*>(l);
    if (key->flags & LLKHF_INJECTED)
        return insertion && insertion->blocksInjectedKey(*key, w) ? 1 : pass();

    const bool down = w == WM_KEYDOWN || w == WM_SYSKEYDOWN;
    const int code = key->scanCode | ((key->flags & LLKHF_EXTENDED) ? 0x100 : 0);
    const bool repeated = down && pressedKeys.count(key->vkCode);
    if (down) pressedKeys.try_emplace(key->vkCode, Press{code});
    else pressedKeys.erase(key->vkCode);
    const int mask = modifiers();
    watchModifiers(mask);
    if (held && !down && (code == trigger || (mask & triggerMask) != triggerMask)) {
        held = false;
        rememberTarget();
        std::cout << "up " << serial << std::endl;
    }
    if (swallowed.count(code)) {
        if (!down) swallowed.erase(code);
        return 1;
    }
    const auto suppress = [&] {
        pressedKeys.at(key->vkCode).suppressed = true;
        swallowed.insert(code);
    };
    if (captureSession) {
        DWORD foreground = 0;
        GetWindowThreadProcessId(GetForegroundWindow(), &foreground);
        if (foreground != capturePid) {
            finishCapture("cancel");
        } else if (down && !repeated) {
            if (key->vkCode == VK_ESCAPE && mask == 0) {
                finishCapture("cancel");
            } else if (mask == 6 && (key->vkCode == VK_LWIN || key->vkCode == VK_RWIN ||
                       key->vkCode == VK_LCONTROL || key->vkCode == VK_RCONTROL)) {
                if (pressedKeys.count(VK_LWIN)) swallowed.insert(0x15b);
                if (pressedKeys.count(VK_RWIN)) swallowed.insert(0x15c);
                finishCapture("-1 6");
            } else if (captureKeys.count(code) && (mask || functionKeys.count(code))
                       && (mask != 8 || !typingKeys.count(code))) {
                finishCapture(std::to_string(code) + " " + std::to_string(mask));
            } else {
                return pass();
            }
            suppress();
            return 1;
        }
        return pass();
    }

    if (!down || repeated) return pass();
    const bool modifierKey = key->vkCode == VK_LWIN || key->vkCode == VK_RWIN ||
        key->vkCode == VK_LCONTROL || key->vkCode == VK_RCONTROL;
    const auto matches = [=](int configuredCode, int configuredMask) {
        return mask == configuredMask && (configuredCode == code || (configuredCode == -1 && modifierKey));
    };
    if (matches(handsFree, handsFreeMask)) {
        suppress();
        if (mask == 1) maskAltMenu();
        if (handsFree == -1) {
            if (pressedKeys.count(VK_LWIN)) swallowed.insert(0x15b);
            if (pressedKeys.count(VK_RWIN)) swallowed.insert(0x15c);
        }
        rememberTarget();
        std::cout << "toggle " << serial << std::endl;
        return 1;
    }
    if (matches(trigger, triggerMask)) {
        held = true;
        suppress();
        if (mask == 1) maskAltMenu();
        // A Windows key pressed first must not open Start when the chord ends.
        if (trigger == -1) {
            if (pressedKeys.count(VK_LWIN)) swallowed.insert(0x15b);
            if (pressedKeys.count(VK_RWIN)) swallowed.insert(0x15c);
        }
        rememberTarget();
        std::cout << "down " << serial << std::endl;
        return 1;
    }
    // Modern editors can share a single HWND between multiple fields.
    // A real key press invalidates the remembered field even before the
    // transcription result has reached the insertion worker.
    if (!modifierKey && key->vkCode != VK_LMENU && key->vkCode != VK_RMENU &&
        key->vkCode != VK_LSHIFT && key->vkCode != VK_RSHIFT) cancelTargets();
    return pass();
}

bool insert(const std::string& line) {
    const auto sep = line.find(' ');
    const int id = atoi(line.c_str());
    auto target = targets.extract(id);
    if (target.empty() || sep == std::string::npos) return false;
    auto data = line.substr(sep+1);
    bool animated = false;
    const auto modeEnd = data.find(' ');
    if (modeEnd != std::string::npos) {
        const auto mode = data.substr(0, modeEnd);
        if (mode != "instant" && mode != "animated") return false;
        animated = mode == "animated";
        data = data.substr(modeEnd + 1);
    }
    DWORD length = static_cast<DWORD>(data.size());
    std::vector<BYTE> bytes(length);
    if (!CryptStringToBinaryA(data.c_str(),length,CRYPT_STRING_BASE64,bytes.data(),&length,nullptr,nullptr)) return false;
    auto utf8 = reinterpret_cast<char*>(bytes.data());
    int count = MultiByteToWideChar(CP_UTF8,MB_ERR_INVALID_CHARS,utf8,length,nullptr,0);
    if (!count) return false;
    std::wstring text(count,L'\0');
    MultiByteToWideChar(CP_UTF8,0,utf8,length,text.data(),count);
    if (id == serial) stopFocusTimer();
    // The insertion worker checks the same window and field even if the
    // transcript arrives before Windows has assigned keyboard focus.
    return insertion->submit(id, target.mapped(), std::move(text), animated);
}

void readKeys(const char* list, std::set<int>& allowed) {
    std::istringstream input(list);
    std::string code;
    while (std::getline(input, code, ',')) allowed.insert(std::stoi(code));
}

void command(const std::string& line) {
    std::istringstream input(line);
    std::string verb;
    input >> verb;
    if (verb == "listen") {
        int nextTrigger = -2, nextMask = 0, nextHandsFree = -2, nextHandsFreeMask = 0;
        input >> nextTrigger >> nextMask >> nextHandsFree >> nextHandsFreeMask;
        if (trigger != nextTrigger || triggerMask != nextMask || handsFree != nextHandsFree || handsFreeMask != nextHandsFreeMask) {
            if (held) std::cout << "cancel" << std::endl;
            cancelTargets();
            held = false;
            trigger = nextTrigger;
            triggerMask = nextMask;
            handsFree = nextHandsFree;
            handsFreeMask = nextHandsFreeMask;
        }
    } else if (verb == "overlay") {
        int id = 0;
        DWORD owner = 0;
        input >> id >> owner;
        // Only a confirmed Stop click can attach this snapshot. Never
        // fetch a new foreground field on receipt of the transcript.
        targets.erase(id);
        if (id > 0 && id <= serial && owner && owner == overlayClick.owner &&
            overlayClick.field.same(current())) targets[id] = overlayClick.field;
        overlayClick = {};
    } else if (verb == "capture") {
        cancelTargets();
        if (held) std::cout << "cancel" << std::endl;
        held = false;
        captureSession = 0;
        capturePid = 0;
        input >> captureSession >> capturePid;
    } else if (!insert(line)) {
        const int id = std::atoi(verb.c_str());
        if (id > 0) std::cout << "delivery " << id << " focus" << std::endl;
        else std::cout << "miss" << std::endl;
    }
}

int main(int argc, char** argv) {
    const std::string mode = argc > 1 ? argv[1] : "";
    if (argc == 4) {
        readKeys(argv[1], captureKeys);
        readKeys(argv[2], functionKeys);
        readKeys(argv[3], typingKeys);
    }
    MSG msg{};
    PeekMessageW(&msg,nullptr,0,0,PM_NOREMOVE);
    for (DWORD vk : modifierKeys)
        if (GetAsyncKeyState(vk) & 0x8000) pressedKeys.emplace(vk, Press{-1});
    HHOOK listener = SetWindowsHookExW(WH_KEYBOARD_LL,hook,GetModuleHandleW(nullptr),0);
    if (!listener) { std::cout << "denied failed" << std::endl; return 2; }
    std::cout << "ready" << std::endl;
    if (mode == "--probe" || mode == "--request") {
        UnhookWindowsHookEx(listener);
        return 0;
    }
    watchModifiers(modifiers());
    HWINEVENTHOOK desktop = SetWinEventHook(EVENT_SYSTEM_DESKTOPSWITCH, EVENT_SYSTEM_DESKTOPSWITCH,
        nullptr, [](HWINEVENTHOOK, DWORD, HWND, LONG, LONG, DWORD, DWORD) { resetShortcuts(); },
        0, 0, WINEVENT_OUTOFCONTEXT);
    const DWORD mainThread = GetCurrentThreadId();
    insertion = std::make_unique<Insertion>([mainThread](int id, InsertResult result) {
        PostThreadMessage(mainThread, WM_APP+2, static_cast<WPARAM>(result), id);
    }, true);
    HHOOK mouse = SetWindowsHookExW(WH_MOUSE_LL, [](int n, WPARAM w, LPARAM l) -> LRESULT {
        const auto event = reinterpret_cast<const MSLLHOOKSTRUCT*>(l);
        if (n == HC_ACTION && !(event->flags & LLMHF_INJECTED) &&
            (w == WM_LBUTTONDOWN || w == WM_RBUTTONDOWN || w == WM_MBUTTONDOWN)) {
            cancelTargets();
            if (w == WM_LBUTTONDOWN) {
                const HWND popup = GetAncestor(WindowFromPoint(event->pt), GA_ROOT);
                if (popup && (GetWindowLongPtrW(popup, GWL_EXSTYLE) & WS_EX_NOACTIVATE)) {
                    GetWindowThreadProcessId(popup, &overlayClick.owner);
                    overlayClick.field = current();
                }
            }
        }
        return CallNextHookEx(nullptr, n, w, l);
    }, GetModuleHandleW(nullptr), 0);
    std::thread([id=GetCurrentThreadId()] {
        std::string line;
        while (std::getline(std::cin,line)) {
            auto input = new std::string(line);
            if (!PostThreadMessage(id,WM_APP+1,0,reinterpret_cast<LPARAM>(input))) delete input;
        }
        PostThreadMessage(id,WM_QUIT,0,0);
    }).detach();
    while (GetMessageW(&msg,nullptr,0,0)>0) {
        if (msg.message==WM_APP+1) {
            auto input = reinterpret_cast<std::string*>(msg.lParam);
            command(*input);
            delete input;
        } else if (msg.message == WM_APP+2) {
            const auto reason = static_cast<InsertResult>(msg.wParam);
            std::cout << "delivery " << msg.lParam << " " <<
                (reason == InsertResult::Sent ? "sent" : reason == InsertResult::Modifier ? "modifier" :
                reason == InsertResult::Clipboard ? "clipboard" :
                reason == InsertResult::Delivery ? "delivery" : "focus") << std::endl;
        }
        else {TranslateMessage(&msg);DispatchMessageW(&msg);}
    }
    stopFocusTimer();
    stopModifierTimer();
    if (desktop) UnhookWinEvent(desktop);
    UnhookWindowsHookEx(listener);
    if (mouse) UnhookWindowsHookEx(mouse);
    insertion.reset();
    return 0;
}
