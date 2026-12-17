// Host unit test of heap.guard's repair (native/f1m/common/heap_guard.h) on the instruction bytes of the Steam 1.11.0
// allocator's two free-list pops and its owner query: when each is answered and where the allocator is sent.
#include "heap_guard.h"

#include <cstring>
#include <vector>

#include "check.hpp"

using check::expect;

static const uint64_t POP_RAX_AT = 0x1423cd301, POP_RSI_AT = 0x1423cddca, OWNER_AT = 0x1423cc54e;

static std::vector<uint8_t> tail(std::initializer_list<int> b)
{
    std::vector<uint8_t> v(16, 0x90);
    size_t i = v.size() - b.size();
    for (int x : b)
        v[i++] = static_cast<uint8_t>(x);
    return v;
}

static std::vector<uint8_t> code(std::initializer_list<int> b)
{
    std::vector<uint8_t> v;
    for (int x : b)
        v.push_back(static_cast<uint8_t>(x));
    v.resize(8, 0xcc);
    return v;
}

static SwoftyF1mGuardRegs regs()
{
    SwoftyF1mGuardRegs r;
    for (int i = 0; i < SWOFTY_F1M_GUARD_REGS; i++)
        r.reg[i] = 0x7ff600001000 + static_cast<uint64_t>(i) * 0x10;
    return r;
}

static int repair(int kind, const SwoftyF1mGuardRegs &r, const std::vector<uint8_t> &before, const std::vector<uint8_t> &c,
                  uint64_t at, uint64_t fault, SwoftyF1mHeapFix *fix)
{
    return swofty_f1m_heap_repair(kind, &r, before.data(), before.size(), c.data(), c.size(), at, fault, fix);
}

static void pop_rax()
{
    auto before = tail({0x74, 0x19, 0xff, 0x4a, 0x08});
    auto c = code({0x48, 0x8b, 0x08, 0x48, 0x89, 0x0a});
    SwoftyF1mGuardRegs r = regs();
    r.reg[SWOFTY_F1M_RAX] = 0x66;
    SwoftyF1mHeapFix fix;
    expect(repair(SWOFTY_F1M_HEAP_POP_RAX, r, before, c, POP_RAX_AT, 0x66, &fix) && fix.clear == r.reg[SWOFTY_F1M_RDX] &&
               fix.rip == 0x1423cd317 && !fix.return_false,
           "a head of 0x66 empties the list and goes to the allocator's own slow path");
    r.reg[SWOFTY_F1M_RAX] = 0x3;
    expect(repair(SWOFTY_F1M_HEAP_POP_RAX, r, before, c, POP_RAX_AT, 0x3, &fix), "a head of 3 is answered too");
    r.reg[SWOFTY_F1M_RAX] = 0x7ff600002000;
    expect(!repair(SWOFTY_F1M_HEAP_POP_RAX, r, before, c, POP_RAX_AT, 0x7ff600002000, &fix),
           "a head that is a real address is not answered");
    r.reg[SWOFTY_F1M_RAX] = 0x66;
    expect(!repair(SWOFTY_F1M_HEAP_POP_RAX, r, before, c, POP_RAX_AT, 0x70, &fix), "a fault at another address is not answered");
    expect(!repair(SWOFTY_F1M_HEAP_POP_RAX, r, tail({0x90, 0x90, 0xff, 0x4a, 0x08}), c, POP_RAX_AT, 0x66, &fix),
           "code that is not the pop is not answered");
    expect(!repair(SWOFTY_F1M_HEAP_POP_RAX, r, before, code({0x48, 0x8b, 0x09}), POP_RAX_AT, 0x66, &fix),
           "another load is not answered");
}

