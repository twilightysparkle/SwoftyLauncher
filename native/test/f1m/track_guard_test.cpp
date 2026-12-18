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
    const uint8_t load[] = {0xf3, 0x0f, 0x10, 0x40, 0x04};
    r.reg[0] = 0;
    expect(swofty_f1m_learn_store_skip(&r, load, sizeof load, 4) == 0, "a load is not a store");
}

int main()
{
    decode();
    repair();
    learn();
    return check::done("f1m track guard");
}
