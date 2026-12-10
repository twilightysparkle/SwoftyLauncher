#include "core/capacity/plans_terminal_damage.hpp"
#include "core/capacity/relocate.hpp"
#include "core/capacity/vehicle_table.hpp"
#include "core/guards/cars/terminal_damage_logic.hpp"
#include "core/guards/env.hpp"
#include "core/guards/guard.hpp"
#include "core/guards/skips.hpp"
#include "core/live/live_car_logic.hpp"
#include "core/runtime/build.hpp"
#include "core/runtime/car_layout.hpp"
#include "core/runtime/runtime.hpp"

#include <windows.h>

#include <swofty/mem.hpp>
#include <swofty/mixin.hpp>

#include <array>
#include <atomic>
#include <cstdint>
#include <cstdio>
#include <cstring>
#include <mutex>

// Terminal damage records past the game's 27 (re/bindings/car/site_Car_TerminalDamage_RecordAppend.json;
// F1_25.exe+0x2f15e13 on the KB build).
//
// site_Car_TerminalDamage_RecordAppend is the test rax, rax in Car_TyreDamageMonitor_Update that decides whether the
// vehicle id in bpl gets a record: rax is its damage component (0 skips it), rsi the system, and the append after the
// je writes at the record count with no capacity check (terminal_damage_logic.hpp). Once the game holds 27 records the
// guard sets rax to 0, so the game takes its own skip to the next vehicle and its records and count stay as they are,
// and keeps the record of an AI car: in the system's extension when the terminal damage capacity plan grew this system
// (capacity/plans_terminal_damage.cpp), where Car_TerminalDamage_UpdateVehicle reads it, else in the core. With the plan
// the guard also keeps the extension header's total: the game's count while the game appends, one more for each record
// in the extension. A human car past the 27th, or a car the core cannot tell (the vehicle table or CarLive's is_ai not
// proven on this build, or the car not in the table), gets no record and a log line.
//
// Its part, site_Car_TerminalDamage_MessageCheck (F1_25.exe+0x2f167d1 on the KB build), is the shr rdx, 4; cmp edx, ecx
// in Car_TerminalDamage_UpdateVehicle that posts MessageVehicleTerminallyDamaged for the record's vehicle (ecx) only
// when it is under the entry count (edx). The subscribers index tables of the game's 27 vehicles with no bound, so for
// a vehicle past them the part sets rdx to 0 and the message is not posted (logged once per car).
//
// Two more parts port `.data1` readers of the records (lanes/COMMON.md item 11, "Terminal damage ports"), each a wrap on
// its `.xtls` thunk that runs the game's body for every car, as that body never reads past the game's count. For a car
// whose record the capacity plan put in the extension the port then applies what the record decides: the AI pit state
// handler (Ai_Handle_PitStateChanged_Thunk) gets the entry's front wing change (+0x13) from it, and the repair times
// (Game_RepairTimes_QueueDamageRepairs_Thunk) get the repairs its wing level and damage values call for, queued with
// Game_RepairTimes_AddRepair_Thunk after the game's own, in the body's order. Both bodies read a pit status per car
// only up to car 26, and the repair body only cars the VehicleSystem holds (26), so until lane pit's and lane cap's
// plans extend those the ports reach only the extension a lowered cap makes (SWOFTY_TD_TEST_CAP), and log a car past
// them once.
//
// SWOFTY_CAP_TERMINAL_DAMAGE_CHECK=1 (diagnostics) also works out both for every car below the records' capacity,
// leaves those cars as the game's code has them, and logs where the core and the game's code differ (`[damage] check`
// lines, with a count at 1, 4, 16, ... comparisons).
//
// SWOFTY_TERMINAL_DAMAGE_RECORDS=0 turns it off; with more than 27 vehicles the game then writes past its records.

