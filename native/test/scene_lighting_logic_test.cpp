#include "core/render/d3d12/scene_lighting_logic.hpp"
#include "core/render/d3d12/scene_lighting_address_filter.hpp"
#include "core/render/d3d12/scene_lighting_baked_state.hpp"
#include <cassert>
#include <iostream>
#include <map>
#include <vector>

using namespace render::d3d12::scene_lighting;
struct Source {
    Camera camera;
    uintptr_t exposure;
    uintptr_t volume;
    uintptr_t probes;
    uintptr_t exposure_identity() const { return exposure; }
    bool same_scene(const Source &other) const
    {
        return camera.same_view(other.camera) && exposure == other.exposure &&
               (!volume || !other.volume || volume == other.volume) && (!probes || !other.probes || probes == other.probes);
    }
    void merge(Source other)
    {
        if (!volume)
            volume = other.volume;
        if (!probes)
            probes = other.probes;
    }
};
void test_address_filter()
{
    AddressMembershipFilter views, resources, lists;
    assert(!views.may_contain(4096) && !views.may_contain(0));
    assert(may_affect_alias(resources, 0, 0));
    assert(!may_affect_alias(resources, 4096, 8192));
    assert(may_affect_alias(resources, 4096, 0));
    assert(may_affect_alias(resources, 0, 4096));
    resources.insert(8192);
    assert(may_affect_alias(resources, 8192, 0));
    assert(may_affect_alias(resources, 0, 8192));
    lists.insert(4096);
    views.insert(16384);
    assert(lists.may_contain(4096) && !resources.may_contain(4096));
    // Collisions and address reuse must never remove a previously observed key.
    for (uintptr_t i = 1; i <= 10000; ++i)
        resources.insert(i * 256);
    for (uintptr_t i = 1; i <= 10000; ++i)
        assert(resources.may_contain(i * 256));
    assert(resources.may_contain(8192) && views.may_contain(16384));
}

void test_resource_state()
{
    constexpr uint32_t pixel = 0x80, non_pixel = 0x40;
    ResourceState state;
    state.observe(1, pixel, true);
    assert(!state.readable_on(1, non_pixel));
    // B's transition may execute only after A's picture, despite earlier CPU submission.
    state.observe(2, non_pixel, true);
    assert(!state.readable_on(1, non_pixel));
    assert(!state.readable_on(2, non_pixel));
    state.observe(1, non_pixel, true);
    assert(!state.readable_on(1, non_pixel)); // cross-queue order is still unproven
    ResourceState single;
    single.observe(1, non_pixel, true);
    assert(single.readable_on(1, non_pixel));
    assert(!single.readable_on(2, non_pixel));
    single.observe(1, 0, false); // alias or split transition invalidates the last state
    assert(!single.readable_on(1, non_pixel));
    single.observe(1, non_pixel | pixel, true);
    assert(single.readable_on(1, non_pixel));
}

void test_baked_resource_names()
{
    assert(is_baked_lightmap_name(L"eaid://environment_package/tracks/monaco/terrain/textures/ws_lightmap.dds.image"));
    assert(is_baked_lightmap_name(
        L"eaid://environment_package/tracks/singapore/terrain/textures/world_space_light_map_d.dds.image"));
    assert(
        is_baked_lightmap_name(L"eaid://environment_package/tracks/bahrain/terrain/textures/world_space_light_map_d.dds.image"));
    assert(!is_baked_lightmap_name(L"eaid://ego_package/default_lightmap"));
    assert(!is_baked_lightmap_name(L"eaid://environment_package/tracks/singapore/terrain/textures/world_space_light_map_d.dds"));
    assert(!is_baked_lightmap_name(
        L"eaid://environment_package/tracks/singapore/objects/textures/world_space_light_map_d.dds.image"));
}

