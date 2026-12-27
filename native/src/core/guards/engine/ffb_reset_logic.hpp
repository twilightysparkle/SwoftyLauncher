#pragma once

#include <array>
#include <cstddef>
#include <cstdint>
#include <mutex>

namespace runtime::ffb_reset {

constexpr int LOG_FIRST = 4;

// What Windows answers for a wheel that is not there to take the reset: ERROR_BAD_COMMAND, ERROR_OPERATION_ABORTED and
// ERROR_NO_SUCH_DEVICE as an HRESULT.
constexpr std::array<uint32_t, 3> WHEEL_GONE = {0x80070016u, 0x800703E3u, 0x800701B1u};

constexpr bool wheel_gone(uint32_t result)
{
    for (uint32_t code : WHEEL_GONE)
        if (code == result)
            return true;
    return false;
}

// How long the next try waits after the first, the second, the third and every later failed try, from the end of the
// failed one. The first is the game's own pause.
constexpr std::array<uint32_t, 4> PAUSES_MS = {501, 2000, 5000, 10000};

constexpr uint32_t pause_after(uint32_t failed)
{
    size_t at = failed ? failed - 1 : 0;
    return PAUSES_MS[at < PAUSES_MS.size() ? at : PAUSES_MS.size() - 1];
}

constexpr bool worked(uint32_t result) { return !(result & 0x80000000u); }

// The wheels that took a reset in this run, one for each effect set, and their failed resets in a row. A wheel that
// never took one is not in here: its driver may always answer this way and still make effects.
class Wheels {
public:
    bool waiting(const void *effects, const void *wheel, uint64_t now) const
    {
        std::lock_guard<std::mutex> hold(lock_);
        for (const Entry &e : entries_)
            if (e.is(effects, wheel))
                return e.failed && now < e.next_try;
        return false;
    }

    // Notes an answer that is not one of WHEEL_GONE and returns how many failed resets in a row it ended.
    uint32_t answered(const void *effects, const void *wheel, uint32_t result)
    {
        std::lock_guard<std::mutex> hold(lock_);
        Entry *entry = of(effects);
        if (entry && entry->wheel == wheel) {
            uint32_t failed = entry->failed;
            entry->failed = 0;
            return failed;
        }
        if (entry)
            *entry = Entry{};
        if (!worked(result))
            return 0;
        if (!entry) {
            entry = &entries_[next_];
            next_ = (next_ + 1) % entries_.size();
        }
        *entry = Entry{effects, wheel, 0, 0};
        return 0;
    }

    // Notes one of WHEEL_GONE and returns how many there are in a row, or 0 for a wheel that never took a reset.
    uint32_t failed(const void *effects, const void *wheel, uint64_t now)
    {
        std::lock_guard<std::mutex> hold(lock_);
        Entry *entry = of(effects);
        if (!entry)
            return 0;
        if (entry->wheel != wheel) {
            *entry = Entry{};
            return 0;
        }
        entry->failed++;
        entry->next_try = now + pause_after(entry->failed);
        return entry->failed;
    }

private:
    struct Entry {
        const void *effects = nullptr;
        const void *wheel = nullptr;
        uint32_t failed = 0;
        uint64_t next_try = 0;

        bool is(const void *set, const void *with) const { return effects && effects == set && wheel == with; }
    };

    Entry *of(const void *effects)
    {
        for (Entry &e : entries_)
            if (effects && e.effects == effects)
                return &e;
        return nullptr;
    }

    mutable std::mutex lock_;
    std::array<Entry, 4> entries_{};
    size_t next_ = 0;
};

}
