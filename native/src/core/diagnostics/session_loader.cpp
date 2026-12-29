#include "core/diagnostics/session_loader.hpp"
#include "core/diagnostics/session_load_logic.hpp"
#include "core/diagnostics/session_loader_logic.hpp"
#include "core/diagnostics/unload_unstick_logic.hpp"
#include "core/guards/env.hpp"
#include "core/guards/session/grid_portrait_guard.hpp"
#include "core/hooks/hooks.hpp"
#include "core/hooks/vtable_point.hpp"
#include "core/runtime/build.hpp"
#include "core/runtime/loader/hook_install.hpp"
#include "core/runtime/runtime.hpp"

#include <windows.h>

#include <safetyhook.hpp>
#include <swofty/mem.hpp>
#include <swofty/mixin.hpp>

#include <atomic>
#include <memory>
#include <cstdint>
#include <cstdio>
#include <cstring>
#include <string>
#include <thread>

// Entry probes for the load-stall report's session loader section (session_loader_logic.hpp). Trace-only mid hooks at
// the first instruction of Game_StreamingAssetLoadTask_Update, which the loader's tick runs every frame while the
// loader is in state 7, and of Sess_Loader_UnloadSession, which every session unload calls once, keep the loader
// they were called on (rcx), when and how often. A third on Sess_Loader_Update, the tick of a loader in state 1, gives
// the loader of a session load, also the first of a launch; the grid portrait timeout (guards/session) runs from it too. A call costs two relaxed stores and one atomic add; nothing
// reads game memory there. Where the load's fields are proven, StateLoadSession's update is taken through slot 9 of its
// vtable (vtable_point.hpp), which keeps the state object for its ready flag (session_load_logic.hpp) and returns what
// the game's function returns. The report reads the
// loader from the newest of them with the core's page-table checked reads, which never raise an exception and never touch
// a page. SWOFTY_SESSION_LOADER_PROBE=0 turns them all off.

