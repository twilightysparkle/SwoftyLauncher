#include "core/guards/session/race_strategy_plan_logic.hpp"

#include <cstdio>
#include <map>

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

namespace rsp = runtime::race_strategy_plan;

struct Memory {
    std::map<uint64_t, uint8_t> bytes;

    void put(uint64_t at, const void *in, size_t n)
    {
        for (size_t i = 0; i < n; i++)
            bytes[at + i] = static_cast<const uint8_t *>(in)[i];
    }
    void u64(uint64_t at, uint64_t v) { put(at, &v, sizeof v); }
    void i32(uint64_t at, int32_t v) { put(at, &v, sizeof v); }
    uint64_t get(uint64_t at)
    {
        uint64_t v = 0;
        read(at, &v, sizeof v);
        return v;
    }
    bool read(uint64_t at, void *out, size_t n) const
    {
        for (size_t i = 0; i < n; i++) {
            auto it = bytes.find(at + i);
            if (it == bytes.end())
                return false;
            static_cast<uint8_t *>(out)[i] = it->second;
        }
        return true;
    }
};

static bool mem_read(uint64_t at, void *out, size_t n, void *ctx) { return static_cast<Memory *>(ctx)->read(at, out, n); }

static bool mem_write(uint64_t at, const void *in, size_t n, void *ctx)
{
    Memory &m = *static_cast<Memory *>(ctx);
    uint8_t probe;
    if (!m.read(at, &probe, 1))
        return false;
    m.put(at, in, n);
    return true;
}

constexpr uint64_t STRATEGY = 0x10000, VIEW = 0x20000, SYSTEM = 0x21000, TABLE = 0x22000, ENTRY = 0x23000, COMPONENT = 0x24000,
                   PLAN0 = 0x30000, PLAN1 = 0x30100, PLAN4 = 0x30400, STINTS = 0x40000;
constexpr uint64_t STACK = 0x50000, RETURN = 0x140123456;

static Memory strategy(uint8_t car, bool vehicle, uint64_t plan_begin[8], uint64_t plan_end[8], uint64_t working,
                       uint64_t count = 20)
{
    Memory m;
    m.put(STRATEGY + rsp::CAR_INDEX, &car, 1);
    m.u64(STRATEGY + rsp::SESSION_VIEW, VIEW);
    m.u64(VIEW + rsp::VEHICLE_SYSTEM, SYSTEM);
    m.u64(SYSTEM + rsp::VEHICLE_TABLE, TABLE);
    m.u64(SYSTEM + rsp::VEHICLE_TABLE_END, TABLE + count * 8);
    for (int i = 0; i < 32; i++)
        m.u64(TABLE + i * 8, 0);
    if (vehicle) {
        m.u64(TABLE + car * 8ull, ENTRY);
        m.u64(ENTRY + rsp::VEHICLE_COMPONENT, COMPONENT);
        m.u64(COMPONENT, 1);
    }
    for (int i = 0; i < 8; i++) {
        uint64_t plan = 0x30000 + i * 0x100;
        m.u64(STRATEGY + rsp::PLAN_TABLE + i * 8, plan);
        m.u64(plan + rsp::PLAN_STINTS_BEGIN, plan_begin[i]);
        m.u64(plan + rsp::PLAN_STINTS_END, plan_end[i]);
    }
    m.u64(STRATEGY + rsp::WORKING_BEGIN, working);
    m.i32(STRATEGY + rsp::SELECTED, 0);
    m.i32(STRATEGY + rsp::SELECTED + 4, 0);
    m.i32(STRATEGY + rsp::SELECTED + 8, 0);
    uint64_t frame[9] = {0xb1, 0xb2, 0xb3, 0xb4, 0xc1, 0xc2, 0xc3, 0xc4, RETURN};
    m.put(STACK + rsp::FRAME_LOCALS, frame, sizeof frame);
    return m;
}

