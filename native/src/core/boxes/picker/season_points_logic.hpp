#pragma once

#include <cstddef>
#include <cstdint>
#include <utility>
#include <vector>

// A career's finished seasons counted with their own points, without the game (career_rules.cpp). The game keeps the
// results and not the totals: a championship standings rebuild counts every season again, each with whatever the
// career's current setup mode names then, so the finished season's preset goes in for its rebuild alone.

namespace era_picker::season_points {

class Swaps {
public:
    bool swap(uint64_t *slot, uint64_t value)
    {
        if (*slot == value)
            return false;
        held_.emplace_back(slot, *slot);
        *slot = value;
        return true;
    }

    void restore()
    {
        for (size_t i = held_.size(); i-- > 0;)
            *held_[i].first = held_[i].second;
        held_.clear();
    }

    size_t size() const { return held_.size(); }

private:
    std::vector<std::pair<uint64_t *, uint64_t>> held_;
};

using Call = void (*)(void *);

// Runs `call`, then `restore`, also when `call` throws. In the core it is season_points_seh.cpp.
#ifdef _WIN32
void restoring(Call call, void *arg, Call restore, void *held);
#else
inline void restoring(Call call, void *arg, Call restore, void *held)
{
    struct Restore {
        Call run;
        void *held;
        ~Restore() { run(held); }
    } after{restore, held};
    call(arg);
}
#endif

}
