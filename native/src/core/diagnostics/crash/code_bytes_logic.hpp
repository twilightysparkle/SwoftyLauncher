#pragma once

#include <algorithm>
#include <cstddef>
#include <cstdint>
#include <cstring>

// The parts of the crash report's Game code section that read no process state, which test/code_bytes_test.cpp pins: the
// exe file's headers, where a piece of the image lies in the file, how much of a function is shown, and the direct call
// before a return address. Nothing here allocates.
namespace crash::code_bytes {

constexpr uint32_t SHOWN = 512, COMPARED = 16384;
constexpr int FUNCTIONS = 12, ROWS = 4;
constexpr uint32_t AFTER_CALL = 64;

struct Span {
    uint32_t from = 0, to = 0;
    uint32_t size() const { return to - from; }
};

// At most size bytes of the function [begin, end), three quarters of them before at. begin <= at < end.
inline Span window(uint32_t begin, uint32_t end, uint32_t at, uint32_t size)
{
    if (end - begin <= size)
        return {begin, end};
    uint32_t before = size / 4 * 3, from = at - begin > before ? at - before : begin;
    from = std::min(from, end - size);
    return {from, from + size};
}

struct Section {
    uint32_t rva, raw, raw_size;
};

struct Image {
    static constexpr int CAPACITY = 64;
    uint32_t stamp = 0, size = 0;
    uint64_t base = 0;
    int nsections = 0;
    Section sections[CAPACITY];
};

template <class T> T at(const uint8_t *b, size_t o)
{
    T v;
    memcpy(&v, b + o, sizeof v);
    return v;
}

// The headers of a 64-bit exe from the first n bytes of its file; false when they are not all there.
inline bool parse(const uint8_t *b, size_t n, Image &out)
{
    if (n < 64 || at<uint16_t>(b, 0) != 0x5a4d)
        return false;
    size_t pe = at<uint32_t>(b, 60);
    if (pe > n || n - pe < 24 + 112 || at<uint32_t>(b, pe) != 0x4550 || at<uint16_t>(b, pe + 24) != 0x20b)
        return false;
    int count = at<uint16_t>(b, pe + 6);
    size_t table = pe + 24 + at<uint16_t>(b, pe + 20);
    if (count > Image::CAPACITY || table > n || n - table < size_t(count) * 40)
        return false;
    out.stamp = at<uint32_t>(b, pe + 8);
    out.base = at<uint64_t>(b, pe + 24 + 24);
    out.size = at<uint32_t>(b, pe + 24 + 56);
    out.nsections = count;
    for (int i = 0; i < count; i++) {
        size_t s = table + size_t(i) * 40;
        uint32_t used = at<uint32_t>(b, s + 8), raw_size = at<uint32_t>(b, s + 16);
        out.sections[i] = {at<uint32_t>(b, s + 12), at<uint32_t>(b, s + 20), used ? std::min(used, raw_size) : raw_size};
    }
    return true;
}

// Where the image's bytes [rva, rva + n) lie in the file; false when not all of them come from one section's file data.
inline bool file_offset(const Image &image, uint32_t rva, uint32_t n, uint64_t &out)
{
    for (int i = 0; i < image.nsections; i++) {
        const Section &s = image.sections[i];
        if (rva < s.rva || rva - s.rva >= s.raw_size)
            continue;
        if (n > s.raw_size - (rva - s.rva))
            return false;
        out = uint64_t(s.raw) + (rva - s.rva);
        return true;
    }
    return false;
}

// The function a direct call (E8 rel32) right before the return address ret goes to, 0 when b holds no such call.
inline uint64_t direct_call(const uint8_t b[5], uint64_t ret) { return b[0] == 0xe8 ? ret + int64_t(at<int32_t>(b, 1)) : 0; }

// Whether the return address found just below rsp can be the last call before rip: rip follows it closely in the same
// function [begin, end).
inline bool returned_from(uint64_t ret, uint64_t rip, uint64_t begin, uint64_t end)
{
    return ret > begin && ret <= rip && rip < end && rip - ret <= AFTER_CALL;
}

// A function's bytes in memory against the file's, a chunk at a time: how many differ and the first rows that do.
struct Difference {
    struct Row {
        uint32_t rva;
        uint8_t memory[16], file[16];
        int n;
    };
    uint32_t checked = 0, bytes = 0, first = 0;
    int nrows = 0;
    Row rows[ROWS];

    void add(uint32_t rva, const uint8_t *memory, const uint8_t *file, uint32_t n)
    {
        checked += n;
        for (uint32_t i = 0; i < n; i += 16) {
            uint32_t len = std::min<uint32_t>(16, n - i), differ = 0;
            for (uint32_t k = i; k < i + len; k++)
                if (memory[k] != file[k]) {
                    if (!bytes && !differ)
                        first = rva + k;
                    differ++;
                }
            if (differ && nrows < ROWS) {
                Row &r = rows[nrows++];
                r.rva = rva + i;
                r.n = int(len);
                memcpy(r.memory, memory + i, len);
                memcpy(r.file, file + i, len);
            }
            bytes += differ;
        }
    }
};

}
