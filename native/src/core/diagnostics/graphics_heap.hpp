#pragma once

#include <cstddef>

namespace runtime {

// Hooks the game's two CreateHeap calls (graphics_heap.cpp).
void graphics_heap_setup();

// Logs the heaps that failed since the last call. Only the load-stall thread calls this and graphics_heap_report.
void graphics_heap_poll();

// Logs what is outstanding, then writes the freeze report's line about it into out and returns its length.
size_t graphics_heap_report(char *out, size_t cap);

}
