#pragma once

#include <atomic>
#include <cstddef>
#include <cstdint>
#include <cstring>

// The decision of the tyre effect list guard (tyre_vfx_guard.cpp): whether a call of Game_Vfx_UpdateWheelTyreInstance
// would run its part list loop over a list that cannot be a list. Mem::read(address, out) is a guarded read.

namespace runtime::tyre_vfx {

constexpr uintptr_t OWNER_AT_RSP = 0x28;
constexpr uintptr_t HOLDERS = 0x1e8;
constexpr uintptr_t HOLDER_LISTS = 0x40;
constexpr uintptr_t HOLDER_STATE = 0x48;
constexpr uintptr_t STATE_PENDING = 0x20;
constexpr uintptr_t STATE_FLAG_A = 0x38;
constexpr uintptr_t STATE_FLAG_B = 0x18;
constexpr uintptr_t STATE_FLAG = 0x31;
constexpr uintptr_t LISTS_OUTER = 0x1e8;
constexpr uintptr_t OUTER_BEGIN = 0x48;
constexpr uint64_t OUTER_ITEM = 0x20;
constexpr uint64_t MOST_ITEMS = 65536;
constexpr int DUMP_WORDS = 12;

enum class Shape : uint8_t { list, backwards, no_begin, ragged, too_long };

// The game runs the loop while end differs from begin and counts (end - begin) >> 5, unsigned.
inline Shape shape(uint64_t begin, uint64_t end)
{
    if (begin == end)
        return Shape::list;
    if (end < begin)
        return Shape::backwards;
    if (!begin)
        return Shape::no_begin;
    if ((end - begin) % OUTER_ITEM)
        return Shape::ragged;
    return (end - begin) / OUTER_ITEM > MOST_ITEMS ? Shape::too_long : Shape::list;
}

inline const char *shape_text(Shape s)
{
    switch (s) {
    case Shape::backwards:
        return "ends before it begins";
    case Shape::no_begin:
        return "has an end and no beginning";
    case Shape::ragged:
        return "is not a whole number of items";
    case Shape::too_long:
        return "is impossibly long";
    default:
        return "is a list";
    }
}

enum class Verdict : uint8_t { run, unread, broken };

struct Check {
    Verdict verdict = Verdict::run;
    Shape shape = Shape::list;
    uint64_t owner = 0, begin = 0, end = 0;
};

// The call's vehicle id, wheel, tyre visual and fifth argument, followed in the order the function reads them. A null
// the function itself returns at, and anything that keeps it out of the loop, leaves the call to the game.
template <class Mem> Check check(Mem &mem, uint32_t vehicle, uint32_t wheel, uint64_t visual, uint64_t fifth)
{
    Check out;
    auto unread = [&out] {
        out.verdict = Verdict::unread;
        return out;
    };
    if ((vehicle & 0xff) == 0xff || !fifth)
        return out;
    uint64_t holder = 0, state = 0, a = 0, b = 0, lists = 0, pending[2] = {}, outer[2] = {};
    uint8_t flag = 0;
    if (!mem.read(visual + HOLDERS + uint64_t(wheel) * 8, holder))
        return unread();
    if (!holder)
        return out;
    if (!mem.read(holder + HOLDER_STATE, state))
        return unread();
    if (!state)
        return out;
    if (!mem.read(state + STATE_FLAG_A, a) || !mem.read(a + STATE_FLAG_B, b) || !mem.read(b + STATE_FLAG, flag))
        return unread();
    if (!flag)
        return out;
    if (!mem.read(holder + HOLDER_LISTS, lists))
        return unread();
    if (!lists)
        return out;
    if (!mem.read(state + STATE_PENDING, pending))
        return unread();
    if (pending[0] != pending[1])
        return out;
    if (!mem.read(lists + LISTS_OUTER, out.owner) || !mem.read(out.owner + OUTER_BEGIN, outer))
        return unread();
    out.begin = outer[0];
    out.end = outer[1];
    out.shape = shape(out.begin, out.end);
    if (out.shape != Shape::list)
        out.verdict = Verdict::broken;
    return out;
}

// One log line for each vehicle id and wheel in each session.
class Told {
public:
    bool first(uint32_t vehicle, uint32_t wheel, uint64_t session)
    {
        std::atomic<uint64_t> &slot = seen_[vehicle & 0xff][wheel & 3];
        return slot.load(std::memory_order_relaxed) != session + 1 && slot.exchange(session + 1) != session + 1;
    }

private:
    std::atomic<uint64_t> seen_[256][4]{};
};

inline bool off(const char *value) { return value && (!std::strcmp(value, "0") || !std::strcmp(value, "off")); }

// The guard and the entry probe share one hook, so it is placed while either is on.
struct Switches {
    bool guard, probe;

    bool hook() const { return guard || probe; }
};

inline Switches switches(const char *guard_env, const char *probe_env) { return {!off(guard_env), !off(probe_env)}; }

}
