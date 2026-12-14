#pragma once
#include <cstddef>
#include <deque>
#include <functional>
#include <mutex>
#include <string>

#include "status.hpp"

// The game-thread queue: capability calls from other threads (plugins' network threads, the JS bridge) wait here,
// and the core's one engine-tick callback runs them on the game thread. The tick is a row of the core's database
// (engine.tick); until it resolves the queue is off and every post answers unavailable: engine.tick.
namespace f1m {

class GameQueue {
public:
    // On once the tick hook is in; off with the row (or other reason) that keeps it out.
    void set_available(bool on, std::string why = {});
    bool available() const;
    Status post(std::function<void()> job);
    // Runs up to `max` queued jobs, oldest first, on the calling thread (the game thread). Returns how many ran.
    size_t drain(size_t max = static_cast<size_t>(-1));
    size_t pending() const;

private:
    mutable std::mutex m_;
    bool on_ = false;
    std::string why_ = "engine.tick";
    std::deque<std::function<void()>> jobs_;
};

GameQueue &game_queue();

} // namespace f1m
