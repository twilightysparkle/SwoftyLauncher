#pragma once
#include <zstd.h>

#include <cstddef>
#include <cstdint>
#include <cstring>
#include <memory>
#include <vector>

// A save slot holds its career as the game wrote it: the career bag as one zstd frame with no content size
// (Game_SaveSlotManager_SerialiseSlot, Game_SaveSlotManager_ReadSlotPropertyBag). The frame may follow a short
// stream header, as the profile's does.

namespace career::slot_data {

constexpr size_t MAX_HEADER = 32;
constexpr size_t CHUNK = 1u << 18;
constexpr size_t MAX_PLAIN = 64u << 20;

// False when the bytes hold no whole frame of at most MAX_PLAIN bytes.
inline bool unpack(const uint8_t *d, size_t n, std::vector<uint8_t> &out)
{
    static constexpr uint8_t MAGIC[4] = {0x28, 0xb5, 0x2f, 0xfd};
    size_t at = 0;
    while (at <= MAX_HEADER && at + sizeof MAGIC <= n && std::memcmp(d + at, MAGIC, sizeof MAGIC))
        ++at;
    if (at > MAX_HEADER || at + sizeof MAGIC > n)
        return false;
    std::unique_ptr<ZSTD_DStream, size_t (*)(ZSTD_DStream *)> stream(ZSTD_createDStream(), ZSTD_freeDStream);
    if (!stream)
        return false;
    ZSTD_inBuffer in{d + at, n - at, 0};
    out.clear();
    for (size_t left = 1; left;) {
        const size_t had = out.size();
        if (had >= MAX_PLAIN)
            return false;
        out.resize(had + CHUNK);
        ZSTD_outBuffer to{out.data() + had, CHUNK, 0};
        left = ZSTD_decompressStream(stream.get(), &to, &in);
        out.resize(had + to.pos);
        if (ZSTD_isError(left) || (left && in.pos == in.size && to.pos < CHUNK))
            return false;
    }
    return true;
}

}
