// swofty_std.dll's Windows side: the exports the loader calls (boot.h), what the core reads of the running game and
// the system, the platform Live runs the game through (reads, writes and calls under SEH, the save handler's lock, and
// the hooks, with F1 25's safetyhook), and the plugin loads, each under a fault guard so a plugin that faults is
// unloaded instead of taking the game with it.
#define WIN32_LEAN_AND_MEAN
#include <windows.h>

#include <psapi.h>

#include <atomic>
#include <cstring>
#include <ctime>
#include <list>
#include <mutex>
#include <optional>
#include <string>
#include <utility>
#include <vector>

#include <safetyhook.hpp>

#include "../common/boot.h"
#include "../common/draw_guard.h"
#include "../common/reentry.h"
#include "../common/string_guard.h"
#include "conflicts.hpp"
#include "core.hpp"
#include "crash.hpp"
#include "exit_record.hpp"
#include "guard.hpp"
#include "guard_veh.hpp"
#include "guarded_call.hpp"
#include "hook_slot.hpp"
#include "live.hpp"
#include "looks_guard.hpp"
#include "log.hpp"
#include "mixin.hpp"
#include "paths.hpp"
#include "plugins.hpp"
#include "ue_table.hpp"

namespace {

bool guarded_copy(void *to, const void *from, size_t n)
{
    return f1m::seh::run([&] { f1m::guard::copy_bytes(to, from, n); });
}

template <class F> bool into_game(uintptr_t fn, F body)
{
    return f1m::seh::call(fn, body, [](const char *line) { f1m::log().line("%s", line); });
}

using GameFn = uintptr_t (*)(uintptr_t, uintptr_t, uintptr_t, uintptr_t);

bool guarded_call(GameFn fn, uintptr_t a, uintptr_t b, uintptr_t c, uintptr_t d, uintptr_t *ret)
{
    return into_game(reinterpret_cast<uintptr_t>(fn), [&] { *ret = fn(a, b, c, d); });
}

using GameFloatFn = uintptr_t (*)(uintptr_t, float);
using GameFloat3Fn = uintptr_t (*)(uintptr_t, uintptr_t, float, uintptr_t);
using Game6Fn = uintptr_t (*)(uintptr_t, uintptr_t, uintptr_t, uintptr_t, uintptr_t, uintptr_t);

bool guarded_call_float3(GameFloat3Fn fn, uintptr_t a, uintptr_t b, float x, uintptr_t d, uintptr_t *ret)
{
    return into_game(reinterpret_cast<uintptr_t>(fn), [&] { *ret = fn(a, b, x, d); });
}

bool guarded_call6(Game6Fn fn, const uintptr_t *a, uintptr_t *ret)
{
    return into_game(reinterpret_cast<uintptr_t>(fn), [&] { *ret = fn(a[0], a[1], a[2], a[3], a[4], a[5]); });
}

bool guarded_call_float(GameFloatFn fn, uintptr_t a, float x, uintptr_t *ret)
{
    return into_game(reinterpret_cast<uintptr_t>(fn), [&] { *ret = fn(a, x); });
}

bool guarded_try_lock(LPCRITICAL_SECTION cs)
{
    bool got = false;
    return f1m::seh::run([&] { got = TryEnterCriticalSection(cs) != 0; }) && got;
}

void reentry_report(const char *hook, int limit)
{
    static std::atomic<uint32_t> reported{0};
    if (reported.fetch_add(1) >= 8)
        return;
    f1m::log().line("hook %s: entered %d deep on one thread; a hook chain loops back into this detour, or the game "
                    "function calls itself. The call is cut here and answers empty",
                    hook, limit);
}

bool cut(const f1m::Reentry &in, const char *hook) { return f1m::reentry_cut(in, hook, reentry_report); }

safetyhook::InlineHook g_engine_tick, g_race_tick, g_sim_step, g_car_update, g_push, g_race_event, g_practice, g_grid,
    g_registrar, g_advance, g_day_end, g_can_advance, g_advance_days, g_stage, g_ai_setup, g_track_entry, g_track_fallback_data,
    g_track_fallback_autogen, g_car_setup, g_string_guard, g_preseason, g_board_long_term, g_board_season;
std::vector<safetyhook::Allocation> g_relays;
uintptr_t g_controller_leaf = 0, g_first_tyre = 0, g_practice_setup = 0, g_release_card = 0, g_ers_limit = 0, g_warned_limit = 0,
          g_team_filter = 0, g_team_build = 0, g_team_copy = 0, g_tryload = 0, g_preseason_settings = 0, g_preseason_sponsors = 0;
thread_local f1m::Preseason t_preseason;

struct EngineTickTag;
struct RaceTickTag;
struct SimStepTag;
struct CarUpdateTag;
struct PushTag;
struct RaceEventTag;
struct PracticeTag;
struct GridTag;
struct RegistrarTag;
struct AdvanceTag;
struct StageTag;
struct DayEndTag;
struct CanAdvanceTag;
struct AdvanceDaysTag;
struct CarSetupTag;
struct AiSetupTag;
struct TrackEntryTag;
struct FallbackDataTag;
struct FallbackAutogenTag;
struct StringGuardTag;

uintptr_t engine_tick(void *engine, float delta, bool idle)
{
    f1m::Reentry in(f1m::ReentryDepth<EngineTickTag>::value);
    if (cut(in, "UGameEngine::Tick"))
        return 0;
    auto r = g_engine_tick.call<uintptr_t>(engine, delta, idle);
    if (!in.outermost())
        return r;
    f1m::crash::note_tick();
    f1m::LoadTimer timer(f1m::live().load());
    f1m::live().on_engine_tick(delta);
    return r;
}

uintptr_t race_tick(void *sim, float delta, uintptr_t type, uintptr_t function)
{
    f1m::Reentry in(f1m::ReentryDepth<RaceTickTag>::value);
    if (cut(in, "race tick"))
        return 0;
    delta = f1m::live().race_delta(reinterpret_cast<uintptr_t>(sim), delta);
    auto r = g_race_tick.call<uintptr_t>(sim, delta, type, function);
    f1m::LoadTimer timer(f1m::live().load());
    f1m::live().on_race_tick(reinterpret_cast<uintptr_t>(sim));
    return r;
}

uintptr_t sim_step(void *sim)
{
    f1m::Reentry in(f1m::ReentryDepth<SimStepTag>::value);
    if (cut(in, "sim step"))
        return 0;
    bool runs = false;
    {
        f1m::LoadTimer timer(f1m::live().load());
        runs = f1m::live().on_sim_step(reinterpret_cast<uintptr_t>(sim));
    }
    if (!runs)
        return 0;
    return g_sim_step.call<uintptr_t>(sim);
}

uintptr_t car_update(void *actor)
{
    f1m::Reentry in(f1m::ReentryDepth<CarUpdateTag>::value);
    if (cut(in, "car update"))
        return 0;
    auto r = g_car_update.call<uintptr_t>(actor);
    f1m::LoadTimer timer(f1m::live().load());
    f1m::live().on_car_updated(reinterpret_cast<uintptr_t>(actor));
    return r;
}

uintptr_t time_scale_push(void *sim, uint8_t layer, bool on, float scale)
{
    f1m::Reentry in(f1m::ReentryDepth<PushTag>::value);
    if (cut(in, "time scale push"))
        return 0;
    if (!f1m::live().on_time_scale_push(layer, on, scale))
        return 0;
    return g_push.call<uintptr_t>(sim, layer, on, scale);
}

uintptr_t race_event(void *manager, void *event)
{
    f1m::Reentry in(f1m::ReentryDepth<RaceEventTag>::value);
    if (cut(in, "race event"))
        return 0;
    f1m::live().on_race_event(reinterpret_cast<uintptr_t>(event));
    return g_race_event.call<uintptr_t>(manager, event);
}

uintptr_t practice_pick(void *manager, uint8_t team, void *car1, void *car2)
{
    f1m::Reentry in(f1m::ReentryDepth<PracticeTag>::value);
    if (cut(in, "practice driver pick"))
        return 0;
    const auto at = reinterpret_cast<uintptr_t>(manager);
    const auto held = f1m::live().practice_begin(at, team);
    auto r = g_practice.call<uintptr_t>(manager, team, car1, car2);
    f1m::live().practice_end(held, at, reinterpret_cast<uintptr_t>(car1), reinterpret_cast<uintptr_t>(car2));
    return r;
}

uintptr_t grid_place(void *sim, void *entry, uint8_t c)
{
    f1m::Reentry in(f1m::ReentryDepth<GridTag>::value);
    if (cut(in, "grid place"))
        return 0;
    f1m::live().on_grid_place(reinterpret_cast<uintptr_t>(sim), reinterpret_cast<uintptr_t>(entry));
    return g_grid.call<uintptr_t>(sim, entry, c);
}

uintptr_t registrar(void *handlers, void *view)
{
    f1m::Reentry in(f1m::ReentryDepth<RegistrarTag>::value);
    if (cut(in, "handler registrar"))
        return 0;
    auto r = g_registrar.call<uintptr_t>(handlers, view);
    f1m::live().on_registrar(reinterpret_cast<uintptr_t>(handlers));
    return r;
}

uintptr_t advance_pressed(void *view, uintptr_t a, uintptr_t b, uintptr_t c)
{
    f1m::Reentry in(f1m::ReentryDepth<AdvanceTag>::value);
    if (cut(in, "advance pressed"))
        return 0;
    if (!f1m::live().on_advance_pressed(reinterpret_cast<uintptr_t>(view)))
        return 0;
    return g_advance.call<uintptr_t>(view, a, b, c);
}

uintptr_t advance_days(void *manager, int32_t days, uint8_t mode)
{
    f1m::Reentry in(f1m::ReentryDepth<AdvanceDaysTag>::value);
    if (cut(in, "advance days"))
        return 0;
    if (!f1m::live().on_advance_days(reinterpret_cast<uintptr_t>(manager), days, mode))
        return 0;
    return g_advance_days.call<uintptr_t>(manager, days, mode);
}

uintptr_t stage_proceed(void *weekend, uintptr_t b, uintptr_t c, uintptr_t d)
{
    f1m::Reentry in(f1m::ReentryDepth<StageTag>::value);
    if (cut(in, "stage proceed"))
        return 0;
    if (!f1m::live().on_stage_proceed(reinterpret_cast<uintptr_t>(weekend)))
        return 0;
    return g_stage.call<uintptr_t>(weekend, b, c, d);
}

uintptr_t day_end(void *manager, int32_t day)
{
    f1m::Reentry in(f1m::ReentryDepth<DayEndTag>::value);
    if (cut(in, "day end"))
        return 0;
    f1m::live().on_day_begin(day, reinterpret_cast<uintptr_t>(manager));
    auto r = g_day_end.call<uintptr_t>(manager, day);
    f1m::live().on_day_end(day);
    return r;
}

bool can_advance_day(void *dbm)
{
    f1m::Reentry in(f1m::ReentryDepth<CanAdvanceTag>::value);
    if (cut(in, "CanAdvanceDay"))
        return false;
    uintptr_t caller = reinterpret_cast<uintptr_t>(__builtin_return_address(0));
    bool r = g_can_advance.call<bool>(dbm);
    if (!r)
        r = f1m::live().on_can_advance_refused(reinterpret_cast<uintptr_t>(dbm), caller,
                                               [dbm] { return g_can_advance.call<bool>(dbm); });
    f1m::live().on_can_advance_day(r, reinterpret_cast<uintptr_t>(dbm));
    return r;
}

uintptr_t ai_team_filter(void *captures, int64_t *team)
{
    int64_t id = 0;
    if (guarded_copy(&id, team, sizeof id) && !f1m::live().on_ai_team_filter(id))
        return 0;
    return reinterpret_cast<uintptr_t (*)(void *, int64_t *)>(g_team_filter)(captures, team);
}

// The team row getter's copy of its optional row to the caller. The optional's set flag follows the row; a row the
// cache query did not set is stack garbage, which the game's copy would read, so the caller gets a zeroed row instead.
uintptr_t team_row_copy(void *to, const void *from)
{
    uint8_t set = 1;
    if (guarded_copy(&set, static_cast<const uint8_t *>(from) + f1m::TEAM_ROW_SET, 1) && !set) {
        int64_t team = 0;
        guarded_copy(&team, static_cast<const uint8_t *>(from) - f1m::TEAM_ID_BEFORE_ROW, sizeof team);
        std::memset(to, 0, f1m::TEAM_ROW_SIZE);
        f1m::live().on_team_row_missing(reinterpret_cast<uintptr_t>(to), team);
        return reinterpret_cast<uintptr_t>(to);
    }
    f1m::live().on_team_row_found(reinterpret_cast<uintptr_t>(to));
    return reinterpret_cast<uintptr_t (*)(void *, const void *)>(g_team_copy)(to, from);
}

uintptr_t preseason_start(uintptr_t dbm, uintptr_t b, uintptr_t c)
{
    f1m::PreseasonScope run(t_preseason, dbm);
    return g_preseason.call<uintptr_t>(dbm, b, c);
}

uintptr_t preseason_settings(uintptr_t out, uintptr_t b, uintptr_t c, uintptr_t d)
{
    auto r = reinterpret_cast<uintptr_t (*)(uintptr_t, uintptr_t, uintptr_t, uintptr_t)>(g_preseason_settings)(out, b, c, d);
    if (t_preseason.dbm)
        t_preseason.earlier = f1m::live().on_preseason_settings(t_preseason.dbm, out);
    return r;
}

uintptr_t preseason_sponsors(uintptr_t dbm, uintptr_t flag)
{
    if (!f1m::live().on_preseason_sponsors(t_preseason, dbm, (flag & 0xff) != 0))
        flag = 0;
    return reinterpret_cast<uintptr_t (*)(uintptr_t, uintptr_t)>(g_preseason_sponsors)(dbm, flag);
}

uintptr_t board_objective(safetyhook::InlineHook &game, bool season_objective, uintptr_t closure, uintptr_t team_row)
{
    f1m::BoardObjective o;
    if (t_preseason.dbm && f1m::live().on_board_objective(t_preseason, closure, team_row, season_objective, o))
        // The builds whose generator takes no last argument ignore it.
        return reinterpret_cast<uintptr_t (*)(uintptr_t, int64_t, uintptr_t, int64_t, uintptr_t)>(o.make)(o.dbm, o.season, o.flag,
                                                                                                          o.team, 0);
    return game.call<uintptr_t>(closure, team_row);
}

uintptr_t board_long_term(uintptr_t closure, uintptr_t team_row)
{
    return board_objective(g_board_long_term, false, closure, team_row);
}

uintptr_t board_season(uintptr_t closure, uintptr_t team_row) { return board_objective(g_board_season, true, closure, team_row); }

// GetTeamData's fill of the FTeamData (the out) from the team row and the season; skipped for a row the getter found no
// team for, which leaves the FTeamData the game default-constructed just before.
uintptr_t team_data_build(void *dbm, void *season, void *row, void *out)
{
    if (f1m::live().on_team_data_build(reinterpret_cast<uintptr_t>(row)))
        return 0;
    return reinterpret_cast<uintptr_t (*)(void *, void *, void *, void *)>(g_team_build)(dbm, season, row, out);
}

// CarActor_Setup's FSoftObjectPath::TryLoad(path, load context) of the car data asset: the season path Live names
// first; what it gives back is used only when Live accepts it, else the actor's own path is loaded as the game would.
uintptr_t car_da_load(void *path, void *context)
{
    auto tryload = reinterpret_cast<uintptr_t (*)(void *, void *)>(g_tryload);
    uintptr_t season = f1m::live().on_car_da_path(reinterpret_cast<uintptr_t>(path));
    if (season) {
        uintptr_t got = tryload(reinterpret_cast<void *>(season), context);
        if (f1m::live().on_car_da_loaded(reinterpret_cast<uintptr_t>(path), got))
            return got;
    }
    return tryload(path, context);
}

uintptr_t car_setup(void *actor, void *params)
{
    f1m::Reentry in(f1m::ReentryDepth<CarSetupTag>::value);
    if (cut(in, "CarActor_Setup"))
        return 0;
    f1m::live().on_car_setup_pre(reinterpret_cast<uintptr_t>(actor));
    auto r = g_car_setup.call<uintptr_t>(actor, params);
    f1m::live().on_car_setup(reinterpret_cast<uintptr_t>(actor));
    return r;
}

uint8_t controller_for(uint8_t car, bool is_player_team)
{
    auto leaf = reinterpret_cast<uint8_t (*)(uint8_t, bool)>(g_controller_leaf);
    return f1m::live().on_controller_for(car, is_player_team, leaf(car, is_player_team));
}

uint8_t start_tyre(void *strategy, uint8_t car)
{
    auto first = reinterpret_cast<uint8_t (*)(void *, uint8_t)>(g_first_tyre);
    return f1m::live().on_start_tyre(car, first(strategy, car));
}

void practice_setup(void *weekend, uint8_t car, float share)
{
    if (!f1m::live().keeps_setup(car))
        reinterpret_cast<void (*)(void *, uint8_t, float)>(g_practice_setup)(weekend, car, share);
}

void release_card(void *screens, uint8_t car, float distance, float fuel, uint8_t controller, float now, uint8_t stage)
{
    if (f1m::live().shows_release(car))
        reinterpret_cast<void (*)(void *, uint8_t, float, float, uint8_t, float, uint8_t)>(g_release_card)(
            screens, car, distance, fuel, controller, now, stage);
}

uint8_t ers_limit(void *db, uint8_t change)
{
    return f1m::live().on_ers_limit(reinterpret_cast<uint8_t (*)(void *, uint8_t)>(g_ers_limit)(db, change));
}

int32_t warned_limit(void *db, uint8_t change)
{
    return f1m::live().on_warned_limit(change, reinterpret_cast<int32_t (*)(void *, uint8_t)>(g_warned_limit)(db, change));
}

constexpr uintptr_t SIM_STATE_TRACK_ID = 0x5d5df;

// RaceAIStrategist_Setup takes the sim state in its fourth argument and the rest of its ten stack arguments through
// (the function reads up to the fourteenth). It reads the track id byte of the sim state twice, to point the
// strategist at that track's AI data; the byte holds the base track's id for the length of the call and is put back
// after it, since everything else reads the real id.
uintptr_t ai_setup(uintptr_t a0, uintptr_t a1, uintptr_t a2, uintptr_t state, uintptr_t a4, uintptr_t a5, uintptr_t a6,
                   uintptr_t a7, uintptr_t a8, uintptr_t a9, uintptr_t a10, uintptr_t a11, uintptr_t a12, uintptr_t a13)
{
    f1m::Reentry in(f1m::ReentryDepth<AiSetupTag>::value);
    if (cut(in, "RaceAIStrategist::Setup"))
        return 0;
    uint8_t real = 0, base = 0;
    uintptr_t at = state + SIM_STATE_TRACK_ID;
    if (guarded_copy(&real, reinterpret_cast<const void *>(at), 1))
        base = f1m::live().on_ai_setup_track(real);
    if (base && !guarded_copy(reinterpret_cast<void *>(at), &base, 1))
        base = 0;
    auto r = g_ai_setup.call<uintptr_t>(a0, a1, a2, state, a4, a5, a6, a7, a8, a9, a10, a11, a12, a13);
    if (base)
        guarded_copy(reinterpret_cast<void *>(at), &real, 1);
    return r;
}

uintptr_t track_entry(uintptr_t mgr, uintptr_t track)
{
    f1m::Reentry in(f1m::ReentryDepth<TrackEntryTag>::value);
    if (cut(in, "track entry"))
        return reinterpret_cast<uintptr_t>(f1m::guard::state().standin) + 8;
    auto r = g_track_entry.call<uintptr_t>(mgr, track);
    if (r >= 0x10)
        return r;
    f1m::live().on_track_entry_miss(static_cast<uint8_t>(track));
    if (static_cast<uint8_t>(track) != f1m::TRACK_FALLBACK_ID) {
        auto h = g_track_entry.call<uintptr_t>(mgr, f1m::TRACK_FALLBACK_ID);
        if (h >= f1m::TRACK_FOUND_MIN)
            return h;
    }
    return reinterpret_cast<uintptr_t>(f1m::guard::state().standin) + 8;
}

int string_readable(uint64_t at, size_t n) { return !IsBadReadPtr(reinterpret_cast<const void *>(at), n); }

uintptr_t string_guard(uintptr_t variant, uintptr_t source)
{
    f1m::Reentry in(f1m::ReentryDepth<StringGuardTag>::value);
    if (cut(in, "string variant"))
        return variant;
    int32_t num = 0;
    uint64_t data = 0;
    if (!IsBadReadPtr(reinterpret_cast<const void *>(source), 0x10)) {
        std::memcpy(&data, reinterpret_cast<const void *>(source), sizeof data);
        std::memcpy(&num, reinterpret_cast<const void *>(source + 8), sizeof num);
        if (swofty_f1m_string_ok(num, data, string_readable))
            return g_string_guard.call<uintptr_t>(variant, source);
    }
    char callers[512] = "";
    if (f1m::live().string_callers_wanted()) {
        void *stack[8];
        const USHORT depth = RtlCaptureStackBackTrace(1, 8, stack, nullptr);
        for (USHORT i = 0; i < depth; i++) {
            HMODULE module = nullptr;
            char path[MAX_PATH];
            if (!GetModuleHandleExW(GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
                                    static_cast<LPCWSTR>(stack[i]), &module))
                continue;
            const DWORD length = GetModuleFileNameA(module, path, MAX_PATH);
            if (length && length < MAX_PATH)
                swofty_f1m_string_caller(callers, sizeof callers, path,
                                         reinterpret_cast<uintptr_t>(stack[i]) - reinterpret_cast<uintptr_t>(module));
        }
    }
    f1m::live().on_string_guard(num, callers);
    swofty_f1m_string_empty(reinterpret_cast<uint8_t *>(variant));
    return variant;
}

uintptr_t track_fallback_data(uintptr_t sim)
{
    f1m::Reentry in(f1m::ReentryDepth<FallbackDataTag>::value);
    if (cut(in, "track data getter"))
        return reinterpret_cast<uintptr_t>(f1m::guard::state().standin) + 8;
    auto r = g_track_fallback_data.call<uintptr_t>(sim);
    if (r >= f1m::TRACK_FOUND_MIN)
        return r;
    r = f1m::live().on_track_getter_miss(f1m::TrackGetter::data, sim, r);
    return r >= f1m::TRACK_FOUND_MIN ? r : reinterpret_cast<uintptr_t>(f1m::guard::state().standin) + 8;
}

uintptr_t track_fallback_autogen(uintptr_t sim)
{
    f1m::Reentry in(f1m::ReentryDepth<FallbackAutogenTag>::value);
    if (cut(in, "autogen track data getter"))
        return reinterpret_cast<uintptr_t>(f1m::guard::state().standin) + 8;
    auto r = g_track_fallback_autogen.call<uintptr_t>(sim);
    if (r >= f1m::TRACK_FOUND_MIN)
        return r;
    r = f1m::live().on_track_getter_miss(f1m::TrackGetter::autogen, sim, r);
    return r >= f1m::TRACK_FOUND_MIN ? r : reinterpret_cast<uintptr_t>(f1m::guard::state().standin) + 8;
}

std::string hook_error(const safetyhook::InlineHook::Error &e)
{
    static const char *const NAMES[] = {"no memory near the target for the trampoline",
                                        "an instruction did not decode",
                                        "a short jump in the bytes it moves",
                                        "a rip-relative instruction out of range",
                                        "an instruction it cannot move",
                                        "the code would not unprotect",
                                        "not enough room at the target"};
    return e.type < sizeof NAMES / sizeof *NAMES ? NAMES[e.type] : "safetyhook error " + std::to_string(e.type);
}

std::string inline_hook(safetyhook::InlineHook &slot, uintptr_t at, void *detour)
{
    auto in = f1m::hook_into(slot, reinterpret_cast<void *>(at), detour);
    return in ? std::string() : hook_error(in.error());
}

// Points the rel32 of the instruction at `site` (its disp32 at `disp`, `len` bytes long) to a relay next to it that
// jumps on to `detour`.
std::string redirect(uintptr_t site, size_t disp, size_t len, void *detour)
{
    auto relay = safetyhook::Allocator::global()->allocate_near({reinterpret_cast<uint8_t *>(site)}, 14);
    if (!relay)
        return "no memory near the call for the relay";
    uint8_t jmp[14] = {0xFF, 0x25};
    auto to = reinterpret_cast<uintptr_t>(f1m::relay_to(detour));
    if (!to)
        return "no memory for the relay";
    std::memcpy(jmp + 6, &to, 8);
    std::memcpy(relay->data(), jmp, sizeof jmp);
    auto rel = static_cast<int32_t>(static_cast<intptr_t>(relay->address() - (site + len)));
    auto unprotected = safetyhook::unprotect(reinterpret_cast<uint8_t *>(site + disp), 4);
    if (!unprotected)
        return "the instruction would not unprotect";
    std::memcpy(reinterpret_cast<void *>(site + disp), &rel, 4);
    FlushInstructionCache(GetCurrentProcess(), reinterpret_cast<void *>(site), len);
    g_relays.push_back(std::move(*relay));
    return {};
}

void learn_image()
{
    auto base = reinterpret_cast<uintptr_t>(GetModuleHandleW(nullptr));
    auto *dos = reinterpret_cast<const IMAGE_DOS_HEADER *>(base);
    auto *nt = reinterpret_cast<const IMAGE_NT_HEADERS64 *>(base + dos->e_lfanew);
    f1m::guard::on_answered([] { f1m::crash::retract_fault_flag(); });
    f1m::crash::set_blame_exempt(
        [](uint64_t rip, uint64_t target) { return f1m::guard::is_site(static_cast<uintptr_t>(rip), target); });
    f1m::guard::learn(
        base, nt->OptionalHeader.SizeOfImage,
        [](uintptr_t at) { f1m::live().on_track_learn(at - reinterpret_cast<uintptr_t>(GetModuleHandleW(nullptr))); },
        [](uintptr_t at, const uint8_t *code, const SwoftyF1mGuardRegs *regs, uint64_t fault) {
            f1m::live().on_track_loop(at - reinterpret_cast<uintptr_t>(GetModuleHandleW(nullptr)), code, *regs, fault);
        },
        [](uintptr_t at, uint64_t value) {
            f1m::crash::damaged_pointer(at - reinterpret_cast<uintptr_t>(GetModuleHandleW(nullptr)), value);
        });
}

class WinPlatform final : public f1m::Platform {
public:
    bool read(uintptr_t at, void *out, size_t n) override
    {
        return at && guarded_copy(out, reinterpret_cast<const void *>(at), n);
    }
    bool write(uintptr_t at, const void *in, size_t n) override
    {
        if (!at || !guarded_copy(reinterpret_cast<void *>(at), in, n))
            return false;
        f1m::crash::wrote(at, n, f1m::crash::writing_part());
        return true;
    }
    bool call(uintptr_t fn, uintptr_t a, uintptr_t b, uintptr_t c, uintptr_t *ret) override
    {
        return fn && guarded_call(reinterpret_cast<GameFn>(fn), a, b, c, 0, ret);
    }
    bool call4(uintptr_t fn, uintptr_t a, uintptr_t b, uintptr_t c, uintptr_t d, uintptr_t *ret) override
    {
        return fn && guarded_call(reinterpret_cast<GameFn>(fn), a, b, c, d, ret);
    }
    bool call_float(uintptr_t fn, uintptr_t a, float x, uintptr_t *ret) override
    {
        return fn && guarded_call_float(reinterpret_cast<GameFloatFn>(fn), a, x, ret);
    }
    bool call_float3(uintptr_t fn, uintptr_t a, uintptr_t b, float x, uintptr_t d, uintptr_t *ret) override
    {
        return fn && guarded_call_float3(reinterpret_cast<GameFloat3Fn>(fn), a, b, x, d, ret);
    }
    bool call6(uintptr_t fn, const std::array<uintptr_t, 6> &args, uintptr_t *ret) override
    {
        return fn && guarded_call6(reinterpret_cast<Game6Fn>(fn), args.data(), ret);
    }
    bool try_lock(uintptr_t cs) override { return cs && guarded_try_lock(reinterpret_cast<LPCRITICAL_SECTION>(cs)); }
    void unlock(uintptr_t cs) override { LeaveCriticalSection(reinterpret_cast<LPCRITICAL_SECTION>(cs)); }
    uint32_t thread_id() override { return GetCurrentThreadId(); }
    std::string reserve_stack() override
    {
        if (f1m::crash::GUARD_PAGE_LINES_ON)
            f1m::crash::watch_guard_pages();
        char value[8] = {};
        const DWORD n = GetEnvironmentVariableA("SWOFTY_F1M_STACK_RESERVE", value, sizeof value);
        const bool set = n && n < sizeof value;
        const bool on = set && (!std::strcmp(value, "1") || !std::strcmp(value, "on"));
        const bool off = set && (!std::strcmp(value, "0") || !std::strcmp(value, "off"));
        if (off || (!on && !f1m::crash::STACK_RESERVE_ON))
            return "stack reserve: off";
        if (!f1m::crash::reserve_stack(f1m::crash::STACK_RESERVE))
            return "stack reserve: off (Windows refused it, error " + std::to_string(GetLastError()) + ")";
        return "stack reserve: " + std::to_string(f1m::crash::STACK_RESERVE / 1024) + " KB on the game thread";
    }
    int64_t process_cpu_us() override { return f1m::process_cpu_us(); }
    uint64_t committed() override
    {
        PROCESS_MEMORY_COUNTERS m{};
        return K32GetProcessMemoryInfo(GetCurrentProcess(), &m, sizeof m) ? m.PagefileUsage : 0;
    }
    std::string attach(uintptr_t at, void *detour, void **original, bool thunk) override
    {
        auto h = safetyhook::InlineHook::create(reinterpret_cast<void *>(at), detour, safetyhook::InlineHook::StartDisabled);
        if (!h)
            return hook_error(h.error());
        if (thunk && h->original_bytes().size() > 5)
            return "no memory near the thunk for the trampoline";
        *original = h->original<void *>();
        // Never taken out: a thread may be anywhere in it.
        static auto *kept = new std::list<safetyhook::InlineHook>;
        static std::mutex m;
        std::lock_guard<std::mutex> lock(m);
        kept->push_back(std::move(*h));
        if (auto on = kept->back().enable(); !on) {
            kept->pop_back();
            *original = nullptr;
            return hook_error(on.error());
        }
        return {};
    }
    bool run_guarded(const std::function<void()> &body) override
    {
        return f1m::seh::run([&] { body(); });
    }
    std::vector<std::pair<uintptr_t, size_t>> code() override
    {
        std::vector<std::pair<uintptr_t, size_t>> out;
        auto base = reinterpret_cast<uintptr_t>(GetModuleHandleW(nullptr));
        auto *dos = reinterpret_cast<const IMAGE_DOS_HEADER *>(base);
        auto *nt = reinterpret_cast<const IMAGE_NT_HEADERS64 *>(base + dos->e_lfanew);
        const IMAGE_SECTION_HEADER *s = IMAGE_FIRST_SECTION(nt);
        for (WORD i = 0; i < nt->FileHeader.NumberOfSections; i++, s++)
            if ((s->Characteristics & IMAGE_SCN_MEM_READ) && (s->Characteristics & IMAGE_SCN_MEM_EXECUTE))
                out.emplace_back(base + s->VirtualAddress, s->Misc.VirtualSize);
        return out;
    }
    std::string hook(f1m::Hook which, uintptr_t at, uintptr_t target, bool) override
    {
        switch (which) {
        case f1m::Hook::engine_tick:
            return inline_hook(g_engine_tick, at, reinterpret_cast<void *>(&engine_tick));
        case f1m::Hook::race_tick:
            return inline_hook(g_race_tick, at, reinterpret_cast<void *>(&race_tick));
        case f1m::Hook::sim_step:
            return inline_hook(g_sim_step, at, reinterpret_cast<void *>(&sim_step));
        case f1m::Hook::car_update:
            return inline_hook(g_car_update, at, reinterpret_cast<void *>(&car_update));
        case f1m::Hook::time_scale_push:
            return inline_hook(g_push, at, reinterpret_cast<void *>(&time_scale_push));
        case f1m::Hook::race_event:
            return inline_hook(g_race_event, at, reinterpret_cast<void *>(&race_event));
        case f1m::Hook::practice_pick:
            return inline_hook(g_practice, at, reinterpret_cast<void *>(&practice_pick));
        case f1m::Hook::grid_place:
            return inline_hook(g_grid, at, reinterpret_cast<void *>(&grid_place));
        case f1m::Hook::registrar:
            return inline_hook(g_registrar, at, reinterpret_cast<void *>(&registrar));
        case f1m::Hook::advance_handler:
            return inline_hook(g_advance, at, reinterpret_cast<void *>(&advance_pressed));
        case f1m::Hook::stage_proceed: {
            auto error = inline_hook(g_stage, at, reinterpret_cast<void *>(&stage_proceed));
            if (error.empty())
                f1m::live().set_stage_replay([](uintptr_t weekend) {
                    g_stage.call<uintptr_t>(reinterpret_cast<void *>(weekend), uintptr_t{0}, uintptr_t{0}, uintptr_t{0});
                });
            return error;
        }
        case f1m::Hook::advance_days:
            return inline_hook(g_advance_days, at, reinterpret_cast<void *>(&advance_days));
        case f1m::Hook::day_end:
            return inline_hook(g_day_end, at, reinterpret_cast<void *>(&day_end));
        case f1m::Hook::can_advance_day:
            return inline_hook(g_can_advance, at, reinterpret_cast<void *>(&can_advance_day));
        case f1m::Hook::preseason_start:
            return inline_hook(g_preseason, at, reinterpret_cast<void *>(&preseason_start));
        case f1m::Hook::preseason_settings:
            g_preseason_settings = target;
            return redirect(at, 1, 5, reinterpret_cast<void *>(&preseason_settings));
        case f1m::Hook::preseason_sponsors:
        case f1m::Hook::preseason_sponsors_quiet:
            g_preseason_sponsors = target;
            return redirect(at, 1, 5, reinterpret_cast<void *>(&preseason_sponsors));
        case f1m::Hook::board_long_term:
            return inline_hook(g_board_long_term, at, reinterpret_cast<void *>(&board_long_term));
        case f1m::Hook::board_season:
            return inline_hook(g_board_season, at, reinterpret_cast<void *>(&board_season));
        case f1m::Hook::controller_for:
            g_controller_leaf = target;
            return redirect(at, 1, 5, reinterpret_cast<void *>(&controller_for));
        case f1m::Hook::start_tyre:
            g_first_tyre = target;
            return redirect(at, 1, 5, reinterpret_cast<void *>(&start_tyre));
        case f1m::Hook::practice_setup:
            g_practice_setup = target;
            return redirect(at, 1, 5, reinterpret_cast<void *>(&practice_setup));
        case f1m::Hook::release_card:
            g_release_card = target;
            return redirect(at, 1, 5, reinterpret_cast<void *>(&release_card));
        case f1m::Hook::ers_limit:
            g_ers_limit = target;
            return redirect(at, 1, 5, reinterpret_cast<void *>(&ers_limit));
        case f1m::Hook::warned_limit:
            g_warned_limit = target;
            return redirect(at, 1, 5, reinterpret_cast<void *>(&warned_limit));
        case f1m::Hook::ai_team_filter:
            g_team_filter = target;
            return redirect(at, 3, 7, reinterpret_cast<void *>(&ai_team_filter));
        case f1m::Hook::team_data_build:
            g_team_build = target;
            return redirect(at, 1, 5, reinterpret_cast<void *>(&team_data_build));
        case f1m::Hook::team_row_copy:
            g_team_copy = target;
            return redirect(at, 1, 5, reinterpret_cast<void *>(&team_row_copy));
        case f1m::Hook::ai_setup:
            return inline_hook(g_ai_setup, at, reinterpret_cast<void *>(&ai_setup));
        case f1m::Hook::track_guard:
            learn_image();
            learn_image();
            return f1m::guard::add_site(at, [](uintptr_t site) { f1m::live().on_track_guard(site); });
        case f1m::Hook::shot_last:
        case f1m::Hook::shot_last_again:
        case f1m::Hook::shot_tail:
            return f1m::guard::add_site(at, [](uintptr_t site) { f1m::live().on_shot_guard(site); });
        case f1m::Hook::track_entry: {
            static const uint8_t PROLOGUE[] = {0x48, 0x89, 0x5C, 0x24, 0x08, 0x48, 0x89, 0x6C,
                                               0x24, 0x10, 0x48, 0x89, 0x74, 0x24, 0x18, 0x57};
            if (IsBadReadPtr(reinterpret_cast<const void *>(at), sizeof PROLOGUE) ||
                std::memcmp(reinterpret_cast<const void *>(at), PROLOGUE, sizeof PROLOGUE) != 0)
                return "the TrackDataMap getter does not start with the expected bytes; left disarmed";
            return inline_hook(g_track_entry, at, reinterpret_cast<void *>(&track_entry));
        }
        case f1m::Hook::string_guard: {
            static const uint8_t PROLOGUE[] = {0x48, 0x89, 0x5C, 0x24, 0x08, 0x48, 0x89, 0x6C, 0x24, 0x10, 0x48, 0x89,
                                               0x74, 0x24, 0x18, 0x57, 0x48, 0x83, 0xEC, 0x20, 0x33, 0xC0, 0xC7, 0x01,
                                               0x04, 0x00, 0x00, 0x00, 0x48, 0x89, 0x41, 0x08, 0x48, 0x8B, 0xF9};
            if (IsBadReadPtr(reinterpret_cast<const void *>(at), sizeof PROLOGUE) ||
                std::memcmp(reinterpret_cast<const void *>(at), PROLOGUE, sizeof PROLOGUE) != 0)
                return "the string variant constructor does not start with the expected bytes; left disarmed";
            return inline_hook(g_string_guard, at, reinterpret_cast<void *>(&string_guard));
        }
        case f1m::Hook::track_fallback_data:
            return inline_hook(g_track_fallback_data, at, reinterpret_cast<void *>(&track_fallback_data));
        case f1m::Hook::track_fallback_autogen:
            return inline_hook(g_track_fallback_autogen, at, reinterpret_cast<void *>(&track_fallback_autogen));
        case f1m::Hook::sql_guard:
            return f1m::guard::add_site(at, [](uintptr_t site) { f1m::live().on_sql_guard(site); });
        case f1m::Hook::heap_pop_rax:
            return f1m::guard::add_heap_site(at, SWOFTY_F1M_HEAP_POP_RAX,
                                             [](uintptr_t site, int kind) { f1m::live().on_heap_guard(site, kind); });
        case f1m::Hook::heap_pop_rsi:
            return f1m::guard::add_heap_site(at, SWOFTY_F1M_HEAP_POP_RSI,
                                             [](uintptr_t site, int kind) { f1m::live().on_heap_guard(site, kind); });
        case f1m::Hook::heap_pop_rax2:
            return f1m::guard::add_heap_site(at, SWOFTY_F1M_HEAP_POP_RAX,
                                             [](uintptr_t site, int kind) { f1m::live().on_heap_guard(site, kind); });
        case f1m::Hook::heap_free_fast:
            return f1m::guard::add_heap_site(at, SWOFTY_F1M_HEAP_FREE_FAST,
                                             [](uintptr_t site, int kind) { f1m::live().on_heap_guard(site, kind); });
        case f1m::Hook::heap_free_slow:
            return f1m::guard::add_heap_site(at, SWOFTY_F1M_HEAP_FREE_SLOW,
                                             [](uintptr_t site, int kind) { f1m::live().on_heap_guard(site, kind); });
        case f1m::Hook::heap_owner:
            return f1m::guard::add_heap_site(at, SWOFTY_F1M_HEAP_OWNER,
                                             [](uintptr_t site, int kind) { f1m::live().on_heap_guard(site, kind); });
        case f1m::Hook::car_setup: {
            static const uint8_t PROLOGUE[] = {0x48, 0x8B, 0xC4, 0x55, 0x48, 0x8D, 0xA8, 0xB8, 0xFE,
                                               0xFF, 0xFF, 0x48, 0x81, 0xEC, 0x40, 0x02, 0x00, 0x00};
            if (IsBadReadPtr(reinterpret_cast<const void *>(at), sizeof PROLOGUE) ||
                std::memcmp(reinterpret_cast<const void *>(at), PROLOGUE, sizeof PROLOGUE) != 0)
                return "CarActor_Setup does not start with the expected bytes; left disarmed";
            return inline_hook(g_car_setup, at, reinterpret_cast<void *>(&car_setup));
        }
        case f1m::Hook::car_da_load: {
            if (IsBadReadPtr(reinterpret_cast<const void *>(at), 5) || *reinterpret_cast<const uint8_t *>(at) != 0xE8)
                return "the car data asset load in CarActor_Setup is not a call as expected; left disarmed";
            g_tryload = target;
            return redirect(at, 1, 5, reinterpret_cast<void *>(&car_da_load));
        }
        }
        return "unknown hook";
    }
};

std::vector<f1m::Section> image_sections()
{
    std::vector<f1m::Section> out;
    auto *base = reinterpret_cast<const uint8_t *>(GetModuleHandleW(nullptr));
    auto *dos = reinterpret_cast<const IMAGE_DOS_HEADER *>(base);
    if (!base || dos->e_magic != IMAGE_DOS_SIGNATURE)
        return out;
    auto *nt = reinterpret_cast<const IMAGE_NT_HEADERS64 *>(base + dos->e_lfanew);
    if (nt->Signature != IMAGE_NT_SIGNATURE)
        return out;
    const IMAGE_SECTION_HEADER *s = IMAGE_FIRST_SECTION(nt);
    for (WORD i = 0; i < nt->FileHeader.NumberOfSections; i++, s++) {
        if (!(s->Characteristics & IMAGE_SCN_MEM_READ))
            continue;
        char name[9] = {};
        std::memcpy(name, s->Name, 8);
        out.push_back({name, base + s->VirtualAddress, s->Misc.VirtualSize, s->VirtualAddress});
    }
    return out;
}

std::filesystem::path local_app_data()
{
    wchar_t buf[MAX_PATH * 2];
    DWORD n = GetEnvironmentVariableW(L"LOCALAPPDATA", buf, MAX_PATH * 2);
    if (!n || n >= MAX_PATH * 2)
        return {};
    return std::filesystem::path(buf);
}

using PluginLoad = int (*)(const SwoftyF1mHost *);
using PluginUnload = void (*)();

int guarded_load(PluginLoad load, const SwoftyF1mHost *host, DWORD *fault)
{
    uint32_t thread = GetCurrentThreadId();
    f1m::crash::guard_enter(thread);
    int rc = -1;
    __try {
        rc = load(host);
    } __except (*fault = GetExceptionCode(), EXCEPTION_EXECUTE_HANDLER) {
        rc = -1;
    }
    f1m::crash::guard_exit(thread);
    return rc;
}

void guarded_unload(PluginUnload unload, DWORD *fault)
{
    uint32_t thread = GetCurrentThreadId();
    f1m::crash::guard_enter(thread);
    __try {
        unload();
    } __except (*fault = GetExceptionCode(), EXCEPTION_EXECUTE_HANDLER) {
    }
    f1m::crash::guard_exit(thread);
}

LONG CALLBACK draw_fault(EXCEPTION_POINTERS *info)
{
    const EXCEPTION_RECORD *rec = info->ExceptionRecord;
    if (rec->ExceptionCode != EXCEPTION_ACCESS_VIOLATION || rec->NumberParameters < 2 || rec->ExceptionInformation[0] != 0 ||
        rec->ExceptionInformation[1] != SWOFTY_F1M_DRAW_FIELD)
        return EXCEPTION_CONTINUE_SEARCH;
    void *base = nullptr;
    if (!RtlPcToFileHeader(rec->ExceptionAddress, &base) || !base)
        return EXCEPTION_CONTINUE_SEARCH;
    auto *image = static_cast<const uint8_t *>(base);
    const CONTEXT *c = info->ContextRecord;
    uintptr_t resume =
        swofty_f1m_draw_resume(image, reinterpret_cast<uintptr_t>(rec->ExceptionAddress) - reinterpret_cast<uintptr_t>(base),
                               rec->ExceptionInformation[1], c->Rax, c->Rcx, reinterpret_cast<const uint8_t *>(c->Rbp),
                               reinterpret_cast<const uint8_t *>(c->Rsp));
    if (!resume)
        return EXCEPTION_CONTINUE_SEARCH;
    static std::atomic<uint32_t> answered{0};
    if (answered.fetch_add(1) < 4)
        f1m::log().line("draw.guard: a UI image has no texture; it is skipped");
    info->ContextRecord->Rip = resume;
    return EXCEPTION_CONTINUE_EXECUTION;
}

} // namespace

