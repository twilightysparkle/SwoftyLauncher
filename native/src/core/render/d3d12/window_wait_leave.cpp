#include "core/render/d3d12/window_wait_leave.hpp"

#include <windows.h>

// On its own because __try needs -fms-extensions (SEH_SOURCES in tools/build_graph.py). run_guard_test.sh runs it with
// work that faults and throws.

namespace render::window_wait {

void run_then(void (*work)(void *), void *at_work, void (*done)(void *), void *at_done)
{
    __try {
        work(at_work);
    } __finally {
        done(at_done);
    }
}

}
