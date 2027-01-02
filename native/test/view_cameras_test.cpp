// Host-native unit test for the core's camera description access (native/src/core/frontend/view_cameras_logic.hpp).
// Built and run by native/test/run_tests.sh view_cameras.

#include "core/frontend/view_cameras_logic.hpp"

#include <cstdint>
#include <cstdio>
#include <cstring>
#include <vector>

namespace fv = frontend::view;

static int failed = 0;

static void expect(bool ok, const char *what)
{
    std::printf("%s: %s\n", ok ? "ok  " : "FAIL", what);
    if (!ok)
        failed++;
}

struct Cameras {
    uint32_t view;
    void *view_object, *camera, *camera_nj;
};

struct Camera {
    float near_plane, far_plane, projection[16], world_to_view[16], camera_to_world[16];
};

static uint64_t at(const void *p) { return reinterpret_cast<uintptr_t>(p); }

int main()
{
    constexpr uint64_t SET = 0x200000000, OBJECTS = 0x300000000;
    std::vector<uint64_t> set(fv::SET_VIEWS / 8 + 28, 0);
    for (uint64_t slot = 0; slot < 28; ++slot)
        set[fv::SET_VIEWS / 8 + slot] = OBJECTS + slot * 0x810;
    auto slots = [&](uint64_t from, uint64_t &to) {
        if (from < SET || from + sizeof to > SET + set.size() * 8)
            return false;
        std::memcpy(&to, reinterpret_cast<const char *>(set.data()) + (from - SET), sizeof to);
        return true;
    };

    Cameras got{};
    for (uint64_t view = 0; view < 2; ++view) {
        const uint64_t pr = OBJECTS + (6 + view) * 0x810;
        expect(fv::view_cameras(slots, SET, view, pr, &got) && got.view == view && at(got.view_object) == pr &&
                   at(got.camera) == OBJECTS + view * 0x810 + 0x10 && at(got.camera_nj) == OBJECTS + (2 + view) * 0x810 + 0x10,
               "a view's cameras are the descriptions in slots view, 2 + view of the object in slot 6 + view");
    }
    const Cameras kept = got;
    auto refused = [&](uint64_t from, uint64_t view, uint64_t object, const char *what) {
        Cameras out = kept;
        expect(!fv::view_cameras(slots, from, view, object, &out) && std::memcmp(&out, &kept, sizeof out) == 0, what);
    };
    refused(SET, 2, OBJECTS + 8 * 0x810, "there is no third view");
    refused(SET, 0, OBJECTS, "an object that is not the view's camera%u_pr is refused");
    refused(SET, 0, OBJECTS + 7 * 0x810, "another view's object is refused");
    refused(0, 0, OBJECTS + 6 * 0x810, "no view set");
    refused(SET + 0x1000000, 0, OBJECTS + 6 * 0x810, "a view set that cannot be read");
    set[fv::SET_VIEWS / 8 + 2] = 0;
    refused(SET, 0, OBJECTS + 6 * 0x810, "an empty camera_nj slot");

    constexpr uint64_t DESC = 0x400000000;
    std::vector<float> desc(0x150 / 4);
    for (size_t i = 0; i < desc.size(); ++i)
        desc[i] = float(i);
    auto read = [&](uint64_t from, auto &to) {
        if (from < DESC || from + sizeof to > DESC + desc.size() * 4)
            return false;
        std::memcpy(&to, reinterpret_cast<const char *>(desc.data()) + (from - DESC), sizeof to);
        return true;
    };
    auto write = [&](uint64_t to, const auto &from) {
        if (to < DESC || to + sizeof from > DESC + desc.size() * 4)
            return false;
        std::memcpy(reinterpret_cast<char *>(desc.data()) + (to - DESC), &from, sizeof from);
        return true;
    };

    Camera camera{};
    expect(fv::camera_read(read, DESC, &camera) && camera.near_plane == 0x2c / 4 && camera.far_plane == 0x30 / 4,
           "the clip distances are at +0x2c and +0x30");
    expect(camera.projection[0] == 0x70 / 4 && camera.world_to_view[0] == 0xb0 / 4 && camera.camera_to_world[0] == 0xf0 / 4 &&
               camera.camera_to_world[12] == 0x120 / 4 && camera.camera_to_world[15] == 0x12c / 4,
           "the three matrices follow each other from +0x70");

    const std::vector<float> before = desc;
    camera.near_plane = -1;
    camera.projection[0] = -2;
    camera.camera_to_world[15] = -3;
    expect(fv::camera_write(write, DESC, &camera) && desc[0x70 / 4] == -2 && desc[0x12c / 4] == -3, "the matrices are written");
    bool outside = true;
    for (size_t i = 0; i < desc.size(); ++i)
        if (i < 0x70 / 4 || i >= 0x130 / 4)
            outside = outside && desc[i] == before[i];
    expect(outside, "nothing outside +0x70 to +0x12f changes, the clip distances included");

    Camera held{};
    held.near_plane = 9;
    expect(!fv::camera_read(read, 0, &held) && !fv::camera_read(read, DESC + 0x1000000, &held) && held.near_plane == 9,
           "a description that cannot be read leaves the output as it was");
    expect(!fv::camera_write(write, 0, &camera) && !fv::camera_write(write, DESC + 0x1000000, &camera),
           "a description that cannot be written is refused");

    std::printf("%s\n", failed ? "FAILED" : "all passed");
    return failed ? 1 : 0;
}
