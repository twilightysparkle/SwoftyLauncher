#pragma once

#include <algorithm>
#include <cstdint>
#include <mutex>

namespace runtime::title {

// Who a start is for. A test's hurries through the video and the notices before the title, which its player has seen;
// anyone else's leaves the notices up as long as the pad always has.
enum class Pace : uint8_t { player, test };

// When the core signs the player in at the title itself, and when the virtual pad presses for them instead. The title's
// key listener reports on the UI's thread that it takes keys, and StateIntro asks on the game's.
class Login {
public:
    // The listener takes keys for SETTLE before the first sign-in; a sign-in that did nothing is tried again after GAP.
    static constexpr uint64_t SETTLE = 300, GAP = 3000, PAD_AFTER = 5000, LAPSE = 1000;
    // While a video or a notice is up the listener takes no keys and only the pad gets past it.
    static constexpr uint64_t TEST_PAD_AFTER = 500;
    static constexpr int TRIES = 3;

    // One update of the listener. True when the core signs the player in with it.
    bool listening(uint64_t now)
    {
        std::lock_guard<std::mutex> g(lock_);
        if (!updates_++ || now - heard_ > LAPSE)
            since_ = now;
        heard_ = now;
        if (tries_ >= TRIES || now - since_ < SETTLE || (tries_ && now - tried_ < GAP))
            return false;
        tries_++;
        tried_ = now;
        return true;
    }

    // One update of the title without a player. True when the pad has to press: the listener was never up, or signing in
    // did nothing.
    bool pad_due(uint64_t now, Pace pace = Pace::player)
    {
        std::lock_guard<std::mutex> g(lock_);
        if (!waiting_) {
            waiting_ = true;
            waits_ = now;
        }
        if (pace == Pace::test && !tries_)
            return now - waits_ >= TEST_PAD_AFTER && (!updates_ || now - heard_ > LAPSE);
        return now - std::max(waits_, tried_) >= PAD_AFTER;
    }

    int tries()
    {
        std::lock_guard<std::mutex> g(lock_);
        return tries_;
    }

    uint64_t updates()
    {
        std::lock_guard<std::mutex> g(lock_);
        return updates_;
    }

private:
    std::mutex lock_;
    uint64_t since_ = 0, heard_ = 0, tried_ = 0, waits_ = 0, updates_ = 0;
    int tries_ = 0;
    bool waiting_ = false;
};

}
