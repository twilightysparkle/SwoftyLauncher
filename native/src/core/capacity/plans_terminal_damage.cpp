#include "core/capacity/plans_terminal_damage.hpp"

#include "core/capacity/relocate.hpp"
#include "core/guards/cars/terminal_damage_logic.hpp"
#include "core/guards/guard.hpp"
#include "core/runtime/loader/hook_install.hpp"

#include <swofty/mixin.hpp>

#include <safetyhook.hpp>

#include <windows.h>

#include <atomic>
#include <charconv>
#include <cstdint>

// The terminal damage plan (lanes/COMMON.md item 11). The VehicleTerminalDamageSystem keeps one 0x70-byte record per
// vehicle at +0x50 and their count at +0xc20, room for 27 (guards/cars/terminal_damage_logic.hpp). The plan allocates
// it at its grown size (site_Car_TerminalDamage_SystemSize, mov edx, 0xfa0 in Game_GameConfig_AddAllSystems) and keeps
// the records of ids 27 to VEHICLES - 1 in an extension past the stock 0xfa0 bytes, with the full count in the
// extension's header. Its ready hook (site_Car_TerminalDamage_SystemReady, right after the allocation call) zeroes each
// new system's extension; the system has no singleton global, so the ready hook's owner lines are the census that it is
// first allocated after the plan applied.
//
// Car_TyreDamageMonitor_Update rebuilds the records: it zeroes the game's count on entry and appends one record per
// vehicle id. The plan's finish hooks its entry to start the extension over with it (records zeroed, total 0), and the
// terminal damage records guard (guards/cars/terminal_damage.cpp) keeps the total at each append and appends past the
// 27th into the extension. Car_TerminalDamage_UpdateVehicle (the record index in dl) compares the index with the total
// (ext_count) and takes the record's offset from an imul the stub raises by the gap from record 27 on (ext_index); the
// record pointer and every record field it reads come from that product. The retire flow in Sess_InGameRace_Update
// reads a vehicle's record state the same way (count compare, then an imul by the stride) to put a car whose record
// says 4 on its watch list and to retire one whose record says 5, so cars past the 27th retire on terminal damage as
// the game's do, and the AI pit calls (Sess_RaceStrategy_UpdateVehicle, and Game_AiPitDecision_UpdateDroppedPlayerCar
// for a dropped online player's car) read its part states to pit a car with a part in state 3. The front wing readers
// (the pit stop's garage state, the tyre and wing change, the garage hold and the safety car's lap change) read its
// front wing level (+0x28), and the AI car job its state, wing level and +0x20, the same way. So do the pit stop's
// front jack and wing change and the out-or-critically-damaged check the safety car rejoin and unlap take; both stop at
// car 26 before the read (lane pit's pit status bound), so they reach the extension only under a lowered cap until that
// bound is raised. Nothing touches a system the ready hook did not zero (cap::ext::latest), and the plan is refused
// when the guard is turned off or its site does not resolve, since nothing would keep the total then.
//
// SWOFTY_CAP_TERMINAL_DAMAGE=0 turns it off; the guard then keeps the records past the 27th in the core, where the game
// does not read them.
//
// SWOFTY_TD_TEST_CAP=n (tests only, 1 to 27) lowers the stock table's capacity to n, so a field of 27 or fewer cars
// runs records n and up through the extension, its stubs and the writer hook. A value outside 1 to 27 refuses the plan.
// It stays test-only: the readers of records n to 26 are neither rows nor ports, so for them those cars have no record.

