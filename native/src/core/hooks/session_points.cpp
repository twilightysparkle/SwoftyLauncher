#include "core/runtime/flow_thread.hpp"
#include "core/runtime/runtime.hpp"

#include <swofty/mem.hpp>
#include <swofty/mixin.hpp>

#include <atomic>
#include <cstring>
#include <string>

#include "core/hooks/hooks.hpp"
#include "core/hooks/pit_hold.hpp"
#include "core/hooks/session_flags.hpp"
#include "core/hooks/session_points.hpp"
#include "core/runtime/loader/core_rank.hpp"

// The session hook points and operations on the live game (session_points.hpp): memory reads are checked
// (swofty::mem), the flow thread is the one that ticks on_frame, and the config picks the ai.controller.update
// site ("ai_controller_site": "vtable" is the default, "apply" the mid-hook on the record-apply call) and the
// controller flag set_control uses ("session_control_flag", default 6, DEV).

namespace swofty_core::hooks {
namespace {

namespace mem = swofty::mem;

struct CoreTag {};
using Points = session_points::Set<CoreTag>;

bool on_flow_thread() { return runtime::on_flow_thread(); }

void frame(double, void *) { Points::drain(); }

int ops_available() { return runtime::enabled("events", nullptr) ? 1 : 0; }

const SwoftySessionOps g_ops = {
    SWOFTY_SESSION_OPS_VERSION,
    ops_available,
    Points::op_control,
    Points::op_set_control,
    Points::op_spectator_set_active,
    Points::op_spectator_follow,
    Points::op_spectator_set_camera,
    Points::op_spectator_current,
    Points::op_disqualify,
    session_flags::op_red_flag_show,
    session_flags::op_red_flag_withdraw,
    session_flags::op_red_flag_held,
    session_flags::op_red_flag_frequency,
    session_flags::op_garage_send,
    session_flags::op_garage_send_all,
    session_flags::op_garage_exit_hold,
    session_flags::op_garage_exit_held,
    session_flags::op_clock_pause,
    session_flags::op_clock_resume,
    session_flags::op_clock_paused,
    session_flags::op_garage_return,
    session_flags::op_restriction_lift,
    session_flags::op_restrictions_lifted,
    Points::op_time_penalty,
    Points::op_set_time_penalty,
    pit_hold::arm,
    pit_hold::read,
};

session_points::Env make_env()
{
    session_points::Env e;
    e.read = [](uintptr_t a, void *out, size_t n) {
        if (!mem::readable(a, n))
            return false;
        std::memcpy(out, reinterpret_cast<const void *>(a), n);
        return true;
    };
    e.write = [](uintptr_t a, const void *in, size_t n) {
        if (!mem::readable(a, n))
            return false;
        std::memcpy(reinterpret_cast<void *>(a), in, n);
        return true;
    };
    e.flow_thread = on_flow_thread;
    e.ai_site = [] {
        char value[16] = {};
        const DWORD size = GetEnvironmentVariableA("SWOFTY_AI_CONTROLLER_SITE", value, sizeof value);
        if (size && size < sizeof value) {
            const std::string site(value, size);
            if (site == "apply" || site == "vtable")
                return site;
        }
        std::string site = runtime::config()["ai_controller_site"].str("vtable");
        return site == "apply" ? site : std::string("vtable");
    };
    e.log = [](const std::string &s) { swofty::log("%s", s.c_str()); };
    long long flag = runtime::config()["session_control_flag"].num(6);
    e.core_flag = flag >= 0 && flag <= 17 ? int(flag) : 6;
    e.session_start = pit_hold::reset;
    return e;
}

VtableOps make_vops()
{
    VtableOps v;
    v.game = game_ops();
    v.in_image = [](const void *p) { return mem::in_image(p); };
    v.write_slot = [](void **slot, void *value) {
        DWORD old = 0;
        if (!VirtualProtect(slot, sizeof(void *), PAGE_READWRITE, &old))
            return false;
        *slot = value;
        VirtualProtect(slot, sizeof(void *), old, &old);
        return true;
    };
    return v;
}

void setup()
{
    session_flags::setup();
    const SwoftyEvents *ev = runtime::events_table();
    uint32_t token = 0;
    if (ev && ev->on_frame) {
        runtime::frame_probe_name("session_points");
        ev->on_frame(frame, nullptr, &token);
    }
}

}

void declare_session_points(Table &t) { Points::declare(t, make_vops(), make_env()); }

int session_control_mode(uint32_t car, uint32_t *mode) { return Points::op_control(car, mode, nullptr); }

void arm_session_points() { Points::arm(); }

}

extern "C" __declspec(dllexport) const SwoftySessionOps *SwoftyCoreSessionOps(void) { return &swofty_core::hooks::g_ops; }

SWOFTY_CORE_RANK(session_points)

SWOFTY_ON_LOAD { runtime::when_code_ready("session operations: flow thread", swofty_core::hooks::setup); }
