#pragma once

#include <cstdint>

// The outermost frames of a stack too deep to print whole: the last KEPT frames of a walk, kept as it goes.

namespace crash::outer {

constexpr int KEPT = 24;

struct Frames {
    uint64_t rip[KEPT] = {}, rsp[KEPT] = {};
    int seen = 0;

    void add(uint64_t at, uint64_t stack)
    {
        rip[seen % KEPT] = at;
        rsp[seen % KEPT] = stack;
        seen++;
    }

    int skipped() const { return seen > KEPT ? seen - KEPT : 0; }

    // frame(i, rip, rsp) for each kept frame, innermost first; i counts the frames added before it.
    template <class F> void each(F frame) const
    {
        for (int i = skipped(); i < seen; i++)
            frame(i, rip[i % KEPT], rsp[i % KEPT]);
    }
};

}
