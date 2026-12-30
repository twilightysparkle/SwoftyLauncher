#pragma once
#include <cstddef>
#include <cstdint>

// The look the career's one human driver wears, walked from the game manager to the championship's entrants. It is read
// while the game saves, on a worker thread, so `read` has to be a copy that fails instead of faulting, and anything that
// is not what the walk expects gives no look: the career index keeps the one it has.

namespace career::look {

struct Layout {
    uintptr_t mode_context, championship_holder, entity, component_registry, entrants_begin, entrants_end, ordinal_flags,
        driver_customisation;
    size_t record, most;
    uint32_t human;
};

template <class Read, class InImage>
bool human_look(uintptr_t manager_slot, const Layout &L, Read &&read, InImage &&in_image, uint32_t &out)
{
    auto pointer = [](uint64_t p) { return p >= 0x10000 && p < 0x800000000000 && !(p & 7); };
    auto follow = [&](uint64_t at, uint64_t &to) { return read(uintptr_t(at), to) && pointer(to); };
    auto object = [&](uint64_t at) {
        uint64_t vtable = 0;
        return follow(at, vtable) && in_image(uintptr_t(vtable));
    };
    uint64_t manager = 0, context = 0, holder = 0, entity = 0, begin = 0, end = 0;
    if (!manager_slot || !follow(manager_slot, manager) || !follow(manager + L.mode_context, context) ||
        !follow(context + L.championship_holder, holder) || !follow(holder + L.entity, entity) || !object(entity) ||
        !object(entity + L.component_registry))
        return false;
    if (!follow(entity + L.entrants_begin, begin) || !follow(entity + L.entrants_end, end) || end < begin ||
        (end - begin) % L.record || (end - begin) / L.record > L.most)
        return false;
    uint32_t humans = 0, look = 0;
    for (uint64_t record = begin; record < end; record += L.record) {
        uint32_t flags = 0;
        if (!read(uintptr_t(record + L.ordinal_flags), flags))
            return false;
        if (!(flags & L.human))
            continue;
        if (!read(uintptr_t(record + L.driver_customisation), look))
            return false;
        ++humans;
    }
    if (humans != 1)
        return false;
    out = look;
    return true;
}

}
