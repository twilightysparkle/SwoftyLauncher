// Host test for the extension table stubs (native/src/core/capacity/extension_stub_logic.hpp): each stub is built from
// a real site's bytes and decoded back, instruction by instruction. Built and run by native/test/run_tests.sh
// extension_stub.
//
// Sites (KB build): `imul r14, rbx, 0x70` in Car_TerminalDamage_UpdateVehicle (0x142f164b7), the writer's
// `imul rcx, [rsi+0xc20], 0x70` (0x142f15e1c), a VehicleHelperSystem cache read `mov rax, [rcx+rdx*8+0xa0]` and a record
// walk's `add rbx, 0x70`. On x86-64 Linux the step stub also runs, over owners in one arena: many live owners, a freed
// owner's memory reused by a new one, and an owner made again at the same address.

#include "core/capacity/extension_stub_logic.hpp"

#include <cstdint>
#include <cstdio>
#include <cstring>
#include <string>
#include <vector>

#if defined(__x86_64__) && defined(__linux__)
#include <sys/mman.h>
#endif

namespace cap = swofty_core::capacity;
namespace stub = swofty_core::capacity::extstub;

static int failed = 0;

static void expect(bool ok, const char *what)
{
    std::printf("%s: %s\n", ok ? "ok  " : "FAIL", what);
    if (!ok)
        failed++;
}

constexpr cap::Extension RECORDS{.name = "records", .base = 0x50, .stride = 0x70, .cap = 27, .count = 0xc20};
constexpr cap::Extension CACHE{.name = "cache", .base = 0xa0, .stride = 8, .cap = 27};
constexpr cap::Extension PAIRS{.name = "pairs", .base = 0xb0, .stride = 0x10, .cap = 27};
constexpr int64_t RECORDS_GAP = 0x390, CACHE_GAP = 0x650, PAIRS_GAP = 0x400;

// The stub's instructions as text, up to its absolute jump back (whose 8-byte address is not code).
static std::vector<std::string> listing(const stub::Stub &s)
{
    std::vector<std::string> out;
    if (!s.ok)
        return {std::string("<refused: ") + s.error + ">"};
    ZydisDecoder z;
    ZydisDecoderInit(&z, ZYDIS_MACHINE_MODE_LONG_64, ZYDIS_STACK_WIDTH_64);
    ZydisFormatter f;
    ZydisFormatterInit(&f, ZYDIS_FORMATTER_STYLE_INTEL);
    for (size_t at = 0; at < size_t(s.back) - 6;) {
        ZydisDecodedInstruction i;
        ZydisDecodedOperand ops[ZYDIS_MAX_OPERAND_COUNT];
        if (!ZYAN_SUCCESS(ZydisDecoderDecodeFull(&z, s.bytes + at, s.back - at, &i, ops)))
            return {"<bad>"};
        char text[96];
        ZydisFormatterFormatInstruction(&f, &i, ops, i.operand_count_visible, text, sizeof text, at, nullptr);
        out.push_back(text);
        at += i.length;
    }
    return out;
}

static bool same(const std::vector<std::string> &got, const std::vector<std::string> &want)
{
    if (got == want)
        return true;
    for (const std::string &g : got)
        std::printf("      | %s\n", g.c_str());
    return false;
}

static bool ends_with_jump_back(const stub::Stub &s)
{
    static const uint8_t jump[6] = {0xff, 0x25, 0, 0, 0, 0};
    return s.back >= 6 && s.length == s.back + 8 && std::memcmp(s.bytes + s.back - 6, jump, 6) == 0;
}

