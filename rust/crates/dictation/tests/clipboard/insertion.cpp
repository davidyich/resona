// Exercise the native Insertion class with no user32, ole32 or gdi32.
// Only the two synthetic fields and the in-memory Board below can receive data.
#include "windows.h"
#include <cassert>
#include <condition_variable>
#include <functional>
#include <future>
#include <mutex>

using HRESULT = int;
using DWORD_PTR = uintptr_t;
using ULONG_PTR = uintptr_t;
using LPARAM = intptr_t;
using WPARAM = uintptr_t;
struct GUITHREADINFO { UINT size, flags; HWND hwndActive, hwndFocus; };
struct MSG {};
struct INPUT { int type; struct { int wVk; DWORD dwFlags; ULONG_PTR dwExtraInfo; } ki; };
struct KBDLLHOOKSTRUCT { int vkCode; DWORD flags; ULONG_PTR dwExtraInfo; };
constexpr DWORD INFINITE = 0xffffffff, WAIT_OBJECT_0 = 0, WAIT_TIMEOUT = 258;
constexpr int TRUE=1, FALSE=0, VK_SHIFT=16, VK_CONTROL=17, VK_MENU=18, VK_LWIN=91, VK_RWIN=92, VK_RETURN=13;
constexpr UINT QS_ALLINPUT=0, PM_REMOVE=1, MAPVK_VK_TO_VSC=0, WM_KEYDOWN=256, WM_KEYUP=257, WM_CHAR=258,
    WM_SYSKEYDOWN=260, WM_PASTE=0x302, LLKHF_INJECTED=16, GA_ROOT=2;
constexpr UINT GUI_INMENUMODE=4, GUI_SYSTEMMENUMODE=8, GUI_POPUPMENUMODE=16;
constexpr UINT SMTO_ABORTIFHUNG=2, SMTO_BLOCK=1, SMTO_ERRORONEXIT=32, INPUT_KEYBOARD=1, KEYEVENTF_KEYUP=2;
constexpr HWND HWND_MESSAGE = nullptr;

namespace fixture {
int window, another_window, original, other, app, owner;
HWND foreground = &window;
HWND focus = &original;
std::wstring field, secondary;
std::function<void()> after_character, after_paste, before_paste_dispatch, during_retry;
std::function<bool(const KBDLLHOOKSTRUCT&, WPARAM)> blocks_key;
unsigned pastes, addressed_pastes, input_batches, released, newline_down, newline_up;
bool native_edit, reject_addressed_paste, reject_character, modifier, menu;
HWND active_override=nullptr;
DWORD editor_thread=77, editor_process=11;
UINT enqueued = 4;
std::mutex lock;
std::condition_variable changed;
bool signaled;
Bytes event;
uint64_t time;
}

