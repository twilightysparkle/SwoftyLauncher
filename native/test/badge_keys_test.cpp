#include "core/render/badges/badge_keys.hpp"

#include <cassert>
#include <cstdio>
#include <thread>

int main()
{
    badge_keys::Store store;
    const std::string family = "osd.timing_tower.team_badges_hud";
    assert(store.snapshot()->revision == 0 && !store.snapshot()->mapped(family, "haas_26"));

    store.publish("progressive", family, {{"haas_26", "sw10_caterham"}});
    auto first = store.snapshot();
    assert(*first->mapped(family, "haas_26") == "sw10_caterham");
    assert(!first->mapped(family, "ferrari_2026") && !first->mapped("other", "haas_26"));

    store.publish("progressive", family, {{"ferrari_2026", "sw11_ferrari"}});
    auto second = store.snapshot();
    assert(second->revision > first->revision);
    assert(!second->mapped(family, "haas_26") && *second->mapped(family, "ferrari_2026") == "sw11_ferrari");
    assert(*first->mapped(family, "haas_26") == "sw10_caterham");

    store.publish("other", family, {{"ferrari_2026", "alt_ferrari"}, {"haas_26", "alt_haas"}});
    auto both = store.snapshot();
    assert(*both->mapped(family, "ferrari_2026") == "alt_ferrari" && *both->mapped(family, "haas_26") == "alt_haas");
    store.publish("progressive", family, {{"ferrari_2026", "sw12_ferrari"}});
    assert(*store.snapshot()->mapped(family, "ferrari_2026") == "sw12_ferrari");
    assert(*store.snapshot()->mapped(family, "haas_26") == "alt_haas");

    store.publish("other", family, {});
    assert(!store.snapshot()->mapped(family, "haas_26"));

    std::thread writer([&] {
        for (int i = 0; i < 2000; i++)
            store.publish("w", family, {{"a", std::to_string(i)}});
    });
    for (int i = 0; i < 2000; i++)
        store.snapshot()->mapped(family, "a");
    writer.join();
    std::puts("PASS: key map publish, republish replaces, last publish wins per key, snapshots stay stable");
}
