#pragma once
#include <cstddef>
#include <cstdint>

#include "core/career/career_state.hpp"

// The game hashes a flow node's own name, not its class name: Game_SessionStateViewInstantReplay is the node
// "InstantReplay" (0x24941c93), the driving node is "InGame" (0xba16bc16). Each entry below is the djb2 of a node
// name that a real run logged, either as a "[career] flow" line or in the "[direct] flow node" graph dump.
namespace frontend::view_flow {

enum Group : uint32_t { G_DRIVING = 1, G_PAUSE = 2, G_REPLAY = 4, G_CUTSCENE = 8, G_SPECTATE = 16, G_SESSION = 32 };

struct Tracked {
    uint32_t hash;
    uint32_t group;
};

constexpr uint32_t djb2(const char *s) { return career::state::djb2(s); }

constexpr Tracked TRACKED[] = {
    {djb2("StateSession"), G_SESSION},
    {djb2("InGame"), G_DRIVING},
    {djb2("PreLights"), G_DRIVING},
    {djb2("StartLights"), G_DRIVING},
    // The formation lap the player drives (the cinematic one is CinFormationLap). A race run logged it as "#576abef1"
    // from the first metres of the lap to the grid, between "FormationLapType" and PreLights.
    {djb2("FormationLap"), G_DRIVING},
    {djb2("InstantReplay"), G_REPLAY},
    {djb2("ViewReplayHighlights"), G_REPLAY},
    {djb2("PostRaceReplay"), G_REPLAY},
    {djb2("FullRaceReplay"), G_REPLAY},
    {djb2("SnapshotReplay"), G_REPLAY},
    {djb2("LoadSnapshot"), G_REPLAY},
    {djb2("QuitReplayHighlights"), G_REPLAY},
    {djb2("SessionStateLoadReplaySession"), G_REPLAY},
    {djb2("SessionStateReplaySessionLoaded"), G_REPLAY},
    {djb2("Cutscene"), G_CUTSCENE},
    {djb2("CutScene"), G_CUTSCENE},
    {djb2("IntroCameras"), G_CUTSCENE},
    {djb2("IntroVideo"), G_CUTSCENE},
    {djb2("DoughnutSequence"), G_CUTSCENE},
    {djb2("WinnerSequence"), G_CUTSCENE},
    {djb2("PostRaceCutscene"), G_CUTSCENE},
    {djb2("ZoomToMonitorCutscene"), G_CUTSCENE},
    {djb2("CinFormationLap"), G_CUTSCENE},
    {djb2("RewardSequence"), G_CUTSCENE},
    {djb2("Spectate"), G_SPECTATE},
};

constexpr size_t TRACKED_N = sizeof TRACKED / sizeof TRACKED[0];
static_assert(TRACKED_N <= 64, "the active set is one word");

constexpr uint32_t GROUP_MASK_ALL = G_DRIVING | G_PAUSE | G_REPLAY | G_CUTSCENE | G_SPECTATE | G_SESSION;

// Standing start on Steam 26566308. The flow stores its selected target
// before reporting Exiting. Some of these nodes also serve garage or exit
// routes, so only the edges reached from StartLights can preserve the view.
namespace race_start {
constexpr uint32_t lights = djb2("StartLights");
constexpr uint32_t grid = 0xcf16b86fu;
constexpr uint32_t release = 0x4852eb9au;
constexpr uint32_t setup = 0xb540350eu;
constexpr uint32_t setup_complete = 0xb17269d9u;
constexpr uint32_t driving_parent = 0x03d0c539u;
constexpr uint32_t in_game = djb2("InGame");

constexpr bool needs_target(bool active, uint32_t hash, uint32_t to)
{
    if (to == 3)
        return hash == lights || (active && (hash == grid || hash == release || hash == setup));
    return active && hash == driving_parent && to == 1;
}

constexpr bool handoff(bool active, uint32_t hash, uint32_t to, uint32_t target, uint32_t groups, bool live_view)
{
    if (groups != G_SESSION)
        return false;
    if (hash == lights && to == 3)
        return live_view && target == release;
    if (!active)
        return false;

    if (to == 1)
        return hash == release || hash == setup || (hash == driving_parent && target == in_game);
    if (to == 3) {
        if (hash == release || hash == grid)
            return target == setup;
        if (hash == setup)
            return target == setup_complete;
        if (hash == driving_parent)
            return false;
    }
    return true;
}
}

// The race flow hands the live viewport to PostRaceCameraControlInhibit
// before WinnerSequence (or the terminal swipe) takes the picture.
constexpr bool finish_camera_handoff(bool active, uint32_t hash, uint32_t to, uint32_t groups)
{
    if (!(groups & G_SESSION) || (groups & (G_REPLAY | G_CUTSCENE | G_SPECTATE)))
        return false;
    if (hash == djb2("PostRaceCameraControlInhibit")) {
        if (to == 1)
            return true;
        if (to == 0 || to == 3)
            return false;
    }
    if (to == 1 || to == 2) {
        if (hash == djb2("F1SwipeTerminal") || hash == djb2("OutroLockFrameRate") || hash == djb2("PostRaceSceneSetup"))
            return false;
    }
    return active;
}

constexpr uint32_t group_of(uint32_t hash)
{
    for (size_t i = 0; i < TRACKED_N; i++)
        if (TRACKED[i].hash == hash)
            return TRACKED[i].group;
    return 0;
}

static_assert(djb2("StateSession") == 0x1505f42au, "state name hashing drifted");
static_assert(djb2("InGame") == 0xba16bc16u, "the driving node moved");
static_assert(djb2("InstantReplay") == 0x24941c93u, "the instant replay node moved");
static_assert(djb2("StartLights") == 0xf00bd57eu && djb2("PreLights") == 0xa5f900d7u, "the start sequence nodes moved");
static_assert(djb2("FormationLap") == 0x576abef1u, "the formation lap node moved");

}