static void index_stubs()
{
    const uint8_t imul[] = {0x4c, 0x6b, 0xf3, 0x70, 0x4a, 0x8d, 0x3c, 0x31};
    stub::Stub s = stub::index(imul, sizeof imul, RECORDS, RECORDS_GAP);
    expect(s.ok && s.original == 4 && ends_with_jump_back(s), "the update's imul gets a stub that jumps back");
    expect(same(listing(s),
                {"imul r14, rbx, 0x70", "pushfq", "cmp r14, 0xBD0", "jb 0x0000000000000015", "lea r14, [r14+0x390]", "popfq"}),
           "it runs the imul, then adds the gap when the product reaches 27 records, keeping the flags");
    const uint8_t imul32[] = {0x6b, 0xc8, 0x70};
    s = stub::index(imul32, sizeof imul32, RECORDS, RECORDS_GAP);
    expect(s.ok && same(listing(s), {"imul ecx, eax, 0x70", "pushfq", "cmp ecx, 0xBD0", "jb 0x0000000000000012",
                                     "lea ecx, [rcx+0x390]", "popfq"}),
           "a 32-bit imul compares and adds at 32 bits");
    const uint8_t writer[] = {0x48, 0x6b, 0x8e, 0x20, 0x0c, 0x00, 0x00, 0x70};
    s = stub::index(writer, sizeof writer, RECORDS, RECORDS_GAP);
    expect(s.ok && s.original == 8, "an imul of a memory operand is copied as it is");
    const uint8_t other[] = {0x4c, 0x6b, 0xf3, 0x68};
    expect(!stub::index(other, sizeof other, RECORDS, RECORDS_GAP).ok, "an imul by another stride is refused");
    const uint8_t rip[] = {0x48, 0x6b, 0x0d, 0x00, 0x10, 0x00, 0x00, 0x70};
    expect(!stub::index(rip, sizeof rip, RECORDS, RECORDS_GAP).ok, "a rip-relative imul is refused");
    const uint8_t mov[] = {0x48, 0x89, 0xc8};
    expect(!stub::index(mov, sizeof mov, RECORDS, RECORDS_GAP).ok, "an instruction that is no imul is refused");
}

static void scaled_stubs()
{
    const uint8_t read[] = {0x48, 0x8b, 0x84, 0xd1, 0xa0, 0x00, 0x00, 0x00};
    stub::Stub s = stub::scaled(read, sizeof read, CACHE, CACHE_GAP);
    expect(s.ok && s.original == 8 && ends_with_jump_back(s), "the cache read gets a stub that jumps back");
    std::vector<std::string> l = listing(s);
    expect(l.size() == 10 && l[0] == "pushfq" && l[1] == "cmp rdx, 0x1B" && l[3] == "popfq" && l[4] == "lea rcx, [rcx+0x650]" &&
               l[5] == "mov rax, [rcx+rdx*8+0xA0]" && l[6] == "lea rcx, [rcx-0x650]" && l[8] == "popfq" &&
               l[9] == "mov rax, [rcx+rdx*8+0xA0]",
           "ids from 27 run with the base raised by the gap and lowered after, the rest as they are");
    if (l.size() != 10)
        same(l, {});
    const uint8_t into_base[] = {0x48, 0x8b, 0x8c, 0xd1, 0xa0, 0x00, 0x00, 0x00};
    s = stub::scaled(into_base, sizeof into_base, CACHE, CACHE_GAP);
    l = listing(s);
    expect(s.ok && l.size() == 9 && l[5] == "mov rcx, [rcx+rdx*8+0xA0]" && l[6].rfind("jmp", 0) == 0,
           "a read into the base register leaves it as the read set it");
    const uint8_t store[] = {0x48, 0x89, 0x84, 0xd1, 0xa0, 0x00, 0x00, 0x00};
    expect(stub::scaled(store, sizeof store, CACHE, CACHE_GAP).ok, "a store into the cache is handled alike");
    const uint8_t scale4[] = {0x8b, 0x84, 0x91, 0xa0, 0x00, 0x00, 0x00};
    expect(!stub::scaled(scale4, sizeof scale4, CACHE, CACHE_GAP).ok, "an index scaled by another stride is refused");
    const uint8_t same_reg[] = {0x48, 0x8b, 0x84, 0xc0, 0xa0, 0x00, 0x00, 0x00};
    expect(!stub::scaled(same_reg, sizeof same_reg, CACHE, CACHE_GAP).ok, "a base that is also the index is refused");
    const uint8_t store_base[] = {0x48, 0x89, 0x8c, 0xd1, 0xa0, 0x00, 0x00, 0x00};
    expect(!stub::scaled(store_base, sizeof store_base, CACHE, CACHE_GAP).ok,
           "a store of the base register itself is refused: it would store the raised value");
    const uint8_t into_low8[] = {0x8a, 0x8c, 0xd1, 0xa0, 0x00, 0x00, 0x00};
    expect(!stub::scaled(into_low8, sizeof into_low8, CACHE, CACHE_GAP).ok,
           "a read into the base's low 8 bits is refused: the bits above would stay raised");
    const uint8_t into_low16[] = {0x66, 0x8b, 0x8c, 0xd1, 0xa0, 0x00, 0x00, 0x00};
    expect(!stub::scaled(into_low16, sizeof into_low16, CACHE, CACHE_GAP).ok,
           "a read into the base's low 16 bits is refused alike");
    const uint8_t into_low32[] = {0x8b, 0x8c, 0xd1, 0xa0, 0x00, 0x00, 0x00};
    s = stub::scaled(into_low32, sizeof into_low32, CACHE, CACHE_GAP);
    expect(s.ok && listing(s).size() == 9, "a read into the base's low 32 bits writes all 64, so it is left as the read set it");
    const uint8_t byte_offset[] = {0x4e, 0x8b, 0x8c, 0x01, 0xb0, 0x00, 0x00, 0x00};
    s = stub::scaled(byte_offset, sizeof byte_offset, PAIRS, PAIRS_GAP);
    l = listing(s);
    expect(s.ok && l.size() == 10 && l[1] == "cmp r8, 0x1B0" && l[4] == "lea rcx, [rcx+0x400]" && l[6] == "lea rcx, [rcx-0x400]",
           "a byte offset index (mov r9, [rcx+r8+0xb0]) is compared with id 27's offset, 27 * stride");
    if (l.size() != 10)
        same(l, {});
}

