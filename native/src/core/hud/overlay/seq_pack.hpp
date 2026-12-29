#pragma once

// The checks on a .swseq frame pack (a video for the overlay, version 1) before any of it is used: the header and
// index when it opens, and each JPEG frame before it is decoded. A pack is untrusted input.

#include <array>
#include <cstddef>
#include <cstdint>
#include <cstring>
#include <vector>

namespace hud::seq {

struct Header {
    uint32_t width, height, fps_num, fps_den, count;
    uint64_t index_offset, data_offset, file_size;
};

struct Frame {
    uint64_t offset;
    uint32_t size, crc;
};

enum class PackError : uint8_t {
    ok,
    short_file,
    magic,
    header_size,
    dimensions,
    fps,
    count,
    flags,
    layout,
    file_size,
    too_big,
    frame_size,
    frame_bounds,
    frame_order
};

enum class FrameError : uint8_t { ok, crc, soi, sof_missing, precision, components, dimensions, eoi, walk };

inline constexpr size_t HEADER_SIZE = 64;
inline constexpr size_t INDEX_ENTRY = 16;
inline constexpr uint64_t MAX_FILE = 600ull * 1024 * 1024;
inline constexpr uint64_t MAX_FRAME = 2ull * 1024 * 1024;
inline constexpr size_t MAX_WALK = 64 * 1024;
inline constexpr uint32_t MAX_COUNT = 1500;
inline constexpr uint32_t WIDTH = 1920;
inline constexpr uint32_t HEIGHT = 1080;
inline constexpr uint32_t FPS_NUM = 50;
inline constexpr uint32_t FPS_DEN = 1;
inline constexpr uint64_t MIN_FRAME = 4;
inline constexpr uint32_t SOF_LENGTH = 17;
inline constexpr std::array<uint8_t, 8> MAGIC{0x53, 0x57, 0x53, 0x45, 0x51, 0x00, 0x00, 0x01};

namespace detail {

inline uint32_t le32(const uint8_t *p)
{
    return uint32_t(p[0]) | (uint32_t(p[1]) << 8) | (uint32_t(p[2]) << 16) | (uint32_t(p[3]) << 24);
}

inline uint64_t le64(const uint8_t *p) { return uint64_t(le32(p)) | (uint64_t(le32(p + 4)) << 32); }

inline uint32_t be16(const uint8_t *p) { return (uint32_t(p[0]) << 8) | uint32_t(p[1]); }

constexpr std::array<uint32_t, 256> make_crc_table()
{
    std::array<uint32_t, 256> table{};
    for (uint32_t i = 0; i < 256; ++i) {
        uint32_t c = i;
        for (int k = 0; k < 8; ++k) {
            c = (c & 1u) ? (0xEDB88320u ^ (c >> 1)) : (c >> 1);
        }
        table[i] = c;
    }
    return table;
}

inline constexpr std::array<uint32_t, 256> CRC_TABLE = make_crc_table();

inline bool is_standalone(uint8_t marker) { return marker == 0x01 || (marker >= 0xD0 && marker <= 0xD7); }

inline bool is_sof_supported(uint8_t marker) { return marker == 0xC0; }

inline bool is_sof_unsupported(uint8_t marker)
{
    switch (marker) {
    case 0xC1:
    case 0xC2:
    case 0xC3:
    case 0xC5:
    case 0xC6:
    case 0xC7:
    case 0xC9:
    case 0xCA:
    case 0xCB:
    case 0xCD:
    case 0xCE:
    case 0xCF:
        return true;
    default:
        return false;
    }
}

} // namespace detail

inline uint32_t crc32(const uint8_t *p, size_t n)
{
    uint32_t c = 0xFFFFFFFFu;
    for (size_t i = 0; i < n; ++i) {
        c = detail::CRC_TABLE[(c ^ p[i]) & 0xFFu] ^ (c >> 8);
    }
    return c ^ 0xFFFFFFFFu;
}

inline const char *describe(PackError e)
{
    switch (e) {
    case PackError::ok:
        return "ok";
    case PackError::short_file:
        return "file or header too short";
    case PackError::magic:
        return "bad magic";
    case PackError::header_size:
        return "header size is not 64";
    case PackError::dimensions:
        return "not 1920x1080";
    case PackError::fps:
        return "not 50 fps";
    case PackError::count:
        return "frame count out of range";
    case PackError::flags:
        return "flags or reserved field not zero";
    case PackError::layout:
        return "index or data offset wrong";
    case PackError::file_size:
        return "file size field differs from real size";
    case PackError::too_big:
        return "file larger than 600 MiB";
    case PackError::frame_size:
        return "frame size out of range";
    case PackError::frame_bounds:
        return "frame outside the file";
    case PackError::frame_order:
        return "frames not packed in order";
    }
    return "unknown pack error";
}

inline const char *describe(FrameError e)
{
    switch (e) {
    case FrameError::ok:
        return "ok";
    case FrameError::crc:
        return "crc mismatch";
    case FrameError::soi:
        return "not a JPEG start";
    case FrameError::sof_missing:
        return "no baseline SOF0 before SOS";
    case FrameError::precision:
        return "precision not 8";
    case FrameError::components:
        return "components not 3";
    case FrameError::dimensions:
        return "dimensions differ from header";
    case FrameError::eoi:
        return "missing FF D9 end";
    case FrameError::walk:
        return "bad marker walk";
    }
    return "unknown frame error";
}

inline PackError read_header(const uint8_t *p, size_t n, uint64_t real_size, Header &out)
{
    if (n < HEADER_SIZE) {
        return PackError::short_file;
    }
    if (std::memcmp(p, MAGIC.data(), MAGIC.size()) != 0) {
        return PackError::magic;
    }
    if (detail::le32(p + 8) != HEADER_SIZE) {
        return PackError::header_size;
    }
    Header h{};
    h.width = detail::le32(p + 12);
    h.height = detail::le32(p + 16);
    h.fps_num = detail::le32(p + 20);
    h.fps_den = detail::le32(p + 24);
    h.count = detail::le32(p + 28);
    const uint32_t flags = detail::le32(p + 32);
    const uint32_t reserved = detail::le32(p + 36);
    h.index_offset = detail::le64(p + 40);
    h.data_offset = detail::le64(p + 48);
    h.file_size = detail::le64(p + 56);

    if (h.width != WIDTH || h.height != HEIGHT) {
        return PackError::dimensions;
    }
    if (h.fps_num != FPS_NUM || h.fps_den != FPS_DEN) {
        return PackError::fps;
    }
    if (h.count < 1 || h.count > MAX_COUNT) {
        return PackError::count;
    }
    if (flags != 0 || reserved != 0) {
        return PackError::flags;
    }
    if (h.index_offset != HEADER_SIZE || h.data_offset != HEADER_SIZE + INDEX_ENTRY * uint64_t(h.count)) {
        return PackError::layout;
    }
    if (h.file_size > MAX_FILE) {
        return PackError::too_big;
    }
    if (h.file_size != real_size) {
        return PackError::file_size;
    }
    if (h.file_size < h.data_offset + MIN_FRAME * h.count) {
        return PackError::short_file;
    }
    out = h;
    return PackError::ok;
}

inline PackError read_index(const uint8_t *p, size_t n, const Header &h, std::vector<Frame> &out)
{
    out.clear();
    if (h.count < 1 || h.count > MAX_COUNT) {
        return PackError::count;
    }
    if (n < INDEX_ENTRY * uint64_t(h.count)) {
        return PackError::short_file;
    }
    out.reserve(h.count);
    uint64_t expected = h.data_offset;
    for (uint32_t i = 0; i < h.count; ++i) {
        const uint8_t *e = p + INDEX_ENTRY * size_t(i);
        const Frame f{detail::le64(e), detail::le32(e + 8), detail::le32(e + 12)};
        if (f.size < 4 || f.size > MAX_FRAME) {
            return PackError::frame_size;
        }
        if (f.offset < h.data_offset || f.size > h.file_size || f.offset > h.file_size - f.size) {
            return PackError::frame_bounds;
        }
        if (f.offset != expected) {
            return PackError::frame_order;
        }
        expected = f.offset + f.size;
        out.push_back(f);
    }
    if (expected != h.file_size) {
        return PackError::frame_order;
    }
    return PackError::ok;
}

inline FrameError locate_sof(const uint8_t *p, size_t n, size_t &sof_at)
{
    const size_t limit = n < MAX_WALK ? n : MAX_WALK;
    const FrameError exhausted = n > MAX_WALK ? FrameError::walk : FrameError::sof_missing;
    size_t pos = 2;
    while (true) {
        if (pos >= limit) {
            return exhausted;
        }
        if (p[pos] != 0xFF) {
            return FrameError::walk;
        }
        while (pos < limit && p[pos] == 0xFF) {
            ++pos;
        }
        if (pos >= limit) {
            return exhausted;
        }
        const uint8_t marker = p[pos++];
        if (marker == 0x00 || marker == 0xD8) {
            return FrameError::walk;
        }
        if (marker == 0xD9 || marker == 0xDA) {
            return FrameError::sof_missing;
        }
        if (detail::is_standalone(marker)) {
            continue;
        }
        if (pos + 2 > limit) {
            return FrameError::walk;
        }
        const size_t length = detail::be16(p + pos);
        if (length < 2 || length > limit - pos) {
            return FrameError::walk;
        }
        if (detail::is_sof_supported(marker)) {
            sof_at = pos;
            return FrameError::ok;
        }
        if (detail::is_sof_unsupported(marker)) {
            return FrameError::sof_missing;
        }
        pos += length;
    }
}

inline FrameError check_sof(const uint8_t *p, size_t at, uint32_t width, uint32_t height)
{
    if (detail::be16(p + at) != SOF_LENGTH) {
        return FrameError::walk;
    }
    if (p[at + 2] != 8) {
        return FrameError::precision;
    }
    if (p[at + 7] != 3) {
        return FrameError::components;
    }
    if (detail::be16(p + at + 3) != height || detail::be16(p + at + 5) != width) {
        return FrameError::dimensions;
    }
    return FrameError::ok;
}

inline FrameError check_frame(const uint8_t *p, size_t n, uint32_t crc, uint32_t width, uint32_t height)
{
    if (crc32(p, n) != crc) {
        return FrameError::crc;
    }
    if (n < 3 || p[0] != 0xFF || p[1] != 0xD8 || p[2] != 0xFF) {
        return FrameError::soi;
    }
    size_t sof_at = 0;
    if (const FrameError e = locate_sof(p, n, sof_at); e != FrameError::ok) {
        return e;
    }
    if (const FrameError e = check_sof(p, sof_at, width, height); e != FrameError::ok) {
        return e;
    }
    if (p[n - 2] != 0xFF || p[n - 1] != 0xD9) {
        return FrameError::eoi;
    }
    return FrameError::ok;
}

} // namespace hud::seq
