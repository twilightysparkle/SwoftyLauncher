#include "core/diagnostics/race_watch.hpp"

#include <windows.h>

#include <swofty/mixin.hpp>

#include <atomic>
#include <cstdio>
#include <cstring>
#include <iterator>
#include <mutex>

#include "core/diagnostics/perf/sysmem.hpp"
#include "core/diagnostics/race_watch_logic.hpp"
#include "core/frontend/view_state.hpp"
#include "core/guards/session/grid_portrait_guard.hpp"
#include "core/hooks/hooks.hpp"
#include "core/live/live_snapshot.hpp"
#include "core/runtime/build.hpp"
#include "core/runtime/loader/hook_install.hpp"
#include "core/runtime/runtime.hpp"

// The race that never gets going (race_watch_logic.hpp): one block of [race-watch] lines per session load, and the
// [screen] lines for the loading screens' view models. It only reads and logs. SWOFTY_RACE_WATCH=0 turns the watch off
// and SWOFTY_LOADING_VIEW_LOG=0 the view model hooks.

namespace {

namespace rw = runtime::race_watch;

std::mutex lock;
constinit rw::Watch watch{};
bool watch_on = false;
uint64_t polled = 0;
std::atomic<bool> laps_read{false};
rw::Look look; // the frame thread's
uint32_t live_cars = 0;
uint32_t no_generator = 0, portraits_before = 0;
uint64_t no_generator_at = 0;

const runtime::Sig S_LOADING_ON{
    "Game_LoadingScreenViewModel activate",
    "41 57 41 56 41 55 41 54 56 57 55 53 48 81 EC B8 00 00 00 C5 F8 29 B4 24 A0 00 00 00 48 89 CE 48 8B 89 90 02 00 00 "
    "48 8B 41 10 48 83 C1 10 FF 90 F0 00 00 00 C7 44 24 20 00 00 00 00 48 89 C1 B2 10 41 B0 01",
    0x1ca43e0};
const runtime::Sig S_LOADING_OFF{
    "Game_LoadingScreenViewModel deactivate",
    "41 56 56 57 53 48 83 EC 68 48 89 CE 48 8B 89 90 02 00 00 48 8B 41 10 48 83 C1 10 FF 90 F0 00 00 00 C7 44 24 20 00 "
    "00 00 00 48 89 C1 B2 10 45 31 C0",
    0x1ca7ae0};
const runtime::Sig S_TRANSITION_ON{
    "Game_LoadingScreenTransitionViewModel activate",
    "41 57 41 56 41 55 41 54 56 57 55 53 B8 C8 18 00 00 E8 ?? ?? ?? ?? 48 29 C4 C5 F8 29 B4 24 B0 18 00 00 49 89 CF 48 "
    "8B 89 70 05 00 00 48 8B 41 10 48 83 C1 10 FF 90 D0 00 00 00",
    0x1c9a7e0};
const runtime::Sig S_TRANSITION_OFF{
    "Game_LoadingScreenTransitionViewModel deactivate",
    "41 56 56 57 53 48 83 EC 78 C5 F8 29 74 24 60 48 89 CE 48 8B 0D ?? ?? ?? ?? 48 8D 15 ?? ?? ?? ?? 4C 8D 05 ?? ?? ?? "
    "?? 45 31 C9 E8",
    0x1ca2990};

constexpr size_t kViews = 2;
constexpr const char *WHAT[kViews] = {"loading screen", "loading transition screen"};
const runtime::Sig *const ON[kViews] = {&S_LOADING_ON, &S_TRANSITION_ON};
const runtime::Sig *const OFF[kViews] = {&S_LOADING_OFF, &S_TRANSITION_OFF};
constinit rw::OpenViews open_views[kViews];
safetyhook::MidHook on_hooks[kViews], off_hooks[kViews];

template <size_t I> void view_on(safetyhook::Context &ctx)
{
    if (open_views[I].on(ctx.rcx, GetTickCount64()))
        swofty::log("[screen] %s on", WHAT[I]);
}

template <size_t I> void view_off(safetyhook::Context &ctx)
{
    uint64_t ms = 0;
    if (open_views[I].off(ctx.rcx, GetTickCount64(), ms)) {
        char line[160];
        rw::off_text(line, sizeof line, WHAT[I], ms, runtime::game_closing());
        swofty::log("%s", line);
    }
}

// Both or neither: an on without its off would read as a screen that never closes.
template <size_t I> void hook_view()
{
    const uintptr_t on = runtime::find(*ON[I], "screen", "screen"), off = runtime::find(*OFF[I], "screen", "screen");
    if (!on || !off)
        return;
    if (auto r = runtime::loader::install(off_hooks[I], off, OFF[I]->what, view_off<I>); !r) {
        swofty::log("[screen] %s not watched: %s", WHAT[I], r.why.c_str());
        return;
    }
    if (auto r = runtime::loader::install(on_hooks[I], on, ON[I]->what, view_on<I>); !r)
        swofty::log("[screen] %s not watched: %s", WHAT[I], r.why.c_str());
}

bool env_off(const char *name)
{
    char v[8] = {};
    DWORD n = GetEnvironmentVariableA(name, v, sizeof v);
    return n && n < sizeof v && (!strcmp(v, "0") || !strcmp(v, "off"));
}

void log_lines(const char *text)
{
    for (const char *at = text; *at;) {
        const char *end = std::strchr(at, '\n');
        const size_t len = end ? size_t(end - at) : std::strlen(at);
        swofty::log("[race-watch] %.*s", int(len), at);
        at += len + (end ? 1 : 0);
    }
}

void tell(uint64_t still, bool cars_read, const char *screens, uint32_t cars, uint32_t generator, uint64_t generator_at,
          uint32_t released, uint64_t now)
{
    static char text[4096];
    if (cars_read) {
        swofty::log("[race-watch] the race has not started moving: no car has moved and there has been no lap, pit or flag "
                    "change for %llu s with the HUD up",
                    (unsigned long long)(still / 1000));
        swofty::log("[race-watch] a player waiting on the grid, in the garage or in the pause menu gives these lines too; "
                    "nothing is changed");
    } else {
        swofty::log("[race-watch] no lap completed for %llu s", (unsigned long long)(still / 1000));
        swofty::log("[race-watch] a long lap is a normal reason, as is a player waiting on the grid, in the garage or in the "
                    "pause menu (the cars' movement and the flags are not read in this session); nothing is changed");
    }
    runtime::load_stall_describe(text, sizeof text);
    log_lines(text);
    log_lines(screens);
    if (runtime::loading_view_report(text, sizeof text))
        log_lines(text);
    else
        swofty::log("[race-watch] no loading screen view model has been on");
    const auto view = frontend::view::current();
    swofty::log("[race-watch] view: camera kind %u, flags 0x%x%s%s, pause reasons 0x%x, %u car(s)", view.kind, view.flags,
                view.flags & frontend::view::MENU ? " (menu)" : "", view.flags & frontend::view::CUTSCENE ? " (cutscene)" : "",
                frontend::view::pause_reasons(), cars);
    swofty::log("[race-watch] grid portraits released by the guard in this load: %u", released);
    if (generator)
        swofty::log("[race-watch] the game found no free texture generator %u time(s) in this load, the last %llu s ago",
                    generator, (unsigned long long)((now - generator_at) / 1000));
    else
        swofty::log("[race-watch] the game never ran out of texture generators in this load");
    perf::sysmem::Video v;
    if (perf::sysmem::last_video(v))
        swofty::log("[race-watch] video memory: %llu MiB used of a %llu MiB budget, read %llu s ago",
                    (unsigned long long)(v.used >> 20), (unsigned long long)(v.budget >> 20),
                    (unsigned long long)((now - v.at_ms) / 1000));
    else
        swofty::log("[race-watch] video memory: not sampled");
}

}