void test_baked_resource_state()
{
    constexpr uint32_t non_pixel = 0x40, pixel = 0x80;
    unsigned finished = 0;
    auto complete = [&](unsigned fence) { return fence <= finished; };
    BakedMapState<unsigned> map;
    assert(!map.readable_on(1, non_pixel));
    assert(map.copy(3, true, true));
    assert(!map.readable_on(1, non_pixel));
    map.submitted(3, 1);
    map.retire(complete);
    assert(!map.readable_on(1, non_pixel));
    finished = 1;
    map.retire(complete);
    assert(map.readable_on(1, non_pixel)); // actual copy completion, implicit COMMON promotion
    assert(map.readable_on(2, non_pixel));

    assert(map.copy(3, true, false)); // partial update of initialized map
    map.submitted(3, 2);
    assert(map.copy(3, true, false)); // newer submission on the same queue
    map.submitted(3, 3);
    assert(map.copy(4, true, false)); // independent copy queue
    map.submitted(4, 4);
    finished = 3;
    map.retire(complete);
    assert(!map.readable_on(1, non_pixel));
    finished = 4;
    map.retire(complete);
    assert(map.readable_on(1, non_pixel));

    assert(!map.transition(1, false, pixel, true));
    assert(!map.readable_on(1, non_pixel));
    assert(!map.transition(1, false, pixel | non_pixel, true));
    assert(map.readable_on(1, non_pixel));
    assert(!map.readable_on(2, non_pixel));
    map.invalidate();
    assert(!map.readable_on(1, non_pixel));

    BakedMapState<unsigned> partial;
    assert(partial.copy(3, true, false));
    partial.submitted(3, 1);
    partial.retire(complete);
    assert(!partial.readable_on(1, non_pixel)); // no complete mip upload

    BakedMapState<unsigned> unproven;
    assert(unproven.copy(3, true, true));
    unproven.submitted(3, 5);
    assert(!unproven.transition(1, false, non_pixel, true)); // cross-queue order unknown
    finished = 5;
    unproven.retire(complete);
    assert(!unproven.readable_on(1, non_pixel));
    assert(!unproven.transition(1, false, non_pixel, true)); // after completed upload
    assert(unproven.readable_on(1, non_pixel));

    BakedMapState<unsigned> direct;
    assert(!direct.copy(1, false, true));
    assert(!direct.readable_on(1, non_pixel));
    assert(!direct.transition(1, false, non_pixel, true));
    assert(direct.readable_on(1, non_pixel));

    BakedMapState<unsigned> failed;
    assert(failed.copy(3, true, true));
    failed.submitted(3, {}); // failed private signal
    failed.retire(complete);
    assert(!failed.readable_on(1, non_pixel));
    failed.invalidate();
    assert(!failed.readable_on(1, non_pixel));
}

void test_forward_qualification_and_mappings()
{
    auto qualifies = [](unsigned slots) { return qualifies_forward([&](unsigned i) { return slots & (1u << i); }); };
    assert(qualifies(0b00000011));                        // exposure + volume
    assert(qualifies(0b01100010));                        // exposure + probes
    assert(qualifies(0b00011110));                        // exposure + direct lights, no ambient
    assert(qualifies(0b100000010));                       // exposure association + baked, other groups absent
    assert(qualifies((1u << 9) | (1u << 6) | (1u << 1))); // exposure + specular probes
    assert(!qualifies((1u << 9) | (1u << 1)));            // no probe records
    assert(!qualifies(0b00000010));                       // exposure alone
    assert(!qualifies(0b00011100));                       // unmatchable exposure
    assert(!qualifies(0b00001110));                       // incomplete direct layout

    struct Mapping {
        uint64_t base, bytes;
        bool live;
        bool alive() const { return live; }
    };
    std::map<int, Mapping> ranges{{1, {100, 100, false}}, {2, {100, 100, true}}};
    assert(find_mapping(ranges, 110, 20)->first == 2);
    assert(find_mapping(ranges, 195, 10) == ranges.end());
    ranges.emplace(3, Mapping{105, 50, true});
    assert(find_mapping(ranges, 110, 20) == ranges.end()); // ambiguous live overlap
    ranges.at(3).live = false;
    assert(find_mapping(ranges, 110, 20)->first == 2);
    ranges.at(2).live = false;
    assert(find_mapping(ranges, 110, 20) == ranges.end());
}

void test_validity()
{
    auto bits = [](const uint32_t (&lights)[4], uint32_t probes, unsigned missing) {
        return validity(lights, probes, [&](unsigned slot) { return !(missing & (1u << slot)); });
    };
    const uint32_t lights[4] = {256, 256, 1, 3};
    constexpr uint32_t all =
        VALID_VOLUME | VALID_EXPOSURE | VALID_DIRECT | VALID_PROBES | VALID_SHADOW | VALID_BAKED | VALID_SPECULAR;
    assert(bits(lights, 128, 0) == all);
    for (unsigned slot : {0u, 1u, 2u, 3u, 4u, 5u, 6u, 7u, 8u, 9u})
        assert(bits(lights, 128, 1u << slot) == (all & ~SLOT_GROUPS[slot]));
    const uint32_t points[4] = {257, 0, 0, 0}, spots[4] = {0, 257, 0, 0}, suns[4] = {0, 0, 3, 2};
    const uint32_t wrapping[4] = {0, 0, 2, UINT32_MAX};
    for (const auto *bad : {&points, &spots, &suns, &wrapping})
        assert(bits(*bad, 128, 0) == (all & ~VALID_DIRECT));
    assert(bits(lights, 129, 0) == (all & ~(VALID_PROBES | VALID_SPECULAR)));
    float values[3] = {0, 1, -1};
    assert(all_finite(values));
    values[2] = NAN;
    assert(!all_finite(values));
    values[2] = INFINITY;
    assert(!all_finite(values));
}

