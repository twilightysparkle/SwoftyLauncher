#pragma once

#include "core/capacity/extension_logic.hpp"
#include "core/capacity/hooked_logic.hpp"

#include "Zydis.h"

#include <cstddef>
#include <cstdint>
#include <cstring>

// The core stubs of extension table sites (lanes/COMMON.md item 11): an inline hook at the site jumps to the stub, the
// stub runs the site's instruction with the extension's gap added for an id at or past the table's capacity, then jumps
// to the hook's trampoline just past its copy of that instruction (relocate.cpp writes that address at `back`). The
// stubs keep the flags the site's instruction leaves (pushfq/popfq around every compare they add) and hold nothing
// position-dependent: the site's instruction is copied only when it is not rip-relative, and the stub returns through
// an absolute jump. No Windows calls, so the host unit test builds, decodes and runs them.
namespace swofty_core::capacity::extstub {

inline constexpr size_t MAX_STUB = 96;

struct Stub {
    bool ok = false;
    char error[ERROR_SIZE] = {};
    uint8_t bytes[MAX_STUB] = {};
    uint8_t length = 0;
    uint8_t original = 0;
    uint8_t back = 0;
};

class Emit {
public:
    explicit Emit(Stub &s) : s_(s) {}

    void raw(const uint8_t *b, size_t n)
    {
        if (!fits(n))
            return;
        std::memcpy(s_.bytes + s_.length, b, n);
        s_.length = uint8_t(s_.length + n);
    }

    void byte(uint8_t b) { raw(&b, 1); }

    void encode(ZydisEncoderRequest &r)
    {
        r.machine_mode = ZYDIS_MACHINE_MODE_LONG_64;
        uint8_t buf[hooked::MAX_INSN];
        ZyanUSize n = sizeof buf;
        if (!ZYAN_SUCCESS(ZydisEncoderEncodeInstruction(&r, buf, &n))) {
            ok_ = false;
            return;
        }
        raw(buf, n);
    }

    // A short conditional or plain jump with its rel8 left to land().
    size_t jump(uint8_t opcode)
    {
        byte(opcode);
        byte(0);
        return s_.length - 1u;
    }

    void land(size_t rel8)
    {
        size_t d = s_.length - (rel8 + 1);
        if (d > 127)
            ok_ = false;
        else
            s_.bytes[rel8] = uint8_t(d);
    }

    void back()
    {
        static constexpr uint8_t JUMP_ABS[6] = {0xff, 0x25, 0, 0, 0, 0};
        raw(JUMP_ABS, sizeof JUMP_ABS);
        s_.back = s_.length;
        uint64_t zero = 0;
        raw(reinterpret_cast<const uint8_t *>(&zero), 8);
    }

    bool ok() const { return ok_; }

private:
    bool fits(size_t n)
    {
        if (s_.length + n > MAX_STUB)
            ok_ = false;
        return ok_;
    }

