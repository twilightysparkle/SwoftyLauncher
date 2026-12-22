#pragma once
#include <atomic>
#include <cstdint>
#include <functional>
#include <string>
#include <string_view>

#include "platform.hpp"
#include "ue.hpp"

namespace f1m {

// race.control frame_limit: the engine's own frame limit (its console variable t.MaxFPS) at LIMIT while a room keeps the
// player waiting, and what it was before once the wait is over. The game keeps no copy of that variable in the player's
// settings, so nothing of it is left in a game that closes meanwhile. A request lasts LEASE_MS and is renewed while the
// wait goes on, so one whose asker is gone ends by itself.
class FrameLimit {
public:
    static constexpr float LIMIT = 60;
    static constexpr int64_t LEASE_MS = 15000;
    // How long a call the engine did not take waits until the next try; there is no last try.
    static constexpr int64_t RETRY_MS = 250;
    using Log = std::function<void(const std::string &)>;

    // Any thread.
    void ask(uint64_t conn, int64_t now);
    void drop() { until_ms_ = 0; }
    void closed(uint64_t conn);
    bool wanted(int64_t now) const { return now < until_ms_; }
    // Whether tick has something to do, for a caller that has to look up the world first.
    bool due(int64_t now) const { return now >= next_ms_ && (wanted(now) ? !on_ && !missing_ : on_ || refused_); }

    // Game thread, with the world that runs now (0: none, it is tried again).
    void tick(Platform &p, const Reflection &r, uintptr_t process_event, uintptr_t world, int64_t now, const Log &log);
    // Whether the limit in the game is ours now.
    bool set() const { return on_ && sent_; }

private:
    bool find(const Reflection &r);
    bool read(Platform &p, const Reflection &r, uintptr_t process_event, float *value) const;
    bool write(Platform &p, const Reflection &r, uintptr_t process_event, uintptr_t world, float value) const;
    std::string start(Platform &p, const Reflection &r, uintptr_t process_event, uintptr_t world);

    std::atomic<int64_t> until_ms_{0};
    std::atomic<uint64_t> conn_{0};
    // The wait has its limit; it was refused; the game lacks the console functions; a command of ours went out, so before_
    // stands until it is put back; putting it back was refused.
    bool on_ = false, refused_ = false, missing_ = false, sent_ = false, stuck_ = false;
    float before_ = 0;
    int64_t next_ms_ = 0;
    uintptr_t library_ = 0, execute_ = 0, value_of_ = 0;
};

} // namespace f1m
