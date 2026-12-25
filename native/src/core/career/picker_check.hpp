#pragma once

#include "core/career/wizard_choice_logic.hpp"

#include <algorithm>
#include <atomic>
#include <chrono>
#include <optional>
#include <thread>
#include <utility>

// The check for the team picker's routes (wizard_choices.cpp) as the game's threads see it: it reads files on a thread
// of its own, and only the first step that needs the answer waits for it, for a short time. Free of the game so the host
// test can run it.
namespace career::wizard::picker_check {

// What the first step that needed the answer found. No wait: the answer was there.
struct Need {
    bool waited = false, in_time = true;
    int ms = 0;
};

class Check {
public:
    // Runs read, which answers whether the choices may show, once on a thread of its own.
    template <class F> void start(F read)
    {
        if (!started_.exchange(true))
            std::thread([this, read = std::move(read)] {
                state_ = read() ? choice_logic::Routes::present : choice_logic::Routes::missing;
            }).detach();
    }
    choice_logic::Routes routes() const { return state_.load(); }

    // Waits up to limit for the answer, only the first time it is called; nothing on every later call. The caller holds no
    // lock.
    std::optional<Need> first_need(std::chrono::milliseconds limit)
    {
        using namespace std::chrono;
        if (asked_.exchange(true))
            return {};
        if (routes() != choice_logic::Routes::unknown)
            return Need{};
        const auto from = steady_clock::now(), until = from + limit;
        for (auto now = from; now < until && routes() == choice_logic::Routes::unknown; now = steady_clock::now())
            std::this_thread::sleep_for(std::min<steady_clock::duration>(milliseconds(5), until - now));
        return Need{true, routes() != choice_logic::Routes::unknown,
                    int(duration_cast<milliseconds>(steady_clock::now() - from).count())};
    }

private:
    std::atomic<bool> started_{false}, asked_{false};
    std::atomic<choice_logic::Routes> state_{choice_logic::Routes::unknown};
};

}
