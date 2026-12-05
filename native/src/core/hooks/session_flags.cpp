#include "core/guards/env.hpp"
#include "core/guards/guard.hpp"
#include "core/runtime/flow_thread.hpp"
#include "core/runtime/runtime.hpp"

#include <swofty/mem.hpp>
#include <swofty/mixin.hpp>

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

bool player_pit(uint32_t &vehicle, uint8_t &pit)
{
    const SwoftyLive *live = SwoftyCoreLive();
    SwoftyLiveSession ses{};
    SwoftyLiveCar car{};
    if (!live || live->session(&ses) != SWOFTY_ASSET_OK || !(ses.have & SWOFTY_LIVE_SHAVE_PLAYER) || ses.player < 0 ||
        live->car(uint32_t(ses.player), &car) != SWOFTY_ASSET_OK || !(car.have & SWOFTY_LIVE_HAVE_PIT))
        return false;
    vehicle = uint32_t(ses.player);
    pit = car.pit_state;
    return true;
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
    e.player_pit = player_pit;
    e.fire_leave = [](GarageLeave &payload) { return events::session_garage_leave(payload); };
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

char *cockpit_entry(void *vm, uint32_t **cmd, void *data)
{
    uintptr_t p = 0;
    uint32_t hash = 0;
    if (cmd && mem::read(reinterpret_cast<uintptr_t>(cmd), p) && p && mem::read(p, hash) && !garage_command(hash))
        return nullptr;
    return cockpit_orig(vm, cmd, data);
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

bool env_switch(const char *name, bool unset)
{
    char value[16] = {};
    if (!GetEnvironmentVariableA(name, value, sizeof value))
        return unset;
    return !guards::switch_off(value);
}

}

bool garage_command(uint32_t hash) { return Flags::leave(hash); }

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

}

namespace runtime {

bool hud_message_refused(const char *id) { return swofty_core::hooks::session_flags::hud_message_refused(id); }

bool hud_message_watched(const char *id) { return swofty_core::hooks::session_flags::hud_message_watched(id); }

}
