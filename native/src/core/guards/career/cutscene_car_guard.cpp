#include "core/guards/career/cutscene_car_logic.hpp"
#include "core/guards/guard.hpp"
#include "core/runtime/runtime.hpp"

#include <windows.h>

#include <swofty/mem.hpp>
#include <swofty/mixin.hpp>

#include <cstdint>

// Cutscene car guard (re/bindings/game/site_Game_CutScene_*.json).
//
// A cutscene spawns each driver with the car its actor names (actor +0x1b2, a vehicle handle).
// Game_CutSceneScript_SpawnDynamicDriverActor looks the car up and passes the result on unchecked, and
// Game_CutSceneScript_ApplyDriverPartOptions reads the car's handle from it: a car the entrants system does not hold is
// a null pointer there and the game dies reading 0 at F1_25.exe+0x24256e. A 2-Player Career whose save names cars by
// another install's stat ids gets there as its weekend loads.
//
// At site_Game_CutScene_SpawnDriverVehicle the guard notes the handle of a car that was not found. At
// site_Game_CutScene_PartOptions_VehicleRead it goes on at the function's own return for a null car, so the driver's
// model keeps the parts it was spawned with and the rest of the scene runs. It does not bring the car back: a session
// whose entrants name cars that are not loaded still fails as it starts.
//
// Both functions have a second caller: a car missing on such a path is skipped too, but the line may name the car noted
// before it, or none.
//
// The heal of a missing My Team car (myteam_vehicle_heal.cpp) runs earlier, so this only sees the cars it cannot heal.
//
// SWOFTY_CUTSCENE_CAR_GUARD=0 turns it off.

namespace {

namespace guards = swofty_core::guards;
namespace cc = runtime::cutscene_car;

constexpr const char *MIXIN = "swofty_core.dll (cutscene car guard)";
constexpr const char *SPAWN = "site_Game_CutScene_SpawnDriverVehicle";
constexpr const char *READ = "site_Game_CutScene_PartOptions_VehicleRead";
constexpr const char *RETURN = "site_Game_CutScene_PartOptions_Return";

uintptr_t part_options_return = 0;
guards::LogFirst<cc::LOG_FIRST> skipped{"skips"};
thread_local cc::Lost lost;

void spawn_vehicle(SwoftyContext *c)
{
    lost =
        cc::note(c->rax, c->rsi, [](uint64_t at, uint32_t &out) { return swofty::mem::read(static_cast<uintptr_t>(at), out); });
}

void vehicle_read(SwoftyContext *c)
{
    if (!cc::missing(c->rax))
        return;
    c->rip = part_options_return;
    cc::Lost of = lost;
    lost = {};
    auto line = skipped.note();
    if (!line)
        return;
    char car[96];
    swofty::log("[cutscene] %s is not loaded; its driver keeps the parts it was spawned with%s",
                cc::describe(of, car, sizeof car), line.tail);
}

guards::SiteGuard guard{guards::CoreSetId::cutscene_car,
                        {
                            .set = MIXIN,
                            .name = "[cutscene] car guard",
                            .env = "SWOFTY_CUTSCENE_CAR_GUARD",
                            .keeps = {{RETURN, &part_options_return}},
                            .needs = {SPAWN, READ, RETURN},
                            .mixins = {{SPAWN, SWOFTY_MIXIN_SITE, 100, (void *)&spawn_vehicle, nullptr},
                                       {READ, SWOFTY_MIXIN_SITE, 100, (void *)&vehicle_read, nullptr}},
                            .armed = "a scene driver whose car is not loaded skips its part options instead of faulting",
                        }};

}
