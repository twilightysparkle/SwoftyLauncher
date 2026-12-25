#pragma once
#include <cstdint>
#include <map>
#include <set>
#include <string>
#include <string_view>
#include <vector>

#include "platform.hpp"
#include "status.hpp"

// career.humans past the AI team list's filter: what the game's AI evaluated for a team, and handing one decision of
// it back to the AI for a team the filter keeps out of management. Layouts are from the game's own code for this build
// (sites.md, "career.humans deadlines"); every hop checks that it reads.
namespace f1m::humans {

// UAITeamsManager: the action list (TArray<TSharedPtr<FAIAction>>) and the per-team queue map.
inline constexpr uintptr_t MANAGER_ACTIONS = 0x100;
// FAIAction: its UAIDecision, and the per-team score map (a TMap keyed by team id); UAIDecision: EAIAction.
inline constexpr uintptr_t ACTION_DECISION = 0x10, ACTION_SCORES = 0x30, DECISION_TYPE = 0xd0;
// TSharedPtr<FAIAction>: the object, then its reference controller.
inline constexpr size_t SHARED_PTR = 16;
// UAITeamsManager: the AI-managed team ids (TArray<int64>, BuildAITeamList's output) that DayEnd walks for every AI
// decision, design starts included.
inline constexpr uintptr_t MANAGER_TEAMS = 0x160;
inline constexpr int32_t MAX_AI_TEAMS = 64;
// One element of the score map is 0x770 bytes, key first: the game's scoring loop (0x23655b0) addresses element i as
// data + i * 0x770 and reads the key at +0.
inline constexpr size_t SCORE_ELEMENT = 0x770;
// TSparseArray header (data, Num, Max, allocation bits inline +0x10, secondary +0x20, NumBits +0x28, NumFree +0x34).
inline constexpr uintptr_t MAP_DATA = 0, MAP_NUM = 8, MAP_INLINE_BITS = 0x10, MAP_SECONDARY_BITS = 0x20, MAP_NUM_BITS = 0x28;
inline constexpr size_t INLINE_BITS = 128, MAX_ACTIONS = 512, MAX_SCORE_TEAMS = 64;
// Largest plausible team id; a score key past it means the element stride is wrong.
inline constexpr int64_t MAX_TEAM_ID = 1000;

struct Action {
    uintptr_t object = 0, controller = 0;
    uint8_t type = 0;
};

// The decision names a handback takes, as the deadline table names them, and the EAIAction each is; 0 when unknown.
uint8_t decision_type(std::string_view name);

// The manager's actions with their decision type; empty when the list does not read.
std::vector<Action> actions(Platform &p, uintptr_t manager);

// The team ids the action's score map holds, in slot order; false when the map does not read (or its keys are not
// team ids, which means the layout is wrong).
bool score_keys(Platform &p, uintptr_t action, std::vector<int64_t> *keys);

// Those of `teams` that every action of the manager has a score entry for. The game reads the score of a team on its list
// with no check, so no other team may go on it; none when the actions or an entry do not read.
std::set<int64_t> scored(Platform &p, uintptr_t manager, const std::set<int64_t> &teams);

struct Listed {
    // Why the list is as it was, in words; empty when it is as asked.
    std::string why;
    std::vector<int64_t> removed, added;
};

// Takes `off` out of the manager's AI team list in place and puts those of `back` it does not hold at its end. The
// list never grows past the memory the game gave it. Nothing is written when it does not read as team ids.
Listed set_teams(Platform &p, uintptr_t manager, const std::set<int64_t> &off, const std::set<int64_t> &back);

struct Rows {
    uintptr_t set_actions = 0, process = 0, malloc = 0, free = 0;
};

struct Handback {
    size_t actions = 0;
    std::string refused;
};

// Hands `type` back to the AI for `team`: the actions of that type (the manager's list, scored today) go into the
// team's queue and its queue is processed once. Refused, with nothing called, when no action has the type or any
// of them has no score entry for the team (the game's score does not check for null).
Handback handback(Platform &p, const Rows &rows, uintptr_t manager, int64_t team, uint8_t type, int32_t day);

// {manager, actions, types: {type: count}, teams: {team: {scored, of}}, keys: [first action's team ids]}.
std::string audit_json(Platform &p, uintptr_t manager, const std::vector<int64_t> &teams);

} // namespace f1m::humans
