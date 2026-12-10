#pragma once

#include "core/capacity/relocate_logic.hpp"

#include "Zydis.h"

#include <algorithm>
#include <cstddef>
#include <cstdint>
#include <cstdio>
#include <cstring>
#include <span>
#include <vector>

// Hooked accessors (Field::disp8, Field::imm_wide): an instruction that cannot be rewritten in place is re-encoded with
// its new displacement or immediate and run from a core stub that an inline hook at the site jumps to (relocate.cpp).
// This header holds the decoder and encoder work, with no Windows calls, so the host unit test runs it: with_disp and
// with_imm build the re-encoded instruction, span checks what the hook's 5-byte jump covers inside the site's function.
// The stubs are VirtualAlloc'd anywhere in the address space, not near the image: that is safe only because a stub
// holds nothing position-dependent. with_disp refuses a rip-relative operand, with_imm a relative immediate, and the
// stub returns through an absolute jump; the covered instructions that may be rip-relative run in the hook's own
// trampoline, which safetyhook allocates within reach and re-encodes.
namespace swofty_core::capacity::hooked {

inline constexpr size_t JUMP = 5;
inline constexpr size_t MAX_INSN = 15;

struct Encoded {
    bool ok = false;
    char error[ERROR_SIZE] = {};
    uint8_t length = 0;
    uint8_t original = 0;
    uint8_t bytes[MAX_INSN] = {};
};

struct Span {
    bool ok = false;
    char error[ERROR_SIZE] = {};
    uint8_t length = 0;
    uint8_t count = 0;
};

inline ZydisDecoder decoder()
{
    ZydisDecoder z;
    ZydisDecoderInit(&z, ZYDIS_MACHINE_MODE_LONG_64, ZYDIS_STACK_WIDTH_64);
    return z;
}

inline bool decode(const uint8_t *code, size_t avail, ZydisDecodedInstruction &i,
                   ZydisDecodedOperand (&ops)[ZYDIS_MAX_OPERAND_COUNT])
{
    ZydisDecoder z = decoder();
    return ZYAN_SUCCESS(ZydisDecoderDecodeFull(&z, code, avail, &i, ops));
}

template <class T> inline T failed(T out, const char *what)
{
    std::snprintf(out.error, sizeof out.error, "%s", what);
    return out;
}

inline bool same_operands(const ZydisDecodedInstruction &a, const ZydisDecodedOperand *ao, const ZydisDecodedInstruction &b,
                          const ZydisDecodedOperand *bo, int changed)
{
    if (a.mnemonic != b.mnemonic || a.operand_count_visible != b.operand_count_visible || a.operand_width != b.operand_width)
        return false;
    for (int k = 0; k < a.operand_count_visible; k++) {
        const ZydisDecodedOperand &x = ao[k], &y = bo[k];
        if (x.type != y.type || (k != changed && x.size != y.size))
            return false;
        if (x.type == ZYDIS_OPERAND_TYPE_REGISTER && x.reg.value != y.reg.value)
            return false;
        if (x.type == ZYDIS_OPERAND_TYPE_MEMORY &&
            (x.mem.base != y.mem.base || x.mem.index != y.mem.index || x.mem.scale != y.mem.scale ||
             x.mem.segment != y.mem.segment || (k != changed && x.mem.disp.value != y.mem.disp.value)))
            return false;
        if (x.type == ZYDIS_OPERAND_TYPE_IMMEDIATE && k != changed && x.imm.value.u != y.imm.value.u)
            return false;
    }
    return true;
}

inline Encoded encode(const ZydisDecodedInstruction &i, const ZydisDecodedOperand (&ops)[ZYDIS_MAX_OPERAND_COUNT], int k,
                      int64_t value)
{
    Encoded out;
    out.original = i.length;
    ZydisEncoderRequest req;
    if (!ZYAN_SUCCESS(ZydisEncoderDecodedInstructionToEncoderRequest(&i, ops, i.operand_count_visible, &req)))
        return failed(out, "cannot be turned into an encoder request");
    if (ops[k].type == ZYDIS_OPERAND_TYPE_MEMORY)
        req.operands[k].mem.displacement = value;
    else
        req.operands[k].imm.s = value;
    ZyanUSize n = sizeof out.bytes;
    if (!ZYAN_SUCCESS(ZydisEncoderEncodeInstruction(&req, out.bytes, &n)))
        return failed(out, "does not encode with the new value");
    ZydisDecodedInstruction j;
    ZydisDecodedOperand jo[ZYDIS_MAX_OPERAND_COUNT];
    if (!decode(out.bytes, n, j, jo) || j.length != n || !same_operands(i, ops, j, jo, k))
        return failed(out, "re-encodes as another instruction");
    int64_t got = jo[k].type == ZYDIS_OPERAND_TYPE_MEMORY ? jo[k].mem.disp.value : int64_t(jo[k].imm.value.s);
    if (jo[k].type == ZYDIS_OPERAND_TYPE_IMMEDIATE && !jo[k].imm.is_signed)
        got = int64_t(jo[k].imm.value.u);
    if (got != value)
        return failed(out, "re-encodes with another value");
    out.length = uint8_t(n);
    out.ok = true;
    return out;
}

inline Encoded with_disp(const uint8_t *code, size_t avail, int64_t disp)
{
    ZydisDecodedInstruction i;
    ZydisDecodedOperand ops[ZYDIS_MAX_OPERAND_COUNT];
    if (!decode(code, avail, i, ops))
        return failed(Encoded{}, "does not decode");
    int k = -1;
    for (int n = 0; n < i.operand_count_visible; n++)
        if (ops[n].type == ZYDIS_OPERAND_TYPE_MEMORY) {
            if (k >= 0)
                return failed(Encoded{}, "has two memory operands");
            k = n;
        }
    if (k < 0 || !ops[k].mem.disp.has_displacement)
        return failed(Encoded{}, "has no displacement");
    if (ops[k].mem.base == ZYDIS_REGISTER_RIP)
        return failed(Encoded{}, "is rip-relative");
    return encode(i, ops, k, disp);
}

inline Encoded with_imm(const uint8_t *code, size_t avail, int64_t imm)
{
    ZydisDecodedInstruction i;
    ZydisDecodedOperand ops[ZYDIS_MAX_OPERAND_COUNT];
    if (!decode(code, avail, i, ops))
        return failed(Encoded{}, "does not decode");
    int k = -1;
    for (int n = 0; n < i.operand_count_visible; n++)
        if (ops[n].type == ZYDIS_OPERAND_TYPE_IMMEDIATE && !ops[n].imm.is_relative) {
            if (k >= 0)
                return failed(Encoded{}, "has two immediates");
            k = n;
        }
    if (k < 0)
        return failed(Encoded{}, "has no immediate");
    return encode(i, ops, k, imm);
}

inline bool moves_rsp(const ZydisDecodedInstruction &i, const ZydisDecodedOperand *ops)
{
    for (int k = 0; k < i.operand_count; k++)
        if (ops[k].type == ZYDIS_OPERAND_TYPE_REGISTER && (ops[k].actions & ZYDIS_OPERAND_ACTION_MASK_WRITE) &&
            ZydisRegisterGetLargestEnclosing(ZYDIS_MACHINE_MODE_LONG_64, ops[k].reg.value) == ZYDIS_REGISTER_RSP)
            return true;
    return false;
}

inline bool branches(const ZydisDecodedInstruction &i)
{
    switch (i.meta.category) {
    case ZYDIS_CATEGORY_COND_BR:
    case ZYDIS_CATEGORY_UNCOND_BR:
    case ZYDIS_CATEGORY_CALL:
    case ZYDIS_CATEGORY_RET:
    case ZYDIS_CATEGORY_INTERRUPT:
    case ZYDIS_CATEGORY_SYSTEM:
        return true;
    default:
        return false;
    }
}

// One accessor of a plan for the overlap check: its instruction [at, at + length) and, when it is hooked, the span its
// hook's jump covers [at, at + span); span 0 for an in-place accessor.
struct Extent {
    uint64_t at = 0;
    uint32_t length = 0;
    uint32_t span = 0;
};

// A hook copies the bytes of its span into its trampoline before the plan writes, so no other accessor of the plan may
// have a byte in a hooked span: an in-place write there would be lost in the trampoline, and two hooks cannot share
// bytes. True with the first pair (hooked first) that breaks this; in-place accessors may share an instruction.
inline bool clash(std::span<const Extent> e, size_t &hooked, size_t &other)
{
    for (size_t i = 0; i < e.size(); i++) {
        if (!e[i].span)
            continue;
        for (size_t j = 0; j < e.size(); j++) {
            if (j == i)
                continue;
            uint64_t end = e[j].at + (e[j].span ? e[j].span : e[j].length);
            if (e[j].at < e[i].at + e[i].span && e[i].at < end) {
                hooked = i;
                other = j;
                return true;
            }
        }
    }
    return false;
}

// Plans patch code independently, so no byte an applied plan writes or hooks may be another plan's: true with the
// first pair (an index into mine, one into theirs) whose bytes meet.
inline bool overlap(std::span<const Extent> mine, std::span<const Extent> theirs, size_t &a, size_t &b)
{
    for (size_t i = 0; i < mine.size(); i++) {
        uint64_t end = mine[i].at + std::max<uint64_t>(mine[i].length, mine[i].span);
        for (size_t j = 0; j < theirs.size(); j++) {
            uint64_t other = theirs[j].at + std::max<uint64_t>(theirs[j].length, theirs[j].span);
            if (mine[i].at < other && theirs[j].at < end) {
                a = i;
                b = j;
                return true;
            }
        }
    }
    return false;
}

// The instructions a `jump`-byte jump at `site` covers (5, or more for a hook that writes an absolute jump because no
// trampoline is in reach), checked against the whole function [begin, end) whose bytes are `func`: the site starts an
// instruction of a linear decode from `begin`, the covered instructions neither branch, call, return nor move rsp, no
// direct branch of the function lands inside the span past its first byte, and the span ends inside the function.
inline Span span(const uint8_t *func, uint64_t begin, uint64_t end, uint64_t site, size_t jump = JUMP)
{
    Span out;
    if (site < begin || site >= end)
        return failed(out, "is outside its function");
    ZydisDecoder z = decoder();
    std::vector<uint64_t> targets;
    uint64_t at = begin, span_end = 0;
    bool in_span = false;
    while (at < end) {
        ZydisDecodedInstruction i;
        ZydisDecodedOperand ops[ZYDIS_MAX_OPERAND_COUNT];
        if (!ZYAN_SUCCESS(ZydisDecoderDecodeFull(&z, func + (at - begin), end - at, &i, ops))) {
            if (at <= site || in_span)
                return failed(out, "its function does not decode up to the span's end");
            break;
        }
        if (at == site)
            in_span = true;
        else if (at > site && !span_end && !in_span)
            return failed(out, "is not the start of an instruction");
        if (in_span) {
            if (at == site && i.mnemonic == ZYDIS_MNEMONIC_JMP)
                return failed(out, "is a jmp already (hooked?)");
            if (branches(i))
                return failed(out, "covers a branch, call or return");
            if (moves_rsp(i, ops))
                return failed(out, "covers an instruction that moves rsp");
            out.count++;
            if (at + i.length - site >= jump) {
                in_span = false;
                span_end = at + i.length;
            }
        }
        if (i.attributes & ZYDIS_ATTRIB_IS_RELATIVE) {
            ZyanU64 t = 0;
            for (int k = 0; k < i.operand_count_visible; k++)
                if (ops[k].type == ZYDIS_OPERAND_TYPE_IMMEDIATE && ops[k].imm.is_relative &&
                    ZYAN_SUCCESS(ZydisCalcAbsoluteAddress(&i, &ops[k], at, &t)))
                    targets.push_back(t);
        }
        at += i.length;
    }
    if (in_span || !span_end)
        return failed(out, "the span leaves its function");
    for (uint64_t t : targets)
        if (t > site && t < span_end)
            return failed(out, "a branch of its function lands inside the span");
    out.length = uint8_t(span_end - site);
    out.ok = true;
    return out;
}

}
