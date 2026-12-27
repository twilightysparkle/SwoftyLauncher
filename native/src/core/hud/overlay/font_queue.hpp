#pragma once
#include "core/hud/hud_ttf.hpp"

#include <chrono>
#include <cstddef>
#include <cstdint>
#include <deque>
#include <memory>
#include <mutex>

namespace hud::overlay {

constexpr uint32_t FONT_FIRST = 0x20, FONT_LAST = 0x7e;

// Loaded fonts whose letters are drawn on a worker: first those a frame already has text in, then in the order they
// were loaded. Text in a waiting font is left out until then.
class FontQueue {
public:
    struct Drained {
        size_t fonts = 0;
        double ms = 0;
    };

    // Whether the caller has to start the worker that drains the queue; false while one is at it.
    bool push(const std::shared_ptr<hud::ttf::TtfFace> &face)
    {
        std::lock_guard<std::mutex> g(lock_);
        waiting_.push_back(face);
        if (busy_)
            return false;
        return busy_ = true;
    }

    // Draws the letters of the next waiting font; false when none waits, which ends the worker's turn.
    bool step()
    {
        std::shared_ptr<hud::ttf::TtfFace> face = take();
        if (face)
            face->warm_apart(FONT_FIRST, FONT_LAST);
        return face != nullptr;
    }

    Drained drain()
    {
        const auto from = std::chrono::steady_clock::now();
        Drained out;
        while (step())
            out.fonts++;
        out.ms = std::chrono::duration<double, std::milli>(std::chrono::steady_clock::now() - from).count();
        return out;
    }

private:
    // A font that nobody holds any more, replaced by a later load, is dropped.
    std::shared_ptr<hud::ttf::TtfFace> take()
    {
        std::lock_guard<std::mutex> g(lock_);
        std::shared_ptr<hud::ttf::TtfFace> next;
        size_t at = 0;
        for (size_t i = 0; i < waiting_.size();) {
            std::shared_ptr<hud::ttf::TtfFace> face = waiting_[i].lock();
            if (!face) {
                waiting_.erase(waiting_.begin() + std::ptrdiff_t(i));
                continue;
            }
            if (!next || (face->wanted() && !next->wanted())) {
                next = std::move(face);
                at = i;
            }
            i++;
        }
        if (next)
            waiting_.erase(waiting_.begin() + std::ptrdiff_t(at));
        else
            busy_ = false;
        return next;
    }

    std::mutex lock_;
    std::deque<std::weak_ptr<hud::ttf::TtfFace>> waiting_;
    bool busy_ = false;
};

}
