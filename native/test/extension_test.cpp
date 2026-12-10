// Host-native unit test for extension tables (native/src/core/capacity/extension_logic.hpp and their place in
// relocate_logic.hpp's plans). Built and run by native/test/run_tests.sh extension.
//
// The three tables are the KB build's: the VehicleTerminalDamageSystem's records (0xfa0-byte owner, 27 records of 0x70
// at +0x50, count at +0xc20; allocation `mov edx, 0xfa0` at 0x1407f2393), the VehicleHelperSystem's per-car cache
// (0x7b8-byte owner, 27 pointers at +0xa0) and the ParameterStudioSystem's slots (0x52b0-byte owner, 32 slots of 0x290
// at +0xa0). The decoded fields stand for `cmp qword ptr [rcx+0xc20], rbx` (0x142f164a7) and its disp8 form.

#include "core/capacity/relocate_logic.hpp"

#include <cstdint>
#include <cstdio>
#include <cstring>
#include <span>

namespace cap = swofty_core::capacity;

static int failed = 0;

static void expect(bool ok, const char *what)
{
    std::printf("%s: %s\n", ok ? "ok  " : "FAIL", what);
    if (!ok)
        failed++;
}

constexpr cap::Extension RECORDS[] = {{.name = "records", .base = 0x50, .stride = 0x70, .cap = 27, .count = 0xc20}};
constexpr cap::Extension CACHE[] = {{.name = "cache", .base = 0xa0, .stride = 8, .cap = 27}};
constexpr cap::Extension SLOTS[] = {{.name = "slots", .base = 0xa0, .stride = 0x290, .cap = 32, .start = 0x52b0}};
constexpr cap::Accessor NONE[] = {{"site_none", cap::Field::ext_count, 0xc20}};

constexpr cap::Plan with(const char *name, cap::Owner owner, std::span<const cap::Extension> x,
                         std::span<const cap::Move> moves = {})
{
    return {.name = name, .env = "SWOFTY_TEST", .owner = owner, .moves = moves, .accessors = NONE, .extensions = x};
}

constexpr cap::Plan DAMAGE = with("terminal damage records", cap::Owner::heap("site_td_size", 0xfa0), RECORDS);
constexpr cap::Plan HELPER = with("vehicle helper cache", cap::Owner::heap("site_vh_size", 0x7b8), CACHE);
constexpr cap::Plan STUDIO = with("parameter studio slots", cap::Owner::heap("site_pss_size", 0x52b0), SLOTS);

static cap::Decoded disp(int64_t value, uint8_t size)
{
    cap::Decoded d;
    d.length = uint8_t(3 + size);
    d.disp_size = size;
    d.disp_offset = 3;
    d.disp = value;
    d.operand_width = 64;
    return d;
}

static void layouts()
{
    cap::Layout l = cap::layout(DAMAGE);
    expect(l.ok, "a plan with an extension and no move lays out");
    expect(l.ext[0].header == 0xfa0 && l.ext[0].start == 0xfb0, "the records' header follows the owner, the slots follow it");
    expect(l.ext[0].gap == 0x390 && l.size == 0x1fe0, "the records' gap is 0x390 and the owner grows to 0x1fe0");
    l = cap::layout(HELPER);
    expect(l.ok && l.ext[0].header == 0, "a table with no count has no header");
    expect(l.ext[0].start == 0x7c8 && l.ext[0].gap == 0x650, "the cache's slot 27 keeps its stock alignment at 0x7c8");
    expect(l.size == 0x8f0, "the cache's owner grows to 0x8f0");
    l = cap::layout(STUDIO);
    expect(l.ok && l.ext[0].start == 0x52b0 && l.ext[0].gap == 0x10,
           "the studio's slot 32 starts at 0x52b0, 0x10 past its stock place");
    expect(l.size == 0x52b0 + 32 * 0x290, "the studio's owner grows by 32 slots");
}

static void refusals()
{
    constexpr cap::Extension inside[] = {{.name = "inside", .base = 0x50, .stride = 0x70, .cap = 27, .count = 0x60}};
    expect(!cap::layout(with("x", cap::Owner::heap("s", 0xfa0), inside)).ok, "a count inside the table is refused");
    constexpr cap::Extension past[] = {{.name = "past", .base = 0x50, .stride = 0x70, .cap = 40}};
    expect(!cap::layout(with("x", cap::Owner::heap("s", 0xfa0), past)).ok, "a stock table past the owner is refused");
    constexpr cap::Extension full[] = {{.name = "full", .base = 0, .stride = 8, .cap = cap::VEHICLES}};
    expect(!cap::layout(with("x", cap::Owner::heap("s", 0x1000), full)).ok, "a table already holding every vehicle is refused");
    constexpr cap::Extension odd[] = {{.name = "odd", .base = 0xa0, .stride = 0x290, .cap = 32, .start = 0x52b8}};
    expect(!cap::layout(with("x", cap::Owner::heap("s", 0x52b0), odd)).ok,
           "a start out of the stock slots' alignment is refused");
    constexpr cap::Move over[] = {{.from = 0xc20, .to = 0xc28, .size = 8}};
    expect(!cap::layout(with("x", cap::Owner::heap("s", 0xfa0), RECORDS, over)).ok, "a move over the count is refused");
    expect(!cap::layout(with("x", cap::Owner::image("g", 0xfa0), RECORDS)).ok, "an extension on an image owner is refused");
    constexpr cap::Move tail[] = {{.from = 0xf78, .to = 0xf90, .size = 0x30}};
    cap::Layout l = cap::layout(with("x", cap::Owner::heap("s", 0xfa0), RECORDS, tail));
    expect(l.ok && l.offset[0] == 0xfa8 && l.ext[0].header == 0xfe0 && l.ext[0].start == 0xff0,
           "moves are placed first and the extension after them");
}