namespace {

namespace sl = runtime::session_loader;
namespace uu = runtime::unload_unstick;
namespace bp = runtime::build_proof;

constexpr const char *UPDATE = "Game_StreamingAssetLoadTask_Update";
constexpr const char *UNLOAD = "Sess_Loader_UnloadSession";
constexpr const char *TICK = "Sess_Loader_Update";
constexpr const char *LOAD_STATE_VT = "vt_Sess_LoadSession";
constexpr size_t LOAD_STATE_UPDATE_SLOT = 9;
constexpr const char *LAYERS = "Game_GameMode_AddTrackLayerWorlds";
constexpr const char *EXTRA = "Game_TrackLayer_BuildExtraWorldDesc";

constexpr bp::Proof LAYOUT{"the session loader's fields (+0x8, +0x10, +0x1c, +0xc0, +0x158, +0x188, +0x190, +0x220, "
                           "+0x228) and its id lookup",
                           bp::bit(bp::Build::kb) | bp::bit(bp::Build::ea) | bp::bit(bp::Build::steam_1_0_145) |
                               bp::bit(bp::Build::ea_1_0_145)};
constexpr bp::Gate GATE{"the session loader's decoded fields", &LAYOUT};

constexpr bp::Proof LOAD_LAYOUT{"the session load's fields (Sess_Loader_Update's gates and lists, StateLoadSession +0xc88 "
                                "and +0xdf4)",
                                bp::bit(bp::Build::kb) | bp::bit(bp::Build::ea) | bp::bit(bp::Build::steam_1_0_145) |
                                    bp::bit(bp::Build::ea_1_0_145)};
constexpr bp::Gate LOAD_GATE{"the session load's waits", &LOAD_LAYOUT};

constexpr bp::Proof UNLOAD_LAYOUT{"the session loader's unload tick gates (+0xc, +0x10, +0x14, +0x1c, +0x24, +0x110), "
                                  "sub-task lists (+0x1d8, +0x200, +0x1f0) and the vehicle spawning sub-task",
                                  bp::bit(bp::Build::steam_1_0_145) | bp::bit(bp::Build::ea_1_0_145)};
constexpr bp::Gate UNLOAD_GATE{"the session loader's unload gates", &UNLOAD_LAYOUT};

constexpr bp::Proof WORLD_LAYOUT{"the world task fields (+0x60, +0x88, +0xa0, +0xc8, +0xcc), its module's world lists "
                                 "(+0xe8, +0xf0, +0xf8) and a world's name, state (+0x200) and stop-pending byte (+0x218)",
                                 bp::bit(bp::Build::steam_1_0_145)};
constexpr bp::Gate WORLD_GATE{"the session loader's world tasks", &WORLD_LAYOUT};

struct Probe {
    std::atomic<bool> hooked{false};
    std::atomic<uint64_t> at{0}, ms{0}, calls{0};
};

safetyhook::MidHook update_hook, unload_hook, tick_hook, layers_hook, extra_hook;
constinit Probe update_probe, unload_probe, tick_probe;
using LoadStateUpdate = void *(*)(void *state, void *out);
constinit std::atomic<LoadStateUpdate> load_state_update{nullptr};
std::unique_ptr<swofty_core::hooks::VtablePoint> load_state_point;
constinit std::atomic<uint64_t> load_state{0}, load_state_ms{0};
constinit std::atomic<uint32_t> load_status{0};
constinit std::atomic<uint64_t> load_since{0};
constinit std::atomic<bool> load_decoded{false};
constinit sl::LoadWait load_wait{};
constinit std::atomic<bool> off{false};
constinit std::atomic<bool> decoded{false};
constinit std::atomic<bool> unload_decoded{false};
constinit std::atomic<bool> world_decoded{false};
constinit std::atomic<uint64_t> entering_ms{0};
char world_proof_line[320];
constinit sl::WorldSet entering_set{};
char unload_proof_line[320];
char off_why[256];
char proof_line[320];

void seen(Probe &p, uint64_t rcx)
{
    p.at.store(rcx, std::memory_order_relaxed);
    p.ms.store(GetTickCount64(), std::memory_order_relaxed);
    p.calls.fetch_add(1, std::memory_order_relaxed);
}

constinit std::atomic<bool> entering_pending{false};
constinit std::atomic<uint64_t> entering_pending_ms{0};
char flow_name[48];
constinit std::atomic<uint32_t> flow_status{0};
constinit std::atomic<uint64_t> flow_ms{0};
constinit std::atomic<uint64_t> session_ready_ms{0};
constinit std::atomic<uint32_t> layer_requests{0};

bool read_game(uint64_t at, void *out, size_t n);
void log_entering(uint64_t loader, bool loose, const char *how);

void on_update(safetyhook::Context &c) { seen(update_probe, c.rcx); }

void on_tick(safetyhook::Context &c)
{
    seen(tick_probe, c.rcx);
    runtime::grid_portraits::tick(c.rcx, load_since.load());
}

void *on_load_state_update(void *state, void *out)
{
    load_state.store(uint64_t(reinterpret_cast<uintptr_t>(state)), std::memory_order_relaxed);
    load_state_ms.store(GetTickCount64(), std::memory_order_relaxed);
    return load_state_update.load(std::memory_order_relaxed)(state, out);
}

void on_unload(safetyhook::Context &c)
{
    seen(unload_probe, c.rcx);
    if (entering_pending.load() && GetTickCount64() - entering_pending_ms.load() < 60000 && entering_pending.exchange(false)) {
        bool loose = !world_decoded.load() && unload_decoded.load();
        if (world_decoded.load() || loose)
            log_entering(c.rcx, loose, "read from the unload call's own loader");
    }
}

const char *flow_status_name(uint32_t to)
{
    static const char *const S[4] = {"None", "Entering", "Updating", "Exiting"};
    return S[to & 3];
}

void say_frames(const char *what)
{
    void *frames[10] = {};
    USHORT n = CaptureStackBackTrace(2, 10, frames, nullptr);
    HMODULE image = GetModuleHandleA(nullptr);
    uint64_t base = image ? uint64_t(reinterpret_cast<uintptr_t>(image)) : 0;
    char text[400];
    size_t at = 0;
    for (USHORT i = 0; i < n && at + 40 < sizeof text; i++) {
        uint64_t a = uint64_t(reinterpret_cast<uintptr_t>(frames[i]));
        bool in_image = base && a - base < 0x8000000;
        at += std::snprintf(text + at, sizeof text - at, in_image ? " F1_25.exe+0x%llx" : " 0x%llx",
                            (unsigned long long)(in_image ? a - base : a));
    }
    swofty::log("[layer] %s caller frames:%s", what, text);
}

void say_flow(char *out, size_t cap)
{
    uint64_t now = GetTickCount64(), at = flow_ms.load(), ready = session_ready_ms.load();
    std::snprintf(out, cap, "flow %s %s for %.1f s%s", flow_name[0] ? flow_name : "(none yet)",
                  flow_status_name(flow_status.load()), at ? double(now - at) / 1000.0 : 0.0,
                  ready ? "" : ", session not ready yet");
    if (ready) {
        size_t n = std::strlen(out);
        std::snprintf(out + n, cap - n, ", %.1f s after the session was ready", double(now - ready) / 1000.0);
    }
}

void on_add_layer_worlds(safetyhook::Context &c)
{
    uint32_t n = layer_requests.fetch_add(1) + 1;
    uint64_t layers = c.r9, count = 0;
    if (layers)
        sl::fetch(read_game, layers + 0x100, count);
    char flow[160];
    say_flow(flow, sizeof flow);
    swofty::log("[layer] request %u to build the track layer worlds (Game_GameMode_AddTrackLayerWorlds): entity 0x%llx, "
                "track 0x%llx, caller list %s (%llu row(s)), %s",
                n, (unsigned long long)c.rcx, (unsigned long long)c.rdx, layers ? "given" : "none: every row matching the query",
                (unsigned long long)count, flow);
    say_frames("world list request");
}

void on_build_extra_world(safetyhook::Context &c)
{
    uint8_t stat = 0;
    uint32_t mode_mask = 0, season_mask = 0, format_mask = 0;
    bool ok = sl::fetch(read_game, c.r8 + 0xc, stat);
    sl::fetch(read_game, c.r8, mode_mask);
    sl::fetch(read_game, c.r8 + 0x4, season_mask);
    sl::fetch(read_game, c.r8 + 0x8, format_mask);
    char flow[160];
    say_flow(flow, sizeof flow);
    swofty::log("[layer] extra world task requested: extraWorld_track_layer_%u from row 0x%llx (%s; mode mask 0x%x, season mask "
                "0x%x, format mask 0x%x), %s",
                unsigned(stat), (unsigned long long)c.r8, ok ? "stat id read" : "stat id unreadable", mode_mask, season_mask,
                format_mask, flow);
    say_frames("extra world");
}

bool place(Probe &p, safetyhook::MidHook &hook, const char *name, safetyhook::MidHookFn fn, std::string &why)
{
    uintptr_t at = swofty::api->resolve(name);
    if (!at) {
        why += std::string(why.empty() ? "" : "; ") + name + " does not resolve on this build";
        return false;
    }
    if (auto r = runtime::loader::install(hook, at, name, fn); !r) {
        why += std::string(why.empty() ? "" : "; ") + "the hook on " + name + " failed: " + r.error;
        return false;
    }
    p.hooked.store(true);
    return true;
}

bool read_game(uint64_t at, void *out, size_t n)
{
    if (!at || at + n < at || !swofty::mem::readable(uintptr_t(at), n))
        return false;
    std::memcpy(out, reinterpret_cast<const void *>(at), n);
    return true;
}

bool loading()
{
    uint32_t status = load_status.load();
    return status == 1 || status == 2;
}

sl::Seen seen_of(const Probe &p)
{
    sl::Seen s;
    s.hooked = p.hooked.load(std::memory_order_relaxed);
    s.at = p.at.load(std::memory_order_relaxed);
    s.ms = p.ms.load(std::memory_order_relaxed);
    s.calls = p.calls.load(std::memory_order_relaxed);
    return s;
}

bool write_load_state_slot(void **slot, void *value)
{
    DWORD old = 0;
    if (!VirtualProtect(slot, sizeof *slot, PAGE_READWRITE, &old))
        return false;
    if (value == reinterpret_cast<void *>(&on_load_state_update))
        load_state_update.store(reinterpret_cast<LoadStateUpdate>(*slot));
    *slot = value;
    VirtualProtect(slot, sizeof *slot, old, &old);
    return true;
}

void take_load_state_update()
{
    swofty_core::hooks::VtableOps ops;
    ops.game = swofty_core::hooks::game_ops();
    ops.in_image = [](const void *code) {
        MEMORY_BASIC_INFORMATION at{};
        return VirtualQuery(code, &at, sizeof at) && at.AllocationBase == GetModuleHandleA(nullptr);
    };
    ops.write_slot = write_load_state_slot;
    load_state_point =
        std::make_unique<swofty_core::hooks::VtablePoint>("session.load_state", LOAD_STATE_VT, LOAD_STATE_UPDATE_SLOT,
                                                          reinterpret_cast<void *>(&on_load_state_update), std::move(ops));
    load_state_point->install(false, "the load-stall report");
}

// The state object of the load in flight and the loader to read: the probes' newest, else the state's own.
sl::LoadState current_load_state(uint64_t &loader)
{
    uint64_t object = load_state_ms.load() >= load_since.load() ? load_state.load() : 0;
    sl::LoadState state = sl::read_load_state(read_game, object);
    uint64_t other = 0;
    sl::Seen update = seen_of(update_probe), unload = seen_of(unload_probe), tick = seen_of(tick_probe);
    loader = sl::pick(update, unload, tick, other);
    if (state.loader)
        loader = state.loader;
    return state;
}

constinit sl::Snapshot snapshot{};
constinit std::atomic<bool> unstick_running{false};
constinit std::atomic<bool> unstick_off{false};

constexpr uint64_t kUnstickPollMs = 500;
constexpr uint64_t kUnstickGiveUpMs = 180000;

void unstick_watch(uint64_t loader, uint64_t base, uint64_t vt0, uint64_t vt1)
{
    const uint64_t vt[2] = {vt0, vt1};
    uint64_t began = GetTickCount64(), in_five = 0;
    bool seen_five = false;
    auto set = std::make_unique<sl::WorldSet>();
    for (;;) {
        Sleep(DWORD(kUnstickPollMs));
        uint64_t now = GetTickCount64();
        uint32_t state = 0;
        if (now - began > kUnstickGiveUpMs || !sl::fetch(read_game, loader + sl::kState, state))
            break;
        if (state != 5) {
            if (seen_five)
                break;
            continue;
        }
        if (!seen_five) {
            seen_five = true;
            in_five = now;
        }
        uint64_t waited = now - in_five;
        if (waited < uu::kWaitMs)
            continue;
        sl::capture_worlds(read_game, loader, base, vt, *set);
        uu::Verdict v = uu::decide(*set, waited);
        if (!v.act)
            continue;
        for (size_t i = 0; i < set->got; i++) {
            if (!v.clear[i])
                continue;
            const sl::WorldTask &t = set->task[i];
            uint8_t busy = 0;
            if (!sl::fetch(read_game, t.object + sl::kTaskBusy, busy) || busy != 1 ||
                !swofty::mem::readable(uintptr_t(t.object + sl::kTaskBusy), 1))
                continue;
            *reinterpret_cast<volatile uint8_t *>(t.object + sl::kTaskBusy) = 0;
            char text[640];
            uu::line(t, waited, text, sizeof text);
            swofty::log("%s", text);
        }
        break;
    }
    unstick_running.store(false);
}

void unstick_start(uint64_t loader, uint64_t base, const uint64_t (&vt)[2])
{
    if (unstick_off.load() || unstick_running.exchange(true))
        return;
    std::thread(unstick_watch, loader, base, vt[0], vt[1]).detach();
}

void log_entering(uint64_t loader, bool loose, const char *how)
{
    HMODULE image = GetModuleHandleA(nullptr);
    uint64_t base = image ? uint64_t(reinterpret_cast<uintptr_t>(image)) : 0;
    uint64_t vt[2] = {};
    if (!base || (!loose && !sl::world_task_vtables(runtime::running_build(), vt))) {
        swofty::log("[stall] unload entering: world tasks not decoded on this build");
        return;
    }
    vt[0] += base;
    vt[1] += base;
    if (!loose)
        unstick_start(loader, base, vt);
    sl::capture_worlds(read_game, loader, base, vt, entering_set, loose);
    if (!entering_set.read) {
        swofty::log("[stall] unload entering: loader 0x%llx +0x200 module list not readable", (unsigned long long)loader);
        return;
    }
    swofty::log("[stall] unload entering: loader 0x%llx has %zu module(s) in the +0x200 list (%s)", (unsigned long long)loader,
                entering_set.total, how);
    char line[640];
    for (size_t i = 0; i < entering_set.got; i++) {
        sl::entering_line(entering_set, i, line, sizeof line);
        swofty::log("[stall] %s", line);
    }
    if (entering_set.got < entering_set.total)
        swofty::log("[stall] unload entering: %zu more module(s) not shown", entering_set.total - entering_set.got);
}

}