    Stub &s_;
    bool ok_ = true;
};

inline constexpr uint8_t PUSHFQ = 0x9c, POPFQ = 0x9d, JB = 0x72, JNE = 0x75, JMP8 = 0xeb;

inline ZydisRegister wide(ZydisRegister r) { return ZydisRegisterGetLargestEnclosing(ZYDIS_MACHINE_MODE_LONG_64, r); }

inline ZydisEncoderRequest request(ZydisMnemonic m)
{
    ZydisEncoderRequest r;
    std::memset(&r, 0, sizeof r);
    r.mnemonic = m;
    return r;
}

inline void reg_imm(Emit &e, ZydisMnemonic m, ZydisRegister reg, int64_t imm)
{
    ZydisEncoderRequest r = request(m);
    r.operand_count = 2;
    r.operands[0].type = ZYDIS_OPERAND_TYPE_REGISTER;
    r.operands[0].reg.value = reg;
    r.operands[1].type = ZYDIS_OPERAND_TYPE_IMMEDIATE;
    r.operands[1].imm.s = imm;
    e.encode(r);
}

inline void reg_mem(Emit &e, ZydisMnemonic m, ZydisRegister reg, ZydisRegister base, int64_t disp)
{
    ZydisEncoderRequest r = request(m);
    r.operand_count = 2;
    r.operands[0].type = ZYDIS_OPERAND_TYPE_REGISTER;
    r.operands[0].reg.value = reg;
    r.operands[1].type = ZYDIS_OPERAND_TYPE_MEMORY;
    r.operands[1].mem.base = base;
    r.operands[1].mem.displacement = disp;
    r.operands[1].mem.size = m == ZYDIS_MNEMONIC_LEA ? 8 : uint16_t(ZydisRegisterGetWidth(ZYDIS_MACHINE_MODE_LONG_64, reg) / 8);
    e.encode(r);
}

inline void reg_reg(Emit &e, ZydisMnemonic m, ZydisRegister a, ZydisRegister b)
{
    ZydisEncoderRequest r = request(m);
    r.operand_count = 2;
    r.operands[0].type = ZYDIS_OPERAND_TYPE_REGISTER;
    r.operands[0].reg.value = a;
    r.operands[1].type = ZYDIS_OPERAND_TYPE_REGISTER;
    r.operands[1].reg.value = b;
    e.encode(r);
}

inline uint8_t reg_number(ZydisRegister r64) { return uint8_t(r64 - ZYDIS_REGISTER_RAX); }

inline void push_pop(Emit &e, ZydisRegister r64, bool push)
{
    uint8_t n = reg_number(r64);
    if (n >= 8)
        e.byte(0x41);
    e.byte(uint8_t((push ? 0x50 : 0x58) + (n & 7)));
}

inline bool writes(const ZydisDecodedInstruction &i, const ZydisDecodedOperand *ops, ZydisRegister r64)
{
    for (int k = 0; k < i.operand_count; k++)
        if (ops[k].type == ZYDIS_OPERAND_TYPE_REGISTER && (ops[k].actions & ZYDIS_OPERAND_ACTION_MASK_WRITE) &&
            wide(ops[k].reg.value) == r64)
            return true;
    return false;
}

// True when the instruction writes only the low 8 or 16 bits of r64: the bits above keep the raised base, which the
// stub could neither leave (the instruction wrote it) nor lower.
inline bool writes_part(const ZydisDecodedInstruction &i, const ZydisDecodedOperand *ops, ZydisRegister r64)
{
    for (int k = 0; k < i.operand_count; k++)
        if (ops[k].type == ZYDIS_OPERAND_TYPE_REGISTER && (ops[k].actions & ZYDIS_OPERAND_ACTION_MASK_WRITE) &&
            wide(ops[k].reg.value) == r64 && ZydisRegisterGetWidth(ZYDIS_MACHINE_MODE_LONG_64, ops[k].reg.value) < 32)
            return true;
    return false;
}

inline bool reads_other(const ZydisDecodedInstruction &i, const ZydisDecodedOperand *ops, int mem, ZydisRegister r64)
{
    for (int k = 0; k < i.operand_count; k++)
        if (k != mem && ops[k].type == ZYDIS_OPERAND_TYPE_REGISTER && (ops[k].actions & ZYDIS_OPERAND_ACTION_MASK_READ) &&
            wide(ops[k].reg.value) == r64)
            return true;
    return false;
}

// The stray count of item 11 amendment 7: when `reg` (an id, or an id times the stride) is at or past `limit`, bump the
// u64 at `counter` (lock inc through a scratch register that is neither a nor b). Nothing when counter is null.
inline void count_stray(Emit &e, ZydisRegister reg, int64_t limit, ZydisRegister a, ZydisRegister b, uint64_t *counter)
{
    if (!counter)
        return;
    ZydisRegister t = ZYDIS_REGISTER_RAX;
    while (t == a || t == b)
        t = ZydisRegister(t + 1);
    reg_imm(e, ZYDIS_MNEMONIC_CMP, reg, limit);
    size_t inside = e.jump(JB);
    push_pop(e, t, true);
    reg_imm(e, ZYDIS_MNEMONIC_MOV, t, int64_t(reinterpret_cast<uintptr_t>(counter)));
    const uint8_t lock_inc[] = {0xf0, 0x48, 0xff, reg_number(t)};
    e.raw(lock_inc, sizeof lock_inc);
    push_pop(e, t, false);
    e.land(inside);
}

inline Stub refused(const char *why) { return hooked::failed(Stub{}, why); }

inline Stub finish(Stub &s, Emit &e, const char *what)
{
    e.back();
    if (!e.ok())
        return refused(what);
    s.ok = true;
    return s;
}

// ext_index: `imul dst, src, stride` (src a register or a memory operand that is not rip-relative, dst 32 or 64 bits).
// The stub runs it, then adds the gap when dst >= cap * stride: for ids below 2^32 / stride that is id >= cap. It
// compares the product rather than the id, so the imul runs once and may overwrite its source or read it from memory;
// the flags the imul set are saved around the compare. A product at or past VEHICLES * stride bumps `stray`.
inline Stub index(const uint8_t *code, size_t avail, const Extension &x, int64_t gap, uint64_t *stray = nullptr)
{
    ZydisDecodedInstruction i;
    ZydisDecodedOperand ops[ZYDIS_MAX_OPERAND_COUNT];
    if (!hooked::decode(code, avail, i, ops))
        return refused("does not decode");
    if (i.mnemonic != ZYDIS_MNEMONIC_IMUL || i.operand_count_visible != 3 || ops[0].type != ZYDIS_OPERAND_TYPE_REGISTER ||
        ops[2].type != ZYDIS_OPERAND_TYPE_IMMEDIATE)
        return refused("is not an imul by an immediate");
    if (int64_t(ops[2].imm.value.s) != int64_t(x.stride))
        return refused("multiplies by another stride");
    if (i.operand_width != 32 && i.operand_width != 64)
        return refused("is not a 32 or 64-bit imul");
    if (ops[1].type == ZYDIS_OPERAND_TYPE_MEMORY && ops[1].mem.base == ZYDIS_REGISTER_RIP)
        return refused("is rip-relative");
    if (!fits_signed(int64_t(x.cap) * x.stride, 32) || !fits_signed(gap, 32))
        return refused("its bound or gap does not fit 32 bits");
    Stub s;
    s.original = i.length;
    Emit e(s);
    ZydisRegister dst = ops[0].reg.value;
    e.raw(code, i.length);
    e.byte(PUSHFQ);
    reg_imm(e, ZYDIS_MNEMONIC_CMP, dst, int64_t(x.cap) * x.stride);
    size_t done = e.jump(JB);
    count_stray(e, dst, int64_t(VEHICLES) * x.stride, wide(dst), wide(dst), stray);
    reg_mem(e, ZYDIS_MNEMONIC_LEA, dst, wide(dst), gap);
    e.land(done);
    e.byte(POPFQ);
    return finish(s, e, "its stub does not encode");
}

// ext_scaled: an instruction whose one memory operand is [base + index*scale + disp], the index an id (scale = stride)
// or a byte offset id * stride (scale 1; extension_logic.hpp, scaled_limit). For an index at or past slot cap's the
// stub runs it with base raised by the gap (lea, flags restored first) and lowers base after, unless the instruction
// wrote it. Refused when another operand reads base (it would see the raised value) and when the instruction writes 8 or
// 16 bits of base (the rest would stay raised). An index at or past VEHICLES' bumps `stray`.
inline Stub scaled(const uint8_t *code, size_t avail, const Extension &x, int64_t gap, uint64_t *stray = nullptr)
{
    ZydisDecodedInstruction i;
    ZydisDecodedOperand ops[ZYDIS_MAX_OPERAND_COUNT];
    if (!hooked::decode(code, avail, i, ops))
        return refused("does not decode");
    if (hooked::branches(i) || (i.attributes & ZYDIS_ATTRIB_IS_RELATIVE))
        return refused("branches or is relative");
    int k = -1;
    for (int n = 0; n < i.operand_count_visible; n++)
        if (ops[n].type == ZYDIS_OPERAND_TYPE_MEMORY) {
            if (k >= 0)
                return refused("has two memory operands");
            k = n;
        }
    if (k < 0)
        return refused("has no memory operand");
    const auto &m = ops[k].mem;
    ZydisRegister base = wide(m.base), idx = wide(m.index);
    if (m.base == ZYDIS_REGISTER_NONE || m.index == ZYDIS_REGISTER_NONE || base == ZYDIS_REGISTER_RSP ||
        base == ZYDIS_REGISTER_RIP || base == idx)
        return refused("does not address [base + index*scale] with two other registers");
    uint64_t limit = scaled_limit(x, m.scale);
    if (!limit || !fits_signed(int64_t(limit / x.cap) * VEHICLES, 32))
        return refused("scales its index by neither the stride nor 1");
    if (reads_other(i, ops, k, base))
        return refused("another operand reads its base register");
    if (writes_part(i, ops, base))
        return refused("writes 8 or 16 bits of its base register");
    if (!fits_signed(gap, 32))
        return refused("its gap does not fit 32 bits");
    Stub s;
    s.original = i.length;
    Emit e(s);
    e.byte(PUSHFQ);
    reg_imm(e, ZYDIS_MNEMONIC_CMP, m.index, int64_t(limit));
    size_t stock = e.jump(JB);
    count_stray(e, m.index, int64_t(limit / x.cap) * VEHICLES, base, idx, stray);
    e.byte(POPFQ);
    reg_mem(e, ZYDIS_MNEMONIC_LEA, base, base, gap);
    e.raw(code, i.length);
    if (!writes(i, ops, base))
        reg_mem(e, ZYDIS_MNEMONIC_LEA, base, base, -gap);
    size_t out = e.jump(JMP8);
    e.land(stock);
    e.byte(POPFQ);
    e.raw(code, i.length);
    e.land(out);
    return finish(s, e, "its stub does not encode");
}

// ext_step: a walk's step `add p, stride` or `lea p, [p + stride]` (p 64 bits). After it the stub reads the word at
// p + l.tag_delta and moves p by the gap when that word xor key is p: p is then the stock end of the owner that tag
// belongs to, the walk's own (extension_logic.hpp, step_tag).
inline Stub step(const uint8_t *code, size_t avail, const Extension &x, const ExtLayout &l, uint64_t key)
{
    ZydisDecodedInstruction i;
    ZydisDecodedOperand ops[ZYDIS_MAX_OPERAND_COUNT];
    if (!hooked::decode(code, avail, i, ops))
        return refused("does not decode");
    if (i.operand_count_visible != 2 || ops[0].type != ZYDIS_OPERAND_TYPE_REGISTER)
        return refused("is not a step of one stride");
    bool add = i.mnemonic == ZYDIS_MNEMONIC_ADD && ops[1].type == ZYDIS_OPERAND_TYPE_IMMEDIATE &&
               int64_t(ops[1].imm.value.s) == int64_t(x.stride);
    bool lea = i.mnemonic == ZYDIS_MNEMONIC_LEA && ops[1].type == ZYDIS_OPERAND_TYPE_MEMORY &&
               ops[1].mem.base == ops[0].reg.value && ops[1].mem.index == ZYDIS_REGISTER_NONE &&
               ops[1].mem.disp.value == int64_t(x.stride);
    if (!add && !lea)
        return refused("is not a step of one stride");
    ZydisRegister p = ops[0].reg.value;
    if (i.operand_width != 64 || p == ZYDIS_REGISTER_RSP)
        return refused("does not step a 64-bit pointer");
    if (!l.tag || !fits_signed(l.tag_delta, 32) || !fits_signed(l.gap, 32) || !(key >> 63))
        return refused("its extension has no step tag, or the tag or gap is out of reach");
    ZydisRegister t = p == ZYDIS_REGISTER_RAX ? ZYDIS_REGISTER_RCX : ZYDIS_REGISTER_RAX;
    Stub s;
    s.original = i.length;
    Emit e(s);
    e.raw(code, i.length);
    e.byte(PUSHFQ);
    push_pop(e, t, true);
    reg_imm(e, ZYDIS_MNEMONIC_MOV, t, int64_t(key));
    reg_mem(e, ZYDIS_MNEMONIC_XOR, t, p, l.tag_delta);
    reg_reg(e, ZYDIS_MNEMONIC_CMP, t, p);
    size_t other = e.jump(JNE);
    reg_mem(e, ZYDIS_MNEMONIC_LEA, p, p, l.gap);
    e.land(other);
    push_pop(e, t, false);
    e.byte(POPFQ);
    return finish(s, e, "its stub does not encode");
}

}
