// Host unit test of track.guard's repair (native/f1m/common/track_guard.h) on the instruction bytes of the three
// builds' circuit-info builders: what it decodes, and when it gives a null base register the stand-in.
#include "track_guard.h"

#include <cstring>
#include <vector>

#include "check.hpp"

using check::expect;

static const uint8_t STEAM_R13[] = {0x41, 0x0f, 0xb6, 0xbd, 0x10, 0x01, 0x00, 0x00,
                                    0xe8, 0x77, 0x8f, 0xdf, 0xff, 0x44, 0x8b, 0xc7};
static const uint8_t EPIC10_RDI[] = {0x0f, 0xb6, 0x9f, 0x10, 0x01, 0x00, 0x00, 0xe8,
                                     0x90, 0x28, 0xdc, 0xff, 0x44, 0x8b, 0xc3, 0x48};
static const uint64_t STANDIN = 0x7ff600001000;

static std::vector<uint8_t> bytes(std::initializer_list<int> b)
{
    std::vector<uint8_t> v;
    for (int x : b)
        v.push_back(static_cast<uint8_t>(x));
    v.resize(16, 0xcc);
    return v;
}

static SwoftyF1mGuardRegs regs_with(int reg, uint64_t value)
{
    SwoftyF1mGuardRegs r;
    for (int i = 0; i < SWOFTY_F1M_GUARD_REGS; i++)
        r.reg[i] = 0x1000 + static_cast<uint64_t>(i);
    r.reg[reg] = value;
    return r;
}

static void decode()
{
    int base = -1;
    uint32_t disp = 0;
    expect(swofty_f1m_guard_decode(STEAM_R13, sizeof STEAM_R13, &base, &disp) == 8 && base == 13 && disp == 0x110,
           "Steam 1.11.0 and Epic 1.11.0: movzx edi, byte [r13+0x110], eight bytes, base r13");
    expect(swofty_f1m_guard_decode(EPIC10_RDI, sizeof EPIC10_RDI, &base, &disp) == 7 && base == 7 && disp == 0x110,
           "Epic 1.10.0: movzx ebx, byte [rdi+0x110], seven bytes, base rdi");
    auto disp8 = bytes({0x8b, 0x41, 0x10});
    expect(swofty_f1m_guard_decode(disp8.data(), disp8.size(), &base, &disp) == 3 && base == 1 && disp == 0x10,
           "mov eax, [rcx+0x10] takes a one byte displacement");
    auto word = bytes({0x4d, 0x0f, 0xb7, 0x87, 0x20, 0x00, 0x00, 0x00});
    expect(swofty_f1m_guard_decode(word.data(), word.size(), &base, &disp) == 8 && base == 15 && disp == 0x20,
           "movzx r8, word [r15+0x20] is a load too");
    for (auto bad : {bytes({0x41, 0x0f, 0xb6, 0xc5}), bytes({0x8b, 0x05, 0x10, 0x00, 0x00, 0x00}),
                     bytes({0x8b, 0x44, 0x24, 0x10}), bytes({0x89, 0x41, 0x10}), bytes({0x8b, 0x41, 0xf0}),
                     bytes({0x0f, 0xb8, 0x41, 0x10}), bytes({0xe8, 0x00, 0x00, 0x00, 0x00}), bytes({})})
        expect(swofty_f1m_guard_decode(bad.data(), bad.size(), &base, &disp) == 0,
               "a register operand, a rip-relative one, a SIB, a store, a negative offset and a call are not the guarded load");
    expect(swofty_f1m_guard_decode(STEAM_R13, 2, &base, &disp) == 0 && swofty_f1m_guard_decode(STEAM_R13, 7, &base, &disp) == 0,
           "a cut instruction does not decode");
}

