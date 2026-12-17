#include "guard.hpp"

namespace f1m {

void TeamGuard::missing(uintptr_t row, int64_t team)
{
    std::string line;
    {
        std::lock_guard<std::mutex> lock(m_);
        row_ = row;
        misses_++;
        if (logged_.size() < LOG_LIMIT && logged_.insert(team).second)
            line = "career.guard: GetTeamData: no team row for team " + std::to_string(team) +
                   " (the game would copy stack garbage); the team reads empty";
        else if (misses_ % LOG_EVERY == 0)
            line = "career.guard: " + std::to_string(misses_) + " team rows missing so far";
    }
    if (!line.empty() && log_)
        log_(line);
}

void TeamGuard::found(uintptr_t row)
{
    std::lock_guard<std::mutex> lock(m_);
    if (row_ == row)
        row_ = 0;
}

bool TeamGuard::skip_build(uintptr_t row)
{
    std::lock_guard<std::mutex> lock(m_);
    if (!row || row_ != row)
        return false;
    row_ = 0;
    skipped_++;
    return true;
}

uint64_t TeamGuard::misses() const
{
    std::lock_guard<std::mutex> lock(m_);
    return misses_;
}

uint64_t TeamGuard::skipped() const
{
    std::lock_guard<std::mutex> lock(m_);
    return skipped_;
}

void TeamGuard::set_log(std::function<void(const std::string &)> log)
{
    std::lock_guard<std::mutex> lock(m_);
    log_ = std::move(log);
}

} // namespace f1m
