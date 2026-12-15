// swofty_std.dll's Windows side: the exports the loader calls (boot.h), what the core reads of the running game and
// the system, the platform Live runs the game through (reads, writes and calls under SEH, the save handler's lock, and
// the hooks, with F1 25's safetyhook), and the plugin loads, each under a fault guard so a plugin that faults is
// unloaded instead of taking the game with it.
#define WIN32_LEAN_AND_MEAN
#include <windows.h>

#include <cstring>
#include <ctime>
#include <optional>
#include <string>
#include <vector>

#include <safetyhook.hpp>

#include "../common/boot.h"
#include "conflicts.hpp"
#include "core.hpp"
#include "live.hpp"
#include "log.hpp"
#include "paths.hpp"

namespace {

bool guarded_copy(void *to, const void *from, size_t n)
{
    __try {
        std::memcpy(to, from, n);
        return true;
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        return false;
    }
}

using GameFn = uintptr_t (*)(uintptr_t, uintptr_t, uintptr_t, uintptr_t);

bool guarded_call(GameFn fn, uintptr_t a, uintptr_t b, uintptr_t c, uintptr_t d, uintptr_t *ret)
{
    __try {
        *ret = fn(a, b, c, d);
        return true;
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        return false;
    }
}

using GameFloatFn = uintptr_t (*)(uintptr_t, float);
using GameFloat3Fn = uintptr_t (*)(uintptr_t, uintptr_t, float, uintptr_t);
using Game6Fn = uintptr_t (*)(uintptr_t, uintptr_t, uintptr_t, uintptr_t, uintptr_t, uintptr_t);

bool guarded_call_float3(GameFloat3Fn fn, uintptr_t a, uintptr_t b, float x, uintptr_t d, uintptr_t *ret)
{
    __try {
        *ret = fn(a, b, x, d);
        return true;
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        return false;
    }
}

bool guarded_call6(Game6Fn fn, const uintptr_t *a, uintptr_t *ret)
{
    __try {
        *ret = fn(a[0], a[1], a[2], a[3], a[4], a[5]);
        return true;
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        return false;
    }
}

bool guarded_call_float(GameFloatFn fn, uintptr_t a, float x, uintptr_t *ret)
{
    __try {
        *ret = fn(a, x);
        return true;
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        return false;
    }
}

bool guarded_try_lock(LPCRITICAL_SECTION cs)
{
    __try {
        return TryEnterCriticalSection(cs) != 0;
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        return false;
    }
}

safetyhook::InlineHook g_engine_tick, g_race_tick, g_sim_step, g_car_update, g_push, g_pop, g_registrar, g_advance, g_day_end,
    g_can_advance, g_stage, g_ai_setup;
std::vector<safetyhook::Allocation> g_relays;
uintptr_t g_controller_leaf = 0, g_team_filter = 0;

uintptr_t engine_tick(void *engine, float delta, bool idle)
{
    auto r = g_engine_tick.call<uintptr_t>(engine, delta, idle);
    f1m::live().on_engine_tick();
    return r;
}

uintptr_t race_tick(void *sim, float delta)
{
    auto r = g_race_tick.call<uintptr_t>(sim, delta);
    f1m::live().on_race_tick(reinterpret_cast<uintptr_t>(sim));
    return r;
}

uintptr_t sim_step(void *sim)
{
    if (!f1m::live().on_sim_step(reinterpret_cast<uintptr_t>(sim)))
        return 0;
    return g_sim_step.call<uintptr_t>(sim);
}

uintptr_t car_update(void *actor)
{
    if (!f1m::live().on_car_update(reinterpret_cast<uintptr_t>(actor)))
        return 0;
    return g_car_update.call<uintptr_t>(actor);
}

uintptr_t time_scale_push(void *sim, uint8_t layer, bool on, float scale)
{
    if (!f1m::live().on_time_scale_push(layer, on, scale))
        return 0;
    return g_push.call<uintptr_t>(sim, layer, on, scale);
}

uintptr_t time_scale_pop(void *sim, uint8_t layer)
{
    if (!f1m::live().on_time_scale_pop(layer))
        return 0;
    return g_pop.call<uintptr_t>(sim, layer);
}

uintptr_t registrar(void *handlers, void *view)
{
    auto r = g_registrar.call<uintptr_t>(handlers, view);
    f1m::live().on_registrar(reinterpret_cast<uintptr_t>(handlers));
    return r;
}

uintptr_t advance_pressed(void *view, uintptr_t a, uintptr_t b, uintptr_t c)
{
    if (!f1m::live().on_advance_pressed(reinterpret_cast<uintptr_t>(view)))
        return 0;
    return g_advance.call<uintptr_t>(view, a, b, c);
}

uintptr_t stage_proceed(void *weekend, uintptr_t b, uintptr_t c, uintptr_t d)
{
    if (!f1m::live().on_stage_proceed(reinterpret_cast<uintptr_t>(weekend)))
        return 0;
    return g_stage.call<uintptr_t>(weekend, b, c, d);
}

uintptr_t day_end(void *manager, int32_t day)
{
    auto r = g_day_end.call<uintptr_t>(manager, day);
    f1m::live().on_day_end(day, reinterpret_cast<uintptr_t>(manager));
    return r;
}

bool can_advance_day(void *dbm)
{
    bool r = g_can_advance.call<bool>(dbm);
    f1m::live().on_can_advance_day(r);
    return r;
}

uintptr_t ai_team_filter(void *captures, int64_t *team)
{
    int64_t id = 0;
    if (guarded_copy(&id, team, sizeof id) && !f1m::live().on_ai_team_filter(id))
        return 0;
    return reinterpret_cast<uintptr_t (*)(void *, int64_t *)>(g_team_filter)(captures, team);
}

uint8_t controller_for(uint8_t car, bool is_player_team)
{
    auto leaf = reinterpret_cast<uint8_t (*)(uint8_t, bool)>(g_controller_leaf);
    return f1m::live().on_controller_for(car, is_player_team, leaf(car, is_player_team));
}

constexpr uintptr_t SIM_STATE_TRACK_ID = 0x5d5df;

// RaceAIStrategist_Setup takes the sim state in its fourth argument and the rest of its ten stack arguments through
// (the function reads up to the fourteenth). It reads the track id byte of the sim state twice, to point the
// strategist at that track's AI data; the byte holds the base track's id for the length of the call and is put back
// after it, since everything else reads the real id.
uintptr_t ai_setup(uintptr_t a0, uintptr_t a1, uintptr_t a2, uintptr_t state, uintptr_t a4, uintptr_t a5, uintptr_t a6,
                   uintptr_t a7, uintptr_t a8, uintptr_t a9, uintptr_t a10, uintptr_t a11, uintptr_t a12, uintptr_t a13)
{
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
    auto h = safetyhook::InlineHook::create(reinterpret_cast<void *>(at), detour);
    if (!h)
        return hook_error(h.error());
    slot = std::move(*h);
    return {};
}

// Points the rel32 of the instruction at `site` (its disp32 at `disp`, `len` bytes long) to a relay next to it that
// jumps on to `detour`.
std::string redirect(uintptr_t site, size_t disp, size_t len, void *detour)
{
    auto relay = safetyhook::Allocator::global()->allocate_near({reinterpret_cast<uint8_t *>(site)}, 14);
    if (!relay)
        return "no memory near the call for the relay";
    uint8_t jmp[14] = {0xFF, 0x25};
    auto to = reinterpret_cast<uintptr_t>(detour);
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

class WinPlatform final : public f1m::Platform {
public:
    bool read(uintptr_t at, void *out, size_t n) override
    {
        return at && guarded_copy(out, reinterpret_cast<const void *>(at), n);
    }
    bool write(uintptr_t at, const void *in, size_t n) override
    {
        return at && guarded_copy(reinterpret_cast<void *>(at), in, n);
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
        case f1m::Hook::time_scale_pop:
            return inline_hook(g_pop, at, reinterpret_cast<void *>(&time_scale_pop));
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
        case f1m::Hook::day_end:
            return inline_hook(g_day_end, at, reinterpret_cast<void *>(&day_end));
        case f1m::Hook::can_advance_day:
            return inline_hook(g_can_advance, at, reinterpret_cast<void *>(&can_advance_day));
        case f1m::Hook::controller_for:
            g_controller_leaf = target;
            return redirect(at, 1, 5, reinterpret_cast<void *>(&controller_for));
        case f1m::Hook::ai_team_filter:
            g_team_filter = target;
            return redirect(at, 3, 7, reinterpret_cast<void *>(&ai_team_filter));
        case f1m::Hook::ai_setup:
            return inline_hook(g_ai_setup, at, reinterpret_cast<void *>(&ai_setup));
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
    __try {
        return load(host);
    } __except (*fault = GetExceptionCode(), EXCEPTION_EXECUTE_HANDLER) {
        return -1;
    }
}

void guarded_unload(PluginUnload unload, DWORD *fault)
{
    __try {
        unload();
    } __except (*fault = GetExceptionCode(), EXCEPTION_EXECUTE_HANDLER) {
    }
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
    if (f1m::known_build(env.exe_sha256))
        env.sections = image_sections();
    env.port_answers = [](uint16_t port) { return f1m::http_answers(port, 300); };
    static WinPlatform platform;
    env.platform = &platform;
    env.loader_log = boot->loader_log ? boot->loader_log : "";
    env.hash_seconds = boot->hash_seconds;
    if (boot->track_slots)
        env.track_slots = std::string(boot->track_slots);
    for (int32_t i = 0; boot->track_slot_list && i < boot->track_slot_count; i++)
        env.track_slot_list.push_back(
            {boot->track_slot_list[i].name ? boot->track_slot_list[i].name : "", boot->track_slot_list[i].id});
    return f1m::core().start(env);
}

SWOFTY_F1M_EXPORT int SwoftyF1mCoreLoadPlugin(const wchar_t *path)
{
    if (!path)
        return 1;
    std::filesystem::path p(path);
    std::string name = f1m::utf8(p.filename());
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
    DWORD fault = 0;
    int rc = guarded_load(load, f1m::host_for(name.c_str()), &fault);
    if (fault) {
        f1m::log().line("plugin %s: faulted in swofty_f1m_plugin_load (0x%08lx); unloaded", name.c_str(), fault);
    } else if (rc != 0) {
        f1m::log().line("plugin %s: swofty_f1m_plugin_load returned %d; unloaded", name.c_str(), rc);
    } else {
        f1m::log().line("plugin %s: loaded", name.c_str());
        return 0;
    }
    size_t dropped = f1m::core().unserve_where([m](void *fn) {
        HMODULE owner = nullptr;
        return GetModuleHandleExW(GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
                                  static_cast<LPCWSTR>(fn), &owner) &&
               owner == m;
    });
    if (dropped)
        f1m::log().line("plugin %s: dropped the %zu services it served", name.c_str(), dropped);
    if (unload) {
        DWORD ufault = 0;
        guarded_unload(unload, &ufault);
        if (ufault)
            f1m::log().line("plugin %s: faulted in swofty_f1m_plugin_unload too (0x%08lx)", name.c_str(), ufault);
    }
    FreeLibrary(m);
    return 1;
}

BOOL WINAPI DllMain(HINSTANCE, DWORD, LPVOID) { return TRUE; }
}