static void repair()
{
    auto r = regs_with(13, 0);
    expect(swofty_f1m_guard_repair(&r, STEAM_R13, sizeof STEAM_R13, 0x110, STANDIN) == 1 && r.reg[13] == STANDIN,
           "a null r13 read at 0x110 gets the stand-in");
    for (int i = 0; i < SWOFTY_F1M_GUARD_REGS; i++)
        if (i != 13)
            expect(r.reg[i] == 0x1000 + static_cast<uint64_t>(i), "no other register changes");
    auto s = regs_with(7, 0);
    expect(swofty_f1m_guard_repair(&s, EPIC10_RDI, sizeof EPIC10_RDI, 0x110, STANDIN) == 1 && s.reg[7] == STANDIN,
           "a null rdi on Epic 1.10.0 gets it too");
    auto later = bytes({0x41, 0x0f, 0xb6, 0xbd, 0x11, 0x01, 0x00, 0x00});
    auto t = regs_with(13, 0);
    expect(swofty_f1m_guard_repair(&t, later.data(), later.size(), 0x111, STANDIN) == 1 && t.reg[13] == STANDIN,
           "the next two compound loads (+0x111, +0x112) are repaired the same way");
    auto u = regs_with(13, STANDIN);
    expect(swofty_f1m_guard_repair(&u, STEAM_R13, sizeof STEAM_R13, 0x110, STANDIN) == 0,
           "a register that is not null is not touched: a fault with the stand-in in place is the game's own");
    auto v = regs_with(13, 0);
    expect(swofty_f1m_guard_repair(&v, STEAM_R13, sizeof STEAM_R13, 0x118, STANDIN) == 0 &&
               swofty_f1m_guard_repair(&v, STEAM_R13, sizeof STEAM_R13, 0, STANDIN) == 0 &&
               swofty_f1m_guard_repair(&v, STEAM_R13, sizeof STEAM_R13, 0x7ffe0000, STANDIN) == 0 && v.reg[13] == 0,
           "a fault on any other address than the instruction's offset is not it");
    auto big = bytes({0x41, 0x0f, 0xb6, 0xbd, 0xd0, 0x01, 0x00, 0x00});
    auto w = regs_with(13, 0);
    expect(swofty_f1m_guard_repair(&w, big.data(), big.size(), 0x1d0, STANDIN) == 0,
           "an offset past the entry is not a field of it");
    auto sib = bytes({0x8b, 0x84, 0x24, 0x10, 0x00, 0x00, 0x00});
    auto x = regs_with(4, 0);
    expect(swofty_f1m_guard_repair(&x, sib.data(), sib.size(), 0x10, STANDIN) == 0 && x.reg[4] == 0,
           "a load through the stack pointer (a SIB) is not repaired");
    auto junk = bytes({0x90, 0x90});
    auto y = regs_with(13, 0);
    expect(swofty_f1m_guard_repair(&y, junk.data(), junk.size(), 0x110, STANDIN) == 0, "bytes that are not a load do nothing");
    expect(SWOFTY_F1M_GUARD_STANDIN_BYTES > 0x112 && SWOFTY_F1M_GUARD_DISP_MAX <= SWOFTY_F1M_GUARD_STANDIN_BYTES,
           "the stand-in covers every offset the guard accepts");
}