namespace runtime {

void race_watch_setup()
{
    static bool done;
    if (done)
        return;
    done = true;
    if (env_off("SWOFTY_LOADING_VIEW_LOG"))
        swofty::log("[screen] loading screen view models not watched (SWOFTY_LOADING_VIEW_LOG=0)");
    else {
        hook_view<0>();
        hook_view<1>();
    }
    if (env_off("SWOFTY_RACE_WATCH")) {
        swofty::log("[race-watch] off (SWOFTY_RACE_WATCH=0)");
        return;
    }
    std::lock_guard<std::mutex> g(lock);
    watch_on = true;
}

void race_watch_flow(uint32_t hash, uint32_t to, const char *name)
{
    std::lock_guard<std::mutex> g(lock);
    if (name && !std::strcmp(name, "StateLoadSession") && to == 1) {
        no_generator = 0;
        portraits_before = grid_portraits::released();
    }
    watch.flow(hash, to, name);
}

void race_watch_screen(const char *name)
{
    std::lock_guard<std::mutex> g(lock);
    watch.screen(name, GetTickCount64());
}

void race_watch_game_line(const char *line)
{
    if (!line || !std::strstr(line, "No available generators"))
        return;
    std::lock_guard<std::mutex> g(lock);
    no_generator++;
    no_generator_at = GetTickCount64();
}

void race_watch_lap()
{
    std::lock_guard<std::mutex> g(lock);
    watch.lap();
}

void race_watch_laps_read() { laps_read.store(true); }

void race_watch_cars(const swofty_core::live::Snapshot &s)
{
    if (GetTickCount64() - polled < 1000)
        return;
    live_cars = 0;
    look = rw::Look{};
    if (!s.valid)
        return;
    look.red_flag = s.ses.red_flag;
    look.safety_car = s.ses.safety_car;
    look.yellow_sectors = s.ses.yellow_sectors;
    look.chequered = s.ses.chequered;
    finish_stall_flag(s.ses.chequered);
    for (size_t i = 0; i < rw::kCars && i < std::size(s.cars); i++) {
        if (!s.present[i])
            continue;
        const SwoftyLiveCar &from = s.cars[i];
        rw::Car &c = look.cars[i];
        live_cars++;
        c.present = true;
        c.has_speed = from.have & SWOFTY_LIVE_HAVE_SPEED;
        c.speed = from.speed;
        if (from.have & SWOFTY_LIVE_HAVE_PROGRESS)
            c.lap = from.lap;
        c.has_pit = from.have & SWOFTY_LIVE_HAVE_PIT;
        if (c.has_pit) {
            c.pit_state = from.pit_state;
            c.pit_status = from.pit_status;
            c.pit_stops = from.pit_stops;
        }
    }
}

void race_watch_tick()
{
    const uint64_t now = GetTickCount64();
    if (now - polled < 1000)
        return;
    polled = now;
    look.now = now;
    look.laps_read = laps_read.load();
    auto facts = swofty_core::hooks::core().current();
    look.race = facts && facts->session && facts->session->type == "race";
    look.room = facts && facts->room;
    const uint32_t flags = frontend::view::current().flags;
    look.away = flags & (frontend::view::REPLAY | frontend::view::PHOTO | frontend::view::SPECTATING);
    static char screens[1024];
    uint64_t still = 0, generator_at = 0;
    uint32_t generator = 0, released = 0;
    bool cars_read = false;
    {
        std::lock_guard<std::mutex> g(lock);
        if (!watch_on || !watch.poll(look))
            return;
        still = watch.still_ms(now);
        cars_read = watch.cars_read();
        watch.screens_line(screens, sizeof screens, now);
        generator = no_generator;
        generator_at = no_generator_at;
        released = grid_portraits::released() - portraits_before;
    }
    tell(still, cars_read, screens, live_cars, generator, generator_at, released, now);
}

size_t loading_view_report(char *out, size_t cap)
{
    if (!cap)
        return 0;
    out[0] = 0;
    const uint64_t now = GetTickCount64();
    size_t n = 0;
    for (size_t i = 0; i < kViews; i++)
        if (n + 1 < cap)
            n += open_views[i].line(WHAT[i], out + n, cap - n, now);
    return n;
}

}
