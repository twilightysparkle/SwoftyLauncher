#include "core/diagnostics/crash/symbolizer.hpp"
#include "core/diagnostics/lobby_loop_logic.hpp"
#include "core/frontend/view_state.hpp"
#include "core/runtime/build.hpp"
#include "core/runtime/runtime.hpp"

#include <windows.h>

#include <safetyhook.hpp>
#include <swofty/mem.hpp>
#include <swofty/mixin.hpp>

#include <atomic>
#include <mutex>
#include <string>

// Logs a room lobby's scenario flipping back and forth, with who sets each value, and ACTOR_MISC_POOL passing 50 and
// 75 per cent outside a session. Log only. SWOFTY_LOBBY_LOG=0 turns it off.

namespace {

namespace ll = runtime::lobby_loop;

constexpr size_t FRAMES = 6;

// The allocation of one front end driver's head morph data, made as the driver is spawned
// (Game_FrontendSceneDriver_DetermineMorphDataForDriver).
const runtime::Sig DRIVER_MORPH{"the front end driver's morph data allocation",
                                "BA 90 D0 00 00 41 B8 10 00 00 00 48 89 D9 41 FF D1", 0x289dacc};

struct Stack {
    int value = -1;
    void *frames[FRAMES] = {};
    USHORT n = 0;
};

struct State {
    std::mutex lock;
    ll::Flips flips;
    ll::Level level;
    Stack to[2];
};

State &state()
{
    static State s;
    return s;
}

safetyhook::MidHook &driver_hook()
{
    static safetyhook::MidHook h;
    return h;
}

constinit std::atomic<uint64_t> drivers{0};

void on_driver(safetyhook::Context &) { drivers.fetch_add(1, std::memory_order_relaxed); }

bool off()
{
    static const bool value = [] {
        char v[8] = {};
        DWORD n = GetEnvironmentVariableA("SWOFTY_LOBBY_LOG", v, sizeof v);
        return n == 1 && v[0] == '0';
    }();
    return value;
}

std::string callers(const Stack &s)
{
    std::string out;
    for (USHORT i = 0; i < s.n; ++i) {
        HMODULE module = nullptr;
        char text[96];
        const auto at = reinterpret_cast<uintptr_t>(s.frames[i]);
        if (GetModuleHandleExW(GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
                               reinterpret_cast<LPCWSTR>(at), &module) &&
            module)
            snprintf(text, sizeof text, "%s+0x%llx", crash::module_name(module).c_str(),
                     (unsigned long long)(at - reinterpret_cast<uintptr_t>(module)));
        else
            snprintf(text, sizeof text, "0x%llx", (unsigned long long)at);
        out += out.empty() ? text : std::string(" < ") + text;
    }
    return out.empty() ? std::string("an unread stack") : out;
}

}

namespace runtime {

void lobby_loop_setup()
{
    static bool done;
    if (done || off() || !verified_build())
        return;
    done = true;
    const uintptr_t at = find(DRIVER_MORPH, "setup", "lobby");
    if (!at)
        return;
    auto made = safetyhook::MidHook::create(reinterpret_cast<void *>(at), on_driver);
    if (made)
        driver_hook() = std::move(*made);
    else
        swofty::log("[lobby] driver count: the hook failed");
}

bool lobby_loop_on() { return !off(); }

void lobby_scenario_set(uint8_t scenario, int role)
{
    Stack now_stack;
    now_stack.value = scenario;
    std::string line;
    Stack to_current, to_previous;
    ll::Flips told;
    {
        State &s = state();
        std::lock_guard<std::mutex> g(s.lock);
        const uint64_t now = GetTickCount64();
        if (!s.flips.change(scenario, now))
            return;
        now_stack.n = RtlCaptureStackBackTrace(1, FRAMES, now_stack.frames, nullptr);
        Stack &slot =
            s.to[0].value == scenario || (s.to[1].value != scenario && s.to[0].value != s.flips.previous) ? s.to[0] : s.to[1];
        slot = now_stack;
        if (!s.flips.due(now))
            return;
        const Stack &other = &slot == &s.to[0] ? s.to[1] : s.to[0];
        told = s.flips;
        to_current = slot;
        if (other.value == told.previous)
            to_previous = other;
    }
    line = ll::flips_line(told, role, callers(to_current), callers(to_previous));
    swofty::log("%s", line.c_str());
}

// Once a second off the flow tick; a session ends the lobby's counts.
void lobby_loop_tick()
{
    static uint64_t next;
    const uint64_t now = GetTickCount64();
    if (off() || !verified_build() || now < next)
        return;
    next = now + 1000;
    const bool session = frontend::view::in_session();
    uint64_t allocated = 0, size = 0;
    const bool read = !session && named_heap_usage("ACTOR_MISC_POOL", allocated, size);
    std::string stopped, level;
    {
        State &s = state();
        std::lock_guard<std::mutex> g(s.lock);
        if (s.flips.stopped(now, session))
            stopped = ll::stopped_line(s.flips, session);
        if (session) {
            s.flips = {};
            s.level = {};
            s.to[0] = {};
            s.to[1] = {};
            drivers.store(0, std::memory_order_relaxed);
        } else if (read) {
            if (int step = s.level.due(allocated, size))
                level = ll::level_line(step, allocated, size, drivers.load(std::memory_order_relaxed), bool(driver_hook()),
                                       s.flips.changes);
        }
    }
    if (!stopped.empty())
        swofty::log("%s", stopped.c_str());
    if (!level.empty())
        swofty::log("%s", level.c_str());
}

}
