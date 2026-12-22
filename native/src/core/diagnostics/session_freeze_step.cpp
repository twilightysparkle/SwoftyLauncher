#include "core/diagnostics/session_freeze.hpp"

#include <windows.h>

// On its own because __try needs -fms-extensions (SEH_SOURCES in tools/build_graph.py). run_guard_test.sh runs it with
// updates that fault and throw.

namespace runtime::session_freeze {

void step(void (*update)(void *), void *stage)
{
    beats.enter(GetTickCount64());
    __try {
        update(stage);
    } __finally {
        beats.leave(GetTickCount64());
    }
}

}