constexpr cap::Accessor STEP[] = {{"site_step", cap::Field::ext_step, 0x70}};
const cap::Extension RECORDS_TABLE[] = {RECORDS};
const cap::Plan WALKED = {.name = "walked records",
                          .env = "SWOFTY_TEST",
                          .owner = cap::Owner::heap("site_td_size", 0xfa0),
                          .accessors = STEP,
                          .extensions = RECORDS_TABLE};
constexpr uint64_t KEY = 0xc3a5c85c97cb3127ull | (uint64_t(1) << 63);

static void step_stubs()
{
    cap::Layout l = cap::layout(WALKED);
    const uint8_t add[] = {0x48, 0x83, 0xc3, 0x70};
    stub::Stub s = stub::step(add, sizeof add, RECORDS, l.ext[0], KEY);
    std::vector<std::string> got = listing(s);
    expect(s.ok && s.original == 4 && ends_with_jump_back(s), "a record walk's step gets a stub that jumps back");
    expect(same(got, {"add rbx, 0x70", "pushfq", "push rax", "mov rax, 0xC3A5C85C97CB3127", "xor rax, [rbx+0x1F20]",
                      "cmp rax, rbx", "jnz 0x0000000000000023", "lea rbx, [rbx+0x390]", "pop rax", "popfq"}),
           "it steps, then moves to the extension only when the word at the tag distance is this stock end's tag");
    const uint8_t add_rax[] = {0x48, 0x83, 0xc0, 0x70};
    got = listing(stub::step(add_rax, sizeof add_rax, RECORDS, l.ext[0], KEY));
    expect(got.size() == 10 && got[2] == "push rcx", "a walk on rax borrows rcx");
    const uint8_t lea[] = {0x48, 0x8d, 0x5b, 0x70};
    expect(stub::step(lea, sizeof lea, RECORDS, l.ext[0], KEY).ok, "a lea step is handled alike");
    const uint8_t other[] = {0x48, 0x83, 0xc3, 0x68};
    expect(!stub::step(other, sizeof other, RECORDS, l.ext[0], KEY).ok, "a step of another stride is refused");
    expect(!stub::step(add, sizeof add, RECORDS, cap::layout(WALKED).ext[1], KEY).ok, "a table without a step tag is refused");
    expect(!stub::step(add, sizeof add, RECORDS, l.ext[0], KEY >> 1).ok, "a key without its top bit is refused");
}

#if defined(__x86_64__) && defined(__linux__)

// Stub bytes run for real: copied into an executable page with the jump back aimed at a ret after them, and called
// with rax, rbx, rcx, rdx and r14 set from (and read back into) a Regs.
struct Regs {
    uint64_t rax = 0, rbx = 0, rcx = 0, rdx = 0, r14 = 0;
};

