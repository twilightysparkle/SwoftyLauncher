// Windows test of the window wait guard (core/render/d3d12/window_wait_guard.hpp) on a made-up game: an exe whose import
// table does not name the function it waits with, tables it fills itself, and a window whose thread waits while another
// thread changes that window. With the argument "named" it checks the import table's way instead, in a run of its own.
#include "core/render/d3d12/window_wait_guard.hpp"

#include <cstdarg>
#include <cstdio>
#include <cstring>
#include <mutex>
#include <string>
#include <vector>

namespace ww = render::window_wait;

static int failures;
static std::mutex log_lock;
static std::vector<std::string> lines;

static void check(bool ok, const char *what)
{
    printf("%s %s\n", ok ? "ok  " : "FAIL", what);
    failures += !ok;
}

static void take_line(const char *fmt, ...)
{
    char b[512];
    va_list a;
    va_start(a, fmt);
    vsnprintf(b, sizeof b, fmt, a);
    va_end(a);
    std::lock_guard<std::mutex> g(log_lock);
    printf("     %s\n", b);
    lines.push_back(b);
}

static int logged(const char *what)
{
    std::lock_guard<std::mutex> g(log_lock);
    int n = 0;
    for (auto &l : lines)
        n += l.find(what) != std::string::npos;
    return n;
}

constexpr size_t PAGE = 4096, ENTRIES = PAGE / sizeof(ULONG_PTR), AT = 5;

// Two pages of the exe's own data that stand for the import table the packer fills.
alignas(PAGE) static volatile ULONG_PTR first_table[ENTRIES], second_table[ENTRIES];

// A stand-in for the function, outside the exe as a DLL's is and at an address nothing else holds.
static void *stand_in()
{
    auto code = static_cast<uint8_t *>(VirtualAlloc(nullptr, PAGE, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE));
    void *real = ww::wait_target();
    if (!code || !real)
        return nullptr;
    const uint8_t jump[] = {0x48, 0xB8, 0, 0, 0, 0, 0, 0, 0, 0, 0xFF, 0xE0};
    memcpy(code, jump, sizeof jump);
    memcpy(code + 2, &real, sizeof real);
    DWORD old;
    VirtualProtect(code, PAGE, PAGE_EXECUTE_READ, &old);
    FlushInstructionCache(GetCurrentProcess(), code, PAGE);
    return code;
}

static void fill(volatile ULONG_PTR *table, void *target)
{
    auto other = reinterpret_cast<ULONG_PTR>(GetProcAddress(GetModuleHandleW(L"kernel32.dll"), "Sleep"));
    for (size_t i = 0; i < 12; i++)
        table[i] = i == AT ? reinterpret_cast<ULONG_PTR>(target) : other;
}

static DWORD protect(volatile ULONG_PTR *table, DWORD now)
{
    DWORD old = 0;
    VirtualProtect(const_cast<ULONG_PTR *>(table), PAGE, now, &old);
    return old;
}

static DWORD protection(volatile ULONG_PTR *table)
{
    MEMORY_BASIC_INFORMATION m{};
    VirtualQuery(const_cast<ULONG_PTR *>(table), &m, sizeof m);
    return m.Protect;
}

static bool holds(volatile ULONG_PTR *table, void *value) { return table[AT] == reinterpret_cast<ULONG_PTR>(value); }

static std::vector<UINT> seen;
static bool in_wait;
static int held_in_wait;

static LRESULT CALLBACK game_window(HWND wnd, UINT msg, WPARAM wp, LPARAM lp)
{
    if (msg == WM_ACTIVATE || msg == WM_SIZE || msg == WM_STYLECHANGED) {
        seen.push_back(msg);
        held_in_wait += in_wait && ww::holds(msg);
    }
    return DefWindowProcW(wnd, msg, wp, lp);
}

struct Pacer {
    HWND wnd;
    HANDLE fence;
    bool notified = false, changed = false;
};

// The frame generation thread: its Present changes the window, which needs the window's thread, and only then does the
// GPU get to the fence.
static DWORD WINAPI pacer(void *arg)
{
    auto p = static_cast<Pacer *>(arg);
    int slot = ww::presents.enter(GetCurrentThreadId(), GetTickCount64());
    p->notified = SendNotifyMessageW(p->wnd, WM_ACTIVATE, WA_INACTIVE, 0);
    SetWindowLongPtrW(p->wnd, GWL_STYLE, WS_POPUP);
    p->changed = SetWindowPos(p->wnd, nullptr, 0, 0, 320, 240, SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED);
    ww::presents.leave(slot);
    SetEvent(p->fence);
    return 0;
}

