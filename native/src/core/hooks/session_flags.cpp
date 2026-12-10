#include "core/guards/env.hpp"
#include "core/guards/guard.hpp"
#include "core/runtime/flow_thread.hpp"
#include "core/runtime/runtime.hpp"

#include <swofty/mem.hpp>
#include <swofty/mixin.hpp>

#include <atomic>
#include <cstring>

#include "core/boxes/options_store.hpp"
#include "core/hooks/core_events.hpp"
#include "core/hooks/session_flags.hpp"
#include "core/live/entrant_ids.hpp"

extern "C" __declspec(dllexport) const SwoftyLive *SwoftyCoreLive(void);

namespace swofty_core::hooks::session_flags {
namespace {

namespace mem = swofty::mem;
namespace store = runtime::options_store;

std::atomic<bool> place_armed{false};

struct CoreTag {};
using Flags = Logic<CoreTag>;

constexpr const char *GAME_MANAGER = "g_Game_Manager";
constexpr const char *RED_FLAG_KEY = "k_Live_RedFlagSystemKey";
constexpr const char *GARAGE_KEY = "k_Live_GarageSystemKey";
constexpr const char *PIT_KEY = "k_Live_PitLaneSystemKey";
constexpr const char *SESSION_TYPE = "g_Sess_TyreRulesSessionType";

struct Mem {
    bool read(uintptr_t a, void *out, size_t n) const
    {
        if (!mem::readable(a, n))
            return false;
        std::memcpy(out, reinterpret_cast<const void *>(a), n);
        return true;
    }
    template <class T> bool get(uintptr_t a, T &out) const { return read(a, &out, sizeof out); }
};

uintptr_t resolve(const char *name) { return swofty::api && swofty::api->resolve ? swofty::api->resolve(name) : 0; }

uintptr_t system(System s)
{
    static live::entrant_ids::SystemSlot red_flag, garage, pit;
    auto &slot = s == System::red_flag ? red_flag : s == System::garage ? garage : pit;
    const char *key = s == System::red_flag ? RED_FLAG_KEY : s == System::garage ? GARAGE_KEY : PIT_KEY;
    return live::entrant_ids::system_by_key(Mem{}, resolve(GAME_MANAGER), resolve(key), slot);
}

int32_t session_type()
{
    uintptr_t at = resolve(SESSION_TYPE);
    uint32_t type = 0;
    return at && Mem{}.get(at, type) && type <= 64 ? int32_t(type) : -1;
}

int32_t red_flag_option()
{
    uintptr_t find = resolve("Game_OptionsStore_FindOption"), slot = resolve("g_Game_OptionsStore");
    if (!find || !slot)
        return -1;
    void *st = mem::readable(reinterpret_cast<void *>(slot), 8) ? *reinterpret_cast<void **>(slot) : nullptr;
    void *option = nullptr;
    int index = -1;
    if (store::find(find, st, "red_flag_frequency", option) != store::Found::ok || !store::get_index(option, index))
        return -1;
    return index;
}

LivePlayer live_player()
{
    LivePlayer p;
    const SwoftyLive *base = SwoftyCoreLive();
    if (!base || !runtime::live_on())
        return p;
    const SwoftyLive *live = base->wide();
    if (!live)
        return p;
    SwoftyLiveSession ses{};
    if (live->session(&ses) != SWOFTY_ASSET_OK) {
        p.read = LiveRead::no_session;
        return p;
    }
    p.player = ses.player;
    p.read = !(ses.have & SWOFTY_LIVE_SHAVE_PLAYER) ? LiveRead::no_player_flag
             : ses.player < 0                       ? LiveRead::no_player
                                                    : LiveRead::ok;
    return p;
}

uint64_t call(uintptr_t fn, uintptr_t a, uintptr_t b, uintptr_t c)
{
    return reinterpret_cast<uint64_t (*)(uintptr_t, uintptr_t, uintptr_t)>(fn)(a, b, c);
}

Env make_env()
{
    Env e;
    e.read = [](uintptr_t a, void *out, size_t n) { return Mem{}.read(a, out, n); };
    e.write = [](uintptr_t a, const void *in, size_t n) {
        if (!mem::readable(a, n))
            return false;
        std::memcpy(reinterpret_cast<void *>(a), in, n);
        return true;
    };
    e.flow_thread = [] { return runtime::on_flow_thread(); };
    e.resolve = resolve;
    e.system = system;
    e.session_type = session_type;
    e.red_flag_option = red_flag_option;
    e.call = call;
    e.live_player = live_player;
    e.fire_leave = [](GarageLeave &payload) { return events::session_garage_leave(payload); };
    e.place_site = [] { return place_armed.load(); };
    e.popup = [](const std::string &title, const std::string &body) { runtime::popup_show(title, body, "swofty.core"); };
    e.hud_open = runtime::hud_message_open;
    e.hud_live = runtime::hud_message_live;
    e.hud_close = runtime::hud_message_close;
    e.hud_close_yellow = [] { return runtime::hud_message_close_watched(); };
    e.log = [](const std::string &s) { swofty::log("%s", s.c_str()); };
    return e;
}

void frame(double, void *) { Flags::frame(); }

namespace guards = swofty_core::guards;

constexpr const char *COCKPIT = "Game_GarageCockpitViewModel_OnCommandRaised";
constexpr const char *MIXIN = "swofty_core.dll (garage exit)";

using Handler = char *(void *vm, uint32_t **cmd, void *data);
Handler *cockpit_orig;

constexpr size_t COMMAND_COPY = 0x20;

char *cockpit_entry(void *vm, uint32_t **cmd, void *data)
{
    uintptr_t p = 0;
    uint32_t hash = 0, run = 0;
    if (!cmd || !mem::read(reinterpret_cast<uintptr_t>(cmd), p) || !p || !mem::read(p, hash))
        return cockpit_orig(vm, cmd, data);
    uint8_t car = 0xff;
    if (!vm || !mem::read(reinterpret_cast<uintptr_t>(vm) + COCKPIT_VEHICLE, car))
        car = 0xff;
    if (!garage_command(hash, run, car))
        return nullptr;
    if (run == hash)
        return cockpit_orig(vm, cmd, data);
    alignas(16) uint8_t copy[COMMAND_COPY] = {};
    if (mem::readable(p, COMMAND_COPY))
        std::memcpy(copy, reinterpret_cast<const void *>(p), COMMAND_COPY);
    std::memcpy(copy, &run, sizeof run);
    uint32_t *swapped = reinterpret_cast<uint32_t *>(copy);
    return cockpit_orig(vm, &swapped, data);
}

guards::SiteGuard guard{guards::CoreSetId::garage_exit,
                        {
                            .set = MIXIN,
                            .name = "[pitlane] garage exit",
                            .env = "SWOFTY_GARAGE_EXIT",
                            .needs = {COCKPIT},
                            .mixins = {{COCKPIT, SWOFTY_MIXIN_WRAP, 100, (void *)&cockpit_entry, (void **)&cockpit_orig}},
                            .armed = "the garage cockpit's leave commands fire session.garage.leave and are refused "
                                     "while the garage exit is held",
                        }};

constexpr const char *PLACE_VEHICLE = "Game_RollingStartSystem_PlaceVehicle";
constexpr const char *PLACE_MIXIN = "swofty_core.dll (rolling start)";

using PlaceFn = void(void *sys, uint8_t car, bool skip_gap, bool charge, bool place);
PlaceFn *place_orig;

void place_entry(void *sys, uint8_t car, bool skip_gap, bool charge, bool place)
{
    rolling_start_place(reinterpret_cast<uintptr_t>(sys), car, place);
    place_orig(sys, car, skip_gap, charge, place);
}

guards::SiteGuard place_guard{guards::CoreSetId::rolling_start,
                              {
                                  .set = PLACE_MIXIN,
                                  .name = "[pitlane] rolling start",
                                  .env = "SWOFTY_ROLLING_START",
                                  .needs = {PLACE_VEHICLE},
                                  .mixins = {{PLACE_VEHICLE, SWOFTY_MIXIN_WRAP, 100, (void *)&place_entry, (void **)&place_orig}},
                                  .armed = "a garage leave placed at the pit exit starts there through the game's rolling start",
                                  .on_armed = [] { place_armed = true; },
                              }};

bool env_switch(const char *name, bool unset)
{
    char value[16] = {};
    if (!GetEnvironmentVariableA(name, value, sizeof value))
        return unset;
    return !guards::switch_off(value);
}

}

bool garage_command(uint32_t hash, uint32_t &run, uint32_t car) { return Flags::leave(hash, run, car); }

void rolling_start_place(uintptr_t sys, uint32_t car, bool place) { Flags::placing(sys, car, place); }

bool hud_message_refused(const char *id) { return Flags::refuses(id); }

bool hud_message_watched(const char *id) { return Flags::watches(id); }

void setup()
{
    Flags::deps = make_env();
    Flags::open_banner = env_switch("SWOFTY_RED_FLAG_BANNER", false);
    Flags::hold_yellow = env_switch("SWOFTY_RED_FLAG_YELLOW_HOLD", true);
    const SwoftyEvents *ev = runtime::events_table();
    uint32_t token = 0;
    if (ev && ev->on_frame) {
        runtime::frame_probe_name("session_flags");
        ev->on_frame(frame, nullptr, &token);
    }
    swofty::log("[sessions] red flag, garage and session clock operations ready (session operations version %d; garage "
                "system %s; red flag hud messages held in place and closed only while the game still lists them; garage "
                "sends skip cars the game's Return to Garage refuses)",
                SWOFTY_SESSION_OPS_VERSION, resolve(GARAGE_KEY) ? "found by its registry key" : "key not exported on this build");
}

int op_red_flag_show() { return Flags::op_show(); }
int op_red_flag_withdraw() { return Flags::op_withdraw(); }
int op_red_flag_held() { return Flags::op_held(); }
int op_red_flag_frequency(int32_t *value) { return Flags::op_frequency(value); }
int op_garage_send(uint32_t car) { return Flags::op_send(car); }
int op_garage_send_all() { return Flags::op_send_all(); }
int op_garage_exit_hold(int held) { return Flags::op_hold(held); }
int op_garage_exit_held() { return Flags::op_exit_held(); }
int op_clock_pause() { return Flags::op_pause(); }
int op_clock_resume() { return Flags::op_resume(); }
int op_clock_paused() { return Flags::op_paused(); }
int op_garage_return(uint32_t car) { return Flags::op_return(car); }
int op_restriction_lift(uint32_t restrictions, int lifted) { return Flags::op_lift(restrictions, lifted); }
int op_restrictions_lifted() { return Flags::op_lifted(); }

}

namespace runtime {

bool hud_message_refused(const char *id) { return swofty_core::hooks::session_flags::hud_message_refused(id); }

bool hud_message_watched(const char *id) { return swofty_core::hooks::session_flags::hud_message_watched(id); }

}