int main()
{
    uint64_t none[8] = {};
    uint64_t empty_block[4] = {};

    CHECK(!rsp::writes_null(0, 0x1000, 0x1038), "a plan with stints fills the working vector");
    CHECK(rsp::writes_null(0, 0x1000, 0x1000), "an empty plan with a null working vector faults");
    CHECK(!rsp::writes_null(0x5000, 0x1000, 0x1000), "a working vector the game already holds does not fault");
    CHECK(rsp::slot_of(rsp::game_selection(1)) == 4 && rsp::slot_of({1, 0, 1}) * 8 == 0x28,
          "the game's selection is a plan 0 or 1 with the other ints 0, slot a * 4");

    {
        Memory m = strategy(3, true, none, none, 0);
        rsp::Regs r;
        r.rsi = STRATEGY;
        r.r13 = PLAN0;
        r.rip = 0x1234;
        rsp::Outcome o = rsp::on_plan_loaded(r, empty_block, mem_read, mem_write, &m);
        CHECK(o.action == rsp::Action::left_empty && o.car == 3, "no plan with stints leaves the plan empty");
        CHECK(r.r13 == PLAN0 && r.rip == 0x1234, "an empty selected plan stays the selected plan");
    }
    {
        uint64_t b[8] = {}, e[8] = {};
        b[4] = STINTS;
        e[4] = STINTS + 0x38;
        b[1] = STINTS;
        e[1] = STINTS + 0x38;
        Memory m = strategy(3, true, b, e, 0);
        rsp::Regs r;
        r.rsi = STRATEGY;
        r.r13 = PLAN0;
        rsp::Outcome o = rsp::on_plan_loaded(r, empty_block, mem_read, mem_write, &m);
        CHECK(o.action == rsp::Action::substituted && r.r13 == PLAN4, "the first selectable plan with stints replaces r13");
        CHECK(m.get(STRATEGY + rsp::SELECTED) == 1, "the selection ints are 1, 0, 0 (a = 1; b and c stay 0)");
        CHECK(o.with == 1, "only selectable plans are counted (plan 1 is not one)");
    }
    {
        uint64_t b[8] = {}, e[8] = {};
        b[0] = STINTS;
        e[0] = STINTS + 0x38;
        Memory m = strategy(3, true, b, e, 0);
        rsp::Regs r;
        r.rsi = STRATEGY;
        r.r13 = PLAN0;
        rsp::Outcome o = rsp::on_plan_loaded(r, empty_block, mem_read, mem_write, &m);
        CHECK(o.action == rsp::Action::none && r.r13 == PLAN0, "a selected plan with stints is left alone");
    }
    {
        Memory m = strategy(3, true, none, none, 0x7000);
        rsp::Regs r;
        r.rsi = STRATEGY;
        r.r13 = PLAN0;
        CHECK(rsp::on_plan_loaded(r, empty_block, mem_read, mem_write, &m).action == rsp::Action::none,
              "a working vector the game holds is left alone");
    }
    {
        Memory m = strategy(3, true, none, none, 0);
        rsp::Regs r;
        r.rsi = STRATEGY;
        r.r13 = 0;
        rsp::on_plan_loaded(r, empty_block, mem_read, mem_write, &m);
        CHECK(r.r13 == reinterpret_cast<uint64_t>(empty_block), "a null plan pointer becomes the empty block");
    }
    {
        Memory m = strategy(20, false, none, none, 0);
        rsp::Regs r;
        r.rsi = STRATEGY;
        r.r13 = PLAN0;
        r.rsp = STACK;
        r.rax = 99;
        rsp::Outcome o = rsp::on_plan_loaded(r, empty_block, mem_read, mem_write, &m);
        CHECK(o.action == rsp::Action::unwound, "a car whose vehicle is not in the table returns from the function");
        CHECK(r.trampoline_rsp == STACK + 0x28 + 8 * 8 && r.rsp == STACK && r.rax == 0,
              "the hook returns through the slot holding the return address");
        CHECK(r.rbx == 0xb1 && r.rbp == 0xb2 && r.rdi == 0xb3 && r.rsi == 0xb4 && r.r12 == 0xc1 && r.r13 == 0xc2 &&
                  r.r14 == 0xc3 && r.r15 == 0xc4,
              "the callee-saved registers are popped in the game's order");
    }

    {
        Memory m = strategy(20, true, none, none, 0);
        CHECK(!rsp::car_resolves(STRATEGY, mem_read, &m),
              "car 20 of 20 session vehicles is past the vector, whatever follows it");
        Memory in = strategy(19, true, none, none, 0);
        CHECK(rsp::car_resolves(STRATEGY, mem_read, &in), "the last session vehicle resolves");
        Memory hole = strategy(5, false, none, none, 0);
        CHECK(!rsp::car_resolves(STRATEGY, mem_read, &hole), "an empty slot inside the vector does not resolve");
    }

    {
        Memory m;
        constexpr uint64_t ALLOC = 0x70000, SETS = 0x80000;
        for (int g = 0; g < rsp::DRY_GROUPS; g++) {
            m.u64(ALLOC + rsp::ALLOCATION_GROUPS_BEGIN + g * rsp::ALLOCATION_GROUP_STRIDE, SETS);
            m.u64(ALLOC + rsp::ALLOCATION_GROUPS_END + g * rsp::ALLOCATION_GROUP_STRIDE,
                  SETS + (g == 0 ? 3 * rsp::TYRE_SET_STRIDE : 0));
        }
        const uint32_t tags[3] = {5, 5, 0};
        const uint8_t flags[3] = {8, 8, 0};
        for (int i = 0; i < 3; i++) {
            m.put(SETS + i * rsp::TYRE_SET_STRIDE + rsp::TYRE_SET_TAG, &tags[i], 4);
            m.put(SETS + i * rsp::TYRE_SET_STRIDE + rsp::TYRE_SET_FLAGS, &flags[i], 1);
        }
        CHECK(rsp::dry_sets_text(ALLOC, mem_read, &m) ==
                  "group 0: 3 sets (2 x tag 5 flags 0x08, 1 x tag 0 flags 0x00); group 1: 0 sets; group 2: 0 sets",
              "the dry groups are described by set tags and flags");
        CHECK(rsp::dry_sets_text(0x1, mem_read, &m).find("group 0: unreadable") == 0, "an unreadable allocation says so");
    }

    {
        Memory m;
        constexpr uint64_t COMPONENT = 0x90000, ALLOC = 0x70000, CLASS = 0xa0000;
        m.i32(ALLOC + rsp::ALLOCATION_KEY, 0x00370004);
        m.i32(ALLOC + rsp::ALLOCATION_PRESET, 1);
        m.u64(COMPONENT + rsp::COMPONENT_CLASS, CLASS);
        m.i32(CLASS + rsp::CLASS_SETUP_MODES, 0x3);
        m.i32(CLASS + rsp::CLASS_SEASONS, 0x10);
        m.i32(CLASS + rsp::CLASS_FORMATS, 0x1);
        CHECK(rsp::allocation_text(COMPONENT, ALLOC, mem_read, &m) ==
                  "allocation driver 4 id 55 preset type 1; compound class masks setup 0x3 season 0x10 format 0x1",
              "the allocation's key and preset type and the class masks are named");
        CHECK(rsp::allocation_text(0x1, 0x1, mem_read, &m) == "allocation unreadable; no compound class",
              "unreadable memory is said, not read");
    }

    rsp::Regs r;
    r.rax = 0;
    CHECK(rsp::on_stint_store(r, 0x1000, rsp::STINT_AGE_STORE_LEN) && r.rip == 0x1007,
          "a null working vector skips the age store to the next instruction");
    r.rax = 0x5000;
    r.rip = 0x2000;
    CHECK(!rsp::on_stint_store(r, 0x1000, rsp::STINT_AGE_STORE_LEN) && r.rip == 0x2000, "a held vector runs the store");
    r.rax = 0;
    CHECK(rsp::on_stint_store(r, 0x3000, rsp::STINT_WEAR_STORE_LEN) && r.rip == 0x3005,
          "a null working vector skips the wear store to the next instruction");

    printf("%s\n", failures ? "FAILED" : "all passed");
    return failures ? 1 : 0;
}
