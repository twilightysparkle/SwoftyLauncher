#pragma once

#include <cstddef>
#include <cstdint>

// An addon that wraps the message constructor installs before the core's popup setup, so the check of its first
// bytes reads through hooks: original(i) is the game's own byte at offset i, or -1 where nothing wrote over it.

namespace frontend::popup {

template <class Original> bool head_matches(const uint8_t *live, const uint8_t *want, size_t n, Original original)
{
    for (size_t i = 0; i < n; i++) {
        int under = original(i);
        if ((under >= 0 ? static_cast<uint8_t>(under) : live[i]) != want[i])
            return false;
    }
    return true;
}

}