namespace {

namespace guards = swofty_core::guards;
namespace mem = swofty::mem;
namespace td = runtime::terminal_damage;
namespace cap = swofty_core::capacity;
namespace tdp = swofty_core::capacity::terminal_damage;
namespace tdx = runtime::terminal_damage::ports;

constexpr const char *MIXIN = "swofty_core.dll (terminal damage records)";
constexpr const char *SITE = "site_Car_TerminalDamage_RecordAppend";
constexpr const char *MESSAGE_MIXIN = "swofty_core.dll (terminal damage messages)";
constexpr const char *MESSAGE = "site_Car_TerminalDamage_MessageCheck";
constexpr const char *PIT_STATE_MIXIN = "swofty_core.dll (terminal damage AI pit port)";
constexpr const char *PIT_STATE = "Ai_Handle_PitStateChanged_Thunk";
constexpr const char *REPAIRS_MIXIN = "swofty_core.dll (terminal damage repair port)";
constexpr const char *QUEUE_REPAIRS = "Game_RepairTimes_QueueDamageRepairs_Thunk";
constexpr const char *ADD_REPAIR = "Game_RepairTimes_AddRepair_Thunk";
constexpr const char *CHECK_ENV = "SWOFTY_CAP_TERMINAL_DAMAGE_CHECK";
constexpr uintptr_t CAR_VEHICLE_ID = 0xe8, CAR_IS_AI = 0x124;
constexpr int LOG_FIRST = 8;
constexpr uint32_t MAX_ENTRIES = 256, MAX_ITEMS = 64;

bool cars_known = false;
uintptr_t vehicle_table = 0, vehicle_count = 0;

std::mutex lock;
td::Table table;
guards::LogFirst<LOG_FIRST> kept{"records kept"};
guards::LogFirst<LOG_FIRST> refused{"refusals"};
std::array<std::atomic<bool>, 256> unposted{};

uint64_t (*orig_pit_state)(void *, void *) = nullptr;
void (*orig_queue_repairs)(void *) = nullptr;
uintptr_t add_repair = 0;
guards::LogFirst<LOG_FIRST> port_wings{"wing changes"};
guards::LogFirst<LOG_FIRST> port_repairs{"repair queues"};
guards::LogFirst<LOG_FIRST> port_past{"cars past the ports"};
guards::LogFirst<LOG_FIRST> check_differs{"differences"};
std::atomic<uint64_t> checked_states{0}, checked_queues{0}, differing{0}, check_runs{0};

td::Driver driver_of(uint8_t vehicle)
{
    uint32_t n = 0;
    uintptr_t car = 0;
    uint8_t id = 0xff;
    uint32_t ai = 0;
    if (!cars_known || !mem::read(vehicle_count, n) || vehicle >= n || vehicle >= td::VEHICLES ||
        !mem::read(vehicle_table + 8 * uintptr_t(vehicle), car) || !car || !mem::read(car + CAR_VEHICLE_ID, id) ||
        id != vehicle || !mem::read(car + CAR_IS_AI, ai))
        return td::Driver::unknown;
    return ai ? td::Driver::ai : td::Driver::human;
}

const char *why(td::Driver d)
{
    switch (d) {
    case td::Driver::human:
        return "a human car (human cars hold vehicle ids 0 to 26)";
    case td::Driver::unknown:
        return "a car the core cannot tell from a human one";
    default:
        return "past the core's vehicles";
    }
}

bool extended(uint64_t system) { return cap::applied(tdp::plan) && system == cap::ext::latest(tdp::plan); }

bool put_extension(uint64_t system, uint8_t vehicle, uint64_t component, uint32_t held)
{
    uint64_t total = cap::ext::total(tdp::plan, tdp::EXT_RECORDS, system);
    bool past = total >= held && total < td::VEHICLES;
    void *at = past ? cap::ext::slot(tdp::plan, tdp::EXT_RECORDS, system, uint32_t(total)) : nullptr;
    if (!at)
        return false;
    td::Record r = td::fresh(vehicle, component);
    std::memcpy(at, r.data(), r.size());
    return cap::ext::set_total(tdp::plan, tdp::EXT_RECORDS, system, td::total_after(td::Append::core, td::GAME_RECORDS, total));
}

void record_append(SwoftyContext *c)
{
    uint64_t system = c->rsi, count = 0;
    if (!system || !mem::read(system + td::COUNT, count))
        return;
    uint8_t vehicle = uint8_t(c->rbp);
    std::lock_guard<std::mutex> g(lock);
    bool grown = extended(system);
    uint32_t held = grown ? tdp::records_cap() : td::GAME_RECORDS;
    if (count == 0)
        table.rebuild(system);
    if (!c->rax)
        return;
    if (count < held) {
        if (grown)
            cap::ext::set_total(tdp::plan, tdp::EXT_RECORDS, system, td::total_after(td::Append::game, count, 0));
        return;
    }
    td::Driver driver = driver_of(vehicle);
    if (td::append(count, vehicle, driver, held) == td::Append::core) {
        uint64_t component = c->rax;
        c->rax = 0;
        if (grown && put_extension(system, vehicle, component, held)) {
            if (auto line = kept.note())
                swofty::log("[damage] terminal damage: the game holds %llu records, so vehicle %u's goes to the system's "
                            "extension, which the game reads (#%d)%s",
                            (unsigned long long)count, unsigned(vehicle), line.n, line.tail);
            return;
        }
        table.put(system, vehicle, component);
        if (auto line = kept.note())
            swofty::log("[damage] terminal damage: the game holds %llu records, so the core keeps vehicle %u's (#%d)%s",
                        (unsigned long long)count, unsigned(vehicle), line.n, line.tail);
        return;
    }
    c->rax = 0;
    if (auto line = refused.note())
        swofty::log("[damage] terminal damage: the game holds %llu records and vehicle %u is %s, so it gets none (#%d)%s",
                    (unsigned long long)count, unsigned(vehicle), why(driver), line.n, line.tail);
}

void message_check(SwoftyContext *c)
{
    uint8_t vehicle = uint8_t(c->rcx);
    if (td::posts_message(vehicle))
        return;
    c->rdx = 0;
    if (!unposted[vehicle].exchange(true))
        swofty::log("[damage] terminal damage: vehicle %u is terminally damaged and its message is not posted, as the "
                    "game's subscribers hold 27 vehicles (logged once per car)",
                    unsigned(vehicle));
}

// SWOFTY_CAP_TERMINAL_DAMAGE_CHECK, read once.
bool checking()
{
    static const bool on = [] {
        char v[16] = {};
        DWORD k = GetEnvironmentVariableA(CHECK_ENV, v, sizeof v);
        bool yes = k && k < sizeof v && !guards::switch_off(v);
        if (yes)
            swofty::log("[damage] check on (%s): the terminal damage ports also work out every car below the records' "
                        "capacity and compare it with the game's code",
                        CHECK_ENV);
        return yes;
    }();
    return on;
}

// The record of `car` in a records system: in the extension past the plan's capacity, else the game's slot while the car
// is under the game's count; 0 when it has none.
uintptr_t record_of(uint64_t system, uint32_t car)
{
    if (!system || car >= td::VEHICLES)
        return 0;
    if (extended(system)) {
        uint64_t total = cap::ext::total(tdp::plan, tdp::EXT_RECORDS, system);
        return car < total ? uintptr_t(cap::ext::slot(tdp::plan, tdp::EXT_RECORDS, system, car)) : 0;
    }
    uint64_t count = 0;
    if (!mem::read(system + td::COUNT, count) || car >= count || car >= td::GAME_RECORDS)
        return 0;
    return uintptr_t(system + td::RECORDS + uint64_t(car) * td::RECORD);
}

// Whether the game's body found no record for `car` that the plan keeps in the extension.
bool past_capacity(uint64_t system, uint32_t car) { return extended(system) && car >= tdp::records_cap(); }

bool status_type(uint64_t pit, uint32_t car, uint32_t &type)
{
    uint64_t status = 0;
    return car < tdx::PIT_STATUS_CARS && mem::read(pit + tdx::PIT_STATUS + uint64_t(car) * tdx::PIT_STATUS_STRIDE, status) &&
           status && mem::read(status + tdx::STATUS_TYPE, type);
}

void check_summary()
{
    uint64_t n = check_runs.fetch_add(1) + 1;
    if ((n & (n - 1)) == 0 && (__builtin_ctzll(n) % 2) == 0)
        swofty::log("[damage] check: %llu AI pit states and %llu repair queues compared, %llu differ",
                    (unsigned long long)checked_states.load(), (unsigned long long)checked_queues.load(),
                    (unsigned long long)differing.load());
}

uintptr_t ai_entry(uintptr_t ai, uint8_t car)
{
    uintptr_t at = 0, end = 0;
    if (!mem::read(ai + tdx::AI_ENTRIES, at) || !mem::read(ai + tdx::AI_ENTRIES_END, end))
        return 0;
    for (uint32_t i = 0; at < end && i < MAX_ENTRIES; i++, at += tdx::AI_ENTRY) {
        uint8_t key = 0;
        if (!mem::read(at, key))
            return 0;
        if (key == car)
            return at;
    }
    return 0;
}

uint64_t pit_state(void *ai, void *msg)
{
    uint64_t r = orig_pit_state(ai, msg);
    bool check = checking();
    if (!check && !cap::applied(tdp::plan))
        return r;
    uintptr_t a = uintptr_t(ai), m = uintptr_t(msg);
    uint32_t kind = 0, type = 0;
    uint8_t car = 0;
    uint64_t pit = 0, system = 0;
    if (!mem::read(m + tdx::MESSAGE_KIND, kind) || !tdx::pit_state_kind(kind) || !mem::read(m + tdx::MESSAGE_CAR, car))
        return r;
    uintptr_t entry = ai_entry(a, car);
    if (!entry || !mem::read(a + tdx::AI_PIT, pit) || !pit || !mem::read(pit + tdx::PIT_RECORDS, system))
        return r;
    bool past = past_capacity(system, car);
    if (!past && !check)
        return r;
    if (!status_type(pit, car, type)) {
        if (past && car >= tdx::PIT_STATUS_CARS)
            if (auto line = port_past.note())
                swofty::log("[damage] terminal damage: vehicle %u's AI pit state has no pit status past the game's 27, so "
                            "its record does not reach the AI's front wing change (#%d)%s",
                            unsigned(car), line.n, line.tail);
        return r;
    }
    int32_t level = 0;
    uintptr_t record = record_of(system, car);
    if (record)
        mem::read(record + tdx::RECORD_WING, level);
    uint8_t want = tdx::wing_wanted(type, level) ? 1 : 0, got = 0;
    if (!mem::read(entry + tdx::AI_ENTRY_WING, got))
        return r;
    if (past) {
        if (got != want) {
            *reinterpret_cast<uint8_t *>(entry + tdx::AI_ENTRY_WING) = want;
            if (auto line = port_wings.note())
                swofty::log("[damage] terminal damage: vehicle %u's record is in the extension, so its AI pit state "
                            "takes front wing level %d: change %u (#%d)%s",
                            unsigned(car), int(level), unsigned(want), line.n, line.tail);
        }
        return r;
    }
    checked_states.fetch_add(1);
    if (got != want) {
        differing.fetch_add(1);
        if (auto line = check_differs.note())
            swofty::log("[damage] check: vehicle %u's AI pit state: the game's front wing change is %u, the core's %u "
                        "(type %u, level %d) (#%d)%s",
                        unsigned(car), unsigned(got), unsigned(want), type, int(level), line.n, line.tail);
    }
    check_summary();
    return r;
}

// The ids queued on a repair times entry, up to `max`.
uint32_t queued(uintptr_t entry, uint32_t *ids, uint32_t max)
{
    uintptr_t at = 0, end = 0;
    if (!mem::read(entry + tdx::ENTRY_ITEMS, at) || !mem::read(entry + tdx::ENTRY_ITEMS_END, end))
        return 0;
    uint32_t n = 0;
    for (; at < end && n < max; at += tdx::ENTRY_ITEM)
        if (!mem::read(at, ids[n++]))
            return n - 1;
    return n;
}

bool part_broken(uintptr_t part)
{
    uint64_t object = 0, states = 0, slot = 0;
    uint32_t index = 0;
    uint8_t broken = 0;
    return part && mem::read(part, object) && object && mem::read(object + tdx::PART_STATES, states) && states &&
           mem::read(part + tdx::PART_INDEX, index) && mem::read(states + tdx::STATE_SLOTS + uint64_t(index) * 8, slot) && slot &&
           mem::read(slot + tdx::STATE_BROKEN, broken) && broken;
}

// What the repair body reads for the entry's car. False when it returns at once: the car is past the VehicleSystem's
// count or has no car.
bool read_repair(uintptr_t entry, uint8_t car, tdx::Repair &in, uint64_t &records)
{
    uint64_t system = 0, vehicles = 0, count = 0, component = 0, object = 0, parts = 0, block = 0, pit = 0, tuning = 0;
    if (!mem::read(entry + tdx::ENTRY_SYSTEM, system) || !system || !mem::read(system + tdx::SYSTEM_VEHICLES, vehicles) ||
        !vehicles || !mem::read(vehicles + tdx::VEHICLES_COUNT, count) || car >= count ||
        !mem::read(vehicles + tdx::VEHICLES_TABLE + uint64_t(car) * 8, component) || !component ||
        !mem::read(component + tdx::COMPONENT_CAR, object) || !object)
        return false;
    if (mem::read(object + tdx::CAR_PARTS, parts) && parts)
        for (uint32_t k = 0; k < tdx::PARTS && !in.parts_broken; k++) {
            uint64_t part = 0;
            in.parts_broken = mem::read(parts + tdx::PARTS_FIRST + 8 * k, part) && part_broken(part);
        }
    in.block = mem::read(object + tdx::CAR_BLOCK, block) && block && mem::read(block + tdx::BLOCK_FLAGS, in.flags) &&
               mem::read(block + tdx::BLOCK_WING, in.block_wing);
    if (!mem::read(entry, tuning) || !tuning || !mem::read(tuning + tdx::TUNING_WING, in.tuning_wing) ||
        !mem::read(tuning + tdx::TUNING_FIRST, in.first) || !mem::read(tuning + tdx::TUNING_SECOND, in.second) ||
        !mem::read(tuning + tdx::TUNING_THIRD, in.third))
        return false;
    records = 0;
    if (mem::read(system + tdx::SYSTEM_PIT, pit) && pit)
        mem::read(pit + tdx::PIT_RECORDS, records);
    in.status = pit && status_type(pit, car, in.type);
    uintptr_t record = record_of(records, car);
    if (record) {
        mem::read(record + tdx::RECORD_WING, in.level);
        for (uint32_t k = 0; k < tdx::DAMAGE_VALUES; k++)
            mem::read(record + tdx::RECORD_DAMAGE + 4 * k, in.damage[k]);
    }
    return true;
}

void ids_text(const uint32_t *ids, uint32_t n, char *out, size_t size)
{
    size_t used = 0;
    out[0] = 0;
    for (uint32_t i = 0; i < n && used + 8 < size; i++)
        used += size_t(std::snprintf(out + used, size - used, "%s0x%x", i ? " " : "", ids[i]));
    if (!n)
        std::snprintf(out, size, "none");
}

void queue_repairs(void *e)
{
    bool check = checking();
    if (!check && !cap::applied(tdp::plan)) {
        orig_queue_repairs(e);
        return;
    }
    uintptr_t entry = uintptr_t(e);
    uint8_t car = 0xff;
    uint32_t before[MAX_ITEMS] = {}, after[MAX_ITEMS] = {};
    uint32_t had = mem::read(entry + tdx::ENTRY_CAR, car) ? queued(entry, before, MAX_ITEMS) : 0;
    orig_queue_repairs(e);
    tdx::Repair in;
    uint64_t records = 0;
    bool held = car != 0xff && read_repair(entry, car, in, records);
    bool past = records ? past_capacity(records, car) : false;
    if (!held) {
        uint64_t system = 0, pit = 0;
        if (!records && mem::read(entry + tdx::ENTRY_SYSTEM, system) && system && mem::read(system + tdx::SYSTEM_PIT, pit) && pit)
            mem::read(pit + tdx::PIT_RECORDS, records);
        if (car != 0xff && records && past_capacity(records, car))
            if (auto line = port_past.note())
                swofty::log("[damage] terminal damage: vehicle %u is past the VehicleSystem's cars, so the game queues no "
                            "damage repairs for it (#%d)%s",
                            unsigned(car), line.n, line.tail);
        return;
    }
    if (past) {
        tdx::Repairs add = tdx::record_repairs(in);
        for (uint32_t i = 0; i < add.n && add_repair; i++)
            reinterpret_cast<void (*)(void *, uint32_t)>(add_repair)(e, add.id[i]);
        if (add.n)
            if (auto line = port_repairs.note()) {
                char text[64];
                ids_text(add.id, add.n, text, sizeof text);
                swofty::log("[damage] terminal damage: vehicle %u's record is in the extension, so the core queues its "
                            "repairs %s (#%d)%s",
                            unsigned(car), text, line.n, line.tail);
            }
        return;
    }
    if (!check)
        return;
    uint32_t n = queued(entry, after, MAX_ITEMS);
    tdx::Repairs want = tdx::gained(tdx::repairs(in), before, had);
    bool same = n >= had && n - had == want.n;
    for (uint32_t i = 0; same && i < want.n; i++)
        same = after[had + i] == want.id[i];
    checked_queues.fetch_add(1);
    if (!same) {
        differing.fetch_add(1);
        if (auto line = check_differs.note()) {
            char game[64], core[64];
            ids_text(n >= had ? after + had : after, n >= had ? n - had : n, game, sizeof game);
            ids_text(want.id, want.n, core, sizeof core);
            swofty::log("[damage] check: vehicle %u's repairs: the game queued %s, the core %s (#%d)%s", unsigned(car), game,
                        core, line.n, line.tail);
        }
    }
    check_summary();
}

void armed()
{
    auto build = runtime::running_build();
    cars_known = runtime::build_proof::proven_on(live_car::CAR_TABLE, build) &&
                 runtime::build_proof::proven_on(runtime::car_layout::CAR_LIVE, build);
    if (cars_known && swofty::api) {
        swofty_core::capacity::VehicleTable t = swofty_core::capacity::live_vehicle_table();
        vehicle_table = t.table;
        vehicle_count = t.count;
    }
    cars_known = cars_known && vehicle_table && vehicle_count;
    if (!cars_known)
        swofty::log("[damage] terminal damage: the vehicle table or CarLive's is_ai is not proven or does not resolve on "
                    "this build, so no vehicle past the game's 27 records gets one");
}

guards::SiteGuard guard{
    guards::CoreSetId::terminal_damage,
    {
        .set = MIXIN,
        .name = "[damage] terminal damage records",
        .env = "SWOFTY_TERMINAL_DAMAGE_RECORDS",
        .needs = {SITE},
        .mixins = {{SITE, SWOFTY_MIXIN_SITE, 100, (void *)&record_append, nullptr}},
        .armed = "past the game's 27 records the game appends none, and the core keeps AI cars' records",
        .parts = {{
                      .set = MESSAGE_MIXIN,
                      .name = "[damage] terminal damage messages",
                      .needs = {MESSAGE},
                      .mixins = {{MESSAGE, SWOFTY_MIXIN_SITE, 100, (void *)&message_check, nullptr}},
                      .armed = "a vehicle past the game's 27 gets no terminally damaged message",
                  },
                  {
                      .set = PIT_STATE_MIXIN,
                      .name = "[damage] terminal damage AI pit port",
                      .needs = {PIT_STATE},
                      .mixins = {{PIT_STATE, SWOFTY_MIXIN_WRAP, 100, (void *)&pit_state, (void **)&orig_pit_state}},
                      .armed = "an AI car whose record is in the extension takes its front wing change "
                               "from it",
                  },
                  {
                      .set = REPAIRS_MIXIN,
                      .name = "[damage] terminal damage repair port",
                      .keeps = {{ADD_REPAIR, &add_repair}},
                      .needs = {QUEUE_REPAIRS, ADD_REPAIR},
                      .mixins = {{QUEUE_REPAIRS, SWOFTY_MIXIN_WRAP, 100, (void *)&queue_repairs, (void **)&orig_queue_repairs}},
                      .armed = "a car whose record is in the extension gets the repairs its record "
                               "calls for",
                  }},
        .on_armed = &armed,
    }};

}
