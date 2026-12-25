#include "core/guards/session/replay_read_logic.hpp"

#include <algorithm>
#include <cstdio>
#include <cstring>
#include <vector>

namespace rg = runtime::replay_grid;
namespace rr = runtime::replay_read;

static int failures;

#define CHECK(cond, msg)                                                                                                         \
    do {                                                                                                                         \
        if (cond) {                                                                                                              \
            printf("ok  : %s\n", msg);                                                                                           \
        } else {                                                                                                                 \
            printf("FAIL: %s\n", msg);                                                                                           \
            failures++;                                                                                                          \
        }                                                                                                                        \
    } while (0)

namespace {

constexpr uint8_t OLD = 0x11, NEIGHBOUR = 0x5a, STATE = 0x86;
constexpr uint64_t PIT_STOP_26_CARS = 6615;
constexpr uintptr_t IMAGE = 0x140000000;

const rg::HolderClass &pit_stop_class() { return rg::CLASSES[10]; }

// A holder with the next heap block right behind it, and the reader's frame for its entry.
struct Reading {
    rg::HolderClass from = pit_stop_class();
    std::vector<uint64_t> heap, larger;
    std::vector<uint64_t> frame = std::vector<uint64_t>(0x130 / 8);
    uint64_t registry_slot = 0;

    Reading() : heap((rg::HEADER + 2 * size_t(from.buf) + 0x400) / 8)
    {
        uint8_t *h = holder();
        memset(h, OLD, rg::HEADER + 2 * size_t(from.buf));
        memset(h + size(), NEIGHBOUR, 0x400);
        rg::frame_slot(h, 0) = IMAGE + from.vtable_rva;
        const uint64_t at = reinterpret_cast<uint64_t>(h);
        registry_slot = at;
        slot(rg::HOLDER) = at;
        slot(rg::CUR_SLOT) = at + rg::HEADER;
        slot(rg::PREV_SLOT) = at + rg::HEADER + from.buf;
        const uint32_t fields[] = {0x1c, 0x20, 0x48, 0x28, 0x30, 0x38, 0x40};
        for (size_t i = 0; i < 7; i++)
            slot(rg::HEADER_SLOTS[i]) = at + fields[i];
        for (uint32_t off : rg::CAP_SLOTS)
            slot(off) = from.cap;
    }

    uint8_t *holder() { return reinterpret_cast<uint8_t *>(heap.data()); }
    size_t size() const { return rg::HEADER + 2 * size_t(from.buf); }
    uint8_t *frame_bytes() { return reinterpret_cast<uint8_t *>(frame.data()); }
    uint64_t &slot(uint32_t off) { return rg::frame_slot(frame_bytes(), off); }
    uint64_t room() { return rg::room_of(slot(rg::CUR_SLOT), slot(rg::PREV_SLOT), rg::capacity_of(slot(rg::HOLDER_CAPACITY))); }

    bool neighbour_intact()
    {
        const uint8_t *n = holder() + size();
        return std::all_of(n, n + 0x400, [](uint8_t b) { return b == NEIGHBOUR; });
    }

    bool grow(uint64_t need, rg::Moved &m)
    {
        const int from_class = rg::class_of_rva(from.vtable_rva), to = rg::grown_class(from_class, need);
        if (to < 0)
            return false;
        larger.assign((rg::HEADER + 2 * size_t(rg::CLASSES[to].buf)) / 8, ~uint64_t(0));
        m.from = from, m.to = rg::CLASSES[to], m.was = registry_slot, m.now = reinterpret_cast<uintptr_t>(larger.data());
        rg::move_holder(frame_bytes(), registry_slot, m, IMAGE);
        return true;
    }

    // The two copies of a keyframe, as Ne_ReplayRecordable_ReadFrom makes them.
    void read_keyframe(uint64_t current, uint64_t previous)
    {
        memset(reinterpret_cast<void *>(slot(rg::PREV_SLOT)), STATE, previous);
        memset(reinterpret_cast<void *>(slot(rg::CUR_SLOT)), STATE, current);
    }
};

std::vector<uint8_t> unchanged(uint64_t state)
{
    std::vector<uint8_t> delta;
    for (; state > 255; state -= 255)
        delta.insert(delta.end(), {255, 0});
    delta.push_back(uint8_t(state));
    return delta;
}

uint64_t expand(const std::vector<uint8_t> &d) { return rr::delta_bytes(d.data(), d.size()); }

}

