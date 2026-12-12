// SPDX-License-Identifier: MIT
// Adapted from Classic Front Wing 2009-2010 by MajorPayne8779, with permission.
#include "core/frontend/classic_front_wing.hpp"

#include "core/frontend/mfd_rows.hpp"
#include "core/runtime/build.hpp"

#define WIN32_LEAN_AND_MEAN
#define NOMINMAX
#include <windows.h>
#include <algorithm>
#include <array>
#include <bit>
#include <cmath>
#include <cstdio>
#include <cstring>
#include <string_view>
#include <swofty/live.hpp>
#include <swofty/mixin.hpp>

namespace frontend::classic_front_wing {

namespace {
namespace live = swofty::live;

const SwoftyCarOps *cars{};
using InternAction = void *(*)(uintptr_t *, const char *);
using ActionPressed = bool (*)(uintptr_t, const uintptr_t *, bool);
InternAction intern_action{};
ActionPressed action_pressed{};
uintptr_t game_manager{};
std::array<uintptr_t, 2> ers_actions{};
enum class Input { mfd, ers };
char last_text[17]{};
constexpr int max_moves = 2;
constexpr int trim_range = 3;
struct Wing {
    uint32_t step;
    float lift;
    float drag;
};
static_assert(sizeof(Wing) == 12);

struct Trim {
    uintptr_t car{}, aero{};
    uint32_t generation{};
    int lap = -1, baseline = 0, current = 0, used = 0;
    bool registered = false;
    bool up_pressed = false, down_pressed = false;
    int last_direction = 0;
    Input last_input = Input::mfd;
    uint64_t last_move_at = 0;
} trim;

template <class T> bool read(uintptr_t address, T &value)
{
    SIZE_T size = 0;
    return address >= 0x10000 &&
           ReadProcessMemory(GetCurrentProcess(), reinterpret_cast<const void *>(address), &value, sizeof value, &size) &&
           size == sizeof value;
}

bool classic_package(uintptr_t car)
{
    uintptr_t vehicle = 0, name = 0;
    std::array<char, 24> text{};
    if (!read(car + 0xe0, vehicle) || !vehicle || !read(vehicle + 0xa18, name) || !read(name, text))
        return false;
    constexpr std::string_view season_2009 = "sw_2009_vehicle_package";
    constexpr std::string_view season_2010 = "sw_2010_vehicle_package";
    if (text[23] != 0)
        return false;
    const std::string_view label(text.data());
    return label == season_2009 || label == season_2010;
}

constexpr float coefficient(const std::array<uint32_t, 28> &fields, size_t offset, int step)
{
    const auto value = [&](size_t i) { return std::bit_cast<float>(fields[i] ^ fields[i + 2]); };
    const float quadratic = value(offset + 8) * float(step);
    return quadratic * quadratic + (value(offset + 4) * float(step) + value(offset));
}

bool apply_step(uintptr_t aero, int next, const Wing &previous)
{
    std::array<uint32_t, 28> fields{};
    if (!read(aero + 0x1748, fields))
        return false;
    const auto limit = fields[0] ^ fields[2];
    if (!limit || limit > 100 || next < 0 || uint32_t(next) > limit || previous.step > limit)
        return false;
    const Wing updated{uint32_t(next), coefficient(fields, 4, next), coefficient(fields, 16, next)};
    if (!std::isfinite(updated.lift) || !std::isfinite(updated.drag) || !std::isfinite(previous.lift) ||
        !std::isfinite(previous.drag) || std::abs(coefficient(fields, 4, int(previous.step)) - previous.lift) > 0.0001f ||
        std::abs(coefficient(fields, 16, int(previous.step)) - previous.drag) > 0.0001f)
        return false;
    auto *target = reinterpret_cast<void *>(aero + 0x19b4);
    MEMORY_BASIC_INFORMATION memory{};
    if (VirtualQuery(target, &memory, sizeof memory) != sizeof memory || memory.State != MEM_COMMIT || memory.Type == MEM_IMAGE ||
        (memory.Protect != PAGE_READWRITE && memory.Protect != PAGE_WRITECOPY))
        return false;
    const size_t offset = reinterpret_cast<uintptr_t>(target) - reinterpret_cast<uintptr_t>(memory.BaseAddress);
    if (offset >= memory.RegionSize || memory.RegionSize - offset < sizeof updated)
        return false;
    std::memcpy(target, &updated, sizeof updated);
    return true;
}

void publish(const char *text, bool force = false)
{
    if (!force && !std::strcmp(last_text, text))
        return;
    if (mfd_rows::set_classic_wing_text(text))
        std::snprintf(last_text, sizeof last_text, "%s", text);
}

int ers_direction()
{
    if (!intern_action || !action_pressed || !game_manager)
        return 0;
    uintptr_t manager = 0, locals = 0, mapper = 0;
    if (!read(game_manager, manager) || !read(manager + 0x140, locals) || !read(locals + 0x1c0, mapper) || !mapper)
        return 0;
    if (!ers_actions[0])
        intern_action(&ers_actions[0], "ERS Mode Up");
    if (!ers_actions[1])
        intern_action(&ers_actions[1], "ERS Mode Down");
    if (!ers_actions[0] || !ers_actions[1])
        return 0;
    const bool up = action_pressed(mapper, &ers_actions[0], true);
    const bool down = action_pressed(mapper, &ers_actions[1], true);
    const int delta = int(up && !trim.up_pressed) - int(down && !trim.down_pressed);
    trim.up_pressed = up;
    trim.down_pressed = down;
    return delta;
}

void update(int delta, Input input)
{
    const auto session = live::session();
    if (!session || session->type < 1 || session->type > 17 || session->player < 0 ||
        !live::hud_visible(*session).value_or(false)) {
        if (!session) {
            trim = {};
            publish("NOT AVAILABLE");
        } else if (delta) {
            publish("NOT AVAILABLE", true);
        }
        return;
    }
    const auto index = static_cast<uint32_t>(session->player);
    const auto state = live::car(index);
    if (!state || !(state->have & SWOFTY_LIVE_HAVE_PROGRESS) || !(state->have & SWOFTY_LIVE_HAVE_SPEED) ||
        !std::isfinite(state->speed) || state->lap < 0) {
        publish("NOT AVAILABLE", delta != 0);
        return;
    }
    void *ptr = nullptr;
    uint32_t ai = 0;
    if (cars->car(index, &ptr, &ai) != SWOFTY_ASSET_OK || !ptr) {
        publish("NOT AVAILABLE", delta != 0);
        return;
    }
    const auto car = reinterpret_cast<uintptr_t>(ptr);
    uintptr_t aero = 0;
    Wing wing{};
    if (!read(car + 0x570, aero) || !aero || !read(aero + 0x19b4, wing) || wing.step > 100) {
        publish("NOT AVAILABLE", delta != 0);
        return;
    }
    if (trim.car != car || trim.aero != aero || trim.generation != session->generation) {
        trim = {};
        trim.car = car;
        trim.aero = aero;
        trim.generation = session->generation;
        trim.registered = classic_package(car);
        trim.baseline = trim.current = int(wing.step);
        if (trim.registered)
            swofty::log("[Classic Front Wing] Classic wing found at setup level %u.", wing.step);
    }
    if (!trim.registered) {
        publish("NOT AVAILABLE", delta != 0);
        return;
    }
    if (input == Input::ers)
        delta = ers_direction();
    if (state->lap > trim.lap) {
        trim.lap = state->lap;
        trim.used = 0;
    }
    if (int(wing.step) != trim.current)
        trim.baseline = trim.current = int(wing.step);
    // The SDK's normalized status is 0 on track, 1 in the lane and 2 in
    // the box. Its separate raw pit_state uses 1 for on-track driving.
    const auto pit = live::pit_status(*state);
    const auto detail = pit ? std::optional<live::CarDetail>{} : live::car_detail(index);
    const bool in_pit_lane =
        pit ? *pit == 1 : (detail && (detail->have & SWOFTY_LIVE_HAVE_PIT_TIMING) && detail->pit_lane_timer_active);
    const bool moving_on_track = pit ? *pit == 0 : ((state->have & SWOFTY_LIVE_HAVE_PIT) && state->pit_state == 1);
    const auto now = GetTickCount64();
    // A shared physical button can report the same move through both paths.
    const bool duplicate = trim.last_direction == delta && trim.last_input != input && now - trim.last_move_at < 80;
    if (delta && !duplicate) {
        const int next = trim.current + delta;
        if ((moving_on_track || in_pit_lane) && state->speed > 1.f && (in_pit_lane || trim.used < max_moves) &&
            std::abs(next - trim.baseline) <= trim_range && apply_step(aero, next, wing)) {
            trim.current = next;
            trim.last_direction = delta;
            trim.last_input = input;
            trim.last_move_at = now;
            if (!in_pit_lane)
                ++trim.used;
            swofty::log("[Classic Front Wing] input=%s lap=%d trim=%+d moves_left=%d pit=%d", input == Input::ers ? "ERS" : "MFD",
                        state->lap, trim.current - trim.baseline, max_moves - trim.used, int(in_pit_lane));
        } else {
            swofty::log("[Classic Front Wing] Move rejected: speed=%.1f pit_status=%u lap=%d trim=%+d moves_left=%d.",
                        double(state->speed), unsigned(pit.value_or(255)), state->lap, trim.current - trim.baseline,
                        max_moves - trim.used);
        }
    }
    char text[17]{};
    if (in_pit_lane)
        std::snprintf(text, sizeof text, "%+d | PIT", trim.current - trim.baseline);
    else
        std::snprintf(text, sizeof text, "%+d | %d LEFT", trim.current - trim.baseline, max_moves - trim.used);
    publish(text, delta != 0);
}

} // namespace

bool start()
{
    if (runtime::running_build() != runtime::build_proof::Build::steam_1_0_145)
        return false;
    auto core = GetModuleHandleW(L"swofty_core.dll");
    auto ops = core ? reinterpret_cast<SwoftyCoreCarOpsFn>(GetProcAddress(core, "SwoftyCoreCarOps")) : nullptr;
    cars = ops ? ops() : nullptr;
    if (!cars || !cars->car)
        return false;
    if (const auto resolve = swofty::api->resolve) {
        game_manager = resolve("g_Game_Manager");
        intern_action = reinterpret_cast<InternAction>(resolve("Ne_Input_InternActionName"));
        action_pressed = reinterpret_cast<ActionPressed>(resolve("Ne_InputMapper_IsActionPressed"));
    }
    swofty::log("[Classic Front Wing] Ready for SWOFTY 2009 and 2010. ERS shortcut %s.",
                game_manager && intern_action && action_pressed ? "available" : "unavailable");
    return true;
}

void tick() { update(0, Input::ers); }

void adjust(bool right) { update(right ? 1 : -1, Input::mfd); }

} // namespace frontend::classic_front_wing