namespace runtime {

void session_loader_setup()
{
    static bool done;
    if (done)
        return;
    done = true;
    char v[16] = {};
    DWORD n = GetEnvironmentVariableA("SWOFTY_SESSION_LOADER_PROBE", v, sizeof v);
    if (n && n < sizeof v && (!strcmp(v, "0") || !strcmp(v, "off"))) {
        std::snprintf(off_why, sizeof off_why, "SWOFTY_SESSION_LOADER_PROBE=%s", v);
        off.store(true);
        swofty::log("[stall] session loader probes off (SWOFTY_SESSION_LOADER_PROBE=%s)", v);
        grid_portraits::setup("the session loader probes are off");
        return;
    }
    char u[16] = {};
    DWORD un = GetEnvironmentVariableA("SWOFTY_UNLOAD_UNSTICK_GUARD", u, sizeof u);
    if (un && un < sizeof u && swofty_core::guards::switch_off(u)) {
        unstick_off.store(true);
        swofty::log("[unload] unstick guard off (SWOFTY_UNLOAD_UNSTICK_GUARD=%s)", u);
    }
    std::string why;
    bool a = place(update_probe, update_hook, UPDATE, on_update, why);
    bool b = place(unload_probe, unload_hook, UNLOAD, on_unload, why);
    bool t = place(tick_probe, tick_hook, TICK, on_tick, why);
    if (!a && !b && !t) {
        std::snprintf(off_why, sizeof off_why, "%s", why.c_str());
        off.store(true);
        swofty::log("[stall] session loader probes off: %s", why.c_str());
        grid_portraits::setup("the session loader probes are off");
        return;
    }
    {
        std::string lwhy;
        Probe lp, ep;
        place(lp, layers_hook, LAYERS, on_add_layer_worlds, lwhy);
        place(ep, extra_hook, EXTRA, on_build_extra_world, lwhy);
        swofty::log("[layer] extra world creation probes: %s%s",
                    (lp.hooked.load() && ep.hooked.load()) ? "hooked" : "partly or not hooked: ", lwhy.c_str());
    }
    load_decoded.store(runtime::holds(LOAD_GATE));
    if (load_decoded.load())
        take_load_state_update();
    grid_portraits::setup(!t                     ? "Sess_Loader_Update is not probed"
                          : !load_decoded.load() ? "the session load's fields are not proven on this build"
                                                 : nullptr);
    decoded.store(runtime::holds(GATE));
    if (!decoded.load())
        std::snprintf(proof_line, sizeof proof_line, "%s is proven on %s only", LAYOUT.what, bp::proven_builds(LAYOUT).c_str());
    unload_decoded.store(runtime::holds(UNLOAD_GATE));
    if (!unload_decoded.load())
        std::snprintf(unload_proof_line, sizeof unload_proof_line, "%s is proven on %s only", UNLOAD_LAYOUT.what,
                      bp::proven_builds(UNLOAD_LAYOUT).c_str());
    world_decoded.store(runtime::holds(WORLD_GATE));
    if (!world_decoded.load())
        std::snprintf(world_proof_line, sizeof world_proof_line, "%s is proven on %s only", WORLD_LAYOUT.what,
                      bp::proven_builds(WORLD_LAYOUT).c_str());
    swofty::log("[stall] session loader probes hooked (%s%s%s%s%s): a load-stall report names the loader they last ran on, "
                "its state, asset load, completion, ids with each id's state and what a session load waits for%s%s",
                a ? UPDATE : "", a && b ? ", " : "", b ? UNLOAD : "", (a || b) && t ? ", " : "", t ? TICK : "",
                why.empty() ? "" : "; ", why.c_str());
}

size_t session_loader_report(char *out, size_t cap, void (*name)(char *out, size_t cap, uint64_t at))
{
    sl::Snapshot &s = snapshot;
    s.off = off.load();
    std::snprintf(s.why, sizeof s.why, "%s", s.off ? (off_why[0] ? off_why : "not set up") : "");
    s.update = seen_of(update_probe);
    s.unload = seen_of(unload_probe);
    s.tick = seen_of(tick_probe);
    s.now = GetTickCount64();
    s.proven = decoded.load();
    std::snprintf(s.proof, sizeof s.proof, "%s", proof_line);
    s.unload_proven = unload_decoded.load();
    std::snprintf(s.unload_proof, sizeof s.unload_proof, "%s", unload_proof_line);
    HMODULE image = GetModuleHandleA(nullptr);
    uint64_t vtable_rva = sl::spawn_vtable_rva(runtime::running_build());
    s.spawn_vtable = s.unload_proven && image && vtable_rva ? uint64_t(reinterpret_cast<uintptr_t>(image)) + vtable_rva : 0;
    s.decals_proven = s.spawn_vtable && runtime::running_build() == bp::Build::steam_1_0_145;
    s.world_proven = world_decoded.load();
    std::snprintf(s.world_proof, sizeof s.world_proof, "%s", world_proof_line);
    s.image_base = image ? uint64_t(reinterpret_cast<uintptr_t>(image)) : 0;
    s.world_proven = s.world_proven && s.image_base && sl::world_task_vtables(runtime::running_build(), s.world_vtable);
    s.world_loose = !s.world_proven && s.unload_proven && s.image_base != 0;
    if (s.world_proven)
        for (uint64_t &v : s.world_vtable)
            v += s.image_base;
    if (s.off)
        return sl::text(s, out, cap, name);
    sl::capture(read_game, s);
    size_t n = sl::text(s, out, cap, name);
    if (loading() && n + 1 < cap) {
        uint64_t loader = 0;
        sl::LoadState state = current_load_state(loader);
        sl::read_load_wait(read_game, loader, load_wait);
        n += sl::load_text(state, load_wait, load_decoded.load(), out + n, cap - n, name);
    }
    return n;
}

size_t session_load_summary(char *out, size_t cap)
{
    if (cap)
        out[0] = 0;
    if (off.load() || !loading())
        return 0;
    uint64_t loader = 0;
    sl::LoadState state = current_load_state(loader);
    sl::read_load_wait(read_game, loader, load_wait);
    return sl::load_summary(state, load_wait, seen_of(tick_probe), GetTickCount64(), load_decoded.load(), out, cap);
}

void session_loader_flow(uint32_t to, const char *name)
{
    if (!name)
        return;
    std::snprintf(flow_name, sizeof flow_name, "%s", name);
    flow_status.store(to);
    flow_ms.store(GetTickCount64());
    if (!std::strcmp(name, "StateLoadSession")) {
        if (to == 1)
            load_since.store(GetTickCount64());
        load_status.store(to);
    }
    if (to == 3 && !std::strcmp(name, "StateLoadSession"))
        session_ready_ms.store(GetTickCount64());
    if (to == 1 && !std::strcmp(name, "StateLoadSession")) {
        session_ready_ms.store(0);
        layer_requests.store(0);
    }
    bool loose = !world_decoded.load() && unload_decoded.load();
    if (to != 1 || std::strcmp(name, "StateUnloadSession") || off.load() || !(world_decoded.load() || loose))
        return;
    uint64_t now = GetTickCount64(), last = entering_ms.load();
    if (last && now - last < 1000)
        return;
    entering_ms.store(now);
    sl::Seen a = seen_of(update_probe), b = seen_of(unload_probe);
    uint64_t other = 0, loader = sl::pick(a, b, other);
    if (!loader) {
        swofty::log("[stall] unload entering: no session loader seen yet; reading it from the unload call");
        entering_pending_ms.store(now);
        entering_pending.store(true);
        return;
    }
    log_entering(loader, loose, "last seen loader");
}

}
