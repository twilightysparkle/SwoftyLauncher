#pragma once

#include <cstddef>
#include <cstdint>
#include <vector>

namespace runtime::ui_root_children {

constexpr uintptr_t ITEM_ROOT = 0x10, ITEM_TREE = 0x39, WALKER_SLOTS = 0x88;
constexpr uintptr_t SLOT_COUNT = 0x9, SLOT_CHILDREN = 0xa, NODE_SLOT = 0x1a8;
constexpr uint8_t NO_TREE = 0xf;
constexpr uint16_t NO_CHILD = 0x7fff;
constexpr size_t SLOT_BYTES = 16;
constexpr size_t COUNTED = 256;
constexpr size_t MAX_SLOTS = 1 << 16;

struct Result {
    size_t cleared = 0;
    size_t widest = 0;
    uintptr_t root = 0;
    int tree = -1;
};

inline uintptr_t slot_node(uintptr_t slot)
{
    uint64_t word = *reinterpret_cast<const uint64_t *>(slot);
    return slot + uintptr_t(static_cast<int64_t>(word << 29) >> 25);
}

template <class Readable> bool load(Readable readable, uintptr_t at, uintptr_t &out)
{
    if (!readable(at, sizeof out))
        return false;
    out = *reinterpret_cast<const uintptr_t *>(at);
    return true;
}

// The children a slot was flattened with. Its count byte is n % 256, and its first child sits 1 + (n + 4) / 8 slots on,
// so the distance to the first child gives the 256s the byte dropped.
template <class Readable> size_t flattened_children(Readable readable, uintptr_t slot, size_t index)
{
    if (!readable(slot, SLOT_BYTES))
        return 0;
    size_t counted = *reinterpret_cast<const uint8_t *>(slot + SLOT_COUNT);
    const uint16_t *child = reinterpret_cast<const uint16_t *>(slot + SLOT_CHILDREN);
    if (!counted && child[0] == NO_CHILD && child[1] == NO_CHILD)
        return 0;
    uint16_t dropped = uint16_t(child[0] - (index + 1 + (counted + 4) / 8));
    size_t n = dropped % (COUNTED / 8) ? counted : counted + dropped / (COUNTED / 8) * COUNTED;
    return n && readable(slot + SLOT_CHILDREN, n * sizeof(uint16_t)) ? n : 0;
}

template <class Readable> Result release(Readable readable, uintptr_t walker, uintptr_t item)
{
    Result r;
    if (!readable(item + ITEM_TREE, 1))
        return r;
    uint8_t tree = *reinterpret_cast<const uint8_t *>(item + ITEM_TREE);
    if (tree >= NO_TREE)
        return r;
    uintptr_t slots = 0;
    if (!load(readable, walker + WALKER_SLOTS + tree * sizeof(uintptr_t), slots) || !slots)
        return r;
    r.tree = tree;
    load(readable, item + ITEM_ROOT, r.root);

    std::vector<size_t> found{0};
    for (size_t next = 0; next < found.size(); next++) {
        size_t index = found[next];
        uintptr_t slot = slots + index * SLOT_BYTES;
        size_t n = flattened_children(readable, slot, index);
        if (n > r.widest)
            r.widest = n;
        const uint16_t *child = reinterpret_cast<const uint16_t *>(slot + SLOT_CHILDREN);
        for (size_t i = 0; i < n && found.size() < MAX_SLOTS; i++)
            if (child[i] > index)
                found.push_back(child[i]);
    }
    if (r.widest < COUNTED)
        return r;

    for (size_t index : found) {
        uintptr_t slot = slots + index * SLOT_BYTES, held = 0;
        if (!readable(slot, SLOT_BYTES))
            continue;
        uintptr_t node = slot_node(slot);
        if (load(readable, node + NODE_SLOT, held) && held == slot) {
            *reinterpret_cast<uintptr_t *>(node + NODE_SLOT) = 0;
            r.cleared++;
        }
    }
    return r;
}

}
