#pragma once
#include <cstddef>
#include <cstdint>

// How the live state copies game memory. It makes hundreds of small reads a frame, and ReadProcessMemory costs a system
// call each. A small read asks the core's page table first (readable) and copies in this process with faults caught
// (copy). Everything else goes through ReadProcessMemory (system): a large read, a page the table refuses, and a page
// that went away between the check and the copy, so a read succeeds exactly when it did with ReadProcessMemory alone.
namespace swofty_core::live {

inline constexpr size_t COPY_MAX = 512;
// A fault inside a large memcpy of the core's runtime cannot be dispatched under Wine, so each guarded copy stays small.
inline constexpr size_t COPY_STEP = 64;

template <class Readable, class Copy, class System>
bool copy_game(uintptr_t at, void *dst, size_t n, Readable readable, Copy copy, System system)
{
    if (n > COPY_MAX || !readable(at, n))
        return system(at, dst, n);
    auto *out = static_cast<unsigned char *>(dst);
    for (size_t done = 0; done < n; done += COPY_STEP)
        if (!copy(out + done, at + done, n - done < COPY_STEP ? n - done : COPY_STEP))
            return system(at, dst, n);
    return true;
}

}
