#pragma once
#include <array>
#include <cstdint>
#include <map>
#include <mutex>
#include <optional>
#include <string>
#include <string_view>
#include <vector>

#include "platform.hpp"

// The race capabilities' own logic, apart from the hooks: who drives which car, the time-scale filter for modal
// screens, the command table, the game's silent pit-release refusals and the race.read frame. Offsets from the RE
// lane (sites.md, race.read and race.control), pinned for this build by the rows race.car_array_guard and
// race.read.car_count_guard.
namespace f1m {

namespace sim {
// URaceSimManager.
inline constexpr uintptr_t SESSION = 0x1b0, FLAGS = 0x24c, DRIVER_COMMANDS = 0x770, CARS = 0x95bc00, PLAYER_TEAM = 0x99aca8,
                           SECOND = 0x99af1c, SESSION_TYPE = 0xa045c0;
inline constexpr uintptr_t COMMAND_STRIDE = 0x50, CAR_STRIDE = 0x10d8;
// The session's car count byte, at [sim + SESSION] + COUNT.
inline constexpr uintptr_t COUNT = 0x5d60c;
// The session's release-block flag, in FLAGS.
inline constexpr uint32_t RELEASE_BLOCKED = 0x100;
// RaceSimCar.
inline constexpr uintptr_t CAR_INDEX = 0x710, CAR_RELEASE_HOLD = 0x7f5, CAR_TEAM = 0x804, CAR_CONTROLLER = 0x806;
// Cars a session can have, as far as the core reads.
inline constexpr unsigned MAX_CARS = 32;
// The race command handlers' `this`: the sim at +0x40.
inline constexpr uintptr_t HANDLER_SIM = 0x40;
// The driver-command bytes the frame reports: name, offset in the car's 0x50-byte block.
struct DriverByte {
    const char *name;
    uintptr_t offset;
};
inline constexpr std::array<DriverByte, 9> DRIVER_BYTES = {{{"lift_coast", 0x1},
                                                            {"pace", 0x3},
                                                            {"ers", 0x5},
                                                            {"attack", 0x7},
                                                            {"defend", 0x9},
                                                            {"clear_air", 0xb},
                                                            {"kerbs", 0xd},
                                                            {"ers_overtake", 0xf},
                                                            {"team_mate_past", 0x19}}};
} // namespace sim

enum class Controller { player, ai, remote };
const char *controller_name(Controller c);

// What the game's own ControllerForCar answers for this choice: 1/2 for a player-team driver (the game's AI never
// decides for the car), 3/4 for an AI one, by the car's seat in its team.
uint8_t controller_value(Controller c, uint8_t car);

// { "<car index>": "player" | "ai" | "remote" } (or the same as an array of [car, mode] pairs is not accepted).
std::optional<std::map<uint8_t, Controller>> parse_controllers(std::string_view json, std::string *why);
// [layer, ...], each 0..255.
std::optional<std::vector<uint8_t>> parse_layers(std::string_view json, std::string *why);

// Modal screens' pause layers that no longer pause the sim: the game pushes scale 0 for a screen's layer when it opens
// and clears the layer when it closes; a listed layer's push is skipped, and so is its clear.
class TimeScaleFilter {
public:
    void set(const std::vector<uint8_t> &layers);
    std::vector<uint8_t> layers() const;
    // Whether the game's SetLayerTimeScale(layer, on, scale) goes through.
    bool push(uint8_t layer, bool on, float scale);
    // Whether the game's ClearLayerTimeScale(layer) goes through.
    bool pop(uint8_t layer);

private:
    mutable std::mutex m_;
    std::array<bool, 256> listed_{}, skipped_{};
};

enum class CommandArgs {
    // (car, value): the handler's r8b; `value` is required.
    car_value,
    // (car, value) where value is a switch: 1 when args leave it out.
    car_toggle,
    // Takes more than a byte, or is registered elsewhere: not mapped yet.
    unmapped,
};

struct Command {
    const char *name;
    // The handler's row, the row the command waits on when unmapped, and the sim method to call when no handler
    // `this` is captured yet (nullptr: none).
    const char *row;
    CommandArgs args;
    const char *sim_row;
    // The value the handler itself passes to the sim method instead of the caller's (retire passes 1).
    int fixed = -1;
};

const std::vector<Command> &commands();
const Command *command(std::string_view name);
// The value of a command's args: {"value": n}, a bare number, or nothing for a switch.
std::optional<uint8_t> command_value(const Command &c, std::string_view args, std::string *why);

// The reason the game's own pit-release handler would do nothing, or nullopt when it would release.
std::optional<std::string> pit_release_refusal(uint32_t sim_flags, uint8_t car_hold);

// The sim's car count, 0 when it does not read or is out of range.
unsigned car_count(Platform &p, uintptr_t sim);
uintptr_t car_block(uintptr_t sim, unsigned car);

// One race.read frame of the sim: the session-level fields and each car's index, team, controller and driver-command
// bytes; every other field is unavailable: race.read.fields. `applied` names the cars the core gave a controller.
std::string frame_json(Platform &p, uintptr_t sim, const std::map<uint8_t, Controller> &applied);

} // namespace f1m
