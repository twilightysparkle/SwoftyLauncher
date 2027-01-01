// Host-native unit test for the core's view eye read (native/src/core/frontend/view_eye_logic.hpp).
// Built and run by native/test/run_tests.sh view_eye.

#include "core/frontend/view_eye_logic.hpp"

#include <cstdint>
#include <cstdio>
#include <cstring>
#include <limits>
#include <vector>

namespace fv = frontend::view;

static int failed = 0;

static void expect(bool ok, const char *what)
{
    std::printf("%s: %s\n", ok ? "ok  " : "FAIL", what);
    if (!ok)
        failed++;
}

int main()
{
    constexpr uint64_t AT = 0x146045d20;
    std::vector<float> blocks(fv::VIEWS * fv::BLOCK / sizeof(float), 0.0f);
    for (uint32_t v = 0; v < fv::VIEWS; ++v)
        for (int i = 0; i < 4; ++i)
            blocks[v * 64 + 60 + i] = i < 3 ? float(v * 10 + i + 1) : 1.0f;

    int reads = 0;
    auto read = [&](uint64_t at, float (&to)[4]) {
        reads++;
        if (at < AT || at + sizeof to > AT + blocks.size() * sizeof(float))
            return false;
        std::memcpy(to, reinterpret_cast<const char *>(blocks.data()) + (at - AT), sizeof to);
        return true;
    };

    float eye[3] = {};
    expect(fv::view_eye(read, AT, 0, eye) && eye[0] == 1 && eye[1] == 2 && eye[2] == 3, "the first view's eye is at +0xf0");
    expect(fv::view_eye(read, AT, 3, eye) && eye[0] == 31 && eye[2] == 33, "a view's block is 0x100 long");

    float kept[3] = {7, 8, 9};
    reads = 0;
    expect(!fv::view_eye(read, AT, fv::VIEWS, kept) && !fv::view_eye(read, 0, 0, kept) && !fv::view_eye(read, AT, 0, nullptr) &&
               reads == 0,
           "no view past the fourth, no table and no output read nothing");
    expect(!fv::view_eye(read, AT + 0x1000000, 0, kept) && kept[0] == 7 && kept[2] == 9,
           "a read that fails leaves the output as it was");

    auto refused = [&](const char *what) {
        float out[3] = {7, 8, 9};
        expect(!fv::view_eye(read, AT, 1, out) && out[0] == 7 && out[1] == 8 && out[2] == 9, what);
    };
    const std::vector<float> good = blocks;
    blocks.assign(blocks.size(), 0.0f);
    refused("a block the game has not written is refused");
    for (int i = 0; i < 3; ++i) {
        blocks = good;
        blocks[64 + 60 + i] = std::numeric_limits<float>::quiet_NaN();
        refused("a NaN coordinate is refused");
        blocks[64 + 60 + i] = -std::numeric_limits<float>::infinity();
        refused("an infinite coordinate is refused");
    }
    for (float w : {0.0f, 0.999f, -1.0f, std::numeric_limits<float>::quiet_NaN()}) {
        blocks = good;
        blocks[64 + 63] = w;
        refused("a w other than 1 is refused");
    }
    blocks = good;
    expect(fv::view_eye(read, AT, 1, eye) && eye[0] == 11 && eye[2] == 13, "a written block reads again");

    std::printf("%s\n", failed ? "FAILED" : "all passed");
    return failed ? 1 : 0;
}
