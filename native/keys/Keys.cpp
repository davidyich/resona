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

struct Target {
    HWND window, field;
    bool same(const Target& other) const {return window && window == other.window && field == other.field;}
};
Target current() {
    HWND hwnd = GetForegroundWindow();
    GUITHREADINFO info{sizeof(info)};
    GetGUIThreadInfo(GetWindowThreadProcessId(hwnd, nullptr), &info);
    return {hwnd, info.hwndFocus};
}

std::map<int,Target> targets;
int serial = 0;
int trigger = -1, triggerMask = 0, handsFree = -1;
bool held = false, locked = false;
std::set<int> swallowed;
std::set<int> captureKeys, functionKeys, typingKeys;
int captureSession = 0;
DWORD capturePid = 0;

int modifiers(DWORD changed, bool down) {
    // The low-level hook runs before Windows updates the state of this key.
    const auto pressed = [changed, down](int key) {
        return changed == static_cast<DWORD>(key) ? down : (GetAsyncKeyState(key) & 0x8000) != 0;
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
    if (key->flags & LLKHF_INJECTED) return pass();

    const bool down = w == WM_KEYDOWN || w == WM_SYSKEYDOWN;
    const int code = key->scanCode | ((key->flags & LLKHF_EXTENDED) ? 0x100 : 0);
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
        } else if (down && !(GetAsyncKeyState(key->vkCode) & 0x8000)) {
            const int mask = modifiers(key->vkCode, down);
            if (key->vkCode == VK_ESCAPE && mask == 0) {
                finishCapture("cancel");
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

    if (!down || (code != trigger && (!held || code != handsFree)) || (GetAsyncKeyState(key->vkCode) & 0x8000)) return pass();
    if (code == trigger && modifiers(key->vkCode, down) == triggerMask) {
        held = true;
        locked = false;
        swallowed.insert(code);
        targets[++serial] = current();
        targets.erase(serial - 16);
        std::cout << "down " << serial << std::endl;
        return 1;
    }
    if (code == handsFree && held) {
        swallowed.insert(code);
        if (!locked) {
            locked = true;
            std::cout << "lock" << std::endl;
        }
        return 1;
    }
    return pass();
}

bool insert(const std::string& line) {
    const auto sep = line.find(' ');
    const int id = atoi(line.c_str());
    auto target = targets.extract(id);
    if (target.empty() || sep == std::string::npos) return false;
    const auto data = line.substr(sep+1);
    DWORD length = static_cast<DWORD>(data.size());
    std::vector<BYTE> bytes(length);
    if (!CryptStringToBinaryA(data.c_str(),length,CRYPT_STRING_BASE64,bytes.data(),&length,nullptr,nullptr)) return false;
    auto utf8 = reinterpret_cast<char*>(bytes.data());
    int count = MultiByteToWideChar(CP_UTF8,MB_ERR_INVALID_CHARS,utf8,length,nullptr,0);
    if (!count) return false;
    std::wstring text(count,L'\0');
    MultiByteToWideChar(CP_UTF8,0,utf8,length,text.data(),count);
    std::vector<INPUT> events;
    for (auto c : text) {
        INPUT e{};
        e.type = INPUT_KEYBOARD;
        e.ki.wScan = c;
        e.ki.dwFlags = KEYEVENTF_UNICODE;
        events.push_back(e);
        e.ki.dwFlags |= KEYEVENTF_KEYUP;
        events.push_back(e);
    }
    if (!target.mapped().same(current())) return false;
    auto size = static_cast<UINT>(events.size());
    return SendInput(size,events.data(),sizeof(INPUT)) == size;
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
        int nextTrigger = -1, nextMask = 0, nextHandsFree = -1;
        input >> nextTrigger >> nextMask >> nextHandsFree;
        if (trigger != nextTrigger || triggerMask != nextMask || handsFree != nextHandsFree) {
            if (held) std::cout << "cancel" << std::endl;
            held = false;
            trigger = nextTrigger;
            triggerMask = nextMask;
            handsFree = nextHandsFree;
        }
    } else if (verb == "capture") {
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
    PeekMessage(&msg,nullptr,0,0,PM_NOREMOVE);
    HHOOK listener = SetWindowsHookExW(WH_KEYBOARD_LL,hook,GetModuleHandleW(nullptr),0);
    if (!listener) { std::cout << "denied failed" << std::endl; return 2; }
    std::cout << "ready" << std::endl;
    if (mode == "--probe" || mode == "--request") {
        UnhookWindowsHookEx(listener);
        return 0;
    }
    std::thread([id=GetCurrentThreadId()] {
        std::string line;
        while (std::getline(std::cin,line)) {
            auto input = new std::string(line);
            if (!PostThreadMessage(id,WM_APP+1,0,reinterpret_cast<LPARAM>(input))) delete input;
        }
        PostThreadMessage(id,WM_QUIT,0,0);
    }).detach();
    while (GetMessage(&msg,nullptr,0,0)>0) {
        if (msg.message==WM_APP+1) {
            auto input = reinterpret_cast<std::string*>(msg.lParam);
            command(*input);
            delete input;
        } else {TranslateMessage(&msg);DispatchMessage(&msg);}
    }
    UnhookWindowsHookEx(listener);
}
