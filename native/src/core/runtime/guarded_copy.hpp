#pragma once
#include "core/runtime/pages.hpp"

#include <windows.h>

#include <cstdint>

namespace runtime {

// Copies a T of the game's memory through ReadProcessMemory: a page the game frees or protects at any moment gives false,
// never a fault. swofty::mem::read checks and then copies, and its answer is cached, so the page can go in between.
inline bool guarded_copy_bytes(uintptr_t at, void *out, size_t n)
{
    SIZE_T got = 0;
    return ReadProcessMemory(GetCurrentProcess(), reinterpret_cast<const void *>(at), out, n, &got) != 0 && got == n;
}

template <class T> bool guarded_copy(uintptr_t at, T &out) { return guarded_copy_bytes(at, &out, sizeof(T)); }

// The same for a write to the game's heap, only where the page is writable as it is: WriteProcessMemory would otherwise
// make a protected page writable for the moment of the write.
template <class T> bool guarded_store(uintptr_t at, const T &value)
{
    if (!pages::read_write_span(at, sizeof(T)))
        return false;
    SIZE_T put = 0;
    BOOL ok = WriteProcessMemory(GetCurrentProcess(), reinterpret_cast<void *>(at), &value, sizeof(T), &put);
    return ok != 0 && put == sizeof(T);
}

}
