#pragma once
#include <array>
#include <cstdint>
#include <functional>
#include <map>
#include <mutex>
#include <optional>
#include <string>
#include <string_view>
#include <vector>

#include "car_setup.hpp"
#include "platform.hpp"

// The race capabilities' own logic, apart from the hooks: who drives which car, the time-scale filter for modal
// screens, the command table, the game's silent pit-release refusals and the race.read frame. Offsets from the RE
// lane (sites.md, race.read and race.control), pinned for this build by the rows race.car_array_guard and
// race.read.car_count_guard.
namespace f1m {

namespace sim {
// URaceSimManager.
inline constexpr uintptr_t OBJECT_SIZE = 0xa132e0;
inline constexpr uintptr_t SESSION = 0x1b0, FLAGS = 0x24c, DRIVER_COMMANDS = 0x770, CARS = 0x95bc00, PLAYER_TEAM = 0x99aca8,
                           STEP_TASK = 0x140, STEP_TASK_RUNNING = 0x10, SECOND = 0x99af1c, SESSION_TYPE = 0xa045c0;
// The sim clock in seconds (float), which CarActor_UpdateCarData and the pit-request handler read.
inline constexpr uintptr_t CLOCK = 0x99af24;
inline constexpr uintptr_t COMMAND_STRIDE = 0x50, CAR_STRIDE = 0x10d8;
// The session's car count byte, at [sim + SESSION] + COUNT.
inline constexpr uintptr_t COUNT = 0x5d60c;
// The session's teams, from [sim + SESSION]: how many (byte), the player's career team, and one record per grid slot
// (a car's CAR_TEAM) whose career TeamID the game passes to its own part queries (rva 0x2282590) and compares with the
// player's (0x228213e). Career ids are int64; the created team has its own.
inline constexpr uintptr_t TEAM_COUNT = 0x5d60d, PLAYER_TEAM_ID = 0x5d540, TEAMS = 0x40, TEAM_STRIDE = 0xb0;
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
inline constexpr std::array<DriverByte, 14> DRIVER_BYTES = {{{"lift_coast", 0x1},
                                                             {"pace", 0x3},
                                                             {"ers", 0x5},
                                                             {"attack", 0x7},
                                                             {"defend", 0x9},
                                                             {"clear_air", 0xb},
                                                             {"kerbs", 0xd},
                                                             {"ers_overtake", 0xf},
                                                             {"team_mate_past", 0x19},
                                                             {"retire", 0x11},
                                                             {"pit_on_sc", 0x13},
                                                             {"delay_pit", 0x15},
                                                             {"delay_pit_if_infront", 0x17},
                                                             {"pit_called", 0x49}}};
} // namespace sim

// FCarData (/Script/RaceSim.CarData) at ACarActor + CAR_DATA, refreshed from the sim every frame; the actors are at
// URaceSimManager + CAR_ACTORS, one per sim car id (both offsets are in the row race.read.car_actor_array's pattern).
namespace cardata {
inline constexpr uintptr_t CAR_ACTORS = 0x99abf0, ACTOR_SIM_ID = 0x480, CAR_DATA = 0x490, SIZE = 0x3c0;
inline constexpr unsigned MAX_ACTORS = 22;
inline constexpr uintptr_t ORIENTATION = 0x0, POSITION = 0x38, FUEL = 0x50, SPEED_KPH = 0x60, VELOCITY_KPH = 0x68,
                           RACE_POS = 0x98, LAP_COUNT = 0x9c, BEST_LAP = 0xa8, GAP_TO_LEADER = 0xac, LAST_LAP = 0xb0,
                           CURRENT_LAP = 0xb4, SECTOR_TIMES = 0xb8, SECTOR_STRIDE = 0x8, SECTOR_STATE = 0x4, LAP_PROGRESS = 0xd0,
                           COMPLETE = 0xd4, LAPS_LAPPED = 0xd8, ERS_PERCENT = 0xdc, ERS_CHARGE = 0xe0, ERS_DEPLOY = 0xe4,
                           ERS_STATE = 0xe8, TYRE_TYPE = 0x108, TYRE_COMPOUND = 0x10a, TYRE_SET = 0x10b, TYRE_TEMPERATURE = 0x10c,
                           TYRE_WEAR = 0x10d, TYRE_LOWEST_WEAR = 0x10e, ENGINE_WEAR = 0x150, GEARBOX_WEAR = 0x151,
                           ERS_WEAR = 0x152, PENALTY_SECONDS = 0x174, GRID_PENALTY = 0x198, DAMAGE = 0x236, DISQUALIFIED = 0x237,
                           PIT_STATE = 0x3bd;
} // namespace cardata

enum class Controller { player, ai, remote };
const char *controller_name(Controller c);

// What the game's own ControllerForCar answers for this choice: 1/2 for a player-team driver (the game's AI never
// decides for the car), 3/4 for an AI one, by the car's seat in its team.
uint8_t controller_value(Controller c, uint8_t car);

// Who drives: by car, or by career team, which the core looks up in the session itself.
struct Controllers {
    std::map<uint8_t, Controller> cars;
    std::map<int64_t, Controller> teams;
};
// { "<car index>": "player" | "ai" | "remote" }, or { "teams": { "<career team id>": mode } }.
std::optional<Controllers> parse_controllers(std::string_view json, std::string *why);
// The career team of each car, by sim index, as the session's own table has it. Empty unless all of it holds together:
// every car's index and team slot, every team's id once, and the player's slot naming the player's team.
std::vector<int64_t> car_teams(Platform &p, uintptr_t sim);
// The game's PauseLayer ids (the second argument of its SimPauseChange event, GameTypes.js PauseLayer).
constexpr uint8_t PAUSE_NOTIFICATIONS = 3;
constexpr uint8_t PAUSE_EDIT_STRATEGY_UI = 7;
constexpr uint8_t PAUSE_PIT_OPTIONS_UI = 8;
constexpr uint8_t PAUSE_CAR1_MODAL = 17;
constexpr uint8_t PAUSE_CAR2_MODAL = 18;
constexpr uint8_t PAUSE_SCENARIO_EDIT = 19;

// The layers of a modal screen by name: pit_options, strategy, notifications, car_modals; empty for any other name.
std::vector<uint8_t> pause_layers_named(std::string_view name);
// [layer, ...], each a whole number 0..255 or a name from pause_layers_named.
std::optional<std::vector<uint8_t>> parse_layers(std::string_view json, std::string *why);

// Modal screens' pause layers that no longer pause the sim: the game pushes scale 0 for a screen's layer when it opens
// and clears the layer when it closes. A listed layer's pause is skipped. Clears are left to the game: a layer holds one
// scale, a clear takes it off whatever it is, and a clear of a layer that holds none does nothing. A push without `on`
// is the red flag's: it opens the pit options of one car after the other, and its pause keeps the second from opening
// over the first.
class TimeScaleFilter {
public:
    void set(const std::vector<uint8_t> &layers);
    std::vector<uint8_t> layers() const;
    // Whether the game's SetLayerTimeScale(layer, on, scale) goes through.
    bool push(uint8_t layer, bool on, float scale) const;

private:
    mutable std::mutex m_;
    std::array<bool, 256> listed_{};
};

enum class CommandArgs {
    // (car, value): the handler's r8b; `value` is required.
    car_value,
    // (car, value) where value is a switch: 1 when args leave it out.
    car_toggle,
    // (car): the handler reads only the car; args are ignored.
    car_only,
    // (car, PitLaneReason): PitStopCallInCar; {value?, reason?}, where value false takes the call back.
    call_in,
    // Session-wide, car null: {"value": rate}, the handler's float (SetPlaybackRate(this, rate)).
    session_rate,
    // Session-wide, car null: {"value": bool}, SimPauseChange(this, on, USER_PAUSE).
    session_pause,
    // (car, change_tyres, tyre, change_parts, serve_penalty): PitStopRequested; {tyre?, parts?, penalty?}.
    pit_stop,
    // (car, float fuel, int32 laps): FuelLoadChange; {fuel, laps?}.
    fuel_load,
    // (car, EPartType, toggled): QualifyingSetReplacePart; {part, replace?}.
    part_toggle,
    // (car, accept, ECommsDilemma): CommsResponse on the race's notifications manager; {accept, dilemma}.
    radio,
    // (car, CarSessionSetup*): UpdateCarSetup; {frontWingAngle?, rearWingAngle?, antiRollBarsStiffness?, camber?, toe?,
    // each 0..1, locked?, agree_break?} on the car's current session setup, read back after the call.
    setup,
    // (car, everything its set-up screen decides): car_setup::Values, given and read back by car_setup::apply.
    car_setup,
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
// The command that takes back a pit call or stop; it has no handler of its own to call.
inline constexpr std::string_view PIT_CANCEL = "pit_cancel";
const Command *command(std::string_view name);
// The value of a command's args: {"value": n}, a bare number, or nothing for a switch.
std::optional<uint8_t> command_value(const Command &c, std::string_view args, std::string *why);
// What a car's command passes to its handler after (this, car): `count` integers from `rest`, or with `fuel` set
// a float third (xmm2) and rest[0] fourth.
struct SetupArgs {
    // The five keys in the game's order (setup::KEYS); unset ones keep the car's current value.
    std::array<std::optional<float>, 5> values{};
    // The car's parc ferme is locked (the game's CarSetup.canEditFullCarSetup is false): only the front wing may change.
    bool locked = false;
    // The caller agrees to break parc ferme: the locked parts may change, and the car starts from the pit lane.
    bool agree_break = false;
};
struct CommandParams {
    std::array<uintptr_t, 4> rest{};
    unsigned count = 1;
    std::optional<float> fuel;
    std::optional<SetupArgs> setup;
    std::optional<car_setup::Values> car;
};
std::optional<CommandParams> command_params(const Command &c, std::string_view args, std::string *why);
// The car's session setup (RaceSimCarSetup's CarSessionSetup, 0x20 bytes). Its block sits in the weekend strategy object
// (the race handlers' this+0x38) at +0xb68 + (car >> 1) * 0x4280 + (car & 1) * 0x2120, +0x1d3c in (rva 0x225a0f0); the handler UpdateCarSetup copies
// its setup argument there and applies it to the sim car. Offsets from the game's ObjectDump (CarSessionSetup) and the
// handler's disassembly (scratch/mp/re/out/setup_dis*.txt).
namespace setup {
inline constexpr uintptr_t WEEKEND = 0x38, BLOCK = 0xb68, TEAM_STRIDE = 0x4280, CAR_STRIDE = 0x2120, IN_BLOCK = 0x1d3c;
inline constexpr size_t SIZE = 0x20;
inline constexpr uintptr_t FUEL = 0x0, TYRE_TYPE = 0x4, TYRE_ID = 0x5, TOE = 0x8, CAMBER = 0xc, ANTI_ROLL = 0x10,
                           FRONT_WING = 0x14, REAR_WING = 0x18, DRIVER = 0x1c;
// The UI's keys, in the order SetupArgs::values holds them. The game holds every value as its slider's place, 0..1:
// RaceSimManager's set-up (rva 0x2287a90) and the screen's formatters turn that into degrees (partsSetupMinMax).
struct Key {
    const char *name;
    uintptr_t offset;
};
inline constexpr std::array<Key, 5> KEYS = {{{"frontWingAngle", FRONT_WING},
                                             {"rearWingAngle", REAR_WING},
                                             {"antiRollBarsStiffness", ANTI_ROLL},
                                             {"camber", CAMBER},
                                             {"toe", TOE}}};
// Only the front wing may change while parc ferme is locked (index 0 in KEYS).
inline constexpr size_t FREE_WHILE_LOCKED = 0;
// The block of a car's setup, from the weekend strategy object.
uintptr_t block(uintptr_t weekend, unsigned car);
} // namespace setup
// The car's setup with the args applied, or refused: while locked, every part but the front wing is kept unless the caller
// agrees to break parc ferme.
std::optional<std::array<uint8_t, setup::SIZE>> apply_setup(const std::array<uint8_t, setup::SIZE> &current,
                                                            const SetupArgs &args, std::string *why);

// ECommsDilemma: PitOptions 1 .. CallIn 7 (0 is NONE).
inline constexpr uintptr_t MAX_DILEMMA = 7;
// The most fuel FuelLoadChange takes, in kg.
inline constexpr double MAX_FUEL_KG = 200;
// A playback rate: {"value": r} or a bare number, 0 < r <= MAX_PLAYBACK_RATE (the game's own buttons send 1 to 16).
inline constexpr double MAX_PLAYBACK_RATE = 64;
std::optional<float> command_rate(std::string_view args, std::string *why);
// The PauseLayer of the player's own pause button, the one pause the player can always end from the race screen.
inline constexpr uintptr_t USER_PAUSE = 2;
std::optional<bool> command_pause(std::string_view args, std::string *why);
// The sim's TMap<PauseLayer, {float scale, bool on}>, this far before the playback rate (Steam 1.11.0 and Epic 1.10.0:
// the rows race.time_scale_push and race.puppet.rate).
inline constexpr uintptr_t LAYERS_BEFORE_RATE = 0x50;
// How many layers the game's PauseLayer has, and the one a replay runs on.
inline constexpr uint8_t PAUSE_LAYERS = 20, PAUSE_REPLAY = 5;
// The scale a layer holds now, as the game looks it up; -1 when it holds none, nullopt when the map does not read as one.
std::optional<float> layer_scale(Platform &p, uintptr_t map, uint8_t layer, bool *on = nullptr);
// Whether it pauses the sim.
std::optional<bool> layer_pauses(Platform &p, uintptr_t map, uint8_t layer);
// The layers of the screens a player opens during a session.
inline constexpr std::array<uint8_t, 5> SCREEN_LAYERS{PAUSE_EDIT_STRATEGY_UI, PAUSE_PIT_OPTIONS_UI, PAUSE_CAR1_MODAL,
                                                      PAUSE_CAR2_MODAL, PAUSE_SCENARIO_EDIT};
// Whether a screen the player opened pauses the sim with it. The game's SimPauseChange sets `on` with its pause
// (0x142233548 in Steam 1.11.0), the red flag's own pause comes without.
bool screen_pauses(Platform &p, uintptr_t map, uint8_t layer);
// The car argument of a session-wide command (JSON null).
inline constexpr int32_t NO_CAR = -1;

// The weekend stage the game holds in RaceWeekendManager (+0xb4d is the inner step, EStageInnerStep): 2 is PreStageUI,
// the pre-session screen, whose Continue starts the session (ObjectDump: EStageInnerStep).
namespace stage {
inline constexpr uintptr_t INNER_STEP = 0xb4d;
inline constexpr uint8_t PRE_STAGE_UI = 2;
} // namespace stage

namespace incidents {
// The race control's incident responses (re, static: scratch/mp/re/out/refl_expect.json): the session's data asset,
// its URaceSimRaceControlDataAsset, whose Scaled and Full FRaceSimRaceControlIncidentResponse hold the
// IncidentResponseTable (a UDataTable) at +0. Its RowMap is a TMap<FName, uint8 *>: a TSparseArray of 24-byte
// elements (the row pointer at +8) with its allocation bits inline (4 words) or in a secondary allocation. Each row is
// an FRaceSimRaceControlIncidentResponseRow with the Practice, Qualifying and Race responses as bytes
// (ERaceControlIncidentResponse, None 0).
inline constexpr uintptr_t SESSION_DATA = 0x5d610, DATA_RACE_CONTROL = 0x428, TABLE_ROW_MAP = 0x30;
inline constexpr std::array<uintptr_t, 2> RESPONSES = {0x30, 0x90};
inline constexpr uintptr_t MAP_DATA = 0, MAP_NUM = 8, MAP_INLINE_BITS = 16, MAP_SECONDARY_BITS = 32, MAP_NUM_BITS = 40,
                           MAP_ELEMENT = 24, MAP_VALUE = 8, ROW_RESPONSES = 0xb;
inline constexpr size_t RESPONSE_COUNT = 3, INLINE_BITS = 128, MAX_ROWS = 1024;
} // namespace incidents

// Whether an object is of a class (by the class's own name) or a subclass of it.
using IsA = std::function<bool(uintptr_t obj, std::string_view cls)>;
// The rows of the race control's incident response tables, each once; empty when a hop does not read or is not of
// its class.
std::vector<uintptr_t> incident_rows(Platform &p, uintptr_t sim, const IsA &is_a);

// The reason the game's own pit-release handler would do nothing, or nullopt when it would release.
std::optional<std::string> pit_release_refusal(uint32_t sim_flags, uint8_t car_hold);

// The sim's car count, 0 when it does not read or is out of range.
unsigned car_count(Platform &p, uintptr_t sim);
uintptr_t car_block(uintptr_t sim, unsigned car);

// What the page's driver panel shows of a car's battery and its ERS mode: FCarData's lap and whole percent, which the game
// reads from the race second on screen, and the car's own command byte.
struct Battery {
    int32_t lap = 0, percent = 0;
    uint8_t mode = 0;
};
std::optional<Battery> battery(Platform &p, uintptr_t sim, unsigned car);

// One race.read frame of the sim: the session-level fields and each car's index, team, career team (null until
// the session's table gives it), controller and driver-command
// bytes, and with `fields_missing` empty each car's FCarData fields; otherwise unavailable.fields says why not.
// `applied` names the cars the core gave a controller; `recording` is recording::frame_recording's text, left out when empty.
// With the race handlers' `handlers`, another player's car has "tyre_sets": [[set, type, percent left, 1 once the car has it
// no more], ...], for that player's pit screen. The set on the car is in "tyre", with what is left of it now.
std::string frame_json(Platform &p, uintptr_t sim, const std::map<uint8_t, Controller> &applied,
                       const std::string &fields_missing, const std::string &recording = {}, uintptr_t handlers = 0);
// The race control's incident rows as the frame carries them: [{severity, location, practice, qualifying, race}] in
// incident_rows order, so a host's list lines up with a member's by index (severity and location checked on apply).
std::string incidents_json(Platform &p, uintptr_t sim, const IsA &is_a);
// Writes a host's incident rows (incidents_json's shape) onto this game's rows; refuses a list that does not line up.
std::optional<unsigned> apply_incidents(Platform &p, uintptr_t sim, std::string_view json, const IsA &is_a, std::string *why);

// The race.pose event: {"poses": [{car, at, position: [x, y, z] (world cm), orientation: [x, y, z, w]}]}, `at` the
// sim clock in ms. Cars whose FCarData does not read are left out.
std::string poses_json(Platform &p, uintptr_t sim);

} // namespace f1m
