#pragma once
#include <atomic>
#include <cstddef>
#include <cstdint>
#include <cstring>

namespace runtime::compound_notice {

constexpr uint32_t ARGS_AT = 0x10;
constexpr uint32_t FIRST_ARG_AT = 0x08;
constexpr size_t EPILOGUE_SEARCH = 0x600;

inline bool message_unreadable(uint64_t first_at_8, uint64_t args_at_10, uint32_t mode)
{
    return args_at_10 == 0 || (mode == 0 && first_at_8 == 0);
}

inline bool message_unreadable(const void *message, uint32_t mode)
{
    uint64_t first = 0, args = 0;
    if (!message)
        return true;
    std::memcpy(&first, static_cast<const uint8_t *>(message) + FIRST_ARG_AT, sizeof first);
    std::memcpy(&args, static_cast<const uint8_t *>(message) + ARGS_AT, sizeof args);
    return message_unreadable(first, args, mode);
}

constexpr uint8_t EPILOGUE[] = {0x90, 0x48, 0x81, 0xc4, 0x88, 0x00, 0x00, 0x00, 0x5b,
                                0x5d, 0x5f, 0x5e, 0x41, 0x5e, 0x41, 0x5f, 0xc3};

inline size_t epilogue_offset(const uint8_t *code, size_t len)
{
    if (len < sizeof EPILOGUE)
        return SIZE_MAX;
    for (size_t i = 0; i + sizeof EPILOGUE <= len; i++)
        if (std::memcmp(code + i, EPILOGUE, sizeof EPILOGUE) == 0)
            return i;
    return SIZE_MAX;
}

struct Tally {
    std::atomic<uint64_t> skipped{0};

    bool first() { return skipped.fetch_add(1, std::memory_order_relaxed) == 0; }
};

}