static Regs run(const stub::Stub &s, Regs r)
{
    static uint8_t *page =
        static_cast<uint8_t *>(mmap(nullptr, 4096, PROT_READ | PROT_WRITE | PROT_EXEC, MAP_PRIVATE | MAP_ANONYMOUS, -1, 0));
    if (page == MAP_FAILED || !s.ok)
        return {};
    std::memcpy(page, s.bytes, s.length);
    page[s.length] = 0xc3;
    uint64_t back = reinterpret_cast<uint64_t>(page + s.length);
    std::memcpy(page + s.back, &back, sizeof back);
    __builtin___clear_cache(reinterpret_cast<char *>(page), reinterpret_cast<char *>(page + s.length + 1));
    asm volatile("sub $128, %%rsp\n\t"
                 "push %%rsi\n\t"
                 "mov 0(%%rsi), %%rax\n\t"
                 "mov 8(%%rsi), %%rbx\n\t"
                 "mov 16(%%rsi), %%rcx\n\t"
                 "mov 24(%%rsi), %%rdx\n\t"
                 "mov 32(%%rsi), %%r14\n\t"
                 "call *%%rdi\n\t"
                 "pop %%rsi\n\t"
                 "mov %%rax, 0(%%rsi)\n\t"
                 "mov %%rbx, 8(%%rsi)\n\t"
                 "mov %%rcx, 16(%%rsi)\n\t"
                 "mov %%rdx, 24(%%rsi)\n\t"
                 "mov %%r14, 32(%%rsi)\n\t"
                 "add $128, %%rsp"
                 :
                 : "S"(&r), "D"(page)
                 : "rax", "rbx", "rcx", "rdx", "r14", "memory", "cc");
    return r;
}

static uint64_t run_rbx(const stub::Stub &s, uint64_t p) { return run(s, {.rbx = p}).rbx; }

static void index_scaled_runs()
{
    uint64_t stray = 0;
    const uint8_t imul[] = {0x4c, 0x6b, 0xf3, 0x70};
    stub::Stub s = stub::index(imul, sizeof imul, RECORDS, RECORDS_GAP, &stray);
    bool ids = true;
    for (uint64_t id = 0; id < cap::VEHICLES; id++)
        ids = ids && run(s, {.rbx = id}).r14 == id * 0x70 + (id >= 27 ? uint64_t(RECORDS_GAP) : 0);
    expect(ids && stray == 0, "the update's imul stub leaves every id's record offset, the gap from id 27 on");
    Regs past = run(s, {.rbx = 64});
    expect(past.r14 == 64 * 0x70 + uint64_t(RECORDS_GAP) && stray == 1,
           "an id at VEHICLES still gets the gap and bumps the stray count");
    uint64_t table[0x200] = {};
    for (size_t k = 0; k < 0x200; k++)
        table[k] = 0x1000 + k;
    uint64_t base = reinterpret_cast<uint64_t>(table);
    const uint8_t read[] = {0x48, 0x8b, 0x84, 0xd1, 0xa0, 0x00, 0x00, 0x00};
    s = stub::scaled(read, sizeof read, CACHE, CACHE_GAP, &stray);
    bool reads = true;
    for (uint64_t id = 0; id < cap::VEHICLES; id++) {
        Regs r = run(s, {.rcx = base, .rdx = id});
        uint64_t at = 0xa0 + id * 8 + (id >= 27 ? uint64_t(CACHE_GAP) : 0);
        reads = reads && r.rax == table[at / 8] && r.rcx == base && r.rdx == id;
    }
    expect(reads && stray == 1, "the cache read stub reads every id's slot, the gap from id 27 on, and puts the base back");
    run(s, {.rcx = base, .rdx = 70});
    expect(stray == 2, "a cache index past VEHICLES bumps the stray count");
    const uint8_t byte_offset[] = {0x48, 0x8b, 0x84, 0x11, 0xb0, 0x00, 0x00, 0x00};
    s = stub::scaled(byte_offset, sizeof byte_offset, PAIRS, PAIRS_GAP, &stray);
    reads = true;
    for (uint64_t id = 0; id < cap::VEHICLES; id++) {
        Regs r = run(s, {.rcx = base, .rdx = id * 0x10});
        uint64_t at = 0xb0 + id * 0x10 + (id >= 27 ? uint64_t(PAIRS_GAP) : 0);
        reads = reads && r.rax == table[at / 8] && r.rcx == base && r.rdx == id * 0x10;
    }
    expect(reads && stray == 2, "a byte offset read stub reads every id's slot, the gap from id 27's offset on");
    run(s, {.rcx = base, .rdx = 64 * 0x10});
    expect(stray == 3, "a byte offset at VEHICLES' bumps the stray count");
}

