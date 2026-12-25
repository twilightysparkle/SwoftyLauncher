#pragma once
#include <cstdint>
#include <optional>
#include <string>
#include <string_view>

#include "platform.hpp"

// game.state's fields, read from the game's own objects: the world's game mode (through GEngine), and from it the save
// handler, the database manager, the game event manager, the race weekend manager and the race sim. Every hop past a
// reflected property checks the class of what it reaches, so a wrong offset reads as "not there", never as a field of
// another object. The native offsets are pinned for this build by the game.* rows (sites.md, "game.state").
namespace f1m {

namespace state {
// Reflected (UHT property offsets): UEngine.GameViewport, UGameViewportClient.World, UWorld.AuthorityGameMode,
// ARaceGameGameMode.CustomisationManager, UCustomisationManager.m_saveGameHandler, USaveGameHandler
// .m_managementDatabaseManager, ARaceManagementGameMode.AITeamsManager, UAITeamsManager.m_gameEventManager,
// ARaceSimGameMode.m_raceSimManager / m_raceWeekendMananger / m_raceSimNotifcationsManager,
// URaceWeekendManager.m_gameEventManager.
inline constexpr uintptr_t ENGINE_VIEWPORT = 0x9a0, VIEWPORT_WORLD = 0x78, WORLD_GAME_MODE = 0x150, MODE_CUSTOMISATION = 0x368,
                           CUSTOMISATION_SAVE_HANDLER = 0x198, SAVE_HANDLER_DB = 0x70, MANAGEMENT_AI_TEAMS = 0x3a0,
                           AI_TEAMS_EVENT_MANAGER = 0xf8, SIM_MODE_SIM = 0x390, SIM_MODE_WEEKEND = 0x398, SIM_MODE_COMMS = 0x420,
                           WEEKEND_EVENT_MANAGER = 0x2e8e8;
// UStruct::SuperStruct.
inline constexpr uintptr_t STRUCT_SUPER = 0x40;
// game.save.lock: the save handler's CRITICAL_SECTION, and its OwningThread.
inline constexpr uintptr_t SAVE_LOCK = 0x80, LOCK_OWNER = 0x10;
// career.flow.is_advancing: the days left in the current run.
inline constexpr uintptr_t EVENT_MANAGER_DAYS_LEFT = 0x2a0;
// game.db.owner_thread, game.player.cache, game.player.row.
inline constexpr uintptr_t DB_OWNER_THREAD = 0x110, DB_CACHE = 0x1c8, CACHE_PLAYER = 0x4a8, PLAYER_TEAM = 0x20;
// game.weekend.stages, game.weekend.stage_getter.
inline constexpr uintptr_t WEEKEND_STAGES = 0x368, STAGES_ARRAY = 0x8, STAGES_CURRENT = 0x1c, STAGE_VALUE = 0x8;
// game.sim.session_state: ESessionState. A new level starts at none; an ended or simulated session leaves over until the
// next one begins.
inline constexpr uintptr_t SIM_SESSION_STATE = 0xa045c0;
inline constexpr int64_t SESSION_NONE = 0, SESSION_OVER = 5;
// URaceWeekendManager, what a start goes through (Steam 1.11.0, rva 0x13b36aa0, 0x22f9120, 0x22e7930, 0x22fa110): a press
// is dropped while PRESSED is set, which the next page clears; STEP is what the tick does next (0 nothing, 1 back, 2 on, 4
// the page, 5 on once the cinematic is over, 6 and 7 the end of a session); SCREEN is the page it showed last, by the UI's
// own ids (0 PreSession, 2 Race, 24 SessionOptions).
inline constexpr uintptr_t WEEKEND_ENTERED = 0xf0, WEEKEND_PRESSED = 0xf2, WEEKEND_SCREEN = 0x108, WEEKEND_PHASE = 0xb49,
                           WEEKEND_STEP = 0xb4d, WEEKEND_SESSION = 0xb4f, WEEKEND_CINEMATICS = 0x2e8c8, WEEKEND_VIEW = 0x2e910,
                           STAGES_STEP = 0x20;
// The rest its tick waits for: the event manager's, and each car actor's parts that have loaded.
inline constexpr uintptr_t EVENT_MANAGER_BUSY = 0x2b0, CINEMATICS_STATE = 0x33c, ACTOR_LOADED = 0x970;
inline constexpr uint8_t ACTOR_ALL_LOADED = 0x3f, CINEMATIC_OVER = 0xf, STEP_AFTER_CINEMATIC = 5;
// How far up a class chain is_a looks.
inline constexpr int MAX_SUPERS = 32;
} // namespace state

// The rows game.state reads through, by address (0 when not resolved).
struct StateRows {
    uintptr_t objects = 0, names = 0, gengine = 0, get_day = 0;
};

enum class Screen { none, main_menu, career, race_weekend, other };
const char *screen_name(Screen s);

// Whether `obj` is of the class named `cls` or a subclass, through the object array's names.
bool is_a(Platform &p, const StateRows &rows, uintptr_t obj, std::string_view cls);

struct GameState {
    Screen screen = Screen::none;
    std::string mode;
    std::optional<int64_t> team_id, day, weekend_stage, session_state;
    std::optional<bool> advancing, saving;
    bool career_loaded = false;
    // The db answered on this thread (game.db.owner_thread), so `day` could be asked.
    bool db_here = false;
    // The world and the save handler it was read through (0 when not there); not in the JSON.
    uintptr_t world = 0, save_handler = 0;
    // On a race weekend, its URaceWeekendManager and its URaceSimManager. The game mode makes the sim with itself (rva
    // 0x226cce3), so it goes with the level.
    uintptr_t weekend = 0, sim = 0;
    // On a race weekend, its URaceSimNotificationsManager, the `this` of the team radio's CommsResponse.
    uintptr_t comms = 0;

    bool in_session() const { return session_state && (*session_state == 1 || *session_state == 2); }
    // The fields the state_changed event compares (day is left out: it moves with day_advanced).
    bool same(const GameState &o) const;
};

// Reads the state. `ask_day` calls the game's GetDay (the caller is on the game thread, and only then).
GameState read_state(Platform &p, const StateRows &rows, bool ask_day);
std::string state_json(const GameState &s, const std::string &build);
// Where the race weekend stands between a press on Continue and the session, and what its tick waits for: "not_entered",
// "no_view", "days", "cars" or "cinematic". Null does not mean that nothing holds it: the tick also waits for a counter of the
// game's UI that we do not read. A field that does not read is null. Empty outside a weekend.
std::string session_start_json(Platform &p, const GameState &s);

} // namespace f1m