static void learn()
{
    int base = -1;
    int32_t disp = 0;
    const uint8_t neg[] = {0x0f, 0xb6, 0x47, 0xff, 0x6b, 0xc8, 0x3c, 0x90};
    expect(swofty_f1m_learn_decode(neg, sizeof neg, &base, &disp) == 4 && base == 7 && disp == -1, "movzx eax,[rdi-1] decodes");
    const uint8_t movups[] = {0x0f, 0x10, 0x41, 0x08, 0x48, 0x8d, 0x59, 0x08};
    expect(swofty_f1m_learn_decode(movups, sizeof movups, &base, &disp) == 4 && base == 1 && disp == 8,
           "movups xmm0,[rcx+8] decodes");
    const uint8_t cmp[] = {0x80, 0x78, 0x03, 0xe3};
    expect(swofty_f1m_learn_decode(cmp, sizeof cmp, &base, &disp) == 0 + 3 && base == 0 && disp == 3,
           "cmp byte [rax+3],imm decodes");
    const uint8_t add[] = {0x48, 0x01, 0x47, 0x08};
    expect(swofty_f1m_learn_decode(add, sizeof add, &base, &disp) == 0, "a store form is not decoded");
    const uint8_t sib[] = {0x48, 0x8b, 0x04, 0x24};
    expect(swofty_f1m_learn_decode(sib, sizeof sib, &base, &disp) == 0, "a SIB operand is not decoded");
    const uint8_t builder[] = {0x0f, 0xb6, 0x9f, 0x10, 0x01, 0x00, 0x00, 0xe8};
    expect(swofty_f1m_learn_decode(builder, sizeof builder, &base, &disp) == 7 && base == 7 && disp == 0x110,
           "the second circuit builder's movzx ebx,[rdi+0x110] decodes");
    const uint8_t history_cmp[] = {0x83, 0xbe, 0xa0, 0x01, 0x00, 0x00, 0x00};
    expect(swofty_f1m_learn_decode(history_cmp, sizeof history_cmp, &base, &disp) == 6 && base == 6 && disp == 0x1a0,
           "the history builder's cmp dword [rsi+0x1a0],0 decodes");
    const uint8_t history_add[] = {0x4c, 0x03, 0xb6, 0x98, 0x01, 0x00, 0x00};
    expect(swofty_f1m_learn_decode(history_add, sizeof history_add, &base, &disp) == 7 && base == 6 && disp == 0x198,
           "the history builder's add r14,[rsi+0x198] decodes");
    const uint8_t movss[] = {0xf3, 0x0f, 0x10, 0x8f, 0xb8, 0x00, 0x00, 0x00};
    expect(swofty_f1m_learn_decode(movss, sizeof movss, &base, &disp) == 8 && base == 7 && disp == 0xb8,
           "movss xmm1,[rdi+0xb8] decodes");
    SwoftyF1mGuardRegs r;
    for (int i = 0; i < SWOFTY_F1M_GUARD_REGS; i++)
        r.reg[i] = 0x7ff600000000 + static_cast<uint64_t>(i) * 0x1000;
    r.reg[7] = 0x29;
    expect(swofty_f1m_learn_repair(&r, neg, sizeof neg, 0x28, STANDIN) && r.reg[7] == STANDIN + 0x29,
           "a near-null base with a negative displacement moves onto the stand-in");
    r.reg[7] = 0x29;
    expect(!swofty_f1m_learn_repair(&r, neg, sizeof neg, 0x30, STANDIN) && r.reg[7] == 0x29,
           "a fault that is not base + displacement is not answered");
    r.reg[7] = 0x7ff600003000;
    expect(!swofty_f1m_learn_repair(&r, neg, sizeof neg, 0x7ff600002fff, STANDIN), "a real base is not answered");
    r.reg[7] = 0;
    expect(!swofty_f1m_learn_repair(&r, neg, sizeof neg, 0x1000, STANDIN), "a fault past the stand-in is not answered");
    r.reg[0] = 0x8;
    expect(swofty_f1m_learn_repair(&r, cmp, sizeof cmp, 0xb, STANDIN) && r.reg[0] == STANDIN + 8, "a base of 8 and offset 3 is");
    const uint8_t mid_race_load[] = {0x48, 0x8b, 0x39};
    for (int i = 0; i < SWOFTY_F1M_GUARD_REGS; i++)
        r.reg[i] = 0x7ff600000000 + static_cast<uint64_t>(i) * 0x1000;
    for (uint64_t damaged : {0x2eull, 0x66ull, 0x86ull, 0x106ull, 0x9f1ull}) {
        r.reg[1] = damaged;
        expect(swofty_f1m_learn_damaged(&r, mid_race_load, sizeof mid_race_load, damaged) &&
                   !swofty_f1m_learn_repair(&r, mid_race_load, sizeof mid_race_load, damaged, STANDIN) && r.reg[1] == damaged,
               "mov rdi,[rcx] (the Steam 1.11.0 +268002a crash) through a misaligned small pointer is not answered");
    }
    r.reg[1] = 0x108;
    expect(!swofty_f1m_learn_damaged(&r, mid_race_load, sizeof mid_race_load, 0x108) &&
               swofty_f1m_learn_repair(&r, mid_race_load, sizeof mid_race_load, 0x108, STANDIN) && r.reg[1] == STANDIN + 0x108,
           "an aligned small base still is");
    r.reg[1] = SWOFTY_F1M_LEARN_BASE_MAX;
    expect(!swofty_f1m_learn_repair(&r, mid_race_load, sizeof mid_race_load, SWOFTY_F1M_LEARN_BASE_MAX, STANDIN),
           "a base at the first page's end is refused");
    r.reg[1] = 0x108;
    expect(!swofty_f1m_learn_repair(&r, mid_race_load, sizeof mid_race_load, 0x110, STANDIN),
           "a fault that is not the base is refused");
    int index = -1, scale = 0;
    const uint8_t cinematics[] = {0x44, 0x38, 0x64, 0x01, 0x32, 0x74, 0x0e};
    expect(swofty_f1m_learn_decode_any(cinematics, sizeof cinematics, &base, &index, &scale, &disp, 1) == 5 && base == 1 &&
               index == 0 && scale == 1 && disp == 0x32,
           "cmp byte [rcx+rax+0x32],r12b decodes with its index");
    expect(swofty_f1m_learn_decode_any(cinematics, sizeof cinematics, &base, &index, &scale, &disp, 0) == 0,
           "a SIB operand is read only when asked for");
    const uint8_t scaled[] = {0x42, 0x0f, 0xb6, 0x44, 0xa1, 0x10};
    expect(swofty_f1m_learn_decode_any(scaled, sizeof scaled, &base, &index, &scale, &disp, 1) == 6 && base == 1 && index == 12 &&
               scale == 4 && disp == 0x10,
           "movzx eax,[rcx+r12*4+0x10] decodes with a REX.X index and a scale");
    const uint8_t no_index[] = {0x48, 0x8b, 0x04, 0x24};
    expect(swofty_f1m_learn_decode_any(no_index, sizeof no_index, &base, &index, &scale, &disp, 1) == 4 && base == 4 &&
               index == -1,
           "a SIB byte with no index decodes with none");
    const uint8_t abs_sib[] = {0x48, 0x8b, 0x04, 0x25, 0x10, 0x00, 0x00, 0x00};
    expect(swofty_f1m_learn_decode_any(abs_sib, sizeof abs_sib, &base, &index, &scale, &disp, 1) == 0,
           "a SIB operand with no base is not decoded");
    for (int i = 0; i < SWOFTY_F1M_GUARD_REGS; i++)
        r.reg[i] = 0x7ff600000000 + static_cast<uint64_t>(i) * 0x1000;
    r.reg[1] = 0;
    r.reg[0] = 0;
    expect(swofty_f1m_learn_repair(&r, cinematics, sizeof cinematics, 0x32, STANDIN) && r.reg[1] == STANDIN && r.reg[0] == 0,
           "an empty row vector read through a null base and index moves the base onto the stand-in");
    r.reg[1] = 0;
    r.reg[0] = 0x78;
    expect(!swofty_f1m_learn_repair(&r, cinematics, sizeof cinematics, 0x32, STANDIN) && r.reg[1] == 0,
           "a fault that is not base + index + displacement is not answered");
    r.reg[0] = 0x7ff600000000;
    expect(!swofty_f1m_learn_repair(&r, cinematics, sizeof cinematics, 0x32, STANDIN), "a real index is not answered");
    const uint8_t store[] = {0xf3, 0x0f, 0x11, 0x40, 0x04, 0x8b, 0x45, 0xaf};
    for (int i = 0; i < SWOFTY_F1M_GUARD_REGS; i++)
        r.reg[i] = 0x7ff600000000 + static_cast<uint64_t>(i) * 0x1000;
    r.reg[0] = 0;
    expect(swofty_f1m_learn_store_skip(&r, store, sizeof store, 4) == 5, "movss [rax+4],xmm0 through a null rax is skipped");
    expect(swofty_f1m_learn_store_skip(&r, store, sizeof store, 8) == 0, "a store whose fault is not base + displacement stays");
    r.reg[0] = 0x7ff600000000;
    expect(swofty_f1m_learn_store_skip(&r, store, sizeof store, 4) == 0, "a store through a real base stays");
    const uint8_t mov[] = {0x4c, 0x89, 0x41, 0x08};
    r.reg[1] = 0;
    expect(swofty_f1m_learn_store_skip(&r, mov, sizeof mov, 8) == 4, "mov [rcx+8],r8 through a null rcx is skipped");
    const uint8_t imm32[] = {0xc7, 0x40, 0x04, 0x00, 0x00, 0x00, 0x00, 0xe9, 0xc8, 0x01, 0x00, 0x00};
    r.reg[0] = 0;
    expect(swofty_f1m_learn_store_skip(&r, imm32, sizeof imm32, 4) == 7,
           "mov dword [rax+4],0 through a null rax is skipped whole");
    const uint8_t imm8[] = {0xc6, 0x40, 0x04, 0x01, 0x90};
    expect(swofty_f1m_learn_store_skip(&r, imm8, sizeof imm8, 4) == 4, "mov byte [rax+4],1 through a null rax is skipped whole");
    const uint8_t imm16[] = {0x66, 0xc7, 0x40, 0x04, 0x01, 0x00, 0x90};
    expect(swofty_f1m_learn_store_skip(&r, imm16, sizeof imm16, 4) == 6, "mov word [rax+4],1 has a 16-bit immediate");
    const uint8_t imm_rex[] = {0x48, 0xc7, 0x41, 0x08, 0xff, 0xff, 0xff, 0xff};
    r.reg[1] = 0;
    expect(swofty_f1m_learn_store_skip(&r, imm_rex, sizeof imm_rex, 8) == 8,
           "mov qword [rcx+8],-1 through a null rcx is skipped");
    const uint8_t imm_cut[] = {0xc7, 0x40, 0x04, 0x00};
    expect(swofty_f1m_learn_store_skip(&r, imm_cut, sizeof imm_cut, 4) == 0, "a cut-off immediate stays");
    const uint8_t imm_ext[] = {0xc7, 0xc0, 0x00, 0x00, 0x00, 0x00};
    expect(swofty_f1m_learn_store_skip(&r, imm_ext, sizeof imm_ext, 0) == 0, "a register destination stays");
    const uint8_t load[] = {0xf3, 0x0f, 0x10, 0x40, 0x04};
    r.reg[0] = 0;
    expect(swofty_f1m_learn_store_skip(&r, load, sizeof load, 4) == 0, "a load is not a store");
    const uint8_t indexed[] = {0xf3, 0x0f, 0x10, 0x44, 0xc8, 0x04, 0x90};
    for (int i = 0; i < SWOFTY_F1M_GUARD_REGS; i++)
        r.reg[i] = 0x7ff600000000 + static_cast<uint64_t>(i) * 0x1000;
    r.reg[0] = 0;
    r.reg[1] = 0x18c;
    expect(
        swofty_f1m_learn_repair(&r, indexed, sizeof indexed, 0xc64, STANDIN) && r.reg[0] == STANDIN && r.reg[1] == 0x18c,
        "movss xmm0,[rax+rcx*8+4] through an empty array's null base and index 0x18c (the Epic end-of-race fault) is answered");
    r.reg[0] = 0;
    r.reg[1] = 0x7ff600001000;
    expect(!swofty_f1m_learn_repair(&r, indexed, sizeof indexed, 0xc64, STANDIN) && r.reg[0] == 0,
           "a real index register is still refused");
    r.reg[1] = SWOFTY_F1M_LEARN_INDEX_MAX;
    expect(!swofty_f1m_learn_repair(&r, indexed, sizeof indexed, 0x2004, STANDIN), "an index past the limit is refused");
    r.reg[1] = 0x18c;
    expect(!swofty_f1m_learn_repair(&r, indexed, sizeof indexed, 0xc68, STANDIN),
           "a fault that is not base + index * 8 + 4 is refused");
    expect(SWOFTY_F1M_GUARD_STANDIN_BYTES >= SWOFTY_F1M_LEARN_FAULT_MAX + 0x10,
           "the stand-in covers every offset the learn guard accepts");
    const uint8_t map_bits[] = {0x44, 0x8b, 0x56, 0x28, 0x48, 0x8d, 0x7e, 0x10};
    for (int i = 0; i < SWOFTY_F1M_GUARD_REGS; i++)
        r.reg[i] = 0x7ff600000000 + static_cast<uint64_t>(i) * 0x1000;
    r.reg[6] = 0;
    auto before = r;
    expect(swofty_f1m_learn_match(&r, map_bits, sizeof map_bits, 0x28) == 6 && std::memcmp(&r, &before, sizeof r) == 0,
           "mov r10d,[rsi+0x28] through a null rsi (the part design effects map, +1f0b30b) matches rsi and changes nothing");
    expect(swofty_f1m_learn_match(&r, map_bits, sizeof map_bits, 0x30) == -1, "a fault that is not base + displacement does not");
    const uint8_t effects_sum[] = {0xf3, 0x0f, 0x58, 0x7c, 0xc8, 0x04, 0x8b, 0x44};
    r.reg[0] = 0;
    r.reg[1] = 0x1a;
    expect(swofty_f1m_learn_match(&r, effects_sum, sizeof effects_sum, 0xd4) == 0,
           "addss xmm7,[rax+rcx*8+4] (+1f0b4ae) through a null base decodes and matches rax");
    r.reg[1] = 0x202;
    expect(swofty_f1m_learn_match(&r, effects_sum, sizeof effects_sum, 0x1014) == -1,
           "its race-end read of 0x1014, a walk of a stand-in another instruction had written, is not answered");
    expect(swofty_f1m_learn_repair(&r, map_bits, sizeof map_bits, 0x28, STANDIN + 0x2000) && r.reg[6] == STANDIN + 0x2000,
           "the repair moves the base onto the stand-in it is given");
    const uint8_t stmt_step[] = {0x48, 0x8b, 0x09, 0x48, 0x85, 0xc9, 0x75, 0x07};
    for (int i = 0; i < SWOFTY_F1M_GUARD_REGS; i++)
        r.reg[i] = 0x7ff600000000 + static_cast<uint64_t>(i) * 0x1000;
    r.reg[1] = 0;
    expect(swofty_f1m_learn_repair(&r, stmt_step, sizeof stmt_step, 0, STANDIN) && r.reg[1] == STANDIN,
           "mov rcx,[rcx] in Stmt_Step (+146d9d4) on the null statement GetDay gets off the database's thread is answered");
    const uint8_t stmt_column[] = {0x48, 0x83, 0x39, 0x00, 0x48, 0x8b, 0xd8};
    r.reg[1] = 0;
    expect(swofty_f1m_learn_repair(&r, stmt_column, sizeof stmt_column, 0, STANDIN + 0x2000) && r.reg[1] == STANDIN + 0x2000,
           "cmp qword [rcx],0 in its column read (+146b72f) is answered with an entry of its own");
}

