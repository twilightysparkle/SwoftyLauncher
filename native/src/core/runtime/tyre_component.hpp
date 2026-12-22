#pragma once

#include <swofty/game.hpp>
#include <swofty/mem.hpp>

#include <cstddef>
#include <cstdint>

namespace runtime::tyre_component {

constexpr size_t CARS_BEGIN = 0x28, CARS_END = 0x30, CAR_ENTITY = 0x10, ALLOCATION = 0x9c68;

inline uintptr_t of(uintptr_t car_list, uint8_t v)
{
    namespace mem = swofty::mem;
    uintptr_t begin = 0, end = 0, slot = 0, obj = 0;
    if (!car_list || !mem::read(car_list + CARS_BEGIN, begin) || !mem::read(car_list + CARS_END, end) || !begin || end <= begin ||
        (end - begin) / sizeof(uintptr_t) <= v || !mem::read(begin + v * sizeof(uintptr_t), slot) || !slot ||
        !mem::read(slot + CAR_ENTITY, obj) || !obj)
        return 0;
    auto type = reinterpret_cast<const uint8_t *>(swofty::api->resolve("k_Sess_TyreComponentType"));
    auto base = reinterpret_cast<const uint8_t *>(swofty::api->resolve("k_Ne_TypeRoot"));
    auto chain_end = reinterpret_cast<const uint8_t *>(swofty::api->resolve("k_Ne_TypeChainEnd"));
    auto find = reinterpret_cast<void *(*)(void *, const void *)>(swofty::api->resolve("Ne_Entity_FindComponent"));
    if (!type || !base || !chain_end || !find)
        return 0;
    bool is_component = type == base || type == chain_end;
    for (const uint8_t *n = type + 8; !is_component && n && mem::readable(n + 0x10, 8);) {
        if (!mem::read(n + 0x10, n))
            break;
        is_component = n == base + 8;
        if (n == chain_end + 8)
            break;
    }
    if (is_component)
        obj = uintptr_t(find(reinterpret_cast<void *>(obj), type));
    uint64_t probe = 0;
    return obj && mem::read(obj + ALLOCATION, probe) ? obj : 0;
}

}
