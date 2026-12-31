#pragma once
#include <windows.h>

#include <intrin.h>

#include <cstdint>

namespace f1m::crash {

// Bytes of the calling thread's stack still below the caller's frame. Inlined, and without a local, so that asking costs a
// handler no stack. The lowest page of a stack's reservation is never committed; on a stack the TEB does not describe
// there is no saying, and the answer is all of it.
__attribute__((always_inline)) inline uint64_t stack_room()
{
    const auto at = reinterpret_cast<uint64_t>(_AddressOfReturnAddress());
    const uint64_t bottom = __readgsqword(0x1478), end = bottom + 0x1000;
    return at >= end ? at - end : at >= bottom ? 0 : UINT64_MAX;
}

} // namespace f1m::crash
