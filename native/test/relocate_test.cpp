// Host-native unit test for the core's relocation plans (native/src/core/capacity/relocate_logic.hpp).
// Built and run by native/test/run_tests.sh relocate.
//
// The decoded fields stand for real instructions of the KB build: the VehicleSystem allocation `mov edx, 0x290`
// (0x1407e82b4), the table store `mov [rsi+rcx*8+0xb0], rax` (0x142f45a0a), the pit lane bound `cmp dl, 0x1a`
// (0x1434bc56e) and a rip-relative read of the engine vehicle table.

#include "core/capacity/relocate_logic.hpp"

#include <cstdint>
#include <cstdio>
#include <cstring>
#include <span>
#include <string>

namespace cap = swofty_core::capacity;

static int failed = 0;

static void expect(bool ok, const char *what)
{
    std::printf("%s: %s\n", ok ? "ok  " : "FAIL", what);
    if (!ok)
        failed++;
}

constexpr cap::Move GROW_IN_PLACE[] = {
    {.from = 0x180, .to = 0x188, .size = 8},
    {.from = 0x188, .to = 0x290, .size = 0x108},
};
constexpr cap::Accessor NONE[] = {{"site_none", cap::Field::disp, 0}};

constexpr cap::Plan plan(const char *name, cap::Owner owner, std::span<const cap::Move> moves)
{
    return {name, "SWOFTY_TEST", owner, moves, NONE};
}

constexpr cap::Plan HEAP = plan("vehicle system", cap::Owner::heap("site_size", 0x290, 0xb0 + cap::VEHICLES * 8), GROW_IN_PLACE);

constexpr cap::Move TRACK_ARRAYS[] = {
    {.from = 0x50, .to = 0x50 + 27 * 4, .size = cap::VEHICLES * 4},
    {.from = 0xbc, .to = 0xbc + 27 * 4, .size = cap::VEHICLES * 4},
};
constexpr cap::Plan TRACK = plan("track space", cap::Owner::heap("site_ts_size", 0x200), TRACK_ARRAYS);

constexpr cap::Move TABLE[] = {{.from = 0, .to = 0x100, .size = cap::VEHICLES * 8}};
constexpr cap::Plan IMAGE = plan("vehicle table", cap::Owner::image("g_table", 0x100), TABLE);

static cap::Decoded disp32(int64_t disp)
{
    cap::Decoded d;
    d.length = 8;
    d.disp_size = 4;
    d.disp_offset = 4;
    d.disp = disp;
    d.operand_width = 64;
    return d;
}

static cap::Decoded imm(uint64_t value, uint8_t size, uint16_t width)
{
    cap::Decoded d;
    d.length = uint8_t(1 + size + 1);
    d.imm_size = size;
    d.imm_offset = 2;
    d.imm = value;
    d.operand_width = width;
    return d;
}

// A fake game for cap::commit: what each step did, in order, and which step fails.
struct FakeOps {
    std::string log;
    int fail_freeze = -1, fail_write = -1, fail_enable = -1, fail_restore = -1;
    int freezes = 0;
    bool frozen = false, fail_finish = false;
    bool freeze()
    {
        log += "F";
        if (freezes++ == fail_freeze)
            return false;
        frozen = true;
        return true;
    }
    void thaw()
    {
        log += "T";
        frozen = false;
    }
    bool write(size_t i)
    {
        log += frozen ? "w" + std::to_string(i) : "!w";
        return int(i) != fail_write;
    }
    bool restore(size_t i)
    {
        log += frozen ? "r" + std::to_string(i) : "!r";
        return int(i) != fail_restore;
    }
    bool enable(size_t i)
    {
        log += frozen ? "!e" : "e" + std::to_string(i);
        return int(i) != fail_enable;
    }
    void disable(size_t i) { log += "d" + std::to_string(i); }
    bool finish()
    {
        log += frozen ? "!f" : "f";
        return !fail_finish;
    }
};

