// Host-native unit test for the VehicleSystem plan (native/src/core/capacity/plans_vehicle_system.cpp): the view its
// input port hands the ControllerSystem's per-car body (vehicle_system_logic.hpp), the game's count its list hooks keep,
// and the layout and rows of the plan as plans_vehicle_system.inc generates them. Built and run by
// native/test/run_tests.sh vehicle_system.
//
// The numbers are the KB build's: the VehicleSystem is 0x290 bytes (mov edx, 0x290 at 0x1407e82b4), with 26 vehicle
// pointers at +0xb0 and their count at +0x180, which the body compares with the car id as a qword
// (cmp qword ptr [rcx+0x180], rdi at 0x1519cf9db).

#include "core/capacity/relocate_logic.hpp"
#include "core/capacity/vehicle_system_logic.hpp"

#include <cstdint>
#include <cstdio>
#include <span>

namespace cap = swofty_core::capacity;
namespace vs = swofty_core::capacity::vehicle_system;

namespace rows {
#include "core/capacity/plans_vehicle_system.inc"
}

static int failed = 0;

static void expect(bool ok, const char *what)
{
    std::printf("%s: %s\n", ok ? "ok  " : "FAIL", what);
    if (!ok)
        failed++;
}

constexpr uint64_t CAR = 0x7ff6'1234'5670;

constexpr cap::Extension VEHICLES_EXT[] = {vs::EXTENSION};

constexpr cap::Plan PLAN{
    .name = "vehicle system",
    .env = "SWOFTY_TEST",
    .owner = cap::Owner::heap("site_Game_VehicleSystem_AllocSize", vs::SYSTEM_SIZE, 0, "g_Game_VehicleSystem"),
    .moves = {},
    .accessors = rows::ACCESSORS,
    .extensions = VEHICLES_EXT,
    .ready = "site_Game_VehicleSystem_Allocated",
};

static void counts()
{
    expect(vs::game_count(0) == 0 && vs::game_count(20) == 20, "the game's count is the total up to 26");
    expect(vs::game_count(26) == 26 && vs::game_count(27) == 26 && vs::game_count(64) == 26,
           "the game's count stops at its 26 slots");
}

static void views()
{
    vs::View v;
    expect(vs::fill_view(v, 30, 40, CAR), "car 30 of 40 fits the view");
    expect(v.words[vs::COUNT / 8] == 31, "the view's count is the car's id plus one");
    expect(vs::view_slot(v, 30) == CAR, "the body takes car 30's slot from the view");
    expect(vs::view_slot(v, 29) == 0, "no other car's slot is in the view");

    expect(vs::fill_view(v, 26, 40, CAR), "car 26 of 40 fits the view");
    expect(v.words[vs::COUNT / 8] == CAR, "car 26's slot is the count, as slot 26 lies on it");
    expect(vs::view_slot(v, 26) == CAR, "the body passes the count check of car 26 and takes its slot");

    expect(vs::fill_view(v, 26, 40, 0) && vs::view_slot(v, 26) == 0, "an empty slot 26 skips the car");
    expect(vs::fill_view(v, 33, 33, CAR) && vs::view_slot(v, 33) == 0, "a car at the total is skipped");
    expect(vs::fill_view(v, 40, 30, CAR) && v.words[vs::COUNT / 8] == 0, "a car past the total leaves the count at 0");
    expect(vs::fill_view(v, 45, 50, 0) && vs::view_slot(v, 45) == 0, "a car with an empty slot is skipped");

    expect(vs::fill_view(v, 5, 20, CAR) && v.words[vs::COUNT / 8] == 6 && vs::view_slot(v, 5) == CAR,
           "a stock car (the check mode) gets its count and slot");
    expect(vs::fill_view(v, cap::VEHICLES - 1, cap::VEHICLES, CAR) && vs::view_slot(v, cap::VEHICLES - 1) == CAR,
           "the last vehicle id fits the view");
    expect(!vs::fill_view(v, cap::VEHICLES, cap::VEHICLES, CAR), "an id past the vehicles is refused");

    vs::Controller c;
    expect(sizeof c > vs::CONTROLLER_VEHICLES && sizeof c > vs::CONTROLLER_ENTITIES_END,
           "the stand-in ControllerSystem holds every field the body reads");
}

static void layout()
{
    cap::Layout l = cap::layout(PLAN);
    expect(l.ok, "the plan lays out");
    expect(l.ext[0].header == 0x290 && l.ext[0].start == 0x2a0, "the header follows the owner, the slots follow it");
    expect(l.ext[0].gap == 0x120, "the slots' gap from the stock end at +0x180 is 0x120");
    expect(l.ext[0].end == 0x2a0 + (cap::VEHICLES - vs::GAME_SLOTS) * vs::SLOT, "the extension holds ids 26 to 63");
    expect(l.ext[0].tag != 0 && l.ext[0].tag >= l.ext[0].end && l.size >= l.ext[0].tag + 8,
           "the walks' step tag lies past the slots, inside the grown owner");
}

static void accessors()
{
    size_t imm = 0, counted = 0, scaled = 0, stepped = 0, other = 0;
    for (const cap::Accessor &a : rows::ACCESSORS) {
        if (a.field == cap::Field::imm && a.old_value == vs::SYSTEM_SIZE)
            imm++;
        else if (a.field == cap::Field::ext_count && a.old_value == vs::COUNT)
            counted++;
        else if (a.field == cap::Field::ext_scaled && a.old_value == vs::TABLE)
            scaled++;
        else if (a.field == cap::Field::ext_step && a.old_value == vs::SLOT)
            stepped++;
        else
            other++;
    }
    expect(imm == 1, "one row grows the owner");
    expect(counted == 20 && scaled == 19 && stepped == 2, "20 count rows, 19 slot rows and 2 walk steps");
    expect(other == 0, "every row reads the count, the table or a step of it");
}

int main()
{
    counts();
    views();
    layout();
    accessors();
    if (failed) {
        std::printf("vehicle_system_test: %d failure(s)\n", failed);
        return 1;
    }
    std::printf("vehicle_system_test: ok\n");
    return 0;
}