static void loop()
{
    const uint8_t chain_cmp[] = {0x4d, 0x39, 0x18};
    static uint8_t standin[SWOFTY_F1M_GUARD_STANDIN_BYTES];
    std::memset(standin, 0, sizeof standin);
    SwoftyF1mGuardRegs r;
    for (int i = 0; i < SWOFTY_F1M_GUARD_REGS; i++)
        r.reg[i] = 0x7ff600000000 + static_cast<uint64_t>(i) * 0x1000;
    r.reg[8] = 0x68;
    SwoftyF1mLearnLoop l = {};
    int abandoned_at = 0;
    bool answered = true;
    for (int fault = 1; fault <= 4000 && !abandoned_at; fault++) {
        SwoftyF1mGuardRegs before = r;
        if (swofty_f1m_learn_loop(&l, 7, 1000, &before) == SWOFTY_F1M_LOOP_ABANDON) {
            abandoned_at = fault;
            break;
        }
        answered =
            answered && swofty_f1m_learn_repair(&r, chain_cmp, sizeof chain_cmp, 0x68, reinterpret_cast<uint64_t>(standin));
        r.reg[8] = 0x68;
    }
    expect(answered, "cmp [r8],r11 through the chain's small element address is answered until the loop is certain");
    expect(abandoned_at == SWOFTY_F1M_LOOP_LIMIT,
           "a chain walk no stand-in ends is left to the game at the limit, with no all-ones entry first");
    for (size_t i = 0; i < sizeof standin; i++)
        if (standin[i]) {
            expect(false, "the stand-in is never filled");
            break;
        }

    SwoftyF1mLearnLoop k = {};
    SwoftyF1mGuardRegs a = regs_with(8, 0x66);
    int last = SWOFTY_F1M_LOOP_NONE;
    for (int i = 0; i < SWOFTY_F1M_LOOP_LIMIT - 1; i++)
        last = swofty_f1m_learn_loop(&k, 7, 5, &a);
    expect(last == SWOFTY_F1M_LOOP_NONE, "one fault short of the limit is still answered");
    last = swofty_f1m_learn_loop(&k, 7, 5, &a);
    expect(last == SWOFTY_F1M_LOOP_ABANDON, "the fault at the limit is left to the game");
    last = swofty_f1m_learn_loop(&k, 7, 5, &a);
    expect(last == SWOFTY_F1M_LOOP_ABANDON, "and every one after it");

    expect(swofty_f1m_learn_key(chain_cmp, sizeof chain_cmp) == 11, "cmp [r8],r11 names r11 as the key");
    const uint8_t cmp_rax_rcx[] = {0x48, 0x3b, 0x01};
    expect(swofty_f1m_learn_key(cmp_rax_rcx, sizeof cmp_rax_rcx) == 0, "cmp rax,[rcx] names rax as the key");
    const uint8_t mov_load[] = {0x4d, 0x8b, 0x18};
    expect(swofty_f1m_learn_key(mov_load, sizeof mov_load) == -1, "a load is not a key compare");
    const uint8_t cmp_disp[] = {0x4d, 0x39, 0x58, 0x08};
    expect(swofty_f1m_learn_key(cmp_disp, sizeof cmp_disp) == -1, "a compare through a displacement is not named");

    SwoftyF1mLearnLoop m = {};
    SwoftyF1mGuardRegs b = regs_with(8, 0x66), c = regs_with(8, 0x86);
    bool quiet = true;
    for (int i = 0; i < 2000; i++)
        quiet = quiet && swofty_f1m_learn_loop(&m, 7, 5, i & 1 ? &b : &c) == SWOFTY_F1M_LOOP_NONE;
    expect(quiet, "faults that change the registers are not a loop");

    SwoftyF1mLearnLoop slow = {};
    quiet = true;
    for (int i = 0; i < 2000; i++)
        quiet = quiet && swofty_f1m_learn_loop(&slow, 7, 1000 + static_cast<uint64_t>(i) * 100, &a) == SWOFTY_F1M_LOOP_NONE;
    expect(quiet, "the same registers, spread over seconds (a frame's own fault), are not a loop");

    SwoftyF1mLearnLoop other = {};
    quiet = true;
    for (int i = 0; i < 2000; i++)
        quiet = quiet && swofty_f1m_learn_loop(&other, static_cast<uint64_t>(i & 1), 5, &a) == SWOFTY_F1M_LOOP_NONE;
    expect(quiet, "two threads taking turns are not a loop");
}

