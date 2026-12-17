#pragma once
#include <cstddef>
#include <cstdint>
#include <set>
#include <string>
#include <string_view>
#include <vector>

#include "sites.h"

// The core's own database of game sites (native/f1m/re/db, compiled in as sites.h by tools/sites.py): the builds it
// knows, and the rows its capabilities need, each of which must match exactly once on the running build and resolve
// to a target inside the exe's image.
namespace f1m {

// The known build with this SHA-256, or nullptr: on any other exe every capability is unavailable: build.
const SwoftyF1mKnownBuild *known_build(std::string_view sha256);

// "Steam 1.11.0, Epic 1.10.0", for the log.
std::string known_build_names();

// The known build whose image has this SizeOfImage and PE timestamp, or nullptr: the same image in another file (one
// with no image size on record never matches).
const SwoftyF1mKnownBuild *twin_build(uint32_t image_size, uint32_t pe_timestamp);

// Why a row with a signature for this build did not match in the image: the one reason a later scan may change, as
// the game unpacks or finishes writing its code.
inline constexpr const char *ROW_NO_MATCH = "no match on this build";

struct Section {
    std::string name;
    const uint8_t *start = nullptr;
    size_t size = 0;
    // The section's offset in the image, for a row the build file gives as a target with no pattern.
    uintptr_t rva = 0;
};

struct RowResult {
    std::string id;
    // Where the pattern matched, the instruction the row is about (the match plus its anchor for an `addr` row, the
    // instruction at `insn` otherwise), and what the row resolves to: the function, global or patch site.
    uintptr_t match = 0;
    uintptr_t site = 0;
    uintptr_t address = 0;
    // The target is a Denuvo jmp thunk: call it like the function, and hook it with a 5-byte jmp.
    bool thunk = false;
    // Empty when the row resolved; else why not.
    std::string why;
};

// The rows as `build` has them (its section names for the analysed ones, its overrides over the analysed rows, no
// scan for the rows its file lists as not resolving), each resolved in `sections`, the running exe's image.
// With `only` given, just those rows are scanned (the others come back not found); every other result is as for the
// whole scan.
std::vector<RowResult> resolve_rows(const SwoftyF1mKnownBuild &build, const std::vector<Section> &sections,
                                    const std::set<std::string> *only = nullptr);

// Each row's match in `sections` (the running exe's image), resolved by its kind.
std::vector<RowResult> resolve_rows(const SwoftyF1mSiteRow *rows, size_t count, const std::vector<Section> &sections);
// The rows of the shipped database: signatures.json's, then pending.tsv's.
size_t site_row_count();

} // namespace f1m
