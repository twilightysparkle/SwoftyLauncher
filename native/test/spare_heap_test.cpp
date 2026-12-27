// Host-native unit test for the core's spare heap guard (native/src/core/guards/engine/spare_heap_logic.hpp): which
// refused blocks are left out, how long the next spare waits, how a half-made block is taken back, and which code the
// guard goes on. Built and run by native/test/run_tests.sh spare_heap.

#include "core/guards/engine/spare_heap_logic.hpp"

#include <cstdint>
#include <cstdio>
#include <cstring>
#include <initializer_list>
#include <string>
#include <vector>

namespace sh = runtime::spare_heap;

static int failed;

static void expect(bool ok, const char *what)
{
    if (ok)
        return;
    std::printf("FAIL %s\n", what);
    failed++;
}

constexpr int32_t REMOVED = int32_t(0x887a0005), HUNG = int32_t(0x887a0006), RESET = int32_t(0x887a0007);
constexpr int32_t INVALID = int32_t(0x80070057);

static sh::Answer spare(int32_t hr, bool empty = true) { return {.hr = hr, .spare = true, .empty = empty}; }
static sh::Answer needed(int32_t hr) { return {.hr = hr, .spare = false, .empty = true}; }

static void answers()
{
    sh::Spares s;
    sh::Spares::Change c;
    expect(s.may_order(0) && s.may_order(5000), "a spare may be ordered before anything was refused");
    expect(!s.leave_out(spare(0, false), 5000) && s.may_order(5000), "a spare the game got changes nothing");
    expect(!s.change(c), "a spare the game got is not told");

    expect(!s.leave_out(needed(sh::OUT_OF_MEMORY), 5000), "a refused block a resource needs is left to the game");
    expect(s.may_order(5000) && !s.change(c), "a refused block a resource needs holds no spare back and is not told");

    for (int32_t hr : {REMOVED, HUNG, RESET, INVALID, int32_t(0x80004005)})
        expect(!s.leave_out(spare(hr), 5000) && s.may_order(5000) && !s.change(c), "a spare that fails otherwise is the game's");

    expect(!s.leave_out(spare(sh::OUT_OF_MEMORY, false), 5000) && s.may_order(5000),
           "a refusal without an empty block to take back is left to the game");

    expect(s.leave_out(spare(sh::OUT_OF_MEMORY), 5000), "a spare refused for lack of memory is left out");
}

static void waits()
{
    sh::Spares s;
    s.leave_out(spare(sh::OUT_OF_MEMORY), 5000);
    expect(!s.may_order(5000) && !s.may_order(5999), "no spare is ordered within a second of a refusal");
    expect(!s.may_order(4990), "a clock read just before the refusal does not end the wait");
    expect(s.may_order(6000), "a second after the refusal a spare may be ordered");
    expect(!s.leave_out(needed(sh::OUT_OF_MEMORY), 5500), "a needed block inside the wait is left to the game");
    expect(!s.leave_out(needed(0), 5600) && !s.may_order(5999), "a needed block does not touch the wait");

    expect(s.leave_out(spare(sh::OUT_OF_MEMORY), 6100), "a second refusal after the wait is left out");
    expect(!s.may_order(7099) && s.may_order(7100), "it starts the wait again");
    expect(s.leave_out(spare(sh::OUT_OF_MEMORY), 6200), "a refusal inside the wait, from the other pool, is left out");
    expect(!s.may_order(7199) && s.may_order(7200), "it moves the wait");

    expect(!s.leave_out(spare(0, false), 7200) && s.may_order(7200), "a spare the game got ends the wait");

    sh::Spares early;
    expect(early.leave_out(spare(sh::OUT_OF_MEMORY), 0) && !early.may_order(0), "a refusal at time 0 waits as well");
}

static void changes()
{
    sh::Spares s;
    sh::Spares::Change c;
    s.leave_out(spare(sh::OUT_OF_MEMORY), 1000);
    expect(s.change(c) && c.refused && c.left_out == 1 && !c.last, "the first refusal is told");
    s.leave_out(spare(sh::OUT_OF_MEMORY), 2000);
    s.leave_out(spare(sh::OUT_OF_MEMORY), 3000);
    expect(!s.change(c), "further refusals are only counted");
    s.leave_out(spare(REMOVED), 4000);
    expect(!s.change(c), "a lost device is no change");
    s.leave_out(spare(0, false), 4000);
    expect(s.change(c) && !c.refused && c.left_out == 3, "a spare after refusals is told with their count");
    expect(!s.change(c), "a change is told once");

    uint32_t told = 2;
    bool last = false;
    for (uint32_t i = 0; i < 4 * sh::LINES; i++) {
        s.leave_out(i % 2 ? spare(0, false) : spare(sh::OUT_OF_MEMORY), 10000 + 2000 * i);
        if (s.change(c)) {
            expect(!last, "nothing is told after the last change");
            told++;
            last = c.last;
        }
    }
    expect(told == sh::LINES && last, "the changes told are capped and the last one says so");
}

