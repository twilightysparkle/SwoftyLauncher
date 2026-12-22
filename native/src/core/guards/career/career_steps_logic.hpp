#pragma once
#include <cstddef>
#include <cstdint>
#include <cstdio>
#include <cstring>
#include <string>

namespace runtime::career_steps {

constexpr uint64_t ROW_BYTES = 0xa0;
constexpr size_t BRANCH_BYTES = 6, STEPS_SHOWN = 32;

// The start of the code that releases a step's two strings and takes the next step: mov rax,[rsp+0x38]; test rax,rax;
// je +0x33; lock dec word [rax+4].
constexpr uint8_t NEXT_STEP[] = {0x48, 0x8b, 0x44, 0x24, 0x38, 0x48, 0x85, 0xc0, 0x74, 0x33, 0x66, 0xf0, 0xff, 0x48, 0x04};

inline uint64_t rows(uint64_t begin, uint64_t end) { return end > begin ? (end - begin) / ROW_BYTES : 0; }

inline bool past(uint64_t row, uint64_t begin, uint64_t end) { return row >= rows(begin, end); }

// Where the je rel32 that ends at `site` goes, or 0 when the bytes before `site` are no forward je rel32.
inline uintptr_t branch_target(const uint8_t (&branch)[BRANCH_BYTES], uintptr_t site)
{
    int32_t rel;
    std::memcpy(&rel, branch + 2, sizeof rel);
    return branch[0] == 0x0f && branch[1] == 0x84 && rel > 0 ? site + uintptr_t(rel) : 0;
}

inline std::string hex(const uint8_t *steps, size_t n)
{
    std::string out;
    for (size_t i = 0; i < n && i < STEPS_SHOWN; i++) {
        char b[4];
        std::snprintf(b, sizeof b, i ? " %02x" : "%02x", unsigned(steps[i]));
        out += b;
    }
    return n > STEPS_SHOWN ? out + " ..." : out;
}

// One warning per setup. A setup is one wizard, until its list is back to its first step.
class Setups {
public:
    void filling(uintptr_t wizard, uint64_t row, uint64_t steps)
    {
        if (wizard != wizard_ || (row == 0 && steps <= 1)) {
            wizard_ = wizard;
            warned_ = false;
        }
    }

    bool warn()
    {
        const bool first = !warned_;
        warned_ = true;
        return first;
    }

private:
    uintptr_t wizard_ = 0;
    bool warned_ = false;
};

}