inline HANDLE CreateEventW(void*, int, int, void*) {fixture::signaled = false; return &fixture::event;}
inline void CloseHandle(HANDLE h) {assert(h == &fixture::event);}
inline void SetEvent(HANDLE) {
    std::lock_guard guard(fixture::lock);
    fixture::signaled = true;
    fixture::changed.notify_all();
}
inline void ResetEvent(HANDLE) {
    std::lock_guard guard(fixture::lock);
    fixture::signaled = false;
}
inline uint64_t GetTickCount64() {return fixture::time;}
inline DWORD MsgWaitForMultipleObjects(int, HANDLE*, bool, DWORD wait, UINT) {
    if (wait == INFINITE) {
        std::unique_lock guard(fixture::lock);
        fixture::changed.wait(guard, []{return fixture::signaled;});
        return WAIT_OBJECT_0;
    }
    fixture::time += wait;
    if (wait == 650 && fixture::after_paste) fixture::after_paste();
    if (wait == 10 && fixture::during_retry) fixture::during_retry();
    return WAIT_TIMEOUT;
}
inline bool PeekMessageW(MSG*, HWND, UINT, UINT, UINT) {return false;}
inline void TranslateMessage(MSG*) {}
inline void DispatchMessageW(MSG*) {}
inline int OleInitialize(void*) {return 0;}
inline void OleUninitialize() {}
inline bool SUCCEEDED(HRESULT code) {return code == 0;}
inline void* GetModuleHandleW(void*) {return nullptr;}
inline DWORD GetCurrentProcessId() {return 93;}
inline HWND CreateWindowExW(int, const wchar_t*, const wchar_t*, int, int, int, int, int, HWND, void*, void*, void*) {
    return &fixture::app;
}
inline void DestroyWindow(HWND h) {assert(h == &fixture::app);}
inline HWND GetForegroundWindow() {return fixture::foreground;}
inline DWORD GetWindowThreadProcessId(HWND h, DWORD* pid) {
    if(h==&fixture::original){*pid=fixture::editor_process;return fixture::editor_thread;}
    *pid=11;return 77;
}
inline bool GetGUIThreadInfo(DWORD thread, GUITHREADINFO* info) {
    assert(thread==77);
    info->hwndActive=fixture::active_override ? fixture::active_override : fixture::foreground;
    info->hwndFocus=fixture::focus;
    info->flags=fixture::menu ? GUI_INMENUMODE : 0;
    return true;
}
inline HWND GetAncestor(HWND field, UINT flag) {
    assert(flag == GA_ROOT);
    if(field == &fixture::another_window) return &fixture::another_window;
    return field == &fixture::original ? &fixture::window : fixture::foreground;
}
inline int GetClassNameW(HWND, wchar_t* name, int capacity) {
    assert(capacity >= 7);
    const std::wstring kind = fixture::native_edit ? L"EDIT" : L"Custom";
    kind.copy(name, kind.size());
    return static_cast<int>(kind.size());
}
inline int GetAsyncKeyState(int) {return fixture::modifier ? 0x8000 : 0;}
inline int MapVirtualKeyW(int, int) {return 28;}
inline void pasteInto(HWND field) {
    const auto& text = *board.items.at(CF_UNICODETEXT);
    auto& contents = field == &fixture::original ? fixture::field : fixture::secondary;
    contents.append(reinterpret_cast<const wchar_t*>(text.data()), text.size()/sizeof(wchar_t)-1);
}
inline bool SendMessageTimeoutW(HWND field, UINT event, wchar_t unit, LPARAM, UINT, UINT, DWORD_PTR*) {
    if (event == WM_PASTE) {
        ++fixture::addressed_pastes;
        if (fixture::before_paste_dispatch) fixture::before_paste_dispatch();
        if (fixture::reject_addressed_paste) return false;
        pasteInto(field);
        return true;
    }
    if (fixture::reject_character) return false;
    assert(field == &fixture::original || field == &fixture::other);
    if (event == WM_KEYDOWN) ++fixture::newline_down;
    if (event == WM_KEYUP) ++fixture::newline_up;
    if (event == WM_CHAR) {
        (field == &fixture::original ? fixture::field : fixture::secondary).push_back(unit);
        if (fixture::after_character) fixture::after_character();
    }
    return true;
}
inline UINT SendInput(UINT count, INPUT* events, int width) {
    assert(width == sizeof(INPUT));
    if (count < 4) {
        for (UINT i = 0; i < count; ++i) assert(events[i].ki.dwFlags == KEYEVENTF_KEYUP);
        fixture::released += count;
        return count;
    }
    assert(count==4 && events[0].ki.wVk==VK_CONTROL && events[1].ki.wVk=='V');
    assert(events[2].ki.dwFlags==KEYEVENTF_KEYUP && events[3].ki.dwFlags==KEYEVENTF_KEYUP);
    ++fixture::input_batches;
    if (fixture::before_paste_dispatch) fixture::before_paste_dispatch();
    if (fixture::enqueued >= 2 &&
        !fixture::blocks_key({events[1].ki.wVk, LLKHF_INJECTED, events[1].ki.dwExtraInfo}, WM_KEYDOWN)) {
        ++fixture::pastes;
        pasteInto(fixture::focus);
        // The helper must never dispatch the same tagged key twice.
        assert(fixture::blocks_key({events[1].ki.wVk, LLKHF_INJECTED, events[1].ki.dwExtraInfo}, WM_KEYDOWN));
    }
    return fixture::enqueued;
}

#include "Insertion.h"

