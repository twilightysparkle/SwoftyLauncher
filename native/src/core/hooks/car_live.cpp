#include "core/runtime/flow_thread.hpp"
#include "core/runtime/loader/core_sets.hpp"
#include "core/runtime/runtime.hpp"

#include <windows.h>

#include <swofty/mem.hpp>
#include <swofty/mixin.hpp>

#include <algorithm>
#include <atomic>
#include <cstring>
#include <map>
#include <memory>
#include <string>
#include <unordered_set>
#include <vector>

#include "core/apply/content/appliers.hpp"
#include "core/apply/content/race_fuel.hpp"
#include "core/apply/content/setup_locks.hpp"
#include "core/apply/content/setup_steps.hpp"
#include "core/career/ops/tables.hpp"
#include "core/diagnostics/perf.hpp"
#include "core/registry/table.hpp"
#include "core/hooks/car_identity.hpp"
#include "core/hooks/car_live.hpp"
#include "core/hooks/car_proofs.hpp"
#include "core/hooks/car_profile.hpp"
#include "core/hooks/context.hpp"
#include "core/hooks/core_events.hpp"
#include "core/hooks/hooks.hpp"
#include "core/hooks/pit_hold.hpp"
#include "core/hooks/player_facts.hpp"
#include "core/hooks/setup_layout_hooks.hpp"
#include "core/hooks/setup_wire_hooks.hpp"
#include "core/hooks/race_fuel_rules.hpp"
#include "core/frontend/view_state.hpp"
#include "core/hooks/session_points.hpp"
#include "core/runtime/loader/core_rank.hpp"
#include "core/live/entrant_ids.hpp"

// The live car operations on the running game (car_live.hpp): g_Sess_VehicleTable and g_Sess_VehicleCount
// resolve once the code is ready, memory reads and writes are checked (swofty::mem), writes run only on the
// flow thread (the one that ticks on_frame), and nothing is handed over on an exe the car_proofs gates refuse
// (runtime::car_layout::CAR_LIVE names the builds whose field offsets these are). car.built and car.reset are game
// points: the mid-hook on site_Car_LiveCarBuilt and the detour on Car_Systems_Reset_Thunk sit there while an addon
// subscribes, and the events fire from the next frame (car_live.hpp, Ops::take).

extern "C" __declspec(dllexport) const SwoftyLive *SwoftyCoreLive(void);