static void shot_list()
{
    const auto last = bytes({0x45, 0x38, 0x64, 0x1e, 0xbb});
    const auto tail = bytes({0xf2, 0x0f, 0x10, 0x74, 0x01, 0xb8});
    const uint64_t at_last = static_cast<uint64_t>(-0x45), at_tail = static_cast<uint64_t>(-0x48);

    SwoftyF1mGuardRegs r = regs_with(14, 0);
    r.reg[3] = 0;
    expect(swofty_f1m_shot_repair(&r, last.data(), last.size(), at_last, STANDIN) == 1, "an empty shot list's last shot check");
    expect(r.reg[14] == STANDIN + 0x45 && r.reg[3] == 0 && r.reg[14] + r.reg[3] - 0x45 == STANDIN,
           "reads the start of the stand-in");

    r = regs_with(1, 0);
    r.reg[0] = 0;
    expect(swofty_f1m_shot_repair(&r, tail.data(), tail.size(), at_tail, STANDIN) == 1, "and its teardown read");
    expect(r.reg[1] + r.reg[0] - 0x48 == STANDIN && r.reg[1] + r.reg[0] - 0x3c == STANDIN + 0xc,
           "with the two reads after it inside the stand-in");

    struct Case {
        int base, index;
        uint64_t base_value, index_value, fault;
        const std::vector<uint8_t> *code;
        const char *what;
    };
    const Case no[] = {
        {14, 3, 0x78, 0x2000000, at_last, &last, "a list with shots is left alone"},
        {14, 3, 0, 0x2000000, at_last, &last, "a list with an array is left alone"},
        {14, 3, 0x78, 0, at_last, &last, "a count with no array is left alone"},
        {14, 3, 0, 0, at_tail, &last, "another address at the last shot check"},
        {1, 0, 0x2000000, 0x78, at_tail, &tail, "a teardown of a list with shots is left alone"},
        {1, 0, 0, 0x78, at_tail, &tail, "a teardown with a count and no array is left alone"},
        {1, 0, 0, 0, at_last, &tail, "another address at the teardown read"},
    };
    for (const auto &c : no) {
        SwoftyF1mGuardRegs before = regs_with(c.base, c.base_value);
        before.reg[c.index] = c.index_value;
        SwoftyF1mGuardRegs after = before;
        expect(swofty_f1m_shot_repair(&after, c.code->data(), c.code->size(), c.fault, STANDIN) == 0 &&
                   memcmp(&after, &before, sizeof after) == 0,
               c.what);
    }

    const auto other = bytes({0x45, 0x38, 0x64, 0x1e, 0xbc});
    r = regs_with(14, 0);
    r.reg[3] = 0;
    expect(swofty_f1m_shot_repair(&r, other.data(), other.size(), at_last, STANDIN) == 0, "other bytes are not the site");
    expect(swofty_f1m_shot_target(at_last) && swofty_f1m_shot_target(at_tail) && !swofty_f1m_shot_target(0x34),
           "the two addresses an empty list faults at");
}

int main()
{
    shot_list();
    decode();
    repair();
    learn();
    loop();
    return check::done("f1m track guard");
}