extern "C" {

SWOFTY_F1M_EXPORT int SwoftyF1mCoreStart(const SwoftyF1mBoot *boot)
{
    if (!boot || boot->size < sizeof(SwoftyF1mBoot) || boot->version != SWOFTY_F1M_BOOT_VERSION || !boot->exe_path ||
        !boot->native_dir || !boot->exe_sha256)
        return 1;
    f1m::Env env;
    env.exe = std::filesystem::path(boot->exe_path);
    env.native_dir = std::filesystem::path(boot->native_dir);
    env.paks_dir = env.exe.parent_path().parent_path().parent_path() / L"Content" / L"Paks";
    auto local = local_app_data();
    if (!local.empty())
        env.saved_dir = local / L"F1Manager24" / L"Saved";
    env.exe_sha256 = boot->exe_sha256;
    env.now = static_cast<int64_t>(std::time(nullptr));
    {
        auto base = reinterpret_cast<uintptr_t>(GetModuleHandleW(nullptr));
        auto *dos = reinterpret_cast<const IMAGE_DOS_HEADER *>(base);
        auto *nt = reinterpret_cast<const IMAGE_NT_HEADERS64 *>(base + dos->e_lfanew);
        env.pe_timestamp = nt->FileHeader.TimeDateStamp;
        env.image_size = nt->OptionalHeader.SizeOfImage;
    }
    if (f1m::known_build(env.exe_sha256) || (env.image_size && f1m::twin_build(env.image_size, env.pe_timestamp)))
        env.sections = image_sections();
    env.port_answers = [](uint16_t port) { return f1m::http_answers(port, 300); };
    static WinPlatform platform;
    env.platform = &platform;
    char looks_env[64] = {};
    if (GetEnvironmentVariableA("SWOFTY_F1M_LOOKS", looks_env, sizeof looks_env) < sizeof looks_env)
        env.looks_env = looks_env;
    for (auto [name, into] :
         {std::pair{"SWOFTY_F1M_MESSAGES", &env.messages_env}, std::pair{"SWOFTY_F1M_REPLAYS", &env.replays_env},
          std::pair{"SWOFTY_F1M_ERS_LIMIT", &env.ers_limit_env}, std::pair{"SWOFTY_F1M_ERS_WEAR", &env.ers_wear_env},
          std::pair{"SWOFTY_F1M_RELEASE_CARDS", &env.release_cards_env},
          std::pair{"SWOFTY_F1M_ROOM_START_FUEL", &env.start_fuel_env}, std::pair{"SWOFTY_F1M_API", &env.api_env},
          std::pair{"SWOFTY_F1M_RENDER_CHECK", &env.render_check_env}}) {
        char value[16] = {};
        if (GetEnvironmentVariableA(name, value, sizeof value) < sizeof value)
            *into = value;
    }
    env.loader_log = boot->loader_log ? boot->loader_log : "";
    env.hash_seconds = boot->hash_seconds;
    if (boot->track_slots)
        env.track_slots = std::string(boot->track_slots);
    for (int32_t i = 0; boot->track_slot_list && i < boot->track_slot_count; i++)
        env.track_slot_list.push_back(
            {boot->track_slot_list[i].name ? boot->track_slot_list[i].name : "", boot->track_slot_list[i].id});
    static std::wstring fault_flag_path;
    f1m::fault_flag().arm = [](const std::filesystem::path &p) {
        fault_flag_path = p.wstring();
        f1m::crash::arm_fault_flag(fault_flag_path.c_str());
    };
    f1m::fault_flag().disarm = [] { f1m::crash::disarm_fault_flag(fault_flag_path.empty() ? nullptr : fault_flag_path.c_str()); };
    int started = f1m::core().start(env);
    if (auto log = f1m::log().path(); !log.empty())
        f1m::log().line("%s", f1m::exit_record::install(log.c_str()));
    if (!env.saved_dir.empty()) {
        auto dir = env.saved_dir / L"Swofty";
        std::error_code ec;
        std::filesystem::create_directories(dir, ec);
        auto file = (dir / L"crash-context.log").wstring();
        auto previous = (dir / L"crash-context.1.log").wstring();
        if (f1m::crash::install(file.c_str(), previous.c_str()))
            f1m::log().line("crash context: on (%s)", f1m::utf8(dir / L"crash-context.log").c_str());
        else
            f1m::log().line("crash context: off (the file or the exception filter did not go in)");
    }
    if (!AddVectoredExceptionHandler(1, draw_fault))
        f1m::log().line("draw.guard: off (the exception handler would not register)");
    return started;
}

SWOFTY_F1M_EXPORT int SwoftyF1mCoreLoadPlugin(const wchar_t *path)
{
    if (!path)
        return 1;
    std::filesystem::path p(path);
    std::string name = f1m::utf8(p.filename());
    const f1m::Plugin *entry = f1m::plugins().named(name);
    if (!f1m::core().may_load(name)) {
        f1m::log().line("plugin %s: not in plugins.json, so it is not loaded; the launcher puts an addon's plugin there",
                        name.c_str());
        return 1;
    }
    HMODULE m = LoadLibraryW(path);
    if (!m) {
        f1m::log().line("plugin %s: did not load (error %lu)", name.c_str(), GetLastError());
        return 1;
    }
    auto load = reinterpret_cast<PluginLoad>(reinterpret_cast<void *>(GetProcAddress(m, "swofty_f1m_plugin_load")));
    auto unload = reinterpret_cast<PluginUnload>(reinterpret_cast<void *>(GetProcAddress(m, "swofty_f1m_plugin_unload")));
    if (!load) {
        f1m::log().line("plugin %s: no swofty_f1m_plugin_load export; unloaded", name.c_str());
        FreeLibrary(m);
        return 1;
    }
    if (entry) {
        MODULEINFO image = {};
        if (!GetModuleInformation(GetCurrentProcess(), m, &image, sizeof image)) {
            f1m::log().line("plugin %s: its image does not read (error %lu); unloaded", name.c_str(), GetLastError());
            FreeLibrary(m);
            return 1;
        }
        const auto begin = reinterpret_cast<uintptr_t>(image.lpBaseOfDll);
        f1m::plugins().loaded(entry, begin, begin + image.SizeOfImage);
    }
    DWORD fault = 0;
    int rc = guarded_load(load, f1m::host_for(name.c_str()), &fault);
    if (fault) {
        f1m::log().line("plugin %s: faulted in swofty_f1m_plugin_load (0x%08lx); unloaded", name.c_str(), fault);
    } else if (rc != 0) {
        f1m::log().line("plugin %s: swofty_f1m_plugin_load returned %d; unloaded", name.c_str(), rc);
    } else {
        f1m::log().line("plugin %s: loaded%s", name.c_str(),
                        entry ? (" (" + entry->addon + " " + entry->version + ")").c_str() : "");
        return 0;
    }
    size_t dropped = f1m::core().unserve_where([m](void *fn) {
        HMODULE owner = nullptr;
        return GetModuleHandleExW(GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
                                  static_cast<LPCWSTR>(fn), &owner) &&
               owner == m;
    });
    if (dropped)
        f1m::log().line("plugin %s: dropped its %zu services and subscriptions", name.c_str(), dropped);
    // Out of the game before its unload frees what they use, and again for any its unload put in.
    f1m::ue_drop(entry);
    f1m::mixin_drop(entry);
    if (unload) {
        DWORD ufault = 0;
        guarded_unload(unload, &ufault);
        if (ufault)
            f1m::log().line("plugin %s: faulted in swofty_f1m_plugin_unload too (0x%08lx)", name.c_str(), ufault);
    }
    if (!entry) {
        FreeLibrary(m);
        return 1;
    }
    f1m::core().release({}, entry->addon);
    f1m::plugins().unloaded(entry);
    f1m::ue_drop(entry);
    f1m::mixin_drop(entry);
    // Its image stays in memory, unused: a call it queued or an event on its way may still reach its code.
    return 1;
}

BOOL WINAPI DllMain(HINSTANCE, DWORD, LPVOID) { return TRUE; }
}
