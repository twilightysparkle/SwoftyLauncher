#pragma once
#include <array>
#include <cstddef>
#include <cstdint>
#include <cstring>
#include <functional>
#include <string>
#include <utility>
#include <vector>

// What the core needs of the running game beyond reading its image: memory reads and writes and calls into the game
// under a fault guard, the save handler's lock, and its hooks. win.cpp has the game's (SEH, safetyhook); the host
// tests have fakes over plain memory.
namespace f1m {

// A hook the core puts in, at a row's target or site. Each one calls back into Live (live.hpp).
enum class Hook {
    // ue.game_engine_tick: UGameEngine::Tick; Live::on_engine_tick after the game's own tick.
    engine_tick,
    // race.manager_tick: URaceSimManager::Tick; Live::on_race_tick after the game's own tick.
    race_tick,
    // race.sim_step: URaceSimManager::StepSecond; skipped while Live::on_sim_step says so.
    sim_step,
    // race.read.car_actor_update: CarActor_UpdateCarData; Live::on_car_updated after the game's own (a puppet's
    // cars take the host's lap times there).
    car_update,
    // race.control.controller_for: the rel32 call in SetupCars, pointed at Live::on_controller_for through a relay.
    controller_for,
    // race.control.start_tyre: the rel32 call in a session build for the tyre set a car starts on, pointed at
    // Live::on_start_tyre through a relay.
    start_tyre,
    // race.control.practice_setup: the rel32 call in a session build that has the game's AI set up a car for a practice,
    // pointed at a relay to Live::keeps_setup, `target` the game's.
    practice_setup,
    // race.control.release_card: the rel32 call in the sim's step that tells the player's own pit card a car was sent out,
    // pointed at a relay to Live::shows_release, `target` the game's.
    release_card,
    // race.rules.ers_limit_call: the rel32 call for the season's ERS limit in the grid penalty check, pointed at a relay to
    // Live::on_ers_limit, `target` the game's.
    ers_limit,
    // race.rules.part_limit_warning: the rel32 call for a part's limit where the game decides whether to warn of a penalty
    // before a session, pointed at a relay to Live::on_warned_limit, `target` the game's.
    warned_limit,
    // race.time_scale_push: filtered by Live::on_time_scale_push.
    time_scale_push,
    // race.puppet.events: RaceSimNotificationsManager::ProcessRaceSimEvent(manager, event), told of by Live::on_race_event.
    race_event,
    // race.practice.pick: the weekend manager's pick of a team's first practice drivers; Live::practice_begin before it
    // and practice_end after.
    practice_pick,
    // race.grid.place: RaceSim's step that puts one start entry's car on the grid, once a car as a session starts;
    // Live::on_grid_place before it.
    grid_place,
    // race.cmd_registrar: RegisterEvents(this, view); Live::on_registrar gets the handlers' `this`.
    registrar,
    // career.flow.advance_handler: the AdvanceToNextEvent handler; skipped while Live::on_advance_pressed says so.
    advance_handler,
    // career.flow.advance_days: AdvanceDays(event manager, days, mode), which the new-season screen and the team change
    // call without the Continue handler; Live::on_advance_days says whether it runs now.
    advance_days,
    // career.humans.ai_teams_dayend: UAITeamsManager::ProcessEvent_DayEnd(day); Live::on_day_begin before
    // the game's, on_day_end after it.
    day_end,
    // career.flow.can_advance_day: CanAdvanceDay(dbm); Live::on_can_advance_day sees what it answered.
    can_advance_day,
    // career.humans.ai_team_filter_site: the lea that loads BuildAITeamList's filter, pointed at a relay to
    // Live::on_ai_team_filter, with `target` the game's filter.
    ai_team_filter,
    // race.gate.stage_proceed: the weekend stage proceed (RaceWeekendManager_StageProceed, the pre-session Continue's
    // path); Live::on_stage_proceed says whether it runs now, and a held proceed is replayed by Live's replay.
    stage_proceed,
    // race.ai_setup: the AI strategist's setup, where it picks its per-track tables by track id; Live::on_ai_setup_track
    // names the id it sees.
    ai_setup,
    // career.guard.team_data_build: the rel32 call in GetTeamData's body that fills its FTeamData from the team row,
    // pointed at a relay to Live::on_team_data_build (skipped for a row the getter did not find), `target` the game's.
    team_data_build,
    // career.guard.team_row_copy: the rel32 call in the team row getter that copies its optional row to the caller,
    // pointed at a relay to Live::on_team_row_missing / on_team_row_found, `target` the game's copy.
    team_row_copy,
    // track.guard.circuit_info: the circuit-info builder's unchecked load of a TrackDataMap entry; `at` is that
    // instruction. Nothing is patched: an access violation there is caught and the load's base register pointed at a
    // zeroed stand-in entry; Live::on_track_guard says it did.
    track_guard,
    // track.guard.shot_last / shot_last_again / shot_tail: CinematicsManager's reads of the last shot of its shot list;
    // `at` is that instruction. An access violation there with no array and no count reads a zeroed stand-in;
    // Live::on_shot_guard says it did.
    shot_last,
    shot_last_again,
    shot_tail,
    // heap.guard.pop_rax, heap.guard.pop_rsi, heap.guard.owner: the allocator's free-list pops and owner query; `at` is
    // the load that faults when a freed block's link was overwritten with a small value. Nothing is patched: the fault
    // is caught and the allocator sent down its own empty-list path (or the owner query answers "not mine").
    // sql.guard.step_busy: the SQL step loop's load of its statement through a holder pointer; a null holder is caught and
    // pointed at a zeroed stand-in, as track_guard does.
    sql_guard,
    // track.entry.getter: the TrackDataMap getter (mgr, track) -> entry, detoured so a miss returns the stand-in entry.
    track_entry,
    // track.fallback.trackdata / track.fallback.autogen: the sim's two track data getters (this) -> entry, detoured so a
    // miss returns the Hungaroring's entry (Live::on_track_getter_miss).
    track_fallback_data,
    track_fallback_autogen,
    // string.guard.variant_fstring: the string variant constructor (variant, FString*), detoured so a source string that
    // cannot be copied gives an empty variant (Live::on_string_guard).
    string_guard,
    // career.season_rollover.preseason: what the game runs for the pre-season start deadline (DatabaseManager, ...),
    // detoured to say whose database the settings call below belongs to.
    preseason_start,
    // career.season_rollover.settings_call: the rel32 call in it that builds the game's settings, pointed at a relay
    // that hands the built settings to Live::on_preseason_settings.
    preseason_settings,
    // career.season_rollover.sponsor_reset and .sponsor_reset_quiet: its two rel32 calls that remake the sponsor
    // packages, pointed at a relay that asks Live::on_preseason_sponsors for the flag.
    preseason_sponsors,
    preseason_sponsors_quiet,
    // career.board_objectives.long_term and .season: the game's two per-team objective generators, detoured so team 32
    // is not left out for a career that Live::on_board_objective names.
    board_long_term,
    board_season,
    heap_pop_rax,
    heap_pop_rsi,
    heap_owner,
    heap_pop_rax2,
    heap_free_fast,
    heap_free_slow,
    // car.setup.func: CarActor_Setup(this, params), every car actor once at spawn; Live::on_car_setup after the game's.
    car_setup,
    // car.setup.da_call: the rel32 call in CarActor_Setup that TryLoads the car data asset from CarDataAssetObject, pointed
    // at a relay that loads the path Live::on_car_da_path names first, `target` the game's TryLoad.
    car_da_load,
};

const char *hook_name(Hook h);

class Platform {
public:
    virtual ~Platform() = default;
    // Copies n bytes at `at`; false when the memory is not readable.
    virtual bool read(uintptr_t at, void *out, size_t n) = 0;
    virtual bool write(uintptr_t at, const void *in, size_t n) = 0;
    // Calls the game's function at `fn` with up to three integer arguments, on this thread; false when it faulted.
    virtual bool call(uintptr_t fn, uintptr_t a, uintptr_t b, uintptr_t c, uintptr_t *ret) = 0;
    // The same with a fourth integer argument.
    virtual bool call4(uintptr_t fn, uintptr_t a, uintptr_t b, uintptr_t c, uintptr_t d, uintptr_t *ret) = 0;
    // A game function that takes a pointer and a float (xmm1), as RaceGUIEvents' SetPlaybackRate does.
    virtual bool call_float(uintptr_t fn, uintptr_t a, float x, uintptr_t *ret) = 0;
    // A game function whose third argument is a float (xmm2) and fourth an integer (r9), as FuelLoadChange.
    virtual bool call_float3(uintptr_t fn, uintptr_t a, uintptr_t b, float x, uintptr_t d, uintptr_t *ret) = 0;
    // A game function of six integer arguments, the last two on the stack, as PitStopRequested.
    virtual bool call6(uintptr_t fn, const std::array<uintptr_t, 6> &args, uintptr_t *ret) = 0;
    // The save handler's CRITICAL_SECTION at `cs`: TryEnterCriticalSection, LeaveCriticalSection.
    virtual bool try_lock(uintptr_t cs) = 0;
    virtual void unlock(uintptr_t cs) = 0;
    // The calling thread's id (GetCurrentThreadId), to compare with the thread a game object says owns it.
    virtual uint32_t thread_id() = 0;
    // Keeps room on the calling thread's stack for the record of its own overflow (crash.hpp); the line for the log, ""
    // where there is none. Starts the guard page lines too.
    virtual std::string reserve_stack() { return {}; }
    // The CPU time of the whole process in microseconds, -1 where it is not known.
    virtual int64_t process_cpu_us() { return -1; }
    // The bytes the game's process has committed; 0 when that does not read.
    virtual uint64_t committed() { return 0; }
    // Puts a hook in at `at` (a function, or for controller_for, ai_team_filter, team_data_build, team_row_copy, preseason_settings, preseason_sponsors, preseason_sponsors_quiet and car_da_load the instruction's site with
    // `target` the function it reaches, or for track_guard the instruction it guards); "" once it is in, else why not.
    virtual std::string hook(Hook which, uintptr_t at, uintptr_t target, bool thunk) = 0;
    // For the ue and mixin tables: points the function at `at` to `detour` for the rest of the process. `*original` is what
    // calls the game's own; it is set before the hook goes in. A thunk is refused when more than its jmp would be moved.
    // "" once it is in, else why not.
    virtual std::string attach(uintptr_t, void *, void **, bool) { return "no game to hook"; }
    // Runs `body`; false when it faulted, which ended it there.
    virtual bool run_guarded(const std::function<void()> &body)
    {
        body();
        return true;
    }
    // The exe's executable sections, each its start and size.
    virtual std::vector<std::pair<uintptr_t, size_t>> code() { return {}; }

    template <class T> bool get(uintptr_t at, T *out) { return read(at, out, sizeof(T)); }
    template <class T> bool put(uintptr_t at, const T &v) { return write(at, &v, sizeof(T)); }
};

} // namespace f1m
