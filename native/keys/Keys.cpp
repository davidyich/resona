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
int serial = 0;
int trigger = -1, triggerMask = 0, handsFree = -1, handsFreeMask = 0;
bool held = false;
std::set<int> swallowed;
std::set<DWORD> pressedKeys;
std::set<int> captureKeys, functionKeys, typingKeys;
int captureSession = 0;
DWORD capturePid = 0;
UINT_PTR focusTimer = 0;
ULONGLONG focusDeadline = 0;

void stopFocusTimer() {
    if (focusTimer) KillTimer(nullptr, focusTimer);
    focusTimer = 0;
}

void cancelTargets() {
    stopFocusTimer();
    targets.clear();
    if (insertion) insertion->cancel();
}

// Retry a missing field only while the same window stays active and before
// any intervening user input. Do not block the low-level keyboard hook.
void CALLBACK retryFocus(HWND, UINT, UINT_PTR timer, DWORD) {
    if (!focusTimer || timer != focusTimer) return;
    auto it = targets.find(serial);
    if (it != targets.end() && GetTickCount64() < focusDeadline) {
        const auto now = current();
        if (it->second.waitingForFocus(now)) return;
        if (it->second.sameWindow(now)) it->second = now;
    }
    stopFocusTimer();
}

void rememberTarget() {
    stopFocusTimer();
    const auto target = current();
    targets[++serial] = target;
    targets.erase(serial - 16);
    if (target.window && !target.field) {
        focusDeadline = GetTickCount64() + 250;
        focusTimer = SetTimer(nullptr, 0, 20, retryFocus);
    }
}

int modifiers(DWORD changed, bool down) {
    // The low-level hook runs before Windows updates the state of this key.
    const auto pressed = [changed, down](int key) {
        return changed == static_cast<DWORD>(key) ? down : pressedKeys.count(key) != 0;
    };
    int mask = 0;
    if (pressed(VK_LMENU) || pressed(VK_RMENU)) mask |= 1;
    if (pressed(VK_LCONTROL) || pressed(VK_RCONTROL)) mask |= 2;
    if (pressed(VK_LWIN) || pressed(VK_RWIN)) mask |= 4;
    if (pressed(VK_LSHIFT) || pressed(VK_RSHIFT)) mask |= 8;
    return mask;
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
    if (down) pressedKeys.insert(key->vkCode);
    else pressedKeys.erase(key->vkCode);
    const int mask = modifiers(key->vkCode, down);
    if (held && !down && (code == trigger || (modifiers(key->vkCode, down) & triggerMask) != triggerMask)) {
        held = false;
        std::cout << "up" << std::endl;
    }
    if (swallowed.count(code)) {
        if (!down) swallowed.erase(code);
        return 1;
    }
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
            swallowed.insert(code);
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
        swallowed.insert(code);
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
        swallowed.insert(code);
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
    const auto focused = current();
    if (!target.mapped().field || (!target.mapped().same(focused) &&
        !target.mapped().waitingForFocus(focused))) return false;
    return insertion->submit(target.mapped(), std::move(text), animated);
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
    } else if (verb == "capture") {
        cancelTargets();
        if (held) std::cout << "cancel" << std::endl;
        held = false;
        captureSession = 0;
        capturePid = 0;
        input >> captureSession >> capturePid;
    } else if (!insert(line)) {
        std::cout << "miss" << std::endl;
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
    for (const int code : {VK_LMENU, VK_RMENU, VK_LCONTROL, VK_RCONTROL, VK_LWIN, VK_RWIN, VK_LSHIFT, VK_RSHIFT})
        if (GetAsyncKeyState(code) & 0x8000) pressedKeys.insert(code);
    HHOOK listener = SetWindowsHookExW(WH_KEYBOARD_LL,hook,GetModuleHandleW(nullptr),0);
    if (!listener) { std::cout << "denied failed" << std::endl; return 2; }
    std::cout << "ready" << std::endl;
    if (mode == "--probe" || mode == "--request") {
        UnhookWindowsHookEx(listener);
        return 0;
    }
    const DWORD mainThread = GetCurrentThreadId();
    insertion = std::make_unique<Insertion>([mainThread](bool success) {
        if (!success) PostThreadMessage(mainThread, WM_APP+2, 0, 0);
    }, true);
    HHOOK mouse = SetWindowsHookExW(WH_MOUSE_LL, [](int n, WPARAM w, LPARAM l) -> LRESULT {
        const auto event = reinterpret_cast<const MSLLHOOKSTRUCT*>(l);
        if (n == HC_ACTION && !(event->flags & LLMHF_INJECTED) &&
            (w == WM_LBUTTONDOWN || w == WM_RBUTTONDOWN || w == WM_MBUTTONDOWN || w == WM_MOUSEWHEEL))
            cancelTargets();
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
        } else if (msg.message == WM_APP+2) std::cout << "miss" << std::endl;
        else {TranslateMessage(&msg);DispatchMessageW(&msg);}
    }
    stopFocusTimer();
    UnhookWindowsHookEx(listener);
    if (mouse) UnhookWindowsHookEx(mouse);
    insertion.reset();
    return 0;
}