static void slots()
{
    cap::Layout l = cap::layout(DAMAGE);
    const cap::Extension &x = RECORDS[0];
    const cap::ExtLayout &e = l.ext[0];
    expect(cap::slot_offset(x, e, 0) == 0x50 && cap::slot_offset(x, e, 26) == 0x50 + 26 * 0x70, "stock ids stay in place");
    expect(cap::slot_offset(x, e, 27) == 0xfb0 && cap::slot_offset(x, e, 63) == 0xfb0 + 36 * 0x70,
           "ids 27 to 63 are in the extension");
    expect(cap::slot_offset(x, e, 64) == -1, "an id past VEHICLES has no slot");
    expect(cap::slot_offset(x, e, 63) + 0x70 <= l.size, "the last slot fits the grown owner");
    for (uint32_t id = 0; id < cap::VEHICLES; id++)
        if (0x50 + int64_t(cap::index_result(x, e, id, 64)) != cap::slot_offset(x, e, id)) {
            expect(false, "ext_index leaves owner + base + dst at the slot for every id");
            break;
        }
    expect(cap::index_result(x, e, 26, 64) == 26 * 0x70 && cap::index_result(x, e, 27, 64) == 27 * 0x70 + 0x390,
           "ext_index adds the gap from id 27 on");
    expect(cap::index_result(x, e, 0x1'0000'001bull, 32) == 27 * 0x70 + 0x390, "a 32-bit imul compares the id at its width");
    expect(cap::scaled_base(x, e, 0x1000, 26, 0x70) == 0x1000 && cap::scaled_base(x, e, 0x1000, 27, 0x70) == 0x1390,
           "ext_scaled raises the base by the gap from id 27 on");
    expect(cap::scaled_base(x, e, 0x1000, 26 * 0x70, 1) == 0x1000 && cap::scaled_base(x, e, 0x1000, 27 * 0x70 - 1, 1) == 0x1000 &&
               cap::scaled_base(x, e, 0x1000, 27 * 0x70, 1) == 0x1390,
           "a byte offset index (scale 1) is raised from id 27's offset on");
    expect(cap::scaled_limit(x, 8) == 0 && cap::scaled_base(x, e, 0x1000, 40, 8) == 0x1000,
           "a scale that is neither the stride nor 1 has no limit");
    const uint64_t owner = 0x7f0000100000ull;
    expect(cap::end_pointer(x, e, owner, owner + 0x50 + 22 * 0x70) == owner + 0x50 + 22 * 0x70,
           "an end inside the stock table stays");
    expect(cap::end_pointer(x, e, owner, owner + 0x50 + 27 * 0x70) == owner + 0xfb0,
           "a walk of the stock slots ends at the extension's start, where its stepped pointer arrives");
    expect(cap::end_pointer(x, e, owner, owner + 0x50 + 60 * 0x70) == owner + 0xfb0 + 33 * 0x70,
           "an end past it moves into the extension");
}