// What the ready hook does to a new owner: the grown bytes zeroed and the tag written. The stock bytes are left as the
// test filled them, standing in for the game's data.
static void ready(uint8_t *owner, const cap::Layout &l)
{
    std::memset(owner + WALKED.owner.size, 0, l.size - WALKED.owner.size);
    uint64_t tag = cap::step_tag(RECORDS, reinterpret_cast<uint64_t>(owner), KEY);
    std::memcpy(owner + l.ext[0].tag, &tag, sizeof tag);
}

// Walks all 64 slots from the stock table's start through the stub; true when every stepped pointer is that slot.
static bool walks(const stub::Stub &s, const cap::Layout &l, uint8_t *owner)
{
    uint64_t o = reinterpret_cast<uint64_t>(owner), p = o + RECORDS.base;
    for (uint32_t id = 1; id <= cap::VEHICLES; id++) {
        p = run_rbx(s, p);
        uint64_t want = id < cap::VEHICLES ? o + uint64_t(cap::slot_offset(RECORDS, l.ext[0], id))
                                           : o + uint64_t(cap::slot_offset(RECORDS, l.ext[0], 63)) + RECORDS.stride;
        if (p != want) {
            std::printf("      | slot %u: 0x%llx, want 0x%llx\n", id, (unsigned long long)(p - o),
                        (unsigned long long)(want - o));
            return false;
        }
    }
    return true;
}

static void step_runs()
{
    cap::Layout l = cap::layout(WALKED);
    const uint8_t add[] = {0x48, 0x83, 0xc3, 0x70};
    stub::Stub s = stub::step(add, sizeof add, RECORDS, l.ext[0], KEY);
    constexpr size_t APART = 0x4000, OWNERS = 6;
    std::vector<uint8_t> arena(APART * (OWNERS + 1));
    uint8_t *first = reinterpret_cast<uint8_t *>((reinterpret_cast<uint64_t>(arena.data()) + 15) & ~uint64_t(15));
    std::memset(first, 0xa5, APART * OWNERS);
    for (size_t k = 0; k < OWNERS; k++)
        ready(first + k * APART, l);
    bool all = true;
    for (size_t k = 0; k < OWNERS; k++)
        all = walks(s, l, first + k * APART) && all;
    expect(all, "six live owners each walk 64 slots, into their own extension at their own stock end (no owner limit)");

    std::memset(first, 0xa5, APART * 2);
    uint8_t *freed = first, *reused = first + 0x200;
    ready(freed, l);
    uint64_t stale = 0;
    std::memcpy(&stale, freed + l.ext[0].tag, sizeof stale);
    std::memset(reused, 0x5a, WALKED.owner.size);
    ready(reused, l);
    uint64_t left = 0;
    std::memcpy(&left, freed + l.ext[0].tag, sizeof left);
    expect(stale == cap::step_tag(RECORDS, reinterpret_cast<uint64_t>(freed), KEY) && left == 0 &&
               freed + l.ext[0].tag >= reused + WALKED.owner.size,
           "a freed owner's tag in memory a new owner reuses lies in the new owner's grown bytes, which its ready zeroes");
    expect(walks(s, l, reused), "the new owner walks its own 64 slots");
    std::memcpy(freed + l.ext[0].tag, &stale, sizeof stale);
    uint64_t at = reinterpret_cast<uint64_t>(freed) + cap::stock_end(RECORDS);
    expect(run_rbx(s, at - RECORDS.stride) == at + uint64_t(l.ext[0].gap),
           "(why the ready hook zeroes: a stale tag kept alive would move the new owner's walk at the freed stock end)");
    ready(reused, l);
    ready(freed, l);
    expect(walks(s, l, freed), "an owner made again at a freed owner's address gets the same tag and walks its own slots");
    uint8_t *raw = first + APART;
    std::memset(raw, 0, l.size);
    uint64_t r = reinterpret_cast<uint64_t>(raw);
    expect(run_rbx(s, r + cap::stock_end(RECORDS) - RECORDS.stride) == r + cap::stock_end(RECORDS),
           "an owner its ready hook never saw has no tag and is not moved");
}

#endif

int main()
{
    index_stubs();
    scaled_stubs();
    step_stubs();
#if defined(__x86_64__) && defined(__linux__)
    step_runs();
    index_scaled_runs();
#endif
    if (failed) {
        std::printf("extension_stub_test: %d failure(s)\n", failed);
        return 1;
    }
    std::printf("extension_stub_test: ok\n");
    return 0;
}