static void pop_rsi()
{
    auto before = tail({0x0f, 0x84, 0x80, 0x00, 0x00, 0x00, 0xff, 0x49, 0x08});
    auto c = code({0x48, 0x8b, 0x06, 0x48, 0x89, 0x01});
    SwoftyF1mGuardRegs r = regs();
    r.reg[SWOFTY_F1M_RSI] = 0x66;
    SwoftyF1mHeapFix fix;
    expect(repair(SWOFTY_F1M_HEAP_POP_RSI, r, before, c, POP_RSI_AT, 0x66, &fix) && fix.clear == r.reg[SWOFTY_F1M_RCX] &&
               fix.rip == 0x1423cde47 && !fix.return_false,
           "a head of 0x66 empties the list and goes to the allocator's slow path");
    r.reg[SWOFTY_F1M_RSI] = 0x10000;
    expect(!repair(SWOFTY_F1M_HEAP_POP_RSI, r, before, c, POP_RSI_AT, 0x10000, &fix), "0x10000 is already an address");
    r.reg[SWOFTY_F1M_RSI] = 0x66;
    r.reg[SWOFTY_F1M_RCX] = 0;
    expect(!repair(SWOFTY_F1M_HEAP_POP_RSI, r, before, c, POP_RSI_AT, 0x66, &fix), "no list to empty is not answered");
}

static void owner()
{
    auto before = tail({0x48, 0x25, 0x00, 0x00, 0xff, 0xff});
    auto c = code({0x80, 0x78, 0x03, 0xe3, 0x75, 0x09});
    SwoftyF1mGuardRegs r = regs();
    r.reg[SWOFTY_F1M_RDX] = 0x66;
    SwoftyF1mHeapFix fix;
    expect(repair(SWOFTY_F1M_HEAP_OWNER, r, before, c, OWNER_AT, 3, &fix) && fix.return_false,
           "a pointer of 0x66 is answered as not the allocator's");
    expect(!repair(SWOFTY_F1M_HEAP_OWNER, r, before, c, OWNER_AT, 0x10003, &fix), "a fault past the first page is not answered");
    r.reg[SWOFTY_F1M_RDX] = 0x7ff600010000;
    expect(!repair(SWOFTY_F1M_HEAP_OWNER, r, before, c, OWNER_AT, 3, &fix), "a real pointer is not answered");
    expect(!repair(99, r, before, c, OWNER_AT, 3, &fix), "an unknown kind is not answered");
}

static void frees()
{
    auto c = code({0x80, 0x7a, 0x03, 0xe3, 0x75, 0x55});
    SwoftyF1mGuardRegs r = regs();
    r.reg[SWOFTY_F1M_RDX] = 0;
    r.reg[SWOFTY_F1M_RBX] = 0x66;
    SwoftyF1mHeapFix fix;
    expect(repair(SWOFTY_F1M_HEAP_FREE_FAST, r, tail({0x90}), c, 0x1423cbe04, 3, &fix) && fix.unwind == 1,
           "a fast free of 0x66 is unwound");
    r.reg[SWOFTY_F1M_RBX] = 0x7ff600010000;
    expect(!repair(SWOFTY_F1M_HEAP_FREE_FAST, r, tail({0x90}), c, 0x1423cbe04, 3, &fix), "a real pointer is not answered");
    auto s = code({0x0f, 0xb6, 0x43, 0x03, 0x3c, 0xe3});
    r = regs();
    r.reg[SWOFTY_F1M_RBX] = 0;
    r.reg[SWOFTY_F1M_RSI] = 0xf8;
    expect(repair(SWOFTY_F1M_HEAP_FREE_SLOW, r, tail({0x90}), s, 0x1423cc17e, 3, &fix) && fix.unwind == 2,
           "a slow free of 0xf8 is unwound");
    r.reg[SWOFTY_F1M_RSI] = 0x7ff600010000;
    expect(!repair(SWOFTY_F1M_HEAP_FREE_SLOW, r, tail({0x90}), s, 0x1423cc17e, 3, &fix), "a real pointer is not answered");
    r.reg[SWOFTY_F1M_RSI] = 0xf8;
    expect(!repair(SWOFTY_F1M_HEAP_FREE_SLOW, r, tail({0x90}), s, 0x1423cc17e, 5, &fix), "another fault address is not answered");
}

int main()
{
    pop_rax();
    pop_rsi();
    owner();
    frees();
    return check::done("f1m heap guard");
}
