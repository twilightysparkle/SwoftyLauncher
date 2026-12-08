#include "core/render/portraits/portrait_data.hpp"
#include "core/render/readback/pixels.hpp"

#include <cstdio>
#include <string>
#include <vector>

using namespace render::portraits;

namespace {

int failures = 0;

#define CHECK(c)                                                                                                                 \
    do {                                                                                                                         \
        if (!(c)) {                                                                                                              \
            std::printf("FAIL %s:%d %s\n", __FILE__, __LINE__, #c);                                                              \
            failures++;                                                                                                          \
        }                                                                                                                        \
    } while (0)

void names_the_pool_texture()
{
    bool srgb = true;
    CHECK(data::resource("eaid://game_rtt_tex_0012", &srgb) == "eaid://game_rtt_tex_0012" && !srgb);
    CHECK(data::resource("eaid://game_rtt_tex_0012.srv", &srgb) == "eaid://game_rtt_tex_0012" && !srgb);
    CHECK(data::resource("eaid://game_rtt_tex_0999_srgb.srv", &srgb) == "eaid://game_rtt_tex_0999" && srgb);
    CHECK(data::resource("eaid://game_rtt_tex_0000.image") == "eaid://game_rtt_tex_0000");
    CHECK(data::resource("D3D eaid://game_rtt_tex_0003") == "eaid://game_rtt_tex_0003");
    CHECK(!data::resource("eaid://game_rtt_tex_12"));
    CHECK(!data::resource("eaid://game_rtt_tex_00123"));
    CHECK(!data::resource("eaid://game_rtt_tex_0012.rtv"));
    CHECK(!data::resource("eaid://game_rtt_tex_00a2"));
    CHECK(!data::resource("xeaid://game_rtt_tex_0012"));
    CHECK(!data::resource("eaid://ego_package/rtt_mainRenderTarget_600_800"));
    CHECK(!data::resource(""));
}

void builds_the_view_model_path()
{
    auto p = data::path(0, 17, 0);
    CHECK(p && std::string(p->list) == "preloaded_drivers" && p->index == 17 && std::string(p->set) == "GridRundownLeft");
    p = data::path(1, 0, 1);
    CHECK(p && std::string(p->list) == "custom_drivers" && std::string(p->set) == "GridRundownRight");
    p = data::path(2, 3, 2);
    CHECK(p && std::string(p->list) == "network_drivers" && std::string(p->set) == "Broadcast");
    CHECK(!data::path(3, 0, 0) && !data::path(0, 0x3fff, 0) && !data::path(0, 1, 3));
}

void says_where_the_walk_stopped()
{
    auto p = *data::path(1, 3, 1);
    CHECK(data::leaf_path(p) == "custom_drivers[3].textures.GridRundownRight.Thumbnail");
    CHECK(data::miss(p, 0, 0, true) == "no custom_drivers in the view model");
    CHECK(data::miss(p, 1, 1, true) == "custom_drivers has 1 element(s), none at 3");
    CHECK(data::miss(p, 1, 0, false) == "custom_drivers is not a list");
    CHECK(data::miss(p, 2, 0, true) == "custom_drivers[3] has no textures");
    CHECK(data::miss(p, 3, 0, true) == "custom_drivers[3].textures has no GridRundownRight");
    CHECK(data::miss(p, 4, 0, true) == "custom_drivers[3].textures.GridRundownRight has no Thumbnail");
    CHECK(data::miss(p, 5, 0, true) == "custom_drivers[3].textures.GridRundownRight.Thumbnail is not a text leaf");
}

// The race load of a 2026-12-07 report (case 1579582066134352033): 20 cars, the player's created driver in car 19 with no
// leaf; the rundown portraits 0354-0373 captured from 20:02:17 to 20:02:38, 0365 (captured between 0364 and 0366) named
// by no car; three 600 x 800 renders 0331-0333 at 19:58:51 and one 512 x 512 render beside them.
void matches_the_one_portrait_no_car_names()
{
    using data::Car;
    using data::Shot;
    const uint64_t s = 1000000;
    std::vector<Shot> shots{{"eaid://game_rtt_tex_0331", 600, 800, s - 206000},
                            {"eaid://game_rtt_tex_0332", 600, 800, s - 205900},
                            {"eaid://game_rtt_tex_0333", 600, 800, s - 205800},
                            {"eaid://game_rtt_tex_0311", 512, 512, s - 20000}};
    std::vector<Car> cars;
    for (unsigned n = 354, v = 0; n <= 373; n++) {
        char name[32];
        std::snprintf(name, sizeof name, "eaid://game_rtt_tex_%04u", n);
        shots.push_back({name, 600, 800, n < 356 ? s : s + 20000 + (n - 356) * 20});
        if (n != 365)
            cars.push_back({v++, std::string(name)});
    }
    cars.push_back({19, std::nullopt});
    std::string why = "x";
    auto found = data::by_elimination(19, cars, shots, 10000, why);
    CHECK(found && *found == "eaid://game_rtt_tex_0365");

    cars[3].reference.reset();
    CHECK(!data::by_elimination(19, cars, shots, 10000, why) && why == "1 other car(s) have no portrait either");
    cars[3].reference = "eaid://game_rtt_tex_0357";

    auto two = shots;
    two.push_back({"eaid://game_rtt_tex_0374", 600, 800, s + 20500});
    CHECK(!data::by_elimination(19, cars, two, 10000, why) && why == "2 rundown portrait(s) of the race load that no car names");

    auto none = shots;
    std::erase_if(none, [](const Shot &x) { return x.name == "eaid://game_rtt_tex_0365"; });
    CHECK(!data::by_elimination(19, cars, none, 10000, why) && why == "0 rundown portrait(s) of the race load that no car names");

    auto first = shots;
    for (auto &x : first)
        if (x.name == "eaid://game_rtt_tex_0365")
            x.at = s - 25;
    found = data::by_elimination(19, cars, first, 10000, why);
    CHECK(found && *found == "eaid://game_rtt_tex_0365");

    std::vector<Car> quali{{0, std::nullopt}, {1, std::nullopt}};
    why = "x";
    CHECK(!data::by_elimination(0, quali, shots, 10000, why) && why.empty());
}

void accepts_the_game_shapes_and_formats()
{
    CHECK(data::game_shape(600, 800) && data::game_shape(400, 400) && !data::game_shape(800, 600) && !data::game_shape(64, 64));
    bool bgra = true;
    CHECK(data::format(27, bgra) && !bgra);
    CHECK(data::format(28, bgra) && !bgra && data::format(29, bgra) && !bgra);
    CHECK(data::format(87, bgra) && bgra && data::format(90, bgra) && bgra && data::format(91, bgra) && bgra);
    CHECK(!data::format(24, bgra) && !data::format(10, bgra) && !data::format(98, bgra) && !data::format(26, bgra));
}

void copies_and_scales_rows()
{
    const unsigned w = 600, h = 800, pitch = 2560;
    std::vector<uint8_t> rows(size_t(pitch) * h, 0xee);
    for (unsigned y = 0; y < h; y++)
        for (unsigned x = 0; x < w; x++) {
            uint8_t *p = rows.data() + size_t(y) * pitch + x * 4;
            p[0] = uint8_t(x);
            p[1] = uint8_t(y);
            p[2] = 200;
            p[3] = x < 300 ? 0 : 255;
        }
    unsigned ow = 0, oh = 0;
    auto full = render::readback::fit(rows.data(), w, h, pitch, false, data::MAX_SIDE, data::MAX_SIDE, ow, oh);
    CHECK(ow == 600 && oh == 800 && full.size() == size_t(600) * 800 * 4);
    CHECK(full[0] == 0 && full[3] == 0 && full[(size_t(799) * 600 + 599) * 4] == uint8_t(599) &&
          full[(size_t(799) * 600 + 599) * 4 + 1] == uint8_t(799) && full[(size_t(799) * 600 + 599) * 4 + 3] == 255);
    auto swapped = render::readback::fit(rows.data(), w, h, pitch, true, data::MAX_SIDE, data::MAX_SIDE, ow, oh);
    CHECK(swapped[0] == 200 && swapped[2] == 0 && swapped[(size_t(10) * 600 + 7) * 4 + 2] == 7);
    auto small = render::readback::fit(full.data(), ow, oh, ow * 4, false, data::MAX_SIDE, 64, ow, oh);
    CHECK(ow == 48 && oh == 64 && small.size() == size_t(48) * 64 * 4 && small.size() <= 16384);
    CHECK(small[3] == 0 && small[(47) * 4 + 3] == 255);
    CHECK(render::readback::fit(rows.data(), 1025, 4, 8192, false, data::MAX_SIDE, 64, ow, oh).empty());
    CHECK(render::readback::fit(rows.data(), 600, 800, 2399, false, data::MAX_SIDE, 64, ow, oh).empty());
}

}

int main()
{
    names_the_pool_texture();
    builds_the_view_model_path();
    says_where_the_walk_stopped();
    matches_the_one_portrait_no_car_names();
    accepts_the_game_shapes_and_formats();
    copies_and_scales_rows();
    if (failures)
        return 1;
    std::printf("driver portraits: ok\n");
    return 0;
}