namespace swofty_core::capacity::terminal_damage {

namespace {

namespace cap = swofty_core::capacity;
namespace td = ::runtime::terminal_damage;

constexpr const char *WRITER = "Car_TyreDamageMonitor_Update";
constexpr const char *GUARD_SITE = "site_Car_TerminalDamage_RecordAppend";
constexpr const char *GUARD_ENV = "SWOFTY_TERMINAL_DAMAGE_RECORDS";
constexpr const char *TEST_CAP_ENV = "SWOFTY_TD_TEST_CAP";

constinit Extension EXTENSIONS[] = {{.name = "terminal damage records",
                                     .base = uint32_t(td::RECORDS),
                                     .stride = uint32_t(td::RECORD),
                                     .cap = td::GAME_RECORDS,
                                     .count = uint32_t(td::COUNT)}};

// The tables and rows are the output of re/tools/relocations.py emit re/db/relocations/terminal_damage.tsv --kb <KB exe>.
// Regenerate rather than edit.
constexpr cap::FnAt AT_142F164A7[] = {{cap::Build::kb, 0x17, "483999200c0000"},
                                      {cap::Build::steam_1_0_145, 0x17, "483999200c0000"},
                                      {cap::Build::ea, 0x17, "483999200c0000"},
                                      {cap::Build::ea_1_0_145, 0x17, "483999200c0000"}};
static_assert(cap::fn_table_ok(AT_142F164A7));
constexpr cap::FnAt AT_142F164B7[] = {{cap::Build::kb, 0x27, "4c6bf370"},
                                      {cap::Build::steam_1_0_145, 0x27, "4c6bf370"},
                                      {cap::Build::ea, 0x27, "4c6bf370"},
                                      {cap::Build::ea_1_0_145, 0x27, "4c6bf370"}};
static_assert(cap::fn_table_ok(AT_142F164B7));
constexpr cap::FnAt AT_142D62370[] = {{cap::Build::kb, 0x600, "4c3982200c0000"},
                                      {cap::Build::steam_1_0_145, 0x600, "4c3982200c0000"},
                                      {cap::Build::ea, 0x600, "4c3982200c0000"},
                                      {cap::Build::ea_1_0_145, 0x600, "4c3982200c0000"}};
static_assert(cap::fn_table_ok(AT_142D62370));
constexpr cap::FnAt AT_142D62379[] = {{cap::Build::kb, 0x609, "4d6bc070"},
                                      {cap::Build::steam_1_0_145, 0x609, "4d6bc070"},
                                      {cap::Build::ea, 0x609, "4d6bc070"},
                                      {cap::Build::ea_1_0_145, 0x609, "4d6bc070"}};
static_assert(cap::fn_table_ok(AT_142D62379));
constexpr cap::FnAt AT_142D62CA8[] = {{cap::Build::kb, 0xf38, "483998200c0000"},
                                      {cap::Build::steam_1_0_145, 0xf38, "483998200c0000"},
                                      {cap::Build::ea, 0xf38, "483998200c0000"},
                                      {cap::Build::ea_1_0_145, 0xf38, "483998200c0000"}};
static_assert(cap::fn_table_ok(AT_142D62CA8));
constexpr cap::FnAt AT_142D62CB1[] = {{cap::Build::kb, 0xf41, "486bcb70"},
                                      {cap::Build::steam_1_0_145, 0xf41, "486bcb70"},
                                      {cap::Build::ea, 0xf41, "486bcb70"},
                                      {cap::Build::ea_1_0_145, 0xf41, "486bcb70"}};
static_assert(cap::fn_table_ok(AT_142D62CB1));
constexpr cap::FnAt AT_14369E552[] = {{cap::Build::kb, 0x1842, "493990200c0000"},
                                      {cap::Build::steam_1_0_145, 0x1842, "493990200c0000"},
                                      {cap::Build::ea, 0x1842, "493990200c0000"},
                                      {cap::Build::ea_1_0_145, 0x1842, "493990200c0000"}};
static_assert(cap::fn_table_ok(AT_14369E552));
constexpr cap::FnAt AT_14369E55F[] = {{cap::Build::kb, 0x184f, "4c6bca70"},
                                      {cap::Build::steam_1_0_145, 0x184f, "4c6bca70"},
                                      {cap::Build::ea, 0x184f, "4c6bca70"},
                                      {cap::Build::ea_1_0_145, 0x184f, "4c6bca70"}};
static_assert(cap::fn_table_ok(AT_14369E55F));
constexpr cap::FnAt AT_143690BB1[] = {{cap::Build::kb, 0x6c1, "493990200c0000"},
                                      {cap::Build::steam_1_0_145, 0x6c1, "493990200c0000"},
                                      {cap::Build::ea, 0x6c1, "493990200c0000"},
                                      {cap::Build::ea_1_0_145, 0x6c1, "493990200c0000"}};
static_assert(cap::fn_table_ok(AT_143690BB1));
constexpr cap::FnAt AT_143690BBA[] = {{cap::Build::kb, 0x6ca, "486bd270"},
                                      {cap::Build::steam_1_0_145, 0x6ca, "486bd270"},
                                      {cap::Build::ea, 0x6ca, "486bd270"},
                                      {cap::Build::ea_1_0_145, 0x6ca, "486bd270"}};
static_assert(cap::fn_table_ok(AT_143690BBA));
constexpr cap::FnAt AT_1403BA38D[] = {{cap::Build::kb, 0x6d, "483999200c0000"},
                                      {cap::Build::steam_1_0_145, 0x6d, "483999200c0000"},
                                      {cap::Build::ea, 0x6d, "483999200c0000"},
                                      {cap::Build::ea_1_0_145, 0x6d, "483999200c0000"}};
static_assert(cap::fn_table_ok(AT_1403BA38D));
constexpr cap::FnAt AT_1403BA396[] = {{cap::Build::kb, 0x76, "486bd370"},
                                      {cap::Build::steam_1_0_145, 0x76, "486bd370"},
                                      {cap::Build::ea, 0x76, "486bd370"},
                                      {cap::Build::ea_1_0_145, 0x76, "486bd370"}};
static_assert(cap::fn_table_ok(AT_1403BA396));
constexpr cap::FnAt AT_1434BDEC9[] = {{cap::Build::kb, 0x169, "4939b0200c0000"},
                                      {cap::Build::steam_1_0_145, 0x169, "4939b0200c0000"},
                                      {cap::Build::ea, 0x169, "4939b0200c0000"},
                                      {cap::Build::ea_1_0_145, 0x169, "4939b0200c0000"}};
static_assert(cap::fn_table_ok(AT_1434BDEC9));
constexpr cap::FnAt AT_1434BDED2[] = {{cap::Build::kb, 0x172, "486bc670"},
                                      {cap::Build::steam_1_0_145, 0x172, "486bc670"},
                                      {cap::Build::ea, 0x172, "486bc670"},
                                      {cap::Build::ea_1_0_145, 0x172, "486bc670"}};
static_assert(cap::fn_table_ok(AT_1434BDED2));
constexpr cap::FnAt AT_1434B9FE2[] = {{cap::Build::kb, 0x1c02, "4d3988200c0000"},
                                      {cap::Build::steam_1_0_145, 0x1c02, "4d3988200c0000"},
                                      {cap::Build::ea, 0x1c02, "4d3988200c0000"},
                                      {cap::Build::ea_1_0_145, 0x1c02, "4d3988200c0000"}};
static_assert(cap::fn_table_ok(AT_1434B9FE2));
constexpr cap::FnAt AT_1434B9FEB[] = {{cap::Build::kb, 0x1c0b, "486b4c245070"},
                                      {cap::Build::steam_1_0_145, 0x1c0b, "486b4c245070"},
                                      {cap::Build::ea, 0x1c0b, "486b4c245070"},
                                      {cap::Build::ea_1_0_145, 0x1c0b, "486b4c245070"}};
static_assert(cap::fn_table_ok(AT_1434B9FEB));
constexpr cap::FnAt AT_142F2293D[] = {{cap::Build::kb, 0x57d, "493992200c0000"},
                                      {cap::Build::steam_1_0_145, 0x57d, "493992200c0000"},
                                      {cap::Build::ea, 0x57d, "493992200c0000"},
                                      {cap::Build::ea_1_0_145, 0x57d, "493992200c0000"}};
static_assert(cap::fn_table_ok(AT_142F2293D));
constexpr cap::FnAt AT_142F22946[] = {{cap::Build::kb, 0x586, "4c6bc270"},
                                      {cap::Build::steam_1_0_145, 0x586, "4c6bc270"},
                                      {cap::Build::ea, 0x586, "4c6bc270"},
                                      {cap::Build::ea_1_0_145, 0x586, "4c6bc270"}};
static_assert(cap::fn_table_ok(AT_142F22946));
constexpr cap::FnAt AT_14063EB0C[] = {{cap::Build::kb, 0x79c, "483981200c0000"},
                                      {cap::Build::steam_1_0_145, 0x79c, "483981200c0000"},
                                      {cap::Build::ea, 0x79c, "483981200c0000"},
                                      {cap::Build::ea_1_0_145, 0x79c, "483981200c0000"}};
static_assert(cap::fn_table_ok(AT_14063EB0C));
constexpr cap::FnAt AT_14063EB15[] = {{cap::Build::kb, 0x7a5, "4c6bc070"},
                                      {cap::Build::steam_1_0_145, 0x7a5, "4c6bc070"},
                                      {cap::Build::ea, 0x7a5, "4c6bc070"},
                                      {cap::Build::ea_1_0_145, 0x7a5, "4c6bc070"}};
static_assert(cap::fn_table_ok(AT_14063EB15));
constexpr cap::FnAt AT_14063EB25[] = {{cap::Build::kb, 0x7b5, "483981200c0000"},
                                      {cap::Build::steam_1_0_145, 0x7b5, "483981200c0000"},
                                      {cap::Build::ea, 0x7b5, "483981200c0000"},
                                      {cap::Build::ea_1_0_145, 0x7b5, "483981200c0000"}};
static_assert(cap::fn_table_ok(AT_14063EB25));
constexpr cap::FnAt AT_14063EB2E[] = {{cap::Build::kb, 0x7be, "486bd070"},
                                      {cap::Build::steam_1_0_145, 0x7be, "486bd070"},
                                      {cap::Build::ea, 0x7be, "486bd070"},
                                      {cap::Build::ea_1_0_145, 0x7be, "486bd070"}};
static_assert(cap::fn_table_ok(AT_14063EB2E));
constexpr cap::FnAt AT_14063EB3C[] = {{cap::Build::kb, 0x7cc, "483981200c0000"},
                                      {cap::Build::steam_1_0_145, 0x7cc, "483981200c0000"},
                                      {cap::Build::ea, 0x7cc, "483981200c0000"},
                                      {cap::Build::ea_1_0_145, 0x7cc, "483981200c0000"}};
static_assert(cap::fn_table_ok(AT_14063EB3C));
constexpr cap::FnAt AT_14063EB45[] = {{cap::Build::kb, 0x7d5, "486bc070"},
                                      {cap::Build::steam_1_0_145, 0x7d5, "486bc070"},
                                      {cap::Build::ea, 0x7d5, "486bc070"},
                                      {cap::Build::ea_1_0_145, 0x7d5, "486bc070"}};
static_assert(cap::fn_table_ok(AT_14063EB45));
constexpr cap::FnAt AT_1403BAC8A[] = {{cap::Build::kb, 0x27a, "493998200c0000"},
                                      {cap::Build::steam_1_0_145, 0x27a, "493998200c0000"},
                                      {cap::Build::ea, 0x27a, "493998200c0000"},
                                      {cap::Build::ea_1_0_145, 0x27a, "493998200c0000"}};
static_assert(cap::fn_table_ok(AT_1403BAC8A));
constexpr cap::FnAt AT_1403BAC93[] = {{cap::Build::kb, 0x283, "486bc370"},
                                      {cap::Build::steam_1_0_145, 0x283, "486bc370"},
                                      {cap::Build::ea, 0x283, "486bc370"},
                                      {cap::Build::ea_1_0_145, 0x283, "486bc370"}};
static_assert(cap::fn_table_ok(AT_1403BAC93));
constexpr cap::FnAt AT_142F2936F[] = {{cap::Build::kb, 0x5f, "4d3981200c0000"},
                                      {cap::Build::steam_1_0_145, 0x5f, "4d3981200c0000"},
                                      {cap::Build::ea, 0x5f, "4d3981200c0000"},
                                      {cap::Build::ea_1_0_145, 0x5f, "4d3981200c0000"}};
static_assert(cap::fn_table_ok(AT_142F2936F));
constexpr cap::FnAt AT_142F29378[] = {{cap::Build::kb, 0x68, "496bc070"},
                                      {cap::Build::steam_1_0_145, 0x68, "496bc070"},
                                      {cap::Build::ea, 0x68, "496bc070"},
                                      {cap::Build::ea_1_0_145, 0x68, "496bc070"}};
static_assert(cap::fn_table_ok(AT_142F29378));

constexpr Accessor ACCESSORS[] = {
    {"site_Car_TerminalDamage_SystemSize", cap::Field::imm, 0xfa0},
    {.site = "Car_TerminalDamage_UpdateVehicle+0x17",
     .field = cap::Field::ext_count,
     .old_value = 0xc20,
     .fn = {"Car_TerminalDamage_UpdateVehicle", AT_142F164A7}},
    {.site = "Car_TerminalDamage_UpdateVehicle+0x27",
     .field = cap::Field::ext_index,
     .old_value = 0x70,
     .fn = {"Car_TerminalDamage_UpdateVehicle", AT_142F164B7}},
    {.site = "Sess_InGameRace_Update+0x600",
     .field = cap::Field::ext_count,
     .old_value = 0xc20,
     .fn = {"Sess_InGameRace_Update", AT_142D62370}},
    {.site = "Sess_InGameRace_Update+0x609",
     .field = cap::Field::ext_index,
     .old_value = 0x70,
     .fn = {"Sess_InGameRace_Update", AT_142D62379}},
    {.site = "Sess_InGameRace_Update+0xf38",
     .field = cap::Field::ext_count,
     .old_value = 0xc20,
     .fn = {"Sess_InGameRace_Update", AT_142D62CA8}},
    {.site = "Sess_InGameRace_Update+0xf41",
     .field = cap::Field::ext_index,
     .old_value = 0x70,
     .fn = {"Sess_InGameRace_Update", AT_142D62CB1}},
    {.site = "Sess_RaceStrategy_UpdateVehicle+0x1842",
     .field = cap::Field::ext_count,
     .old_value = 0xc20,
     .fn = {"Sess_RaceStrategy_UpdateVehicle", AT_14369E552}},
    {.site = "Sess_RaceStrategy_UpdateVehicle+0x184f",
     .field = cap::Field::ext_index,
     .old_value = 0x70,
     .fn = {"Sess_RaceStrategy_UpdateVehicle", AT_14369E55F}},
    {.site = "Game_AiPitDecision_UpdateDroppedPlayerCar+0x6c1",
     .field = cap::Field::ext_count,
     .old_value = 0xc20,
     .fn = {"Game_AiPitDecision_UpdateDroppedPlayerCar", AT_143690BB1}},
    {.site = "Game_AiPitDecision_UpdateDroppedPlayerCar+0x6ca",
     .field = cap::Field::ext_index,
     .old_value = 0x70,
     .fn = {"Game_AiPitDecision_UpdateDroppedPlayerCar", AT_143690BBA}},
    {.site = "Game_PitStopLogic_StateInGarage+0x6d",
     .field = cap::Field::ext_count,
     .old_value = 0xc20,
     .fn = {"Game_PitStopLogic_StateInGarage", AT_1403BA38D}},
    {.site = "Game_PitStopLogic_StateInGarage+0x76",
     .field = cap::Field::ext_index,
     .old_value = 0x70,
     .fn = {"Game_PitStopLogic_StateInGarage", AT_1403BA396}},
    {.site = "Car_Tyre_ChangeToNextCompound+0x169",
     .field = cap::Field::ext_count,
     .old_value = 0xc20,
     .fn = {"Car_Tyre_ChangeToNextCompound", AT_1434BDEC9}},
    {.site = "Car_Tyre_ChangeToNextCompound+0x172",
     .field = cap::Field::ext_index,
     .old_value = 0x70,
     .fn = {"Car_Tyre_ChangeToNextCompound", AT_1434BDED2}},
    {.site = "Game_PitLane_HoldInGarage+0x1c02",
     .field = cap::Field::ext_count,
     .old_value = 0xc20,
     .fn = {"Game_PitLane_HoldInGarage", AT_1434B9FE2}},
    {.site = "Game_PitLane_HoldInGarage+0x1c0b",
     .field = cap::Field::ext_index,
     .old_value = 0x70,
     .fn = {"Game_PitLane_HoldInGarage", AT_1434B9FEB}},
    {.site = "Sess_SafetyCar_OnLapChanged+0x57d",
     .field = cap::Field::ext_count,
     .old_value = 0xc20,
     .fn = {"Sess_SafetyCar_OnLapChanged", AT_142F2293D}},
    {.site = "Sess_SafetyCar_OnLapChanged+0x586",
     .field = cap::Field::ext_index,
     .old_value = 0x70,
     .fn = {"Sess_SafetyCar_OnLapChanged", AT_142F22946}},
    {.site = "Ai_Job_UpdateCarsParallel+0x79c",
     .field = cap::Field::ext_count,
     .old_value = 0xc20,
     .fn = {"Ai_Job_UpdateCarsParallel", AT_14063EB0C}},
    {.site = "Ai_Job_UpdateCarsParallel+0x7a5",
     .field = cap::Field::ext_index,
     .old_value = 0x70,
     .fn = {"Ai_Job_UpdateCarsParallel", AT_14063EB15}},
    {.site = "Ai_Job_UpdateCarsParallel+0x7b5",
     .field = cap::Field::ext_count,
     .old_value = 0xc20,
     .fn = {"Ai_Job_UpdateCarsParallel", AT_14063EB25}},
    {.site = "Ai_Job_UpdateCarsParallel+0x7be",
     .field = cap::Field::ext_index,
     .old_value = 0x70,
     .fn = {"Ai_Job_UpdateCarsParallel", AT_14063EB2E}},
    {.site = "Ai_Job_UpdateCarsParallel+0x7cc",
     .field = cap::Field::ext_count,
     .old_value = 0xc20,
     .fn = {"Ai_Job_UpdateCarsParallel", AT_14063EB3C}},
    {.site = "Ai_Job_UpdateCarsParallel+0x7d5",
     .field = cap::Field::ext_index,
     .old_value = 0x70,
     .fn = {"Ai_Job_UpdateCarsParallel", AT_14063EB45}},
    {.site = "Game_PitStopAction_FrontJackAndWingChange+0x27a",
     .field = cap::Field::ext_count,
     .old_value = 0xc20,
     .fn = {"Game_PitStopAction_FrontJackAndWingChange", AT_1403BAC8A}},
    {.site = "Game_PitStopAction_FrontJackAndWingChange+0x283",
     .field = cap::Field::ext_index,
     .old_value = 0x70,
     .fn = {"Game_PitStopAction_FrontJackAndWingChange", AT_1403BAC93}},
    {.site = "Sess_Race_IsVehicleOutOrCriticallyDamaged+0x5f",
     .field = cap::Field::ext_count,
     .old_value = 0xc20,
     .fn = {"Sess_Race_IsVehicleOutOrCriticallyDamaged", AT_142F2936F}},
    {.site = "Sess_Race_IsVehicleOutOrCriticallyDamaged+0x68",
     .field = cap::Field::ext_index,
     .old_value = 0x70,
     .fn = {"Sess_Race_IsVehicleOutOrCriticallyDamaged", AT_142F29378}},
};
static_assert(td::SYSTEM_SIZE == 0xfa0 && td::COUNT == 0xc20 && td::RECORD == 0x70);

constinit safetyhook::MidHook *reset_hook = nullptr;
constinit std::atomic<bool> unseen_logged = false;

void on_rebuild(safetyhook::Context &c)
{
    uint64_t system = c.rcx;
    if (!system)
        return;
    if (system != ext::latest(plan)) {
        if (!unseen_logged.exchange(true))
            swofty::log("[cap] terminal damage: the records of system 0x%llx are rebuilt, and the plan's ready hook did not "
                        "allocate it, so its extension is left alone",
                        (unsigned long long)system);
        return;
    }
    ext::clear(plan, EXT_RECORDS, system);
    ext::set_total(plan, EXT_RECORDS, system, 0);
}

bool test_cap()
{
    char value[16] = {};
    DWORD n = GetEnvironmentVariableA(TEST_CAP_ENV, value, sizeof value);
    if (!n)
        return true;
    bool fits = n < sizeof value;
    uint32_t held = 0;
    auto [end, error] = std::from_chars(value, fits ? value + n : value, held);
    if (!fits || error != std::errc{} || end != value + n || held < 1 || held > td::GAME_RECORDS) {
        swofty::log("[cap] terminal damage: TEST ONLY: %s=%s is refused, as it takes a record capacity from 1 to %u",
                    TEST_CAP_ENV, fits ? value : "(too long)", td::GAME_RECORDS);
        return false;
    }
    EXTENSIONS[EXT_RECORDS].cap = held;
    EXTENSIONS[EXT_RECORDS].note = "TEST ONLY, SWOFTY_TD_TEST_CAP";
    swofty::log("[cap] terminal damage: TEST ONLY: %s=%u puts the records from index %u on in the extension, where the "
                "game holds %u; never set it outside a test",
                TEST_CAP_ENV, held, held, td::GAME_RECORDS);
    return true;
}

bool keep_total(uint64_t, uint64_t)
{
    char value[16] = {};
    if (guards::env_off(GUARD_ENV, value)) {
        swofty::log("[cap] terminal damage: %s=%s turns off the records guard that keeps the extension's total", GUARD_ENV,
                    value);
        return false;
    }
    if (!swofty::api->resolve(GUARD_SITE)) {
        swofty::log("[cap] terminal damage: %s does not resolve, so no guard keeps the extension's total", GUARD_SITE);
        return false;
    }
    uint64_t at = swofty::api->resolve(WRITER);
    if (!at) {
        swofty::log("[cap] terminal damage: %s does not resolve", WRITER);
        return false;
    }
    auto *h = new safetyhook::MidHook;
    ::runtime::loader::Installed r = ::runtime::loader::install(*h, uintptr_t(at), WRITER, on_rebuild);
    if (!r) {
        swofty::log("[cap] terminal damage: %s", r.why.c_str());
        delete h;
        return false;
    }
    if (!cap::claim_hook(plan, WRITER, at, h->original_bytes().size())) {
        // The hook was live from its install, so a thread may be in its trampoline: it stays allocated, disabled.
        (void)h->disable();
        return false;
    }
    reset_hook = h;
    return true;
}

}

constinit const Plan plan{
    .name = "terminal damage",
    .env = "SWOFTY_CAP_TERMINAL_DAMAGE",
    .owner = Owner::heap("site_Car_TerminalDamage_SystemSize", uint32_t(td::SYSTEM_SIZE)),
    .moves = {},
    .accessors = ACCESSORS,
    .finish = keep_total,
    .extensions = EXTENSIONS,
    .ready = "site_Car_TerminalDamage_SystemReady",
    .prepare = test_cap,
};

uint32_t records_cap() { return EXTENSIONS[EXT_RECORDS].cap; }

}
