#pragma once

#include <cstdint>
#include <mutex>

namespace runtime::pad {

// The virtual pad's buttons, and whether they may be pressed at all. The title helper presses on the game's thread and
// a plugin on its own, while the player takes over on the present thread or with a game message, so a press and a block
// take the same lock: a block lets go of what is held, and no press gets in after it.
class Gate {
public:
    // False when the presses are blocked.
    bool set(uint16_t buttons, uint8_t lt, uint8_t rt)
    {
        std::lock_guard<std::mutex> g(lock_);
        if (blocked_ && (buttons || lt || rt))
            return false;
        put(uint32_t(buttons) | uint32_t(lt) << 16 | uint32_t(rt) << 24);
        return true;
    }

    void block(bool on)
    {
        std::lock_guard<std::mutex> g(lock_);
        blocked_ = on;
        if (on && word_)
            put(0);
    }

    bool blocked()
    {
        std::lock_guard<std::mutex> g(lock_);
        return blocked_;
    }

    void read(uint32_t &word, uint32_t &packet)
    {
        std::lock_guard<std::mutex> g(lock_);
        word = word_;
        packet = packet_;
    }

private:
    void put(uint32_t word)
    {
        word_ = word;
        packet_++;
    }

    std::mutex lock_;
    uint32_t word_ = 0, packet_ = 1;
    bool blocked_ = false;
};

// The title's press: a held for HOLD, then let go for GAP, or for TEST_GAP in a test's start, until the title passes.
class Presser {
public:
    static constexpr uint64_t HOLD = 250, GAP = 1750, TEST_GAP = 350;

    void tick(uint64_t now, Gate &gate, uint16_t button, uint64_t gap = GAP)
    {
        if (gate.blocked()) {
            pressing_ = false;
            return;
        }
        if (pressing_ && now - at_ >= HOLD) {
            gate.set(0, 0, 0);
            pressing_ = false;
        } else if (!pressing_ && (!at_ || now - at_ >= HOLD + gap) && gate.set(button, 0, 0)) {
            pressing_ = true;
            at_ = now;
            count_++;
        }
    }

    // Lets go of a press of its own.
    void stop(Gate &gate)
    {
        if (pressing_)
            gate.set(0, 0, 0);
        pressing_ = false;
    }

    int count() const { return count_; }

private:
    uint64_t at_ = 0;
    int count_ = 0;
    bool pressing_ = false;
};

}