// A submission replays each list in order, so a read sees only the barriers ahead of it.
void test_submit_order()
{
    constexpr uint32_t required = 0x40;
    struct Step {
        bool read;
        uint32_t next;
    };
    auto replay = [](History<Step, 4> &list) {
        ResourceState state;
        std::vector<bool> seen;
        for (const auto &step : list)
            if (step.read)
                seen.push_back(state.readable_on(1, required));
            else
                state.observe(1, step.next, true);
        return seen;
    };
    History<Step, 4> list;
    assert(!list.pending());
    list.push({true, 0});
    list.push({false, required});
    list.push({true, 0});
    list.push({false, 0});
    assert(list.pending() && !list.overflowed() && list.size() == 4);
    assert((replay(list) == std::vector<bool>{false, true}));
    list.push({false, required});
    assert(list.pending() && list.overflowed() && list.size() == 0);
    list.push({true, 0});
    assert(list.size() == 0 && replay(list).empty());
}

int main()
{
    test_forward_qualification_and_mappings();
    test_validity();
    test_submit_order();
    test_resource_state();
    test_baked_resource_names();
    test_baked_resource_state();
    test_address_filter();
    // Captured root signatures 17498 and 21331, reconstituted from PIX C++.
    // Primary material CBV4 is parameter 2 offset 0; CBV9 is offset 5;
    // t39 is parameter 2 offset 29, t48 offset 38, t26 offset 16, t81 offset 71.
    const std::vector<Range> forward{
        {1, 0, 1, 2, 2, 0}, {1, 2, 0, 20, 0, 0}, {2, 0, 4, 10, 2, 0}, {2, 10, 20, 70, 0, 0}, {4, 0, 100, 2, 0, 0}};
    const std::vector<Range> tone{{0, 0, 0, 6, 2, 0}, {0, 6, 0, 20, 0, 0}, {2, 0, 37, 3, 0, 0}, {2, 3, 61, 25, 0, 0}};
    auto cb4 = resolve(forward, 2, 4);
    assert(cb4 && cb4->table == 2 && cb4->offset == 0);
    auto cb9 = resolve(forward, 2, 9);
    assert(cb9 && cb9->table == 2 && cb9->offset == 5);
    auto exposure = resolve(forward, 0, 39);
    assert(exposure && exposure->offset == 29);
    auto volume = resolve(forward, 0, 48);
    assert(volume && volume->offset == 38);
    auto cube = resolve(forward, 0, 26);
    assert(cube && cube->offset == 16);
    auto probe = resolve(forward, 0, 81);
    assert(probe && probe->offset == 71);
    auto tone_exposure = resolve(tone, 0, 39);
    assert(tone_exposure && tone_exposure->table == 2 && tone_exposure->offset == 2);
    assert(!resolve(forward, 0, 39, 1));
    auto ambiguous = forward;
    ambiguous.push_back({0, 0, 39, 1, 0, 0});
    assert(!resolve(ambiguous, 0, 39));
    Camera camera{{.98513216f, -.00000965f, .17179815f, 0, .01040222f, .99816859f, -.05959283f, 0, -.17148295f, .06049390f,
                   .98332804f, 0, -509.629547f, 5.043258f, -637.333313f, 1},
                  {-509.629547f, 5.0432558f, -637.333374f}};
    assert(camera.valid());
    Source main{camera, 5621, 5805, 9803}; // exact captured source IDs, not runtime selectors
    Timeline<Source> timeline;
    assert(!timeline.take());
    timeline.forward(main);
    timeline.tonemap(camera, 5621);
    assert(timeline.take()->same_scene(main));
    assert(!timeline.take());
    timeline.forward(main);
    timeline.tonemap(camera, 5614);
    assert(!timeline.take());
    auto other = camera;
    other.position[0] += 1;
    timeline.forward(main);
    timeline.tonemap(other, 5621);
    assert(!timeline.take());
    timeline.forward(main);
    timeline.unknown_forward();
    timeline.tonemap(camera, 5621);
    assert(!timeline.take());
    auto invalid = camera;
    invalid.position[0] = NAN;
    timeline.forward(main);
    timeline.tonemap(invalid, 5621);
    assert(!timeline.take());
    timeline.forward(main);
    timeline.tonemap(camera, 5621);
    timeline.forward(main);
    assert(!timeline.take());
    timeline.forward(main);
    timeline.tonemap(camera, 5621);
    timeline.tonemap(camera, 5621);
    assert(!timeline.take());
    timeline.forward(main);
    auto changed = main;
    changed.volume = 1;
    timeline.forward(changed);
    timeline.tonemap(camera, 5621);
    assert(!timeline.take());
    // PIX primary draws 2500 and 2503 bind complementary diffuse inputs.
    timeline.forward(Source{camera, 5621, 0, 9803});
    timeline.forward(Source{camera, 5621, 5805, 0});
    timeline.tonemap(camera, 5621);
    const auto merged = timeline.take();
    assert(merged && merged->volume == 5805 && merged->probes == 9803);
    timeline.forward(Source{camera, 5621, 0, 9803});
    timeline.forward(Source{other, 5621, 5805, 0});
    timeline.tonemap(camera, 5621);
    assert(!timeline.take());
    std::cout << "Captured root tables and scene ownership cases passed\n";
}
