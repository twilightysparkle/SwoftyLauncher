#pragma once

#include <atomic>
#include <cstddef>
#include <cstdint>
#include <cstring>

// What the spare heap guard (spare_heap_guard.cpp) decides when Windows answers the game's request for a spare block of
// graphics memory. The game's pool threads call it under the lock of their pool, so it only touches atomics; the
// load-stall thread takes the changes of state with change().
namespace runtime::spare_heap {

constexpr int32_t OUT_OF_MEMORY = int32_t(0x8007000e);
// After a refused spare block the pool threads ask for no other one this long.
constexpr uint64_t WAIT_MS = 1000;
constexpr uint32_t LINES = 32;

// The block maker (Render_Gfx2ResourceBlock_CreateHeap) and the pool thread that orders spare blocks from it
// (Render_Gfx2ResourceBlock_HeapBalanceThread). The offsets of the first are from its start, the others from the order.
constexpr size_t MAKER_REFUSED = 0x174, MAKER_EXIT = 0x46d;
constexpr size_t ORDER_DONE = 10, ORDER_CALL = 5, ORDER_DESTROY = 0x43;
// From the block maker's stack pointer to its return address: 0x68 of frame and 6 saved registers.
constexpr size_t RETURN_SLOT = 0x98;
// A block: its ID3D12Heap and the pointer to its critical section. A pool starts with the allocator its blocks are from.
constexpr size_t BLOCK_HEAP = 0, BLOCK_LOCK = 0x10, POOL_ALLOCATOR = 0;
// The allocator's virtual functions.
constexpr size_t ALLOCATOR_FREE = 0x38;

// Whether the value of SWOFTY_GRAPHICS_HEAP_SPARE turns the guard on. Without one, and with any but 1, it is off.
inline bool turned_on(const char *value) { return value && value[0] == '1' && value[1] == 0; }

inline uintptr_t pointer_at(uintptr_t at)
{
    uintptr_t value;
    std::memcpy(&value, reinterpret_cast<const void *>(at), sizeof value);
    return value;
}

inline uintptr_t call_target(uintptr_t call)
{
    int32_t to;
    std::memcpy(&to, reinterpret_cast<const void *>(call + 1), sizeof to);
    return call + 5 + intptr_t(to);
}

// Whether the code around the two sites is the code the guard was proven on: the order calls the block maker, which takes
// 200 bytes from the pool's allocator, sets up the block's critical section and leaves through the exit the guard uses;
// and the pool thread's own way to drop a block deletes that critical section and gives the block back to that allocator.
inline bool same_code(uintptr_t refused, uintptr_t order)
{
    static constexpr uint8_t start[] = {0x41, 0x57, 0x41, 0x56, 0x41, 0x54, 0x56, 0x57, 0x53, 0x48, 0x83, 0xec, 0x68};
    static constexpr uint8_t take[] = {0xba, 0xc8, 0x00, 0x00, 0x00, 0x41, 0xb8, 0x08, 0x00,
                                       0x00, 0x00, 0xff, 0x50, 0x18, 0x48, 0x89, 0xc7};
    static constexpr uint8_t lock[] = {0x48, 0x8d, 0x4f, 0x18, 0x48, 0x89, 0x4f, 0x10, 0xff, 0x15};
    static constexpr uint8_t leave[] = {0x48, 0x89, 0xf8, 0x48, 0x83, 0xc4, 0x68, 0x5b, 0x5f,
                                        0x5e, 0x41, 0x5c, 0x41, 0x5e, 0x41, 0x5f, 0xc3};
    static constexpr uint8_t ask[] = {0x48, 0x89, 0xf1, 0x31, 0xd2, 0xe8};
    static constexpr uint8_t after[] = {0x48, 0x8b, 0x8e, 0x10, 0x01, 0x00, 0x00};
    static constexpr uint8_t drop[] = {0x48, 0x89, 0xf1, 0xe8};
    static constexpr uint8_t drop_lock[] = {0x48, 0x8b, 0x3f, 0x48, 0x8b, 0x4e, 0x10, 0xff, 0x15};
    static constexpr uint8_t give_back[] = {0x48, 0x8b, 0x07, 0x48, 0x8b, 0x40, 0x38, 0x48, 0x89, 0xf9, 0x48, 0x89, 0xf2};
    const auto same = [](uintptr_t at, const auto &bytes) {
        return std::memcmp(reinterpret_cast<const void *>(at), bytes, sizeof bytes) == 0;
    };
    const uintptr_t maker = refused - MAKER_REFUSED;
    if (!same(order, ask) || call_target(order + ORDER_CALL) != maker || !same(order + ORDER_DONE, after))
        return false;
    if (!same(maker, start) || !same(maker + 0x48, take) || !same(maker + 0x6d, lock) || !same(maker + MAKER_EXIT, leave))
        return false;
    if (!same(order - ORDER_DESTROY, drop))
        return false;
    const uintptr_t destroy = call_target(order - ORDER_DESTROY + 3);
    return same(destroy + 0x75, drop_lock) && same(destroy + 0x97, give_back);
}

// One answer to the block maker's CreateHeap.
struct Answer {
    int32_t hr = 0;
    // Whether the pool thread ordered it as a spare. A block a resource needs is never one.
    bool spare = false;
    // Whether there is a block and it holds no heap.
    bool empty = false;
};

class Spares {
public:
    // Whether the pool thread may order a spare block now.
    bool may_order(uint64_t now) const
    {
        const uint64_t at = refused_at_.load();
        return !at || now >= at + WAIT_MS;
    }

    // Whether the pool thread goes on without the block it ordered instead of reporting the error.
    bool leave_out(const Answer &a, uint64_t now)
    {
        if (!a.spare)
            return false;
        if (a.hr >= 0) {
            refused_at_.store(0);
            return false;
        }
        if (a.hr != OUT_OF_MEMORY || !a.empty)
            return false;
        left_out_.fetch_add(1);
        refused_at_.store(now ? now : 1);
        return true;
    }

    struct Change {
        bool refused = false;
        uint64_t left_out = 0;
        // The last change that is told.
        bool last = false;
    };

    // Whether the pool threads went from having their spare blocks to doing without one, or back, since the last call.
    // One caller.
    bool change(Change &out)
    {
        const bool refused = refused_at_.load() != 0;
        if (refused == told_ || lines_ == LINES)
            return false;
        told_ = refused;
        out = {refused, left_out_.load(), ++lines_ == LINES};
        return true;
    }

private:
    std::atomic<uint64_t> refused_at_{0}, left_out_{0};
    bool told_ = false;
    uint32_t lines_ = 0;
};

// Takes back a block the block maker has begun and nobody else knows of: deletes its critical section, then gives its
// memory back to the pool's allocator.
template <class DeleteLock, class GiveBack>
void take_back(uintptr_t pool, uintptr_t block, DeleteLock &&delete_lock, GiveBack &&give_back)
{
    delete_lock(pointer_at(block + BLOCK_LOCK));
    give_back(pointer_at(pool + POOL_ALLOCATOR), block);
}

}
