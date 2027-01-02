#pragma once

#include <array>
#include <cstddef>
#include <cstdint>
#include <string_view>

namespace swofty_core::guards {

// The guards that hook game code through safetyhook themselves, in the order they are armed (when_code_ready): the
// order 1.9 armed them in, which is the order their sources' SDK on-load entries run in. Those run in reverse link
// order (tools/core_link_order.txt): lld lays a DLL's static constructors out in link order and the mingw crt calls them
// from the last (gccmain.c __do_global_ctors), and the SDK lists on-load entries as they are constructed.
enum class HookGuardId : uint8_t {
    phys_freed_body,
    audio_cue_route,
    pit_route,
    tyre_compounds,
    replay_page,
    absent_team,
    ai_speed_walk,
    race_strategy_plan,
    leverage_event,
    compound_notice,
    results_points,
    ui_walk,
    ai_behaviour_cell,
    phys_list,
    driver_head_miss,
    team_move_sort,
    myteam_partrates,
    pit_garage_state,
    gp_weekend_track,
    rnd_suppliers,
    replay_read,
    ai_curves,
    ai_ers,
    calendar_track,
    teamhq_track,
    setup_vm,
    teammate_pairs,
    race_retirement,
    sequencer_records,
    activity_resume,
    grid_reveal,
    track_probe,
    reflect_delay,
    blank_element,
    option_condition,
    ui_root_children,
    penalty_car,
    career_steps,
    spare_heap,
    track_limit,
    acclim_mode,
    audio_zones,
    phys_island,
    splitscreen_finish,
    race_event_car,
    contract_talks,
    decal_body,
    decal_set,
    count,
};

constexpr size_t HOOK_GUARD_COUNT = size_t(HookGuardId::count);

constexpr std::array<std::string_view, HOOK_GUARD_COUNT> HOOK_GUARD_NAMES = {
    "phys_freed_body",   "audio_cue_route",  "pit_route",        "tyre_compounds",
    "replay_page",       "absent_team",      "ai_speed_walk",    "race_strategy_plan",
    "leverage_event",    "compound_notice",  "results_points",   "ui_walk",
    "ai_behaviour_cell", "phys_list",        "driver_head_miss", "team_move_sort",
    "myteam_partrates",  "pit_garage_state", "gp_weekend_track", "rnd_suppliers",
    "replay_read",       "ai_curves",        "ai_ers",           "calendar_track",
    "teamhq_track",      "setup_vm",         "teammate_pairs",   "race_retirement",
    "sequencer_records", "activity_resume",  "grid_reveal",      "track_probe",
    "reflect_delay",     "blank_element",    "option_condition", "ui_root_children",
    "penalty_car",       "career_steps",     "spare_heap",       "track_limit",
    "acclim_mode",       "audio_zones",      "phys_island",      "splitscreen_finish",
    "race_event_car",    "contract_talks",   "decal_body",       "decal_set",
};

constexpr std::string_view hook_guard_name(HookGuardId id) { return HOOK_GUARD_NAMES[size_t(id)]; }

}