namespace swofty_core::hooks {
namespace {

namespace mem = swofty::mem;

struct CoreTag {};
using Ops = car_live::Ops<CoreTag>;

bool on_flow_thread() { return runtime::on_flow_thread(); }

std::unique_ptr<session_points::MidPoint> g_built, g_setup;
std::unique_ptr<GamePoint> g_reset, g_replay, g_wing, g_hit, g_pit, g_pit_tyres, g_apply;

// Set to 0 by the pit stop tyres detour around the game's change; race_tyres_keep sets it to 1 when it keeps the set.
thread_local int t_tyres_kept = -1;

// Game_PitLane_ApplyPitstopTyres (void(mgr, u8 car)) is equal over the whole function on both 1.0.145 builds
// (re/tools/sigport.py --witness; re/bindings/game/Game_PitLane_ApplyPitstopTyres.json V110006).
namespace bp = runtime::build_proof;
constexpr bp::Proof PIT_TYRES{"Game_PitLane_ApplyPitstopTyres (mgr, car)",
                              bp::bit(bp::Build::kb) | bp::bit(bp::Build::steam_1_0_145) | bp::bit(bp::Build::ea_1_0_145)};
constexpr bp::Gate PIT_TYRES_POINT{"session.pit_stop.tyres", &PIT_TYRES};

// The KB rows the live levers rest on. A row is ready once it has an independent agree verify row (re/PROTOCOL.md
// section 5); the others stay off and log "<field> off: needs <row>". Flip a row here after the lead's verify agent
// has recorded its agree row.
struct Row {
    const char *name;
    bool ready;
};

constexpr Row ROWS[] = {
    {"site_Car_EngineDriveTorque", true},
    {"site_Car_FuelFlowStore", true},
    {"Car_Upgrades_ApplyToVehicle", true},
    {"Car_Setup_ApplyTuning", true},
    {"site_Car_SetupTuningApplied", true},
    {"site_Ai_TableGripInput", true},
    {"CarF1Aero.lift_scale", true},
    {"CarF1Aero.drag_scale", true},
    {"CarF1Aero.slipstream", true},
    {"CarBrakeEcu.brake_bias", true},
    {"CarBrakeEcu.brake_pressure", true},
    {"CarSuspTyreType.grip_multiplier", false},
    {"CarSuspAxle.setup_camber", true},
    {"CarSuspAxle.setup_toe", true},
    {"CarSuspAxle.setup_anti_roll", true},
    {"CarSuspAxle.ride_height_offset", true},
    {"Car_Tuning_SetChassisZCom", true},
    {"CarChassis.tyre_physics_group", true},
    {"Car_Tyre_SetWearFactor", true},
    {"Car_FrontWing_Init", true},
    {"Car_Register_DetachablePart_Thunk", true},
    {"Car_FrontWing_OnCollision", true},
    {"Game_Pitlane_SetVehicleStatus", true},
    {"Game_PitLane_ApplyPitstopTyres", true},
    {"Game_Get_ModelNodeId", true},
    {"PitStopInstance.car", false},
    {"Car_FuelEcu_SetMode_Thunk", true},
    {"EngineModeAvail.fuel", true},
    {"site_Ai_BuildSystem_RecordPushed", true},
    {"AiSystem.records_begin", true},
    {"AiCarRecord.vehicle_index", true},
    {"AiCarRecord.driver_config", true},
    {"AiDriverConfig.blocking_fraction_of_follow_speed", true},
    {"AiDriverConfig.blocking_fraction_of_follow_speed_at_race_start", true},
    {"AiDriverConfig.blocking_max_blocking_distance", true},
    {"AiDriverConfig.blocking_max_blocking_distance_at_race_start", true},
    {"AiDriverConfig.alongside_speed_difference_for_limited_zone_yielding", true},
    {"AiDriverConfig.alongside_yield_overtake_rate", true},
    {"AiDriverConfig.alongside_min_presence_within_buffer", false},
    {"AiDriverConfig.divebomb_defense_max_presence_alongside", false},
    {"AiDriverConfig.divebomb_defense_max_time_to_ignore", false},
    {"AiDriverConfig.divebomb_defense_max_track_offset", false},
    {"AiDriverConfig.divebomb_defense_max_track_radius", false},
    {"AiDriverConfig.offset_variation_max_offset", true},
    {"AiDriverConfig.offset_variation_offset_limit_at_corner_start", true},
    {"AiDriverConfig.offset_variation_offset_limit_blend_distance", true},
    {"AiDriverConfig.offset_variation_half_width_scaling_graph", true},
    {"AiDriverConfig.offset_variation_radius_scalar_graph", true},
    {"AiDriverConfig.overtake_attacker_close_enough_car_lengths", true},
    {"AiDriverConfig.overtake_braking_zone_abort_overtake_time", true},
    {"AiDriverConfig.overtake_close_range_car_lengths_to_continue_overtake", true},
    {"AiDriverConfig.overtake_close_range_car_lengths_to_start_overtake", true},
    {"AiDriverConfig.overtake_oppertunist_overtake_time", true},
    {"AiDriverConfig.overtake_oppertunist_overtake_track_speed_difference", false},
    {"AiDriverConfig.overtake_danger_overtake_continue_time_adjustment", true},
    {"AiDriverConfig.overtake_danger_overtake_full_heat_time_adjustment", false},
    {"AiDriverConfig.overtake_danger_overtake_initiate_time_adjustment", true},
    {"AiDriverConfig.overtake_danger_overtake_pull_out_time", true},
    {"AiDriverConfig.overtake_regular_overtake_continue_time_adjustment", true},
    {"AiDriverConfig.overtake_regular_overtake_full_heat_time_adjustment", false},
    {"AiDriverConfig.overtake_regular_overtake_initiate_time_adjustment", true},
    {"AiDriverConfig.overtake_regular_overtake_pull_out_time", true},
    {"AiDriverConfig.overtake_overlap_percentage", true},
    {"AiDriverConfig.overtake_concede_speed_diff", true},
    {"AiDriverConfig.overtake_concede_slowdown_speed_diff", true},
    {"AiDriverConfig.overtake_concede_time_vs_behind", true},
    {"AiDriverConfig.space_seeking_added_buffer", true},
    {"AiDriverConfig.space_seeking_speed_below_follow", true},
    {"AiDriverConfig.space_seeking_first_speed_below_follow", true},
    {"AiDriverConfig.space_seeking_car_in_front_needed", true},
    {"AiDriverConfig.space_seeking_remember_crowed", false},
    {"AiDriverConfig.space_seeking_concede_overtake_blocked_by_crowed_time", true},
    {"AiDriverConfig.space_seeking_total_queue_needed", true},
    {"AiDriverConfig.space_seeking_distance_braking_point", true},
    {"AiDriverConfig.space_seeking_time_to_switch_sides", true},
    {"AiDriverConfig.space_seeking_track_distance_needed", true},
    {"AiDriverConfig.space_seeking_track_abort_distance", true},
    {"AiDriverConfig.space_seeking_cars_moving_away_speed_to_ignore", true},
    {"AiDriverConfig.space_seeking_can_start_track_radius", true},
    {"AiDriverConfig.blocking_start_blocking_intersection_time", false},
    {"AiDriverConfig.blocking_start_blocking_maximum_time_to_corner", true},
    {"AiDriverConfig.blocking_start_blocking_minimum_time_to_corner", true},
    {"AiDriverConfig.blocking_time_to_corner_for_end_merge_rate", true},
    {"AiDriverConfig.blocking_time_to_corner_for_start_merge_rate", true},
    {"AiDriverConfig.blocking_end_blocking_time_to_corner_vs_offset", true},
    {"AiDriverConfig.blocking_blocking_offset_from_car_behind", true},
    {"AiDriverConfig.blocking_blocking_speed_differential", true},
    {"AiDriverConfig.blocking_blocking_threat_time_modifier", true},
    {"AiDriverConfig.blocking_blocking_variable_offset_fraction", true},
    {"AiDriverConfig.blocking_avoidance_decrease_rate", true},
    {"AiDriverConfig.blocking_merge_back_to_racing_line", false},
    {"CarErs.max_deploy_power", true},
    {"CarErs.deploy_limit_mguk", true},
    {"CarErs.lap_harvest_limit", true},
    {"CarErs.energy_harvest_efficiency_mguk", true},
    {"CarErs.energy_harvest_efficiency_mguh", true},
    {"CarErs.max_brake_torque_mguk", true},
    {"CarErs.exhaust_power_coefficient", true},
    {"CarErs.base_wear_rate_es", true},
    {"CarErs.base_wear_rate_mguk", true},
    {"CarErs.modes", true},
    {"CarEngine.wear_ice_rate", true},
    {"CarEngine.wear_tc_rate", true},
    {"CarEngine.wear_mguh_rate", true},
    {"CarEngine.wear_ce_rate", true},
};

bool row_ready(const char *name)
{
    for (const Row &r : ROWS)
        if (!std::strcmp(r.name, name))
            return r.ready;
    return false;
}

void m_built(safetyhook::Context &ctx) { Ops::built(ctx.rdi); }
// Box setup locks (apply/content/setup_locks.hpp, SWOFTY_BOX_SETUP=1): the pressed box's slider bits go into the lock mask
// of the setup entry (rsi, the entry Car_Setup_ApplyTuning was called with; mask at +8) after every setup apply, so the
// setters refuse those sliders the way they do in parc ferme. The game's own bits stay; a box without locks adds none.
std::atomic<uint64_t> g_setup_locks{0};
std::atomic<uint32_t> g_setup_lock_lines{0};

void lock_setup_entry(uintptr_t entry)
{
    uint64_t box = g_setup_locks.load(std::memory_order_relaxed);
    if (!box || !entry)
        return;
    auto *mask = reinterpret_cast<uint64_t *>(entry + 8);
    if (!mem::readable(mask, sizeof *mask))
        return;
    uint64_t added = 0;
    *mask = apply::content::setup_locks_merge(*mask, box, &added);
    if (added && g_setup_lock_lines.fetch_add(1, std::memory_order_relaxed) < 8)
        swofty::log("[setup] setup entry %p: lock bits 0x%llx added (mask now 0x%llx)", reinterpret_cast<void *>(entry),
                    static_cast<unsigned long long>(added), static_cast<unsigned long long>(*mask));
}

// Car_Setup_ApplyTuning's third argument is the block of steps it applies; the end site (m_setup) runs inside the call,
// so the entry hook keeps the block for it (setup_steps.hpp).
thread_local uintptr_t t_apply_block = 0;

void d_apply_tuning(void *entry, void *mask, void *block)
{
    setup_layout_hooks::refresh();
    uintptr_t before = t_apply_block;
    t_apply_block = reinterpret_cast<uintptr_t>(block);
    g_apply->original<void>(entry, mask, block);
    t_apply_block = before;
}

std::atomic<uint32_t> g_setup_paths{0};

void m_setup(safetyhook::Context &ctx)
{
    lock_setup_entry(ctx.rsi);
    apply::content::SetupSteps steps{};
    auto read = [](uintptr_t a, void *out, size_t n) {
        if (!mem::readable(a, n))
            return false;
        std::memcpy(out, reinterpret_cast<const void *>(a), n);
        return true;
    };
    bool hooked = t_apply_block != 0;
    uintptr_t block = hooked ? t_apply_block : 0;
    bool got = hooked && apply::content::read_setup_steps(block, read, steps);
    uint32_t path = got ? 0 : 1;
    if (!got && ctx.rsi) {
        block = apply::content::setup_entry_block(ctx.rsi, read);
        got = apply::content::read_setup_steps(block, read, steps);
        if (got)
            path = 2;
    }
    uint32_t bit = 1u << (path + (hooked ? 0 : 3));
    if (!(g_setup_paths.fetch_or(bit, std::memory_order_relaxed) & bit))
        swofty::log("[setup] setup applied (thread %lu, ApplyTuning entry hook %s): steps %s", GetCurrentThreadId(),
                    hooked ? "ran" : "did not run",
                    path == 0   ? "from the hook's block"
                    : path == 2 ? "from the setup entry's active block"
                                : "not read");
    Ops::setup_applied(ctx.rdi, got ? steps.data() : nullptr, ctx.rsi, got ? block : 0);
}

void d_reset(void *loader, uint32_t arg)
{
    g_reset->original<void>(loader, arg);
    Ops::reset(reinterpret_cast<uintptr_t>(loader));
}

uint64_t d_replay(void *loader, void *name, uint32_t flag, float perc)
{
    uint64_t r = g_replay->original<uint64_t>(loader, name, flag, perc);
    Ops::replayed(reinterpret_cast<uintptr_t>(loader), perc);
    return r;
}

constexpr uintptr_t WING_CAR = 0x08, WING_SIDE_SCALE = 0x34, WING_FULL_SCALE = 0x38, WING_LEFT = 0x48, WING_RIGHT = 0x4c;
constexpr uintptr_t PITLANE_STATUS_TABLE = 0x68, PITLANE_STATUS = 0x04, PITLANE_STOPS = 0x14;
constexpr uint32_t MAX_PIT_CARS = 27;

bool detach_predicate(void *wing, float k)
{
    float full = 0, left = 0, right = 0;
    if (!mem::read(reinterpret_cast<uintptr_t>(wing) + WING_FULL_SCALE, full) ||
        !mem::read(reinterpret_cast<uintptr_t>(wing) + WING_LEFT, left) ||
        !mem::read(reinterpret_cast<uintptr_t>(wing) + WING_RIGHT, right))
        return false;
    return k * full <= left + right;
}

int32_t add_part(void *wing, const char *node, float detach_at, bool)
{
    uintptr_t reg = swofty::api->resolve("Car_Register_DetachablePart_Thunk");
    uintptr_t intern = swofty::api->resolve("Game_Get_ModelNodeId");
    if (!reg || !intern || !wing)
        return SWOFTY_ASSET_UNAVAILABLE;
    uint32_t id = reinterpret_cast<uint32_t (*)(const char *)>(intern)(node);
    struct Callback {
        bool (*fn)(void *, float);
        void *ctx;
    } cb{&detach_predicate, wing};
    alignas(16) float params[28] = {};
    int32_t kind = 2;
    std::memcpy(&params[0], &kind, sizeof kind);
    params[1] = 0.4f;
    for (int i = 0; i < 4; i++)
        params[4 + i * 5] = 1.0f;
    params[20] = params[21] = params[22] = 0.05f;
    reinterpret_cast<void (*)(void *, void *, uint32_t *, void *, float)>(reg)(wing, &cb, &id, params, detach_at);
    return SWOFTY_ASSET_OK;
}

void d_wing_init(void *wing, char reset)
{
    g_wing->original<void>(wing, reset);
    uintptr_t car = 0;
    uint8_t id = 0;
    if (reset || !mem::read(reinterpret_cast<uintptr_t>(wing) + WING_CAR, car) || !car || !mem::read(car + 0xe8, id))
        return;
    events::car_parts_register(id, "", wing,
                               [wing](const char *node, float at, bool debris) { return add_part(wing, node, at, debris); });
}

std::atomic<WingAround> g_wing_around{nullptr};

void wing_game(void *wing, void *contact) { g_hit->original<void>(wing, contact); }

void d_wing_hit(void *wing, void *contact)
{
    float left = 0, right = 0, left_after = 0, right_after = 0;
    uintptr_t w = reinterpret_cast<uintptr_t>(wing);
    bool ok = mem::read(w + WING_LEFT, left) && mem::read(w + WING_RIGHT, right);
    if (WingAround around = g_wing_around.load(std::memory_order_acquire))
        around(wing, contact, &wing_game);
    else
        wing_game(wing, contact);
    if (ok && mem::read(w + WING_LEFT, left_after) && mem::read(w + WING_RIGHT, right_after)) {
        Ops::damaged(w, swofty::cars::events::Damage::front_wing_left, left_after - left);
        Ops::damaged(w, swofty::cars::events::Damage::front_wing_right, right_after - right);
    }
}

void d_pit_status(void *lane, uint8_t vehicle, uint32_t status)
{
    uint32_t before = 0, stops_before = 0, after = 0, stops_after = 0;
    uintptr_t entry = 0;
    auto read_entry = [&](uint32_t &state, uint32_t &stops) {
        uintptr_t base = reinterpret_cast<uintptr_t>(lane) + PITLANE_STATUS_TABLE + uintptr_t(vehicle) * 16;
        return mem::read(base, entry) && entry && mem::read(entry + PITLANE_STATUS, state) &&
               mem::read(entry + PITLANE_STOPS, stops);
    };
    bool known = vehicle < MAX_PIT_CARS && read_entry(before, stops_before);
    g_pit->original<void>(lane, vehicle, status);
    if (!known || !read_entry(after, stops_after) || after == before)
        return;
    pit_hold::on_status(vehicle, before, after);
    events::session_pit(vehicle, before, after);
    if (stops_after != stops_before)
        events::session_pit_stop(vehicle, stops_after);
}

void d_pit_tyres(void *mgr, uint8_t vehicle)
{
    t_tyres_kept = 0;
    g_pit_tyres->original<void>(mgr, vehicle);
    bool kept = t_tyres_kept > 0;
    t_tyres_kept = -1;
    if (uint32_t applied = Ops::stop_tyres_fitted(vehicle))
        swofty::log("[cars] car %u: queued tyre pressure steps applied at the stop (sliders 0x%x from 21)", unsigned(vehicle),
                    applied);
    events::session_pit_stop_tyres(vehicle, kept);
}

std::string session_type()
{
    auto facts = core().current();
    return facts && facts->session ? facts->session->type : std::string();
}

std::vector<car_profile::Entry> profile_entries()
{
    std::vector<car_profile::Entry> out;
    auto &store = swofty_core::registry::store();
    for (const std::string &id : store.list("car.profile", "")) {
        auto rec = store.get("car.profile", id);
        if (rec.status != swofty_core::registry::Status::ok)
            continue;
        car_profile::Entry e;
        e.id = id;
        e.owner = rec.owner.empty() ? id.substr(0, id.find('/')) : rec.owner;
        std::string why;
        if (!car_profile::parse(rec.value, e.profile, &why)) {
            swofty::log("[cars] car.profile %s skipped: %s", id.c_str(), why.c_str());
            continue;
        }
        out.push_back(std::move(e));
    }
    return out;
}

std::unordered_set<std::string> g_logged;

std::map<std::string, car_profile::OwnerContent> g_owned;
uint64_t g_owned_gen = ~uint64_t(0);

const car_profile::OwnerContent &owned(const std::string &owner)
{
    auto &store = swofty_core::registry::store();
    uint64_t gen = store.generation();
    if (gen != g_owned_gen) {
        g_owned.clear();
        g_owned_gen = gen;
    }
    auto it = g_owned.find(owner);
    if (it != g_owned.end())
        return it->second;
    car_profile::OwnerContent o;
    if (!owner.empty()) {
        o.boxes = !store.list("content.package", owner + "/").empty();
        for (const char *registry : {"career.mode", "career.content"})
            for (const std::string &id : store.list(registry, owner + "/")) {
                auto rec = store.get(registry, id);
                if (rec.status != swofty_core::registry::Status::ok)
                    continue;
                if (std::string group = car_profile::owned_group(rec.value); !group.empty())
                    o.groups.push_back(std::move(group));
            }
    }
    return g_owned[owner] = std::move(o);
}

bool within(const car_profile::Entry &e)
{
    auto facts = core().current();
    if (e.profile.within.is_null()) {
        const auto &own = owned(e.owner);
        if (own.any() && e.profile.scope == swofty::cars::ProfileScope::automatic && g_logged.insert("scope:" + e.id).second)
            swofty::log("[cars] car.profile %s: no within, so it applies only in %s's own boxes and careers (\"scope\": "
                        "\"global\" applies it everywhere)",
                        e.id.c_str(), e.owner.c_str());
        return car_profile::in_scope(e, own, facts.get());
    }
    if (!facts)
        return false;
    std::string why;
    bool hit = car_profile::within_matches(e.profile, *facts, &why);
    if (!why.empty() && g_logged.insert("compile:" + e.id).second)
        swofty::log("[cars] car.profile %s: within does not compile: %s%s", e.id.c_str(), why.c_str(),
                    car_profile::within_hint(why).c_str());
    return hit;
}

namespace ids = swofty_core::live::entrant_ids;

car_identity::Source registry_source()
{
    car_identity::Source s;
    s.list = [](const char *registry) { return swofty_core::registry::store().list(registry, ""); };
    s.get = [](const char *registry, const std::string &id) -> std::optional<swofty::json::Value> {
        auto rec = swofty_core::registry::store().get(registry, id);
        if (rec.status != swofty_core::registry::Status::ok)
            return std::nullopt;
        return rec.value;
    };
    s.row = [](const char *what, const std::string &label) { return career::ops::live::has_label(what, label); };
    return s;
}

car_identity::Index &identity_index()
{
    static car_identity::Index index;
    static uint64_t index_gen = ~uint64_t(0);
    uint64_t gen = swofty_core::registry::store().generation();
    if (gen != index_gen) {
        index = car_identity::build(registry_source());
        index_gen = gen;
    }
    return index;
}

// The refs each car answers to, read from its session entrant once per session and car object. A car whose entrant
// isn't readable yet is read again at most once a second while a profile waits for it.
struct Identity {
    uint64_t epoch = 0, tried = 0, gen = 0;
    uintptr_t car = 0;
    bool known = false;
    car_identity::Refs refs;
    uint32_t driver = 0; // the entrant's driver ref as it was read, for driver_changed
};

Identity g_identity[car_live::MAX_CARS];
uint32_t g_waiting = 0;

constexpr uint32_t NO_ENTRANT = ~uint32_t(0);

uint32_t driver_ref(const ids::Ids &e) { return uint32_t(e.driver_domain) << 16 | e.driver; }

const car_identity::Refs *identity_of(uint32_t index, uintptr_t car)
{
    if (index >= car_live::MAX_CARS)
        return nullptr;
    auto facts = core().current();
    uint64_t epoch = facts ? facts->epoch : 0, gen = swofty_core::registry::store().generation();
    Identity &id = g_identity[index];
    if (id.epoch != epoch || id.car != car || (id.known && id.gen != gen)) {
        id = Identity{};
        id.epoch = epoch;
        id.car = car;
    }
    if (id.known)
        return &id.refs;
    uint64_t now = GetTickCount64();
    if (id.tried && now - id.tried < 1000)
        return nullptr;
    id.tried = now;
    ids::Ids e;
    std::string why;
    ids::Read r = ids::read_car(index, e, &why);
    if (r == ids::Read::ok && !career::ops::live::labels()) {
        r = ids::Read::not_ready;
        why = "the game database's labels are not loaded";
    }
    if (r == ids::Read::no_entrant) {
        if (g_logged.insert("no entrant:" + std::to_string(epoch) + ":" + std::to_string(index)).second)
            swofty::log("[cars] car %u: no session entrant has this car's vehicle index (the safety car has none), so no "
                        "car.profile team, vehicle or driver selector picks it",
                        index);
        id.refs = {};
        id.driver = NO_ENTRANT;
        id.known = true;
        id.gen = gen;
        return &id.refs;
    }
    if (r != ids::Read::ok) {
        std::string once =
            r == ids::Read::off ? "identity off:" + why : "identity:" + std::to_string(epoch) + ":" + std::to_string(index) + why;
        if (g_logged.insert(once).second) {
            if (r == ids::Read::off)
                swofty::log("[cars] the cars' team, vehicle and driver are not read: %s; a car.profile that names them "
                            "applies to no car",
                            why.c_str());
            else
                swofty::log("[cars] car %u: its team, vehicle and driver are not read yet: %s", index, why.c_str());
        }
        return nullptr;
    }
    namespace rows = career::ops::live;
    car_identity::Seen seen;
    if (e.team_kind == ids::TEAM_TABLE && e.team != ids::NONE) {
        seen.team = rows::team_label(e.team);
        seen.worn = apply::content::worn_team(e.team);
    }
    if (e.vehicle != ids::NONE) {
        seen.vehicle = rows::vehicle_label(e.vehicle);
        seen.package = rows::vehicle_package_label(seen.vehicle);
    }
    if (e.driver_read && e.driver_domain == 0 && e.driver != ids::NONE)
        seen.driver = rows::driver_label(e.driver);
    static const std::vector<std::string> no_chain;
    id.refs = car_identity::refs_of(seen, facts ? facts->chain : no_chain, identity_index(), registry_source());
    id.driver = driver_ref(e);
    id.known = true;
    id.gen = gen;
    std::string kind = e.team_kind == ids::MY_TEAM      ? " (a My Team car)"
                       : e.team_kind != ids::TEAM_TABLE ? " (team table " + std::to_string(e.team_kind) + ")"
                       : !e.driver_read                 ? " (the driver is not read on this build)"
                                                        : "";
    std::string line = car_identity::describe(id.refs) + kind;
    if (g_logged.insert("car:" + std::to_string(epoch) + ":" + std::to_string(index) + ":" + line).second)
        swofty::log("[cars] car %u: %s", index, line.c_str());
    return &id.refs;
}

// Whether the car's entrant names another driver than the one its refs were read from. The refs are then dropped, so the
// next identity_of reads them again.
bool driver_changed(uint32_t index)
{
    if (index >= car_live::MAX_CARS || !g_identity[index].known)
        return false;
    ids::Ids e;
    std::string why;
    ids::Read r = ids::read_car(index, e, &why);
    if (r != ids::Read::ok && r != ids::Read::no_entrant)
        return false;
    if (g_identity[index].driver == (r == ids::Read::ok ? driver_ref(e) : NO_ENTRANT))
        return false;
    g_identity[index] = Identity{};
    return true;
}

void check_names(const std::vector<car_profile::Entry> &entries)
{
    car_identity::Source src = registry_source();
    car_identity::Index &ix = identity_index();
    for (const auto &e : entries) {
        if (!car_identity::needs(e.profile.cars))
            continue;
        for (const auto &line : car_identity::unknown(e.profile.cars, ix, src))
            if (g_logged.insert("name:" + e.id + ":" + line).second)
                swofty::log("[cars] car.profile %s: %s; that entry matches no car", e.id.c_str(), line.c_str());
    }
}

std::vector<std::vector<std::string>> box_chains()
{
    std::vector<std::vector<std::string>> out;
    auto &store = swofty_core::registry::store();
    for (const std::string &id : store.list("content.package", "")) {
        auto chain = store.chain("content.package", id);
        if (chain.empty())
            chain.push_back(id);
        out.push_back(std::move(chain));
    }
    return out;
}

void check_within(const std::vector<car_profile::Entry> &entries)
{
    for (const auto &e : entries) {
        if (!g_logged.insert("within:" + e.id).second)
            continue;
        std::string why = car_profile::unreachable(e.profile.within, box_chains);
        if (!why.empty())
            swofty::log("[cars] car.profile %s never matches: %s", e.id.c_str(), why.c_str());
    }
}

car_profile::Memo g_profiled;

car_profile::Memo::Key profile_key(bool ai)
{
    car_profile::Memo::Key k;
    k.store = swofty_core::registry::store().generation();
    auto facts = core().current();
    k.epoch = facts ? facts->epoch : 0;
    k.tick = GetTickCount64() / 1000;
    k.session = session_type();
    k.ai = ai;
    return k;
}

void apply_profiles(car_profile::FrameProfiles &profiles, uint32_t index, bool force = false)
{
    static const uint32_t probe = perf::probe("core", "car_live profiles");
    perf::Scope scope(probe);
    uint32_t is_ai = 1;
    void *handle = nullptr;
    Ops::op_car(index, &handle, &is_ai);
    auto key = profile_key(is_ai != 0);
    if (force)
        g_profiled.forget(index);
    if (g_profiled.fresh(index, key))
        return;
    g_profiled.note(index, key);
    const auto &entries = profiles.get(key.store, profile_entries);
    check_within(entries);
    bool wants = std::any_of(entries.begin(), entries.end(),
                             [](const car_profile::Entry &e) { return car_identity::needs(e.profile.cars); });
    car_profile::Car car{index, is_ai != 0, nullptr};
    if (wants) {
        check_names(entries);
        car.refs = identity_of(index, reinterpret_cast<uintptr_t>(handle));
    }
    auto report = car_profile::Applier<Ops>::evaluate(entries, session_type(), within, car);
    if (index < 32)
        g_waiting = report.waiting.empty() ? g_waiting & ~(1u << index) : g_waiting | (1u << index);
    uint64_t epoch = core().current() ? core().current()->epoch : 0;
    for (const auto &id : report.waiting)
        if (g_logged.insert("waits:" + std::to_string(epoch) + ":" + id).second)
            swofty::log("[cars] car.profile %s waits for car %u's team, vehicle and driver, and applies to it once they are "
                        "read",
                        id.c_str(), index);
    for (const auto &why : report.misplaced)
        if (g_logged.insert("misplaced:" + why).second)
            swofty::log("[cars] car.profile %s refused: %s", why.substr(0, why.find(": ")).c_str(),
                        why.substr(why.find(": ") + 2).c_str());
    for (const auto &why : report.refused)
        if (g_logged.insert("refused:" + why).second)
            swofty::log("[cars] car.profile layer refused: %s (the field is off or unknown)", why.c_str());
    for (const auto &e : entries)
        if (e.profile.fuel_modes && g_logged.insert("fuel:" + e.id).second)
            swofty::log("[cars] car.profile %s: fuel_modes off: the fuel mode call is not bound", e.id.c_str());
    if (report.matched && g_logged.insert("applied:" + std::to_string(index) + session_type()).second)
        swofty::log("[cars] car %u: %zu car.profile layer(s) from %zu profile(s) in a %s session", index, report.layers,
                    report.matched, session_type().c_str());
    if (wants && g_logged.insert("picked:" + std::to_string(epoch) + ":" + std::to_string(index)).second) {
        std::string picked;
        for (const auto &id : report.applied)
            for (const auto &e : entries)
                if (e.id == id && car_identity::needs(e.profile.cars))
                    picked += (picked.empty() ? "" : ", ") + id;
        if (!picked.empty())
            swofty::log("[cars] car %u: picked by its team, vehicle or driver: %s", index, picked.c_str());
    }
}

void retry_waiting(car_profile::FrameProfiles &profiles)
{
    if (!g_waiting)
        return;
    uint32_t n = 0;
    if (Ops::op_count(&n) != SWOFTY_ASSET_OK)
        return;
    for (uint32_t i = 0; i < n && i < 32; i++) {
        if (!(g_waiting & (1u << i)))
            continue;
        void *handle = nullptr;
        if (Ops::op_car(i, &handle, nullptr) != SWOFTY_ASSET_OK) {
            g_waiting &= ~(1u << i);
            continue;
        }
        if (identity_of(i, reinterpret_cast<uintptr_t>(handle)))
            apply_profiles(profiles, i, true);
    }
}

uint64_t g_epoch = 0;
player_facts::Cache g_players;

void sync_players()
{
    auto facts = core().current();
    if (!facts)
        return;
    // The driver and vehicle of each participant (and so of the player): the registry record when one names the game's
    // row, else game/<row>. Addons read them from the event context; SwoftyLapHost.player_label(1) is the vehicle.
    auto identify = [](uint32_t car, Entrant &out) {
        void *handle = nullptr;
        if (Ops::op_car(car, &handle, nullptr) != SWOFTY_ASSET_OK)
            return true;
        const car_identity::Refs *refs = identity_of(car, reinterpret_cast<uintptr_t>(handle));
        if (!refs)
            return false;
        out.vehicle = player_facts::record_of(refs->vehicle);
        out.driver = player_facts::record_of(refs->driver);
        return true;
    };
    auto change = player_facts::sync<Ops>(g_players, *facts, session_control_mode, identify, driver_changed, GetTickCount64());
    if (!change)
        return;
    const bool seen = facts->epoch == g_epoch;
    update_facts([&](Facts &f) {
        f.player = std::move(change->player);
        f.participants = std::move(change->participants);
    });
    if (seen)
        g_epoch = core().current()->epoch;
}

// A box's fuel rules (apply/content/race_fuel.hpp): the era picker hands over the pressed box's rules, and every frame
// the plan reads each car's fuel and pit stop counter (the live snapshot) and writes the fuel it decides.
std::mutex g_fuel_lock;
apply::content::FuelRules g_fuel_rules;
bool g_fuel_new = false;
apply::content::FuelPlan g_fuel_plan;
std::atomic<bool> g_tyres_kept{false};
std::atomic<uint32_t> g_session_type{0}; // the live session type, read each frame while a box rule needs it

void fuel_tick()
{
    apply::content::FuelRules rules;
    {
        std::lock_guard<std::mutex> g(g_fuel_lock);
        if (g_fuel_new) {
            g_fuel_new = false;
            g_fuel_plan.reset();
        }
        if (!g_fuel_rules.any() && !g_fuel_rules.tyres_kept())
            return;
        rules = g_fuel_rules;
    }
    const SwoftyLive *live = SwoftyCoreLive()->wide();
    SwoftyLiveSession ses{};
    if (!live || live->session(&ses) != SWOFTY_ASSET_OK || !(ses.have & SWOFTY_LIVE_SHAVE_TYPE)) {
        g_session_type.store(0, std::memory_order_relaxed);
        return;
    }
    g_session_type.store(ses.type, std::memory_order_relaxed);
    if (!rules.any())
        return;
    if (!apply::content::fuel_quali_session(ses.type) && !apply::content::fuel_race_session(ses.type))
        return;
    uint32_t n = 0;
    if (Ops::op_count(&n) != SWOFTY_ASSET_OK || !n)
        return;
    n = std::min<uint32_t>(n, apply::content::FuelPlan::MAX);
    apply::content::FuelCar cars[apply::content::FuelPlan::MAX];
    mem::Trust trust(runtime::HEAP_TRUST_MS);
    for (uint32_t i = 0; i < n; i++) {
        SwoftyLiveCar c{};
        auto &f = cars[i];
        if (live->car(i, &c) != SWOFTY_ASSET_OK || !(c.flags & SWOFTY_LIVE_CAR_RACER) ||
            Ops::fuel_of(i, f.fuel, f.capacity) != SWOFTY_ASSET_OK)
            continue;
        f.present = true;
        f.lap = c.lap;
        f.pit_stops_ok = (c.have & SWOFTY_LIVE_HAVE_PIT_LANE) != 0;
        f.pit_stops = c.pit_stops;
    }
    for (const auto &w : g_fuel_plan.tick(rules, ses.type, ses.generation, cars, n)) {
        int r = Ops::op_set(w.car, nullptr, SWOFTY_CAR_FUEL_MASS, w.kg);
        if (r != SWOFTY_ASSET_OK)
            g_fuel_plan.failed(w.car);
        swofty::log("[fuel] car %u: %s, %.1f -> %.1f kg%s", w.car, w.why, cars[w.car].fuel, w.kg,
                    r == SWOFTY_ASSET_OK ? "" : " (not written yet)");
    }
}

void frame(double, void *)
{
    static const uint32_t unlock_probe = perf::probe("core", "car_live unlock_tick");
    static const uint32_t apply_probe = perf::probe("core", "car_live apply_car");
    static const uint32_t flush_probe = perf::probe("core", "car_live flush");
    car_profile::FrameProfiles profiles;
    sync_players();
    auto facts = core().current();
    bool changed = facts && facts->epoch != g_epoch;
    if (facts)
        g_epoch = facts->epoch;
    if (changed) {
        mem::invalidate();
        Ops::racecraft_forget();
        uint32_t n = 0;
        if (Ops::op_count(&n) == SWOFTY_ASSET_OK)
            for (uint32_t i = 0; i < n; i++)
                apply_profiles(profiles, i);
        Ops::flush();
    }
    {
        mem::Trust trust(runtime::HEAP_TRUST_MS);
        perf::Scope scope(unlock_probe);
        const int gate = Ops::unlock_tick();
        if (gate > 0) {
            static std::atomic<bool> told{false};
            if (!told.exchange(true))
                swofty::log("[cars] fuel mix: an add-on unlocked Max, so the MFD offers it in race sessions too "
                            "(site_Game_Mfd_FuelMixMaxRaceGate patched); the rule is put back when the unlock clears");
        }
        Ops::racecraft_tick();
    }
    const frontend::view::State view_now = frontend::view::current();
    const bool in_replay = view_now.valid && (view_now.flags & frontend::view::REPLAY);
    if (Ops::resume_due(in_replay)) {
        uint32_t n = 0;
        if (Ops::op_count(&n) == SWOFTY_ASSET_OK) {
            mem::Trust trust(runtime::HEAP_TRUST_MS);
            for (uint32_t i = 0; i < n; i++) {
                apply_profiles(profiles, i, true);
                Ops::apply_car(i);
            }
        }
    }
    uint32_t profiled = 0, applied = 0;
    for (const auto &p : Ops::take_frame()) {
        swofty::cars::live::Car car(p.index, reinterpret_cast<void *>(p.car));
        uint32_t bit = 1u << p.index;
        const bool hold = Ops::skip_in_replay(p.what, in_replay);
        bool rebuilt = p.what == Ops::What::built || p.what == Ops::What::reset;
        if (!hold && p.what != Ops::What::setup && (rebuilt || !(profiled & bit))) {
            profiled |= bit;
            apply_profiles(profiles, p.index, rebuilt);
        }
        if (!hold && !(applied & bit)) {
            applied |= bit;
            mem::Trust trust(runtime::HEAP_TRUST_MS);
            perf::Scope scope(apply_probe);
            Ops::apply_car(p.index);
        }
        switch (p.what) {
        case Ops::What::built:
            events::car_built(car);
            break;
        case Ops::What::reset:
            events::car_reset(car, false);
            break;
        case Ops::What::replayed:
            events::car_upgrades_replayed(car, p.progress);
            break;
        case Ops::What::setup:
            events::car_setup_applied(car, p.has_steps ? p.steps : nullptr);
            break;
        case Ops::What::damage:
            events::car_damage(car, p.part, p.progress);
            break;
        }
    }
    if (!in_replay)
        retry_waiting(profiles);
    mem::Trust trust(runtime::HEAP_TRUST_MS);
    perf::Scope scope(flush_probe);
    Ops::flush();
    fuel_tick();
}

void setup()
{
    car_live::Env e;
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
    e.enabled = [] { return runtime::enabled("events", nullptr); };
    e.row_ready = row_ready;
    runtime::build_proof::Build build = runtime::running_build();
    if (!runtime::proven(car_proofs::OPERATIONS)) {
        runtime::build_proof::Exe exe = runtime::running_exe();
        swofty::log("[cars] live car operations off: build %u (image 0x%x) has no checked car layouts", exe.pe_timestamp,
                    exe.size_of_image);
    } else {
        e.table = swofty::api->resolve("g_Sess_VehicleTable");
        e.count = swofty::api->resolve("g_Sess_VehicleCount");
        if (!e.table || !e.count)
            swofty::log("[cars] live car operations off: g_Sess_VehicleTable or g_Sess_VehicleCount does not resolve");
        else
            swofty::log("[cars] live car operations on (%s): %zu fields", car_proofs::log_name(build),
                        sizeof car_live::FIELDS / sizeof car_live::FIELDS[0]);
        if (uintptr_t fn = swofty::api->resolve("Car_Engine_ComputeDerived_Thunk"))
            e.engine_derived = [fn](uintptr_t engine) {
                reinterpret_cast<void (*)(void *)>(fn)(reinterpret_cast<void *>(engine));
            };
        else
            swofty::log("[cars] engine_limiter off: Car_Engine_ComputeDerived_Thunk does not resolve");
        if (uintptr_t fn = swofty::api->resolve("Car_Tuning_SetFinalDrive"))
            e.gearbox_reset = [fn](uintptr_t gearbox, uint32_t flags) {
                reinterpret_cast<void (*)(void *, uint32_t)>(fn)(reinterpret_cast<void *>(gearbox), flags);
            };
        else
            swofty::log("[cars] final_drive and gear ratios off: Car_Tuning_SetFinalDrive does not resolve");
        e.chassis_reset = [](uintptr_t chassis, uint32_t flags) {
            uintptr_t vt = 0, fn = 0;
            if (!mem::object_like(chassis) || !mem::read(chassis, vt) || !mem::read(vt + 0x18, fn) || !mem::in_image(fn))
                return;
            reinterpret_cast<void (*)(void *, uint32_t)>(fn)(reinterpret_cast<void *>(chassis), flags);
        };
        if (uintptr_t fn = swofty::api->resolve("Car_Tyre_SetWearFactor"))
            e.tyre_refit = [fn](uintptr_t component) {
                reinterpret_cast<void (*)(void *, bool, uint16_t)>(fn)(reinterpret_cast<void *>(component), true, 0x101);
            };
        for (const car_live::Field &f : car_live::FIELDS)
            if (f.needs && !row_ready(f.needs) && g_logged.insert(std::string("off:") + f.needs).second)
                swofty::log("[cars] %s off: needs %s", f.name, f.needs);
        swofty::log("[session] session.pit_stop stationary time and tyre change off: needs PitStopInstance.car");
        swofty::log("[cars] refit_tyres off: needs Car_Tyre_SetWearFactor, CarChassis.tyre_physics_group and the car to tyre "
                    "component path");
        if (!row_ready("Car_Setup_ApplyTuning"))
            swofty::log("[cars] queue_setup_step off: needs Car_Setup_ApplyTuning");
        else if (uintptr_t fn = swofty::api->resolve("Car_Setup_ApplyTuning"))
            e.apply_tuning = [fn](uintptr_t entry, uint64_t *skip, uintptr_t block) {
                reinterpret_cast<void (*)(void *, uint64_t *, void *)>(fn)(reinterpret_cast<void *>(entry), skip,
                                                                           reinterpret_cast<void *>(block));
            };
        else
            swofty::log("[cars] queue_setup_step off: Car_Setup_ApplyTuning does not resolve");
        e.slider_cells = setup_layout_hooks::slider_cells;
        if (uintptr_t fn = swofty::api->resolve("Car_FuelEcu_SetMode_Thunk"))
            e.fuel_set_mode = [fn](uintptr_t ecu, int mode) {
                reinterpret_cast<void (*)(void *, int)>(fn)(reinterpret_cast<void *>(ecu), mode);
            };
        else
            swofty::log("[cars] fuel_ecu fields off: Car_FuelEcu_SetMode_Thunk does not resolve");
        e.race_max_gate = [](bool lifted) {
            static const uintptr_t at = swofty::api->resolve("site_Game_Mfd_FuelMixMaxRaceGate");
            if (!at)
                return false;
            static const uint16_t stock = 0x2172, lifted_bytes = 0x9090;
            uint16_t now = 0;
            if (!mem::read(at, now))
                return false;
            const uint16_t want = lifted ? lifted_bytes : stock, from = lifted ? stock : lifted_bytes;
            if (now == want)
                return true;
            if (now != from)
                return false;
            DWORD old = 0, back = 0;
            auto p = reinterpret_cast<void *>(at);
            if (!VirtualProtect(p, sizeof want, PAGE_EXECUTE_READWRITE, &old))
                return false;
            std::memcpy(p, &want, sizeof want);
            VirtualProtect(p, sizeof want, old, &back);
            FlushInstructionCache(GetCurrentProcess(), p, sizeof want);
            return true;
        };
        e.mode_avail = [rva = runtime::car_layout::mode_avail_rva(build)] {
            uintptr_t at = swofty::api->module_base() + rva, ptr = 0;
            return mem::read(at, ptr) && mem::object_like(ptr) ? ptr : uintptr_t(0);
        };
    }
    Ops::bind(std::move(e));
    const SwoftyEvents *ev = runtime::events_table();
    uint32_t token = 0;
    if (ev && ev->on_frame) {
        runtime::frame_probe_name("car_live");
        ev->on_frame(frame, nullptr, &token);
    }
}

}

void race_fuel_rules(const apply::content::FuelRules &rules)
{
    std::lock_guard<std::mutex> g(g_fuel_lock);
    if (rules.line == g_fuel_rules.line && rules.package == g_fuel_rules.package)
        return;
    g_fuel_rules = rules;
    g_fuel_new = true;
    g_tyres_kept.store(rules.tyres_kept(), std::memory_order_relaxed);
    if (rules.any() || !rules.line.empty())
        swofty::log("[fuel] %s", rules.line.empty() ? "the game's own fuel" : rules.line.c_str());
}

void box_setup_locks(uint64_t mask, const std::string &line)
{
    if (g_setup_locks.exchange(mask, std::memory_order_relaxed) == mask)
        return;
    g_setup_lock_lines.store(0, std::memory_order_relaxed);
    std::string where = mask && !row_ready("site_Car_SetupTuningApplied")
                            ? "; not applied (site_Car_SetupTuningApplied is not a ready binding row)"
                            : std::string();
    swofty::log("[setup] %s%s", line.empty() ? "the game's own setup locks" : line.c_str(), where.c_str());
}

// The pit stop tyre change wrap (pit_box.cpp) asks whether to skip the change for this tyre component and call flag.
bool race_tyres_keep(uintptr_t tyre_component, bool pit_stop_call)
{
    bool rule = g_tyres_kept.load(std::memory_order_relaxed);
    uint32_t type = g_session_type.load(std::memory_order_relaxed);
    if (!rule || !pit_stop_call)
        return false;
    auto read = [](uint64_t at, auto &out) { return swofty::mem::read(uintptr_t(at), out); };
    bool witnessed = runtime::build_proof::proven_on(runtime::car_layout::PUNCTURES, runtime::running_build());
    uint8_t punctured = witnessed ? apply::content::punctured_wheels(tyre_component, read) : 0;
    uintptr_t physics = 0, car = 0;
    uint8_t vehicle = 0xff;
    if (swofty::mem::read(tyre_component + apply::content::TYRE_PHYSICS, physics) && physics &&
        swofty::mem::read(physics + apply::content::PHYSICS_CAR, car) && car)
        swofty::mem::read(car + car_live::CAR_VEHICLE_ID, vehicle);
    auto pick = apply::content::race_tyre_change_pick(rule, type, pit_stop_call, punctured);
    if (pick == apply::content::TyreChange::game)
        return false;
    if (pick == apply::content::TyreChange::punctured)
        swofty::log("[tyres] vehicle %u pit stop in the race: tyres changed for a puncture (%s)", unsigned(vehicle),
                    apply::content::wheel_names(punctured).c_str());
    else
        swofty::log("[tyres] vehicle %u pit stop in the race: tyres kept (box rule race_tyre_change false)%s", unsigned(vehicle),
                    witnessed ? "" : "; this build has no witness for the puncture state, so a punctured tyre stays fitted");
    if (pick == apply::content::TyreChange::kept && t_tyres_kept == 0)
        t_tyres_kept = 1;
    return pick == apply::content::TyreChange::kept;
}

void declare_car_points(Table &t)
{
    g_built = std::make_unique<session_points::MidPoint>("car.built", "site_Car_LiveCarBuilt", &m_built, game_ops());
    t.declare_game("car.built", SWOFTY_POINT_NOTIFY, swofty::cars::events::Built::version, g_built.get());
    g_reset = std::make_unique<GamePoint>("car.reset", "Car_Systems_Reset_Thunk", reinterpret_cast<void *>(&d_reset), game_ops());
    t.declare_game("car.reset", SWOFTY_POINT_NOTIFY, swofty::cars::events::Reset::version, g_reset.get());
    g_replay = std::make_unique<GamePoint>("car.upgrades.replayed", "Car_Upgrades_ApplyToVehicle",
                                           reinterpret_cast<void *>(&d_replay), game_ops());
    t.declare_game("car.upgrades.replayed", SWOFTY_POINT_NOTIFY, swofty::cars::events::UpgradesReplayed::version, g_replay.get());
    g_wing = std::make_unique<GamePoint>("car.parts.register", "Car_FrontWing_Init", reinterpret_cast<void *>(&d_wing_init),
                                         game_ops());
    t.declare_game("car.parts.register", SWOFTY_POINT_NOTIFY, swofty::cars::events::PartsRegister::version, g_wing.get());
    g_hit =
        std::make_unique<GamePoint>("car.damage", "Car_FrontWing_OnCollision", reinterpret_cast<void *>(&d_wing_hit), game_ops());
    t.declare_game("car.damage", SWOFTY_POINT_NOTIFY, swofty::cars::events::Damage::version, g_hit.get());
    g_pit = std::make_unique<GamePoint>("session.pit", "Game_Pitlane_SetVehicleStatus", reinterpret_cast<void *>(&d_pit_status),
                                        game_ops());
    t.declare_game("session.pit", SWOFTY_POINT_NOTIFY, swofty::sessions::events::Pit::version, g_pit.get());
    t.declare_game("session.pit_stop", SWOFTY_POINT_NOTIFY, swofty::sessions::events::PitStop::version, g_pit.get());
    g_pit_tyres = std::make_unique<GamePoint>("session.pit_stop.tyres", "Game_PitLane_ApplyPitstopTyres",
                                              reinterpret_cast<void *>(&d_pit_tyres), game_ops());
    t.declare_game("session.pit_stop.tyres", SWOFTY_POINT_NOTIFY, swofty::sessions::events::PitStopTyres::version,
                   g_pit_tyres.get());
    g_apply = std::make_unique<GamePoint>("car.setup.apply_entry", "Car_Setup_ApplyTuning",
                                          reinterpret_cast<void *>(&d_apply_tuning), game_ops());
    g_setup =
        std::make_unique<session_points::MidPoint>("car.setup.applied", "site_Car_SetupTuningApplied", &m_setup, game_ops());
    t.declare_game("car.setup.applied", SWOFTY_POINT_NOTIFY, swofty::cars::events::SetupApplied::version, g_setup.get());
}

bool keep_front_wing_hits(WingAround around)
{
    core();
    if (!g_hit || !runtime::holds(car_proofs::POINTS))
        return false;
    g_wing_around.store(around, std::memory_order_release);
    g_hit->keep(true);
    return g_hit->install(false, "the core");
}

void arm_car_points()
{
    if (!runtime::holds(car_proofs::POINTS))
        return;
    g_built->keep(true);
    g_built->install(false, "the core");
    g_reset->keep(true);
    g_reset->install(false, "the core");
    if (row_ready("Car_Upgrades_ApplyToVehicle")) {
        g_replay->keep(true);
        g_replay->install(false, "the core");
    }
    if (row_ready("Game_Pitlane_SetVehicleStatus")) {
        g_pit->keep(true);
        g_pit->install(false, "the core");
    }
    if (row_ready("Game_PitLane_ApplyPitstopTyres") && runtime::holds(PIT_TYRES_POINT)) {
        g_pit_tyres->keep(true);
        g_pit_tyres->install(false, "the core");
    }
    if (row_ready("Car_Setup_ApplyTuning")) {
        g_apply->keep(true);
        g_apply->install(false, "the core");
    }
    if (row_ready("site_Car_SetupTuningApplied")) {
        g_setup->keep(true);
        g_setup->install(false, "the core");
    }
    setup_layout_hooks::arm();
    setup_wire_hooks::arm();
}

}