int main()
{
    CHECK(pit_stop_class().cap == 6144 && pit_stop_class().buf == 0x1880, "PitStopMG's holder takes 6144 bytes");

    Reading game;
    game.read_keyframe(PIT_STOP_26_CARS, PIT_STOP_26_CARS);
    CHECK(!game.neighbour_intact(), "without the guard the stored PitStopMG state of 26 cars runs over the next holder");

    Reading guarded;
    CHECK(rr::plan(PIT_STOP_26_CARS, guarded.room(), pit_stop_class().cap) == rr::Read::grow,
          "a stored state larger than its holder asks for a larger one");
    rg::Moved m;
    const bool grew = guarded.grow(PIT_STOP_26_CARS, m);
    CHECK(grew && m.to.cap >= 2 * PIT_STOP_26_CARS, "the larger holder takes twice the stored state");
    const uint8_t *fresh = reinterpret_cast<const uint8_t *>(guarded.larger.data());
    CHECK(fresh[rg::HEADER] == OLD && fresh[rg::HEADER + m.from.buf - 1] == OLD && fresh[rg::HEADER + m.from.buf] == 0 &&
              fresh[rg::HEADER + m.to.buf] == OLD && fresh[rg::HEADER + m.to.buf + m.from.buf - 1] == OLD &&
              fresh[rg::HEADER + m.to.buf + m.from.buf] == 0,
          "both states move along and the rest of each buffer is zero");
    guarded.read_keyframe(PIT_STOP_26_CARS, PIT_STOP_26_CARS);
    CHECK(guarded.neighbour_intact(), "with the guard the next holder keeps every byte");
    CHECK(fresh[rg::HEADER + PIT_STOP_26_CARS - 1] == STATE && fresh[rg::HEADER + PIT_STOP_26_CARS] == 0 &&
              fresh[rg::HEADER + m.to.buf + PIT_STOP_26_CARS - 1] == STATE,
          "both stored states are read whole");
    CHECK(rg::frame_slot(const_cast<uint8_t *>(fresh), 0) == IMAGE + m.to.vtable_rva, "the holder has the larger class's vtable");
    CHECK(guarded.registry_slot == m.now && guarded.slot(rg::HOLDER) == m.now, "the registry and the reader have the new holder");
    CHECK(guarded.slot(0xc8) == m.to.cap && guarded.slot(0x108) == m.to.cap, "both noted capacities are the new holder's");
    CHECK(guarded.slot(0xb8) == m.now + 0x1c && guarded.slot(0xd0) == m.now + 0x20 && guarded.slot(0xf0) == m.now + 0x30,
          "the header fields the reader writes are the new holder's");
    CHECK(rr::plan(PIT_STOP_26_CARS, guarded.room(), m.to.cap) == rr::Read::as_is, "the next read leaves the holder alone");

    uint64_t current = m.was + rg::HEADER, previous = m.was + rg::HEADER + m.from.buf, scratch = 0x1234;
    rr::follow(current, m), rr::follow(previous, m), rr::follow(scratch, m);
    CHECK(current == guarded.slot(rg::CUR_SLOT) && previous == guarded.slot(rg::PREV_SLOT) && scratch == 0x1234,
          "a delta loop's buffers follow the holder and its scratch buffer stays");

    const uint64_t room = pit_stop_class().buf, cap = pit_stop_class().cap;
    CHECK(rr::plan(0, room, cap) == rr::Read::as_is && rr::plan(cap, room, cap) == rr::Read::as_is &&
              rr::plan(room, room, cap) == rr::Read::as_is,
          "a stored state that fits the buffer is read by the game's code");
    CHECK(rr::plan(room + 1, room, cap) == rr::Read::grow, "one byte more is not");
    CHECK(rr::plan(cap, 0, cap) == rr::Read::as_is && rr::plan(cap + 1, 0, cap) == rr::Read::grow,
          "buffers that read out of order leave the capacity as the limit");

    const int largest = rg::CLASS_COUNT - 1;
    CHECK(rr::plan(rr::STATE_MAX, room, cap) == rr::Read::grow && rg::grown_class(10, rr::STATE_MAX) == largest,
          "the largest length the replay can hold takes the largest holder");
    CHECK(rr::plan(rr::STATE_MAX, rg::CLASSES[largest].buf, rg::CLASSES[largest].cap) == rr::Read::as_is,
          "the largest holder takes every length the replay can hold");
    CHECK(rr::plan(rr::STATE_MAX + 1, rg::CLASSES[largest].buf, rg::CLASSES[largest].cap) == rr::Read::leave_out &&
              rr::plan(~uint64_t(0), room, cap) == rr::Read::leave_out,
          "a longer state is left out, also where the buffer has a few bytes more");

    CHECK(expand({}) == 0 && expand({7}) == 7 && expand({7, 0}) == 7, "a delta may end after a count");
    CHECK(expand({7, 3, 1, 2, 3}) == 10 && expand({0, 2, 1, 2, 5, 0}) == 7, "copied and changed bytes both count");
    CHECK(expand({7, 200, 1, 2, 3}) == 10, "a run past the end of the delta counts the bytes that are there");
    CHECK(expand(unchanged(PIT_STOP_26_CARS)) == PIT_STOP_26_CARS, "a delta of an unchanged state counts the whole state");
    const std::vector<uint8_t> damaged(0xffff, 255);
    CHECK(expand(damaged) > rr::STATE_MAX && rr::plan(expand(damaged), room, cap) == rr::Read::leave_out,
          "a damaged delta that adds up to more than a state can be is left out");
    const std::vector<uint8_t> most = [] {
        std::vector<uint8_t> d;
        for (int i = 0; i < 0x7fff; i++)
            d.insert(d.end(), {255, 0});
        return d;
    }();
    CHECK(expand(most) == 0x7fffull * 255, "the largest sum a delta can make does not wrap");

    CHECK(rr::grown_line("PitStopMG", 6615, 6272, 16384) ==
              "[replay] the replay being read holds 6615 bytes of state for PitStopMG and its holder has room for 6272, so the "
              "holder grew to 16384",
          "the grown line names the recordable, the state, the room and the new capacity");
    CHECK(rr::left_out_line("", 70000, 6272) ==
              "[replay] the replay being read holds 70000 bytes of state for ?, its holder has room for 6272 and no larger "
              "holder is to be had, so that state is read past and it keeps its current one",
          "the left out line reads for an unnamed recordable");
    return failures ? 1 : 0;
}