static void commit_tests()
{
    const bool kinds[] = {false, true, false, true, false};
    std::span<const bool> k(kinds);
    FakeOps ok;
    cap::Committed c = cap::commit(ok, k);
    expect(c && ok.log == "Fw0w2w4Te1e3f", "the in-place writes go in frozen, then the hooks are enabled thawed, then finish");

    FakeOps bad_write;
    bad_write.fail_write = 2;
    c = cap::commit(bad_write, k);
    expect(!c && c.stage == cap::Committed::Stage::write && c.at == 2 && c.restored && bad_write.log == "Fw0w2r0T",
           "a failed write puts the writes before it back, still frozen, and enables nothing");

    FakeOps bad_enable;
    bad_enable.fail_enable = 3;
    c = cap::commit(bad_enable, k);
    expect(!c && c.stage == cap::Committed::Stage::enable && c.at == 3 && c.restored &&
               bad_enable.log == "Fw0w2w4Te1e3d1Fr4r2r0T",
           "a failed enable disables the hooks before it and puts every in-place write back, frozen, without finish");

    FakeOps bad_finish;
    bad_finish.fail_finish = true;
    c = cap::commit(bad_finish, k);
    expect(!c && c.stage == cap::Committed::Stage::finish && c.restored && bad_finish.log == "Fw0w2w4Te1e3fd3d1Fr4r2r0T",
           "a failed finish disables every hook and puts every in-place write back, frozen");

    FakeOps finish_undo;
    finish_undo.fail_finish = true;
    finish_undo.fail_restore = 2;
    c = cap::commit(finish_undo, k);
    expect(!c && c.stage == cap::Committed::Stage::finish && !c.restored && finish_undo.log == "Fw0w2w4Te1e3fd3d1Fr4r2r0T",
           "a failed undo after a failed finish still tries every write and reports half patched");

    FakeOps bad_freeze;
    bad_freeze.fail_freeze = 0;
    c = cap::commit(bad_freeze, k);
    expect(!c && c.stage == cap::Committed::Stage::freeze && c.restored && bad_freeze.log == "FT", "no thread hold, no write");

    FakeOps no_refreeze;
    no_refreeze.fail_enable = 1;
    no_refreeze.fail_freeze = 1;
    c = cap::commit(no_refreeze, k);
    expect(!c && !c.restored && no_refreeze.log == "Fw0w2w4Te1FT", "an undo that cannot hold the threads reports half patched");

    FakeOps bad_restore;
    bad_restore.fail_enable = 3;
    bad_restore.fail_restore = 2;
    c = cap::commit(bad_restore, k);
    expect(!c && !c.restored && bad_restore.log == "Fw0w2w4Te1e3d1Fr4r2r0T", "a failed undo write still tries the others");
}

static void after_tests()
{
    static const cap::Plan system{.name = "pit system"};
    static const cap::Plan manager{.name = "pit manager", .after = "pit system"};
    static const cap::Plan early{.name = "early", .after = "pit manager"};
    static const cap::Plan lost{.name = "lost", .after = "nowhere"};
    const cap::Plan *const list[] = {&early, &system, &manager, &lost};
    std::span<const cap::Plan *const> plans(list);
    const bool none[4] = {}, system_only[4] = {false, true, false, false};
    expect(cap::after_state(plans, 1, std::span<const bool>(none, 1)) == cap::After::ok, "a plan without after may apply");
    expect(cap::after_state(plans, 2, std::span<const bool>(system_only, 2)) == cap::After::ok,
           "a plan applies after the plan it names applied");
    expect(cap::after_state(plans, 2, std::span<const bool>(none, 2)) == cap::After::not_applied,
           "a plan whose named plan did not apply is refused");
    expect(cap::after_state(plans, 0, std::span<const bool>(none, 0)) == cap::After::not_listed,
           "a plan named only later in the list does not count");
    expect(cap::after_state(plans, 3, std::span<const bool>(system_only, 3)) == cap::After::not_listed,
           "an unknown name is refused");
}

