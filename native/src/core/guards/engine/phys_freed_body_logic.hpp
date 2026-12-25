#pragma once

#include <cstddef>
#include <cstdint>
#include <cstring>

namespace runtime::phys_freed_body {

// The physics world: its two moving lists (first and last body) and which of them the step reads and fills next.
inline constexpr uintptr_t WORLD_FIRST = 0x98, WORLD_LAST = 0xa8, WORLD_LIST = 0xf8, WORLD_NEXT_LIST = 0xfc;
// A rigid body: its links in a moving list, its world, the pointer to its centre of mass and the list it is in.
inline constexpr uintptr_t BODY_NEXT = 0x310, BODY_PREV = 0x318, BODY_WORLD = 0x368, BODY_CENTRE = 0x378, BODY_LIST = 0x444;
// The word the body pool keeps before each body: its pool, or the next free block.
inline constexpr uintptr_t POOL_WORD_BEFORE = 0x10;

inline constexpr size_t WALK_CAP = 65536;

template <typename T> T load(uintptr_t at)
{
    T v;
    std::memcpy(&v, reinterpret_cast<const void *>(at), sizeof v);
    return v;
}

template <typename T> void store(uintptr_t at, T v) { std::memcpy(reinterpret_cast<void *>(at), &v, sizeof v); }

inline uintptr_t ptr(uintptr_t at) { return load<uintptr_t>(at); }

// Ne_PhysWorld_CreateRigidBody points the centre into the body before it lists the body, and nothing clears it while
// the body lives; the pool wipes a body as it frees it. The step reads through the pointer of every body in its list.
inline bool freed(uintptr_t body) { return ptr(body + BODY_CENTRE) == 0; }

struct Found {
    uintptr_t body = 0, pool_word = 0, first = 0, last = 0;
    uint32_t list = 0, next_list = 0;
    size_t before = 0, after = 0;
    // The first body of the list whose world is another one. Only reported.
    uintptr_t foreign = 0;
};

// The bodies that can be reached from the end of the list: each names this world and this list, and points at the body
// it was reached from. Returns the first of them, or 0.
inline uintptr_t reach_back(uintptr_t world, uint32_t list, uintptr_t last, uintptr_t kept, size_t &count)
{
    uintptr_t first = 0;
    for (uintptr_t n = last, behind = 0; n && n != kept && count < WALK_CAP; behind = n, n = ptr(n + BODY_PREV)) {
        if (freed(n) || ptr(n + BODY_WORLD) != world || load<uint32_t>(n + BODY_LIST) != list || ptr(n + BODY_NEXT) != behind)
            break;
        first = n;
        count++;
    }
    return first;
}

// Walks the moving list the step is about to hand to its workers. A freed body in it is taken out, with the bodies
// before it and those that can be reached from the end kept in order. Returns true when it took one out.
inline bool take_out(uintptr_t world, Found &f)
{
    f.list = load<uint32_t>(world + WORLD_LIST);
    f.next_list = load<uint32_t>(world + WORLD_NEXT_LIST);
    if (f.list > 1)
        return false;
    const uintptr_t at_first = world + WORLD_FIRST + 8 * f.list, at_last = world + WORLD_LAST + 8 * f.list;
    f.first = ptr(at_first);
    uintptr_t kept = 0, n = f.first;
    for (; n && !freed(n); kept = n, n = ptr(n + BODY_NEXT)) {
        if (!f.foreign && ptr(n + BODY_WORLD) != world)
            f.foreign = n;
        if (++f.before >= WALK_CAP)
            return false;
    }
    if (!n)
        return false;
    f.body = n;
    f.pool_word = ptr(n - POOL_WORD_BEFORE);
    f.last = ptr(at_last);
    const uintptr_t rest = reach_back(world, f.list, f.last, kept, f.after);
    store(kept ? kept + BODY_NEXT : at_first, rest);
    if (rest)
        store(rest + BODY_PREV, kept);
    else
        store(at_last, kept);
    return true;
}

}
