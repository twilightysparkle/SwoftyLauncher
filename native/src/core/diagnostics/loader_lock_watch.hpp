#pragma once

#include <atomic>

namespace runtime {

// The thread holding Windows' loader lock, 0 when it is free. Read from the PEB: it takes no lock and asks the loader
// nothing.
unsigned long loader_lock_owner(long &recursion);

// Starts the watch's own thread (loader_lock_watch_logic.hpp); called once, while the loader lock is free to start a
// thread with. started turns true at the main menu or a session. SWOFTY_LOADER_LOCK_WATCH=0 turns it off.
void loader_lock_watch_start(const std::atomic<bool> &started);
// The watch's thread id, 0 when it is off.
unsigned long loader_lock_watch_thread();

}
