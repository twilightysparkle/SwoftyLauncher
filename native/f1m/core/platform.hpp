#pragma once
#include <cstddef>
#include <cstdint>
#include <cstring>
#include <string>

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
    // race.control.controller_for: the rel32 call in SetupCars, pointed at Live::on_controller_for through a relay.
    controller_for,
    // race.time_scale_push / race.time_scale_pop: filtered by Live::on_time_scale_push / on_time_scale_pop.
    time_scale_push,
    time_scale_pop,
    // race.cmd_registrar: RegisterEvents(this, view); Live::on_registrar gets the handlers' `this`.
    registrar,
    // career.flow.advance_handler: the AdvanceToNextEvent handler; skipped while Live::on_advance_pressed says so.
    advance_handler,
    // career.humans.ai_teams_dayend: UAITeamsManager::ProcessEvent_DayEnd(day); Live::on_day_end after the game's.
    day_end,
    // career.flow.can_advance_day: CanAdvanceDay(dbm); Live::on_can_advance_day sees what it answered.
    can_advance_day,
    // career.humans.ai_team_filter_site: the lea that loads BuildAITeamList's filter, pointed at a relay to
    // Live::on_ai_team_filter, with `target` the game's filter.
    ai_team_filter,
    // race.ai_setup: the AI strategist's setup, where it picks its per-track tables by track id; Live::on_ai_setup_track
    // names the id it sees.
    ai_setup,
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
    // The save handler's CRITICAL_SECTION at `cs`: TryEnterCriticalSection, LeaveCriticalSection.
    virtual bool try_lock(uintptr_t cs) = 0;
    virtual void unlock(uintptr_t cs) = 0;
    // Puts a hook in at `at` (a function, or for controller_for and ai_team_filter the instruction's site with
    // `target` the function it reaches); "" once it is in, else why not.
    virtual std::string hook(Hook which, uintptr_t at, uintptr_t target, bool thunk) = 0;

    template <class T> bool get(uintptr_t at, T *out) { return read(at, out, sizeof(T)); }
    template <class T> bool put(uintptr_t at, const T &v) { return write(at, &v, sizeof(T)); }
};

} // namespace f1m
