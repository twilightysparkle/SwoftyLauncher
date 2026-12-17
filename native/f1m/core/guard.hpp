#pragma once
#include <cstddef>
#include <cstdint>
#include <functional>
#include <mutex>
#include <set>
#include <string>

// career.guard: the game's team row getter (UDatabaseManager's cache query behind GetTeamData, the email Blueprint
// library's native) copies its TOptional<TeamRow> to the caller whether or not the query set it; for a team id the
// cache has no row for, that copy reads stack garbage and the copy constructor's memcpy faults. The core replaces that
// one copy by a zeroed row, and GetTeamData's build of its FTeamData from the row by nothing, so the Blueprint reads
// the game's default (empty) team instead of the game dying.
namespace f1m {

// The row's size: its TOptional's set flag is the byte after it.
constexpr size_t TEAM_ROW_SIZE = 0x78;
constexpr size_t TEAM_ROW_SET = TEAM_ROW_SIZE;
// The id the getter was asked for sits this far below its optional's storage (rbp-0x70 against rbp-0x60).
constexpr size_t TEAM_ID_BEFORE_ROW = 0x10;

class TeamGuard {
public:
    // A row the getter did not find: `row` is the caller's storage (the getter's out), `team` the id it was asked for.
    void missing(uintptr_t row, int64_t team);
    // A row the getter found: drops a miss recorded for the same storage.
    void found(uintptr_t row);
    // Whether the build of the FTeamData from `row` is skipped: once for each miss of that storage.
    bool skip_build(uintptr_t row);
    uint64_t misses() const;
    uint64_t skipped() const;
    // One line the first time a team id is missing (at most LOG_LIMIT of them), and one every LOG_EVERY misses.
    void set_log(std::function<void(const std::string &)> log);

    static constexpr size_t LOG_LIMIT = 40;
    static constexpr uint64_t LOG_EVERY = 500;

private:
    mutable std::mutex m_;
    std::function<void(const std::string &)> log_;
    uintptr_t row_ = 0;
    uint64_t misses_ = 0, skipped_ = 0;
    std::set<int64_t> logged_;
};

} // namespace f1m