static bool insert(bool animated, const std::wstring& text, bool manual=false,
                   Target target={&fixture::window,&fixture::original,11,77}) {
    using namespace fixture;
    field.clear();
    secondary.clear();
    std::promise<bool> done;
    auto answer = done.get_future();
    Insertion helper([&](int id, InsertResult result){
        assert(id==42);
        done.set_value(result==InsertResult::Sent);
    }, true);
    blocks_key = [&](const auto& key, WPARAM message) { return helper.blocksInjectedKey(key, message); };
    if (manual) after_character = [&]{
        field.push_back(L'!');
        helper.cancel(); // Keys.cpp cancels insertion on a physical key-down.
    };
    assert(helper.submit(42,target,text,animated));
    assert(answer.wait_for(std::chrono::seconds(2)) == std::future_status::ready);
    after_character = nullptr;
    blocks_key = nullptr;
    return answer.get();
}

int main() {
    using namespace fixture;
    const auto copy = [](const Bytes& text) {
        assert(OpenClipboard(&owner));
        assert(EmptyClipboard());
        assert(SetClipboardData(CF_UNICODETEXT, new Bytes(text)));
        assert(SetClipboardData(html, new Bytes{2,4,6}));
        CloseClipboard();
    };
    const Bytes old{42,0,0,0}, recent{53,0,0,0};
    copy(old);
    const std::wstring words = L"\u0414\u0435\u043d\u044c \U0001F4AC\r\nsecond\nthird\rlast";
    assert(insert(false, words));
    assert(field==words && secondary.empty() && pastes==1);
    assert(*board.items.at(CF_UNICODETEXT)==old && *board.items.at(html)==Bytes({2,4,6}));
    after_paste = [&]{copy(recent);};
    assert(insert(false, words));
    assert(*board.items.at(CF_UNICODETEXT)==recent);
    after_paste = nullptr;
    enqueued=0;
    assert(!insert(false, words));
    assert(field.empty() && released==0 && *board.items.at(CF_UNICODETEXT)==recent);
    enqueued=1;
    assert(!insert(false, words));
    assert(field.empty() && released==1);
    enqueued=4;
    const auto sequence=board.sequence;
    const auto before=fixture::time;
    assert(insert(true, words));
    assert(field==L"\u0414\u0435\u043d\u044c \U0001F4AC\rsecond\rthird\rlast");
    assert(newline_down==3 && newline_up==3);
    assert(fixture::time-before==12*(field.size()-1)); // surrogate pair paced once
    assert(board.sequence==sequence);
    after_character=[] {focus=&other;};
    assert(!insert(true,words));
    assert(field==words.substr(0,1) && secondary.empty());
    assert(!insert(false,words));
    assert(field.empty() && secondary.empty() && board.sequence==sequence);
    focus=&original;
    assert(!insert(true,words,true));
    assert(field==words.substr(0,1)+L"!" && secondary.empty());
    reject_character=true;
    assert(!insert(true,words));
    assert(field.empty());
    reject_character=false;
    modifier=true;
    assert(!insert(false,words));
    assert(pastes==2 && field.empty() && board.sequence==sequence);
    modifier=false;

    before_paste_dispatch=[] { foreground=&another_window; focus=&other; };
    assert(!insert(false, words));
    assert(field.empty() && secondary.empty() && pastes == 2);
    assert(*board.items.at(CF_UNICODETEXT)==recent);
    foreground=&window;
    focus=&original;
    before_paste_dispatch=[] { menu=true; };
    assert(!insert(false, words));
    assert(field.empty() && secondary.empty());
    menu=false;
    before_paste_dispatch=[] { focus=&other; };
    assert(!insert(false, words));
    assert(field.empty() && secondary.empty());
    focus=&original;
    before_paste_dispatch=[&] { copy(old); };
    assert(!insert(false, words));
    assert(field.empty() && *board.items.at(CF_UNICODETEXT)==old);

    native_edit=true;
    const auto batches=input_batches;
    before_paste_dispatch=[] { foreground=&another_window; focus=&other; };
    assert(insert(false, words));
    assert(field==words && secondary.empty() && addressed_pastes==1 && input_batches==batches);
    foreground=&window;
    focus=&original;
    before_paste_dispatch=nullptr;
    reject_addressed_paste=true;
    assert(!insert(false, words));
    assert(field.empty() && addressed_pastes==2 && input_batches==batches);

    reject_addressed_paste=false;
    focus=nullptr;
    const auto priorSequence=board.sequence;
    assert(!insert(false, L"no focus") && board.sequence == priorSequence);
    during_retry=[] {focus=&other;};
    assert(!insert(false, L"wrong field") && field.empty() && secondary.empty() && board.sequence == priorSequence);
    focus=nullptr;
    during_retry=[] {focus=&original;};
    assert(insert(false, L"focus restored") && field==L"focus restored" && secondary.empty());
    // Alt+D immediately after returning to an embedded editor. On the first
    // sample the input queue still reports the previously active window.
    active_override=&another_window;
    auto returning=current();
    returning.focusDeadline=fixture::time+650;
    during_retry=[] {active_override=nullptr;};
    assert(insert(false,L"returned",false,returning) && field==L"returned" && secondary.empty());
    // The previous window's control must never become our target. Only
    // allow its replacement inside the foreground captured at stop.
    focus=&another_window;
    auto old_queue=current();
    assert(old_queue.window==&window && !old_queue.field);
    old_queue.focusDeadline=fixture::time+650;
    during_retry=[] {focus=&original;};
    assert(insert(false,L"new queue",false,old_queue) && field==L"new queue" && secondary.empty());
    focus=&another_window;
    old_queue=current();
    old_queue.focusDeadline=fixture::time+650;
    during_retry=[] {foreground=&another_window;};
    assert(!insert(false,L"left again",false,old_queue) && field.empty() && secondary.empty());
    assert(foreground==&another_window);
    foreground=&window;
    focus=&original;
    // A transient menu during Alt release cannot become a paste destination.
    menu=true;
    during_retry=[] {menu=false;};
    assert(insert(false,L"after alt") && field==L"after alt" && secondary.empty());
    menu=true;
    const auto at_stop=current();
    during_retry=[] {menu=false;focus=&other;};
    assert(!insert(false,L"other editor",false,at_stop) && field.empty() && secondary.empty());
    focus=&original;
    menu=true;
    during_retry=nullptr;
    const auto unchanged=board.sequence;
    assert(!insert(false,L"menu still open") && field.empty() && board.sequence==unchanged);
    during_retry=[] {menu=false;focus=&other;};
    assert(!insert(false,L"replaced") && field.empty() && secondary.empty() && board.sequence==unchanged);
    focus=&original;
    // Recognition can finish before the shortcut modifiers are released.
    modifier=true;
    const auto releaseAt=fixture::time+610;
    during_retry=[&]{if(fixture::time>=releaseAt) modifier=false;};
    assert(insert(false,L"fast result") && field==L"fast result");
    // Re-entering an embedded editor can attach a second UI thread.
    editor_thread=93;
    editor_process=23;
    const auto child=current();
    assert(child.field==&original);
    assert(insert(false,L"embedded",false,child) && field==L"embedded");
    ++editor_thread;
    assert(!insert(false,L"reused handle",false,child) && field.empty());
    editor_thread=77;
    editor_process=11;
    // The result arrives before the focus capture timer fires.
    focus=nullptr;
    auto pending=current();
    pending.focusDeadline=fixture::time+650;
    during_retry=[] {focus=&original;};
    assert(insert(false,L"fast focus",false,pending) && field==L"fast focus");
    assert(!insert(false,L"expired",false,pending) && field.empty());
    focus=nullptr;
    pending.focusDeadline=fixture::time+650;
    during_retry=[] {foreground=&another_window; focus=&other;};
    assert(!insert(false,L"redirected",false,pending) && secondary.empty() && field.empty());
    foreground=&window;
    focus=&original;
    during_retry=nullptr;
    field.clear();
    std::promise<bool> drained;
    auto answer=drained.get_future();
    unsigned finished=0;
    Insertion helper([&](int id, InsertResult result) {
        assert(id==finished+1);
        assert(result==InsertResult::Sent);
        if (++finished == 2) drained.set_value(result==InsertResult::Sent);
    });
    after_paste=[&] {
        if (finished != 0) return;
        const auto target=current();
        assert(helper.submit(2,target,L"second",false));
        assert(!helper.submit(3,target,L"would replace second",false));
    };
    assert(helper.submit(1,current(),L"first",false));
    assert(answer.wait_for(std::chrono::seconds(2)) == std::future_status::ready);
    after_paste=nullptr;
    assert(answer.get() && field==L"firstsecond");
}