static void taken_back()
{
    uintptr_t allocator = 0x1234, lock = 0x5678;
    uintptr_t pool[4] = {allocator, 1, 2, 3}, block[25] = {};
    block[sh::BLOCK_LOCK / sizeof(uintptr_t)] = lock;
    std::vector<uintptr_t> seen;
    sh::take_back(
        reinterpret_cast<uintptr_t>(pool), reinterpret_cast<uintptr_t>(block), [&](uintptr_t l) { seen.push_back(l); },
        [&](uintptr_t a, uintptr_t b) {
            seen.push_back(a);
            seen.push_back(b);
        });
    expect(seen == std::vector<uintptr_t>{lock, allocator, reinterpret_cast<uintptr_t>(block)},
           "the block's own critical section is deleted first, then the block goes back to its pool's allocator");
    expect(pool[0] == allocator && pool[1] == 1 && pool[2] == 2 && pool[3] == 3, "the pool is left as it is");
}

// The game's code around a spare block, as Steam 26566308, the KB build and EA App 1.0.145 have it. ORDER, DESTROY and
// MAKER are where Steam 26566308 has them, from F1_25.exe+0x39be160.
struct Code {
    static constexpr size_t ORDER = 0x4d, DESTROY = 0xa0, MAKER = 0x150;
    std::vector<uint8_t> bytes = std::vector<uint8_t>(0x640, 0xcc);

    void put(size_t at, std::initializer_list<int> b)
    {
        for (int one : b)
            bytes[at++] = uint8_t(one);
    }
    void call(size_t at, size_t to)
    {
        const int32_t rel = int32_t(to) - int32_t(at + 5);
        bytes[at] = 0xe8;
        std::memcpy(&bytes[at + 1], &rel, sizeof rel);
    }
    Code()
    {
        put(ORDER - 0x43, {0x48, 0x89, 0xf1});
        call(ORDER - 0x40, DESTROY);
        put(ORDER, {0x48, 0x89, 0xf1, 0x31, 0xd2});
        call(ORDER + 5, MAKER);
        put(ORDER + 10, {0x48, 0x8b, 0x8e, 0x10, 0x01, 0x00, 0x00});
        put(DESTROY + 0x75, {0x48, 0x8b, 0x3f, 0x48, 0x8b, 0x4e, 0x10, 0xff, 0x15});
        put(DESTROY + 0x97, {0x48, 0x8b, 0x07, 0x48, 0x8b, 0x40, 0x38, 0x48, 0x89, 0xf9, 0x48, 0x89, 0xf2});
        put(MAKER, {0x41, 0x57, 0x41, 0x56, 0x41, 0x54, 0x56, 0x57, 0x53, 0x48, 0x83, 0xec, 0x68});
        put(MAKER + 0x48, {0xba, 0xc8, 0x00, 0x00, 0x00, 0x41, 0xb8, 0x08, 0x00, 0x00, 0x00, 0xff, 0x50, 0x18, 0x48, 0x89, 0xc7});
        put(MAKER + 0x6d, {0x48, 0x8d, 0x4f, 0x18, 0x48, 0x89, 0x4f, 0x10, 0xff, 0x15});
        put(MAKER + 0x46d,
            {0x48, 0x89, 0xf8, 0x48, 0x83, 0xc4, 0x68, 0x5b, 0x5f, 0x5e, 0x41, 0x5c, 0x41, 0x5e, 0x41, 0x5f, 0xc3});
    }
    bool known() const
    {
        const uintptr_t at = reinterpret_cast<uintptr_t>(bytes.data());
        return sh::same_code(at + MAKER + sh::MAKER_REFUSED, at + ORDER);
    }
};

static void code()
{
    expect(Code().known(), "the code the guard was proven on is known");
    struct {
        const char *what;
        size_t at;
    } const changed[] = {
        {"the order", Code::ORDER + 1},
        {"the unlock after the order", Code::ORDER + 13},
        {"the call that drops a block", Code::ORDER - 0x43},
        {"the way a block's critical section is deleted", Code::DESTROY + 0x7b},
        {"the way a block is given back", Code::DESTROY + 0x9d},
        {"the frame of the block maker", Code::MAKER + 12},
        {"the size of a block", Code::MAKER + 0x49},
        {"the place of a block's critical section", Code::MAKER + 0x74},
        {"the exit", Code::MAKER + 0x46d + 6},
    };
    for (const auto &c : changed) {
        Code other;
        other.bytes[c.at] ^= 1;
        expect(!other.known(), (std::string("other code is not hooked: ") + c.what).c_str());
    }
    Code elsewhere;
    elsewhere.call(Code::ORDER + 5, Code::MAKER + 0x10);
    expect(!elsewhere.known(), "an order that calls another function is not hooked");
}

static void off_by_default()
{
    expect(!sh::turned_on(nullptr) && !sh::turned_on(""), "without SWOFTY_GRAPHICS_HEAP_SPARE the guard is off");
    expect(sh::turned_on("1"), "SWOFTY_GRAPHICS_HEAP_SPARE=1 turns the guard on");
    for (const char *other : {"0", "off", "on", "true", "2", "10", "1 ", " 1"})
        expect(!sh::turned_on(other), (std::string("another value leaves the guard off: ") + other).c_str());
}

int main()
{
    answers();
    waits();
    changes();
    taken_back();
    code();
    off_by_default();
    std::printf("%d failed\n", failed);
    return failed ? 1 : 0;
}
