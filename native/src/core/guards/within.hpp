#pragma once

#include <cstdint>

namespace swofty_core::guards {

// A function's code range, from its .pdata entry; empty when it has none.
struct Extent {
    uintptr_t begin = 0;
    uintptr_t end = 0;
};

// True when `site` is in the function that starts at `function`, whose .pdata entry spans `extent`.
inline bool within(uintptr_t site, uintptr_t function, const Extent &extent)
{
    return function && extent.begin == function && site >= extent.begin && site < extent.end;
}

}