// A plan with an ext_step site gets a tag word per stepped table. Walks through owners are modelled with the stub's
// rule (cap::stepped): every word a walk reads must be its own owner's tag or a byte the game never writes.
static void steps()
{
    constexpr cap::Accessor STEP[] = {{"site_step", cap::Field::ext_step, 0x70}};
    const cap::Plan WALKED = {.name = "walked records",
                              .env = "SWOFTY_TEST",
                              .owner = cap::Owner::heap("site_td_size", 0xfa0),
                              .accessors = STEP,
                              .extensions = RECORDS};
    cap::Layout l = cap::layout(WALKED);
    const cap::ExtLayout &e = l.ext[0];
    expect(l.ok && e.start == 0xfb0 && e.end == 0x1fe0, "a step site leaves the extension where it was");
    expect(e.tag == 0x2b40 && e.tag_delta == 0x1f20 && l.size == 0x3f10,
           "its tag sits 26 strides past the extensions, and the owner grows to hold every read of a walk");
    expect(cap::layout(DAMAGE).ext[0].tag == 0 && cap::layout(DAMAGE).size == 0x1fe0, "a plan without step sites has no tag");
    const uint64_t key = 0xc3a5c85c97cb3127ull | (uint64_t(1) << 63);
    const cap::Extension &x = RECORDS[0];
    uint64_t owners[] = {0x7f0000100000ull, 0x7f0000104000ull, 0x7f0000108000ull,
                         0x7f000010c000ull, 0x7f0000110000ull, 0x7f0000114000ull};
    auto word = [&](uint64_t at) -> uint64_t {
        for (uint64_t o : owners)
            if (at == o + e.tag)
                return cap::step_tag(x, o, key);
        return 0;
    };
    bool walks = true, reads = true;
    for (uint64_t o : owners) {
        uint64_t p = o + x.base;
        for (uint32_t id = 1; id <= cap::VEHICLES; id++) {
            p += x.stride;
            uint64_t at = p + uint64_t(e.tag_delta);
            reads = reads && at >= o + 0x1fe0 && at + 8 <= o + l.size && (word(at) == 0 || at == o + e.tag);
            p = cap::stepped(e, p, word(at), key);
            walks = walks &&
                    p == o + uint64_t(cap::slot_offset(x, e, id < cap::VEHICLES ? id : 63)) + (id < cap::VEHICLES ? 0 : x.stride);
        }
    }
    expect(walks, "six live owners each walk 64 slots, into their own extension at their own stock end");
    expect(reads, "every word a walk reads is its own tag or a grown byte past every extension, inside the owner");
    expect(cap::stepped(e, owners[0] + 0xc20, cap::step_tag(x, owners[1], key), key) == owners[0] + 0xc20,
           "another owner's tag does not move a walk");
    expect(cap::stepped(e, owners[0] + 0xc20, 0, key) == owners[0] + 0xc20 &&
               cap::stepped(e, owners[0] + 0xc20, owners[0] + 0xc20, key) == owners[0] + 0xc20,
           "a zeroed word or a pointer is no tag");
}

static void counts()
{
    cap::Layout l = cap::layout(DAMAGE);
    cap::Patch p = cap::patch(DAMAGE, l, NONE[0], disp(0xc20, 4), {});
    expect(p.ok && !p.hooked && p.size == 4 && p.bytes == 0xfa0, "an ext_count disp32 goes to the header's total in place");
    p = cap::patch(DAMAGE, l, NONE[0], disp(0xc28, 4), {});
    expect(!p.ok, "an ext_count with another displacement is refused");
    constexpr cap::Accessor small[] = {{"site_small", cap::Field::ext_count, 0x40}};
    constexpr cap::Extension low[] = {{.name = "low", .base = 0x50, .stride = 0x10, .cap = 27, .count = 0x40}};
    const cap::Plan LOW = with("low", cap::Owner::heap("s", 0x300), low);
    cap::Layout ll = cap::layout(LOW);
    p = cap::patch(LOW, ll, small[0], disp(0x40, 1), {});
    expect(ll.ok && p.ok && p.hooked && p.to == ll.ext[0].header, "an ext_count disp8 is hooked toward the header");
    constexpr cap::Accessor stranger[] = {{"site_x", cap::Field::ext_count, 0xc28}};
    expect(!cap::patch(DAMAGE, l, stranger[0], disp(0xc28, 4), {}).ok, "an ext_count naming no extension's count is refused");
    constexpr cap::Accessor index[] = {{"site_i", cap::Field::ext_index, 0x70}};
    expect(cap::extension_of(DAMAGE, cap::Field::ext_index, 0x70) == 0, "an ext_index finds its extension by stride");
    cap::Decoded imul;
    imul.length = 4;
    imul.imm_size = 1;
    imul.imm_offset = 3;
    imul.imm = 0x70;
    imul.operand_width = 64;
    p = cap::patch(DAMAGE, l, index[0], imul, {});
    expect(p.ok && p.hooked && p.to == 0x390, "an ext_index imul by the stride is hooked with the records' gap");
    imul.imm = 0x68;
    expect(!cap::patch(DAMAGE, l, index[0], imul, {}).ok, "an imul by another stride is refused");
    constexpr cap::Accessor scaled[] = {{"site_s", cap::Field::ext_scaled, 0x50}, {"site_p", cap::Field::ext_scaled, 0x50, 0}};
    p = cap::patch(DAMAGE, l, scaled[0], disp(0x50, 4), {});
    expect(p.ok && p.hooked && p.to == 0x390, "an ext_scaled at the table's offset is hooked with the records' gap");
    p = cap::patch(DAMAGE, l, scaled[1], disp(0, 0), {});
    expect(p.ok && p.hooked && p.to == 0x390,
           "an ext_scaled whose base already holds the table (value 0, no displacement) is hooked with the same gap");
    expect(!cap::patch(DAMAGE, l, scaled[1], disp(0x50, 4), {}).ok && !cap::patch(DAMAGE, l, scaled[0], disp(0, 0), {}).ok,
           "an ext_scaled is refused when its displacement is not the one the row names");
    constexpr cap::Accessor end[] = {{"site_e", cap::Field::ext_end, 0x50}};
    expect(!cap::patch(DAMAGE, l, end[0], disp(0x50, 4), {}).ok, "ext_end is refused: lea and imul sites cover it");
}

int main()
{
    layouts();
    steps();
    refusals();
    slots();
    counts();
    if (failed) {
        std::printf("extension_test: %d failure(s)\n", failed);
        return 1;
    }
    std::printf("extension_test: ok\n");
    return 0;
}