int main()
{
    cap::Layout l = cap::layout(HEAP);
    expect(l.ok, "the grow-in-place plan lays out");
    expect(l.offset[0] == 0x2b0 && l.offset[1] == 0x2b8, "moved fields start past the grown table, offsets kept mod 16");
    expect(l.size == 0x3c0, "the owner grows to 0x3c0 bytes");
    expect(cap::moved(HEAP, l, 0x180) == 0x2b0 && cap::moved(HEAP, l, 0x270) == 0x2b8 + 0xe8,
           "a moved byte keeps its place in its field");
    expect(cap::moved(HEAP, l, 0xb0 + 8 * 10) == 0xb0 + 8 * 10, "a byte outside every move stays");

    cap::Where w{0x1407e82b4, 0x140000000, 0, 0};
    cap::Patch p = cap::patch(HEAP, l, {"site_size", cap::Field::imm, 0x290}, imm(0x290, 4, 32), w);
    expect(p.ok && p.size == 4 && p.offset == 2 && p.bytes == 0x3c0, "the allocation size becomes the grown size");

    p = cap::patch(HEAP, l, {"site_count", cap::Field::disp, 0x180}, disp32(0x180), w);
    expect(p.ok && p.size == 4 && p.offset == 4 && p.bytes == 0x2b0, "the count's displacement follows its move");
    p = cap::patch(HEAP, l, {"site_cfg", cap::Field::disp, 0x1d0}, disp32(0x1d0), w);
    expect(p.ok && p.bytes == 0x2b8 + 0x48, "a config field's displacement follows its move");
    p = cap::patch(HEAP, l, {"site_end", cap::Field::disp, 0x180, 0xb0 + cap::VEHICLES * 8}, disp32(0x180), w);
    expect(p.ok && p.bytes == 0x2b0, "a table end pointer takes the value the plan gives");
    p = cap::patch(HEAP, l, {"site_table", cap::Field::disp, 0xb0}, disp32(0xb0), w);
    expect(!p.ok && std::strstr(p.error, "in no move"), "a displacement outside every move needs a value");
    p = cap::patch(HEAP, l, {"site_count", cap::Field::disp, 0x180}, disp32(0x188), w);
    expect(!p.ok && std::strstr(p.error, "the plan says"), "a displacement other than the plan's is refused");
    cap::Decoded small = disp32(0x68);
    small.disp_size = 1;
    p = cap::patch(HEAP, l, {"site_pit", cap::Field::disp, 0x68}, small, w);
    expect(!p.ok && std::strstr(p.error, "disp8"), "a disp8 instruction listed as disp is refused");
    p = cap::patch(HEAP, l, {"site_pit", cap::Field::disp8, 0x68}, small, w);
    expect(!p.ok && std::strstr(p.error, "in no move"), "a disp8 outside every move needs a value");
    p = cap::patch(HEAP, l, {"site_pit", cap::Field::disp8, 0x68, 0x2b0}, small, w);
    expect(p.ok && p.hooked && p.size == 0 && p.from == 0x68 && p.to == 0x2b0, "a disp8 with a given value is hooked");
    cap::Layout tl = cap::layout(TRACK);
    cap::Decoded store50 = disp32(0x50);
    store50.disp_size = 1;
    p = cap::patch(TRACK, tl, {"site_store50", cap::Field::disp8, 0x50}, store50, w);
    expect(tl.ok && p.ok && p.hooked && p.to == cap::moved(TRACK, tl, 0x50) && p.to == 0x200,
           "a disp8 inside a move is hooked with the moved offset");
    p = cap::patch(TRACK, tl, {"site_storebc", cap::Field::disp8, 0xbc}, disp32(0xbc), w);
    expect(!p.ok && std::strstr(p.error, "has a disp32"), "a disp32 instruction listed as disp8 is refused");
    p = cap::patch(TRACK, tl, {"site_storebc", cap::Field::disp, 0xbc}, disp32(0xbc), w);
    expect(p.ok && !p.hooked && p.bytes == 0x30c, "the disp32 sibling is written in place, offset kept mod 16");

    p = cap::patch(HEAP, l, {"site_bound", cap::Field::imm, 0x1a, cap::VEHICLES - 1}, imm(0x1a, 1, 8), w);
    expect(p.ok && p.size == 1 && p.bytes == 0x3f, "cmp dl, 0x1a becomes cmp dl, 0x3f");
    p = cap::patch(HEAP, l, {"site_bound", cap::Field::imm, 0x1a, 0xc0}, imm(0x1a, 1, 8), w);
    expect(p.ok && p.bytes == 0xc0, "an 8-bit operand takes an unsigned imm8");
    p = cap::patch(HEAP, l, {"site_bound", cap::Field::imm, 0x1a, 0xc0}, imm(0x1a, 1, 32), w);
    expect(!p.ok && std::strstr(p.error, "does not fit"), "a sign-extended imm8 cannot hold 0xc0");
    p = cap::patch(HEAP, l, {"site_bound", cap::Field::imm, 0x1b}, imm(0x1b, 1, 32), w);
    expect(!p.ok && std::strstr(p.error, "needs its new value"), "a bound without a new value is refused");
    p = cap::patch(HEAP, l, {"site_bound", cap::Field::imm, -1, 0x40}, imm(0xff, 1, 32), w);
    expect(p.ok && p.bytes == 0x40, "a sign-extended imm8 of -1 matches -1");
    p = cap::patch(HEAP, l, {"site_bound", cap::Field::imm, 0x1a, 0x3f}, imm(0x1b, 1, 8), w);
    expect(!p.ok, "an immediate other than the plan's is refused");
    p = cap::patch(HEAP, l, {"site_bound", cap::Field::imm_wide, 0x1a, 0x1234}, imm(0x1a, 1, 32), w);
    expect(p.ok && p.hooked && p.to == 0x1234, "an immediate that needs a wider encoding is hooked");
    p = cap::patch(HEAP, l, {"site_bound", cap::Field::imm_wide, 0x1a, 0x3f}, imm(0x1a, 1, 32), w);
    expect(!p.ok && std::strstr(p.error, "fits in place"), "an immediate that fits in place listed as imm_wide is refused");

    cap::Layout il = cap::layout(IMAGE);
    expect(il.ok && il.offset[0] == 0 && il.size == cap::VEHICLES * 8, "an image owner's block holds the grown table");
    cap::Where iw{0x140602000, 0x140000000, 0x146ce86e0, 0x14d000000};
    cap::Decoded rip = disp32(0);
    rip.rip_relative = true;
    rip.length = 8;
    rip.disp = int64_t(0x146ce86e0 + 0x10) - int64_t(0x140602000 + 8);
    p = cap::patch(IMAGE, il, {"site_read", cap::Field::rip, 0x10}, rip, iw);
    expect(p.ok && int32_t(uint32_t(p.bytes)) == int64_t(0x14d000000 + 0x10) - int64_t(0x140602000 + 8),
           "a rip-relative read is retargeted into the block");
    p = cap::patch(IMAGE, il, {"site_read", cap::Field::rip, 0x18}, rip, iw);
    expect(!p.ok && std::strstr(p.error, "the plan says"), "a rip-relative read of another slot is refused");
    cap::Decoded based = disp32(0x6ce86e0 + 0x20);
    p = cap::patch(IMAGE, il, {"site_based", cap::Field::disp, 0x6ce86e0 + 0x20}, based, iw);
    expect(p.ok && p.bytes == 0xd000000 + 0x20, "an image-base-relative displacement is retargeted into the block");
    cap::Where far{0x140602000, 0x140000000, 0x146ce86e0, 0x1d0000000};
    p = cap::patch(IMAGE, il, {"site_read", cap::Field::rip, 0x10}, rip, far);
    expect(!p.ok && std::strstr(p.error, "reach"), "a block out of reach is refused");
    p = cap::patch(HEAP, l, {"site_read", cap::Field::rip, 0x10}, rip, w);
    expect(!p.ok, "a rip-relative accessor of a heap owner is refused");
    cap::Decoded image_small = disp32(0x6ce86e0 + 0x20);
    image_small.disp_size = 1;
    p = cap::patch(IMAGE, il, {"site_based", cap::Field::disp8, 0x6ce86e0 + 0x20, 0x40}, image_small, iw);
    expect(!p.ok && std::strstr(p.error, "image owner is live"), "a disp8 accessor of an image owner is refused");
    p = cap::patch(IMAGE, il, {"site_bound", cap::Field::imm_wide, 0x1a, 0x1234}, imm(0x1a, 1, 32), iw);
    expect(!p.ok && std::strstr(p.error, "image owner is live"), "an imm_wide accessor of an image owner is refused");

    constexpr cap::Move OVERLAP[] = {{.from = 0x10, .to = 0x20, .size = 0x10}, {.from = 0x18, .to = 0x28, .size = 0x10}};
    constexpr cap::Owner SMALL_OWNER = cap::Owner::heap("s", 0x40);
    const cap::Plan BAD = plan("bad", SMALL_OWNER, OVERLAP);
    expect(!cap::layout(BAD).ok, "overlapping moves are refused");
    constexpr cap::Move SHRINK[] = {{.from = 0x10, .to = 0x20, .size = 8}};
    const cap::Plan SMALL = plan("small", SMALL_OWNER, SHRINK);
    expect(!cap::layout(SMALL).ok, "a move that shrinks is refused");
    constexpr cap::Move OUTSIDE[] = {{.from = 0x30, .to = 0x50, .size = 0x20}};
    const cap::Plan PAST = plan("past", SMALL_OWNER, OUTSIDE);
    expect(!cap::layout(PAST).ok, "a move past the owner is refused");

    commit_tests();
    after_tests();

    if (failed) {
        std::printf("%d failed\n", failed);
        return 1;
    }
    std::printf("all passed\n");
    return 0;
}
