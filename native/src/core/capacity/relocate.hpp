#pragma once

#include "core/capacity/relocate_logic.hpp"

#include <cstdint>
#include <span>

namespace swofty_core::capacity {

// Every relocation plan the core applies, in order (plans.cpp).
std::span<const Plan *const> plans();

// True once the plan was applied in this process.
bool applied(const Plan &p);

// For a plan's finish, once it put a hook at `at` whose jump covers `length` bytes: records them with the bytes every
// applied plan patched or hooked. False, logged, when any of them is another plan's, one of this plan's accessors or
// another hook of its finish; the finish then takes its hook out and returns false, which undoes the plan.
bool claim_hook(const Plan &p, const char *site, uint64_t at, uint64_t length);

// Where the owner byte at old_offset lives: its new offset when the plan was applied and moved it, else old_offset.
uint32_t offset_of(const Plan &p, uint32_t old_offset);

// An image owner's core block (0 for a heap owner or a plan that was not applied).
uint64_t block_of(const Plan &p);

// The extension tables of a heap owner at `owner` (lanes/COMMON.md item 11). x is the extension's index in
// p.extensions.
namespace ext {

// Slot id's address: in the stock table below the capacity, in the extension up to VEHICLES - 1 once the plan was
// applied, else null.
void *slot(const Plan &p, size_t x, uint64_t owner, uint32_t id);

// The owner the plan's ready hook last zeroed: the latest one allocated at the grown size, or 0 before the first (or
// when the plan was not applied). An owner the plan has not seen may be one allocated at the stock size, so a caller
// with a single owner checks it before touching its extensions.
uint64_t latest(const Plan &p);
// The table's total: the u64 in the extension's header once the plan was applied, else the game's count (0 for a table
// without a count).
uint64_t total(const Plan &p, size_t x, uint64_t owner);

// Sets the total in the header: the full count, stock slots included (the game's own count stays min(total, cap)).
// False when the plan was not applied or the table has no count.
bool set_total(const Plan &p, size_t x, uint64_t owner, uint64_t n);

// Zeroes the extension slots (ids cap to VEHICLES - 1), for a writer that starts the table over. False when the plan
// was not applied.
bool clear(const Plan &p, size_t x, uint64_t owner);

}

}
