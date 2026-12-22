#pragma once
#include <cstddef>
#include <cstdint>
#include <cstring>
#include <string>

namespace runtime::blank_element {

constexpr uint64_t EXIT_FROM_SITE = 0x28c;

constexpr uint8_t EXIT_BYTES[] = {0x48, 0x89, 0xf0, 0x48, 0x83, 0xc4, 0x48, 0x5b, 0x5d, 0x5f,
                                  0x5e, 0x41, 0x5c, 0x41, 0x5d, 0x41, 0x5e, 0x41, 0x5f, 0xc3};

inline bool is_exit(const void *bytes) { return std::memcmp(bytes, EXIT_BYTES, sizeof EXIT_BYTES) == 0; }

inline bool has_no_factory(uint64_t factory) { return factory == 0; }

inline bool has_no_element(uint64_t element) { return element == 0; }

constexpr size_t DEF_PARENT = 0x38, DEF_NAME = 0x50, DEF_CHILDREN = 0x138, DEF_TYPE = 0x150, DEF_ID = 0x160;
constexpr size_t DEF_BYTES = 0x170, TYPE_BYTES = 16, NAME_BYTES = 64, PATH_DEPTH = 16, CHILD_LIMIT = 256;

template <class T> inline T field(uintptr_t def, size_t at)
{
    T v;
    std::memcpy(&v, reinterpret_cast<const void *>(def + at), sizeof v);
    return v;
}

template <class Readable> std::string text(uintptr_t at, size_t limit, Readable readable)
{
    std::string out;
    while (at && out.size() < limit && readable(at + out.size(), 1)) {
        const char c = *reinterpret_cast<const char *>(at + out.size());
        if (!c)
            break;
        out += c >= 32 && c < 127 ? c : '?';
    }
    return out;
}

struct Definition {
    std::string name, type, path;
    uint32_t id = 0;
    unsigned blank = 0, siblings = 0;
};

template <class Readable> Definition describe(uintptr_t def, Readable readable)
{
    Definition d;
    if (!def || !readable(def, DEF_BYTES))
        return d;
    d.name = text(field<uintptr_t>(def, DEF_NAME), NAME_BYTES, readable);
    d.type = text(def + DEF_TYPE, TYPE_BYTES, readable);
    d.id = field<uint32_t>(def, DEF_ID);
    uintptr_t at = field<uintptr_t>(def, DEF_PARENT);
    if (at && readable(at, DEF_BYTES)) {
        const uintptr_t begin = field<uintptr_t>(at, DEF_CHILDREN), end = field<uintptr_t>(at, DEF_CHILDREN + 8);
        const size_t n = end > begin ? (end - begin) / DEF_BYTES : 0;
        if (n && n <= CHILD_LIMIT && readable(begin, n * DEF_BYTES)) {
            d.siblings = unsigned(n);
            for (size_t i = 0; i < n; i++)
                d.blank += !field<uint8_t>(begin + i * DEF_BYTES, DEF_TYPE);
        }
    }
    for (size_t depth = 0; depth < PATH_DEPTH && at && readable(at, DEF_BYTES); depth++) {
        std::string step = text(field<uintptr_t>(at, DEF_NAME), NAME_BYTES, readable);
        if (step.empty())
            step = "(" + text(at + DEF_TYPE, TYPE_BYTES, readable) + ")";
        d.path = d.path.empty() ? step : step + "/" + d.path;
        at = field<uintptr_t>(at, DEF_PARENT);
    }
    return d;
}

inline uint64_t case_key(const std::string &text)
{
    uint64_t h = 0xcbf29ce484222325ull;
    for (char c : text)
        h = (h ^ uint8_t(c)) * 0x100000001b3ull;
    return h;
}

struct Cases {
    static constexpr size_t LIMIT = 32;
    uint64_t seen[LIMIT] = {};
    size_t used = 0;

    bool first(uint64_t key)
    {
        for (size_t i = 0; i < used; i++)
            if (seen[i] == key)
                return false;
        if (used == LIMIT)
            return false;
        seen[used++] = key;
        return true;
    }
};

}
