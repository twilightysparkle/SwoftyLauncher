#pragma once
#include "core/render/d3d12/window_wait_logic.hpp"
#include "core/runtime/iat_scan.hpp"
#include "core/runtime/imports.hpp"

#include <swofty/mixin.hpp>

#include <windows.h>

#include <atomic>
#include <cstdint>

// The hook on the game's import of WaitForSingleObject that window_wait_logic.hpp describes, and the window procedure
// that holds messages back. SWOFTY_WINDOW_WAIT=0 or off keeps it out (swapchain_hooks.cpp). Its state is the including
// file's own, so only swapchain_hooks.cpp and the test include it.
namespace render::window_wait {

namespace {

using WaitFn = DWORD(WINAPI *)(HANDLE, DWORD);

constinit Presents presents;
std::atomic<WaitFn> wait_original;
std::atomic<DWORD> window_thread;
std::atomic<HWND> window_handle;
std::atomic<int> waits_helped;
std::atomic<bool> look_again;
// What the window's thread waits on without a time limit, for a load-stall report.
std::atomic<HANDLE> waiting_on;

// The game window's procedure from the first stuck Present on. It passes everything on, but what window_wait holds back
// during a wait goes to the next procedure once the game's message loop runs again.
struct WindowGate {
    HWND window = nullptr;
    WNDPROC next = nullptr;
    UINT replay = 0;
    bool lost = false;
    Held held;

    bool ready();
    void ask();
    template <class Work> void during(Work work)
    {
        held.during(work);
        ask();
    }
    static LRESULT CALLBACK proc(HWND wnd, UINT msg, WPARAM wp, LPARAM lp);
};

constinit WindowGate gate;

// False when the game's window is not behind this procedure; the wait then stays the game's own.
bool WindowGate::ready()
{
    HWND wnd = window_handle.load();
    if (window) {
        bool other = window != wnd;
        if (!other && GetWindowLongPtrW(wnd, GWLP_WNDPROC) == reinterpret_cast<LONG_PTR>(&proc))
            return true;
        if (!lost)
            swofty::log("[d3d12] window wait: %s; a stuck Present no longer gets the window's messages handled",
                        other ? "the game has a new window" : "another window procedure is in front of the core's");
        lost = true;
        return false;
    }
    replay = RegisterWindowMessageW(L"SwoftyWindowWaitReplay");
    next = reinterpret_cast<WNDPROC>(GetWindowLongPtrW(wnd, GWLP_WNDPROC));
    if (!replay || !next || !SetWindowLongPtrW(wnd, GWLP_WNDPROC, reinterpret_cast<LONG_PTR>(&proc)))
        return false;
    window = wnd;
    return true;
}

void WindowGate::ask()
{
    held.ask([&] { return PostMessageW(window, replay, 0, 0) != 0; });
}

LRESULT CALLBACK WindowGate::proc(HWND wnd, UINT msg, WPARAM wp, LPARAM lp)
{
    if (msg == gate.replay) {
        int handled = 0;
        gate.held.replay([&](const Message &m) {
            if (!handled++)
                swofty::log("[d3d12] window wait: %d message(s) held back during the wait are handled now",
                            int(gate.held.size()));
            CallWindowProcW(gate.next, wnd, m.id, m.wide, m.data);
            return IsWindow(wnd) != 0;
        });
        return 0;
    }
    bool kept = gate.held.keep({msg, wp, lp});
    gate.ask();
    return kept ? 0 : CallWindowProcW(gate.next, wnd, msg, wp, lp);
}

struct WindowWait {
    HANDLE object;
    bool told = false;

    uint32_t wait(uint32_t ms) { return wait_original.load()(object, ms); }
    uint32_t wait_or_message(uint32_t ms)
    {
        // Wine can send the window its focus messages from inside this call.
        uint32_t r = FAILED;
        gate.during([&] { r = MsgWaitForMultipleObjectsEx(1, &object, ms, QS_SENDMESSAGE, MWMO_INPUTAVAILABLE); });
        return r;
    }
    bool present_stuck() { return presents.stuck(GetCurrentThreadId(), GetTickCount64()) && gate.ready(); }
    void handle_sent()
    {
        if (!told && waits_helped.fetch_add(1) < 3)
            swofty::log("[d3d12] window wait: stepped in; a Present on another thread waits for the game window while its "
                        "thread waits for the GPU, so the window's messages are handled during the wait");
        told = true;
        gate.during([] {
            MSG m;
            PeekMessageW(&m, nullptr, 0, 0, PM_NOREMOVE | PM_QS_SENDMESSAGE);
        });
    }
};

DWORD WINAPI wait_hook(HANDLE object, DWORD ms)
{
    if (ms != INFINITE || GetCurrentThreadId() != window_thread.load(std::memory_order_relaxed))
        return wait_original.load()(object, ms);
    WindowWait os{object};
    HANDLE outer = waiting_on.exchange(object, std::memory_order_relaxed);
    DWORD result = wait(os);
    waiting_on.store(outer, std::memory_order_relaxed);
    return result;
}

// Where the game keeps WaitForSingleObject. The EA App exe names no kernel32 import: its packer fills the game's table
// at load, so there the slot is found by the address it holds.
struct WaitSlots {
    using Slot = runtime::ImportSlot;
    void *target;

    template <class F> void imports(F &&visit)
    {
        runtime::each_import(GetModuleHandleW(L"kernel32.dll"), "kernel32.dll", [&](const Slot &s) {
            if (s.fn == target)
                visit(s);
        });
    }
    template <class F> void values(F &&visit) { runtime::each_value_slot(target, visit); }
    bool take(const Slot &s)
    {
        auto held = reinterpret_cast<WaitFn>(*s.slot);
        WaitFn first = nullptr;
        if (!held || (!wait_original.compare_exchange_strong(first, held) && first != held))
            return false;
        return runtime::write_slot(s.slot, reinterpret_cast<void *>(&wait_hook));
    }
};

Armed arm(void *target, bool last)
{
    WaitSlots os{target};
    Armed a = target ? take_slots(os) : Armed{};
    const char *way = a.by_value ? "found by address in the table the exe filled at load" : "from the exe's import table";
    switch (a.state) {
    case State::ARMED:
        swofty::log("[d3d12] window wait armed: %d import slot(s), %s; a stuck Present on another thread gets the window's "
                    "messages handled",
                    a.slots, way);
        break;
    case State::REFUSED:
        swofty::log("[d3d12] window wait off: %d import slot(s) of WaitForSingleObject, %s, could not be changed", a.slots, way);
        break;
    case State::SEVERAL:
        swofty::log("[d3d12] window wait off: %d places in the exe hold the address of WaitForSingleObject, not one; none is "
                    "changed",
                    a.slots);
        break;
    case State::NONE:
        swofty::log("[d3d12] window wait %s: no import slot of WaitForSingleObject found, by name or by address%s",
                    last ? "off" : "not armed yet", last ? "" : "; looked for again at the first Present");
        break;
    }
    return a;
}

void *wait_target()
{
    HMODULE kernel = GetModuleHandleW(L"kernel32.dll");
    return kernel ? reinterpret_cast<void *>(GetProcAddress(kernel, "WaitForSingleObject")) : nullptr;
}

// The probe swapchain is made after the game registered its window class or made its mutex, which it does through the
// filled table. Should the table still be empty then, the first Present looks once more: the game runs by that time.
void arm_first(void *target)
{
    if (arm(target, false).state == State::NONE)
        look_again.store(true);
}

void arm_at_present(void *target)
{
    if (look_again.exchange(false))
        arm(target, true);
}

}

}