static void finding(void *target)
{
    ww::arm_first(target);
    check(logged("window wait not armed yet") == 1 && ww::look_again.load(), "an empty table is not armed and looked at again");

    fill(first_table, target);
    fill(second_table, target);
    ww::arm_at_present(target);
    check(logged("window wait off: 2 places") == 1 && holds(first_table, target) && holds(second_table, target),
          "two tables with the address are both left alone");
    ww::arm_at_present(target);
    check(logged("window wait off") == 1, "the table is looked at once more, not at every Present");

    protect(second_table, PAGE_NOACCESS);
    protect(first_table, PAGE_NOACCESS);
    ww::Armed a = ww::arm(target, true);
    check(a.state == ww::State::NONE, "pages that cannot be read are passed over");
    protect(first_table, PAGE_EXECUTE_READ);
    a = ww::arm(target, true);
    check(a.state == ww::State::NONE, "and so are pages of code");
    protect(first_table, PAGE_READWRITE);
    protect(second_table, PAGE_READWRITE);
    memset(const_cast<ULONG_PTR *>(second_table), 0, PAGE);
    memset(const_cast<ULONG_PTR *>(first_table), 0, PAGE);

    first_table[AT] = reinterpret_cast<ULONG_PTR>(target);
    a = ww::arm(target, true);
    check(a.state == ww::State::NONE && holds(first_table, target), "the address on its own, outside a table, is not taken");
    first_table[AT] = 0;

    ww::arm_first(target);
    check(ww::look_again.load(), "a table that is still empty is looked at again");
    fill(first_table, target);
    protect(first_table, PAGE_READONLY);
    ww::arm_at_present(target);
    check(logged("window wait armed: 1 import slot(s), found by address") == 1,
          "a table filled late is armed at the first Present");
    check(holds(first_table, reinterpret_cast<void *>(&ww::wait_hook)) && protection(first_table) == PAGE_READONLY,
          "a read-only table is written and read-only again");
}

static void stepping_in()
{
    WNDCLASSW wc{};
    wc.lpfnWndProc = game_window;
    wc.hInstance = GetModuleHandleW(nullptr);
    wc.lpszClassName = L"SwoftyWindowWaitTest";
    RegisterClassW(&wc);
    HWND wnd =
        CreateWindowExW(0, wc.lpszClassName, L"", WS_OVERLAPPEDWINDOW, 0, 0, 640, 480, nullptr, nullptr, wc.hInstance, nullptr);
    check(wnd != nullptr, "the game has a window");
    if (!wnd)
        return;
    ww::window_handle.store(wnd);
    ww::window_thread.store(GetCurrentThreadId());
    seen.clear();
    auto game_wait = reinterpret_cast<ww::WaitFn>(first_table[AT]);

    HANDLE done = CreateEventW(nullptr, TRUE, TRUE, nullptr);
    check(game_wait(done, INFINITE) == WAIT_OBJECT_0 && game_wait(done, 0) == WAIT_OBJECT_0 && !logged("stepped in"),
          "a wait that ends by itself stays the game's");

    Pacer p{wnd, CreateEventW(nullptr, TRUE, FALSE, nullptr)};
    HANDLE t = CreateThread(nullptr, 0, pacer, &p, 0, nullptr);
    in_wait = true;
    DWORD r = game_wait(p.fence, INFINITE);
    in_wait = false;
    check(r == WAIT_OBJECT_0 && p.changed && p.notified, "the Present that waits for the window ends and so does the wait");
    WaitForSingleObject(t, INFINITE);
    check(logged("stepped in") == 1, "one line says that the guard stepped in");
    check(!seen.empty() && seen[0] == WM_STYLECHANGED && !held_in_wait,
          "the style change is handled in the wait, the rest is held");

    size_t before = seen.size();
    MSG m;
    while (PeekMessageW(&m, nullptr, 0, 0, PM_REMOVE))
        DispatchMessageW(&m);
    check(logged("held back during the wait are handled now") == 1 && seen.size() > before && seen[before] == WM_ACTIVATE,
          "the game's message loop then gets the held messages, in order");
    bool sized = false;
    for (size_t i = before; i < seen.size(); i++)
        sized |= seen[i] == WM_SIZE;
    check(sized, "the new size among them");
    CloseHandle(t);
    CloseHandle(p.fence);
    CloseHandle(done);
    DestroyWindow(wnd);
}

static void named()
{
    void *real = ww::wait_target();
    ww::arm_first(real);
    check(logged("window wait armed: ") == 1 && logged("from the exe's import table") == 1 && !ww::look_again.load(),
          "a function the import table names is armed there");
    HANDLE done = CreateEventW(nullptr, TRUE, TRUE, nullptr);
    check(WaitForSingleObject(done, INFINITE) == WAIT_OBJECT_0, "and the wait still works");
    CloseHandle(done);
}

int main(int argc, char **argv)
{
    setvbuf(stdout, nullptr, _IONBF, 0);
    static SwoftyApi api{};
    api.log = take_line;
    swofty::api = &api;
    if (argc > 1 && !strcmp(argv[1], "named")) {
        named();
        return failures != 0;
    }
    void *target = stand_in();
    check(target != nullptr, "the stand-in for the function is made");
    if (!target)
        return 1;
    finding(target);
    if (!failures)
        stepping_in();
    return failures != 0;
}
