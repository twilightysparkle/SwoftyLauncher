#pragma once

#include <cstdint>

namespace runtime::camera_target_key {

constexpr int LOG_FIRST = 3;

constexpr uint64_t BLOCK_BYTES = 64;

inline bool unbound(uint64_t key) { return key == 0; }

inline uint64_t key_to_read(uint64_t key, uint64_t zero_block) { return unbound(key) ? zero_block : key; }

}
