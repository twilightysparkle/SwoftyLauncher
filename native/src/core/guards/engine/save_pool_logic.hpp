#pragma once

#include <cstddef>
#include <cstdint>
#include <cstdio>
#include <cstring>
#include <string>

namespace runtime::save_pool {

constexpr uint64_t kMiB = 1048576;
constexpr char kHeapName[] = "SAVE_TEMP_ALLOC";
constexpr size_t kHeapNameAt = 0x58;
constexpr size_t kPoolFlags = 0x80;
constexpr size_t kPoolSize = 0xa0;
constexpr uint32_t kFlagFatal = 1;

// The header the heap keeps in front of a block: its answer is that much short of the whole.
constexpr uint64_t kHeader = 16;
// What has to be left besides a smaller pool: the save's write buffer (14 to 25 MiB) and what other threads take meanwhile.
constexpr uint64_t kRoom = 64 * kMiB;
// With this much left besides the whole pool nothing is tried.
constexpr uint64_t kPlenty = 128 * kMiB;
// The heap has 75 MiB in the game's own files; it commits in steps of up to 2 MiB.
constexpr uint64_t kLeast = 76 * kMiB;
constexpr uint64_t kSizes[] = {384 * kMiB, 256 * kMiB, 192 * kMiB, 128 * kMiB, kLeast};
// No further size is tried after this long: a refused commit can make Windows grow the page file first.
constexpr uint64_t kMostMs = 250;

struct System {
    // What Windows can still commit; false when it cannot be read.
    bool (*left)(uint64_t &bytes);
    // Whether Windows commits that much now. The memory is given back at once.
    bool (*commits)(uint64_t bytes);
    uint64_t (*now_ms)();
};

struct Fit {
    uint64_t give = 0;
    bool reduced = false;
    // Whether the size given was committed in a try.
    bool fits = true;
    uint64_t left = 0;
    int tries = 0;
    uint64_t ms = 0;
};

// The size the heap answers when its largest free block is `full`.
inline Fit fit(uint64_t full, const System &windows)
{
    Fit f;
    f.give = full;
    if (full <= kLeast || !windows.left(f.left) || f.left >= full + kPlenty)
        return f;
    uint64_t began = windows.now_ms();
    f.tries = 1;
    // Where the whole block commits, the save has the pool it has in the game without this guard.
    if (windows.commits(full))
        return f;
    f.reduced = true;
    f.fits = false;
    f.give = kLeast - kHeader;
    for (uint64_t size : kSizes) {
        if (size >= full)
            continue;
        if (windows.now_ms() - began >= kMostMs)
            break;
        f.tries++;
        if (windows.commits(size + kRoom)) {
            f.give = size - kHeader;
            f.fits = true;
            break;
        }
    }
    f.ms = windows.now_ms() - began;
    return f;
}

// The game's code outside its memory code, which lies around the function that answers: its error reports and its size
// check ask too, and so does the core's crash report, from another module.
struct Callers {
    uint64_t image = 0, image_size = 0, function = 0;

    bool builds_a_pool(uint64_t from) const
    {
        uint64_t away = from > function ? from - function : function - from;
        return from - image < image_size && away > kMiB;
    }
};

inline bool is_save_heap(const char *name) { return name && std::strncmp(name, kHeapName, sizeof kHeapName) == 0; }

inline std::string mib(uint64_t bytes)
{
    char b[48];
    std::snprintf(b, sizeof b, "%.1f MiB", double(bytes) / double(kMiB));
    return b;
}

inline std::string fit_line(uint64_t full, const Fit &f)
{
    return "[saves] temp pool: Windows is short of memory (" + mib(f.left) + " left), so this save or load gets " + mib(f.give) +
           " instead of " + mib(full) + (f.fits ? "" : "; even that may not fit") + " (" + std::to_string(f.tries) +
           " sizes tried in " + std::to_string(f.ms) + " ms)";
}

}