namespace {

constexpr const char *LEVERS = "swofty_core.dll (car levers)";
constexpr const char *RACECRAFT = "swofty_core.dll (ai racecraft)";
bool g_levers_offered = false;

void engine_torque(SwoftyContext *c)
{
    c->xmm0.f32[0] = swofty_core::hooks::Ops::drive_torque_with(c->rbx, c->xmm0.f32[0], c->xmm7.f32[0], [&] {
        float limiter = 0;
        swofty::mem::read(c->rbx + 0x2528, limiter);
        return limiter;
    });
}

void fuel_flow_store(SwoftyContext *c) { c->xmm0.f32[0] = swofty_core::hooks::Ops::fuel_flow(c->rbx, c->xmm0.f32[0]); }

void ai_system_built(SwoftyContext *c) { swofty_core::hooks::Ops::racecraft_pushed(c->rbx); }

void ai_grip(SwoftyContext *c)
{
    c->xmm1.f32[0] = swofty_core::hooks::Ops::ai_grip(uint32_t(c->r12), uint8_t(c->rcx), c->xmm1.f32[0]);
}

}

namespace runtime {

static std::vector<CoreMixins> car_levers_mixins()
{
    std::vector<CoreMixins> out;
    if (g_levers_offered || !code_ready() || !holds(swofty_core::hooks::car_proofs::LEVERS))
        return out;
    g_levers_offered = true;
    std::vector<SwoftyMixin> mixins;
    bool torque_armed = false;
    if (swofty_core::hooks::row_ready("site_Car_EngineDriveTorque") && swofty::api->resolve("site_Car_EngineDriveTorque")) {
        mixins.push_back({"site_Car_EngineDriveTorque", SWOFTY_MIXIN_SITE, 100, (void *)&engine_torque, nullptr});
        torque_armed = true;
    } else
        swofty::log("[cars] engine.power_scale and engine.limiter_offset_rpm off: needs site_Car_EngineDriveTorque");
    if (torque_armed && swofty_core::hooks::row_ready("site_Car_FuelFlowStore") && swofty::api->resolve("site_Car_FuelFlowStore"))
        mixins.push_back({"site_Car_FuelFlowStore", SWOFTY_MIXIN_SITE, 100, (void *)&fuel_flow_store, nullptr});
    else if (torque_armed)
        swofty::log("[cars] engine.power_scale fuel cut off: needs site_Car_FuelFlowStore");
    if (swofty_core::hooks::row_ready("site_Ai_TableGripInput") && swofty::api->resolve("site_Ai_TableGripInput"))
        mixins.push_back({"site_Ai_TableGripInput", SWOFTY_MIXIN_SITE, 100, (void *)&ai_grip, nullptr});
    else
        swofty::log("[cars] ai.grip_scale off: needs site_Ai_TableGripInput");
    bool racecraft_rows = true;
    for (const char *row : swofty_core::hooks::car_live::RACECRAFT_ROWS)
        racecraft_rows = racecraft_rows && swofty_core::hooks::row_ready(row);
    if (racecraft_rows && swofty::api->resolve("site_Ai_BuildSystem_RecordPushed"))
        out.push_back(
            {RACECRAFT, {{"site_Ai_BuildSystem_RecordPushed", SWOFTY_MIXIN_SITE, 50, (void *)&ai_system_built, nullptr}}});
    else
        swofty::log("[ai] ai.<group>.<key> fields off: need AiSystem.records_begin, AiCarRecord.vehicle_index and "
                    "driver_config and site_Ai_BuildSystem_RecordPushed");
    if (!mixins.empty())
        out.push_back({LEVERS, std::move(mixins)});
    return out;
}

static void car_levers_commit()
{
    if (g_levers_offered)
        swofty::log("[cars] car levers %s", core_mixins_active(LEVERS) ? "armed" : "did not install (see the [core] lines)");
}

static loader::FunctionSet car_levers_core_set{loader::CoreSetId::car_levers, car_levers_mixins, car_levers_commit};

}

extern "C" __declspec(dllexport) const SwoftyCarOps *SwoftyCoreCarOps(void) { return &swofty_core::hooks::Ops::table; }

SWOFTY_CORE_RANK(car_live)

SWOFTY_ON_LOAD { runtime::when_code_ready("live car operations", swofty_core::hooks::setup); }
