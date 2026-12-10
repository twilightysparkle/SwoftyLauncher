#pragma once

#include "core/capacity/relocate_logic.hpp"

#include <cstddef>
#include <cstdint>
#include <cstring>
#include <span>

// Scanned accessors (lanes/COMMON.md "Shared mechanisms" item 5 in the GT3 repo): the rule that finds every rip-relative
// instruction toward an image owner's offset, so a plan with hundreds of them lists one expected count per build
// instead of a binding per instruction. re/tools/ripscan.py runs the same rule on an exe or an image dump, which is
// where the counts in re/db/relocations/*.tsv come from. This header holds the rule with no Windows or decoder calls,
// so the host unit test runs it; rip_scan.cpp reads the game's code section and decodes with Zydis.
namespace swofty_core::capacity::rip_scan {

inline constexpr unsigned MAX_INSN = 15;
// Immediate bytes that may follow a displacement: its target, taken from the displacement's end, is up to 4 below the
// instruction's.
inline constexpr uint64_t IMMEDIATE = 4;

inline bool rip_modrm(uint8_t modrm) { return (modrm & 0xc7) == 0x05; }

// Calls hit(offset, target) for every displacement in code (mapped at va) that follows a rip-relative ModRM byte and
// whose target, taken from the displacement's end, lies in [targets[target] - 4, targets[target]]. offset is the
// displacement's offset in code, in rising order.
template <class Hit> void raw_pass(const uint8_t *code, size_t size, uint64_t va, std::span<const uint64_t> targets, Hit &&hit)
{
    if (size < 6 || targets.empty())
        return;
    uint64_t lo = UINT64_MAX, hi = 0;
    for (uint64_t t : targets) {
        lo = t - IMMEDIATE < lo ? t - IMMEDIATE : lo;
        hi = t > hi ? t : hi;
    }
    for (size_t p = 1; p + 5 <= size; p++) {
        if (!rip_modrm(code[p - 1]))
            continue;
        int32_t d;
        std::memcpy(&d, code + p, 4);
        uint64_t x = va + p + 4 + uint64_t(int64_t(d));
        if (x < lo || x > hi)
            continue;
        for (size_t i = 0; i < targets.size(); i++)
            if (x + IMMEDIATE >= targets[i] && x <= targets[i])
                hit(p, i);
    }
}

enum class Verdict : uint8_t {
    hit,
    other,
    unconfirmed,
};

struct Confirmed {
    Verdict verdict = Verdict::other;
    // The start of the instruction that holds the displacement (0 when no decode uses it).
    uint64_t insn = 0;
};

// The linear decode of one .pdata function, kept between candidates that come in rising order.
struct Walk {
    uint64_t function = 0;
    uint64_t at = 0;
};

inline bool uses_as_rip(const Decoded &d, uint64_t start, uint64_t disp_at)
{
    return d.rip_relative && d.disp_size == 4 && start + d.disp_offset == disp_at;
}

// Confirms the candidate whose displacement starts at disp_at. Inside a .pdata function (function_start, else 0) the
// function is decoded linearly from its start, and the instruction that covers disp_at must use it as its rip
// displacement. Outside every function the bytes 1 to 15 before it are decoded, and every decode that uses it as its
// rip displacement must end at the same byte, or the candidate is unconfirmed; the instruction is the longest of them,
// prefixes included. A confirmed displacement is a hit when it reaches target. decode(va, Decoded &) decodes one
// instruction and returns false when it cannot.
template <class Decode> Confirmed confirm(uint64_t disp_at, uint64_t target, uint64_t function_start, Walk &w, Decode &&decode)
{
    Decoded d;
    if (function_start) {
        if (w.function != function_start || w.at > disp_at)
            w = {function_start, function_start};
        for (;;) {
            if (!decode(w.at, d) || !d.length)
                return {Verdict::unconfirmed, w.at};
            if (w.at + d.length > disp_at)
                break;
            w.at += d.length;
        }
        if (!uses_as_rip(d, w.at, disp_at))
            return {Verdict::other, 0};
        return {w.at + d.length + uint64_t(d.disp) == target ? Verdict::hit : Verdict::other, w.at};
    }
    uint64_t start = 0, end = 0, reach = 0;
    for (unsigned k = 1; k <= MAX_INSN; k++) {
        uint64_t s = disp_at - k;
        if (!decode(s, d) || !uses_as_rip(d, s, disp_at))
            continue;
        if (start && s + d.length != end)
            return {Verdict::unconfirmed, s};
        start = s, end = s + d.length, reach = end + uint64_t(d.disp);
    }
    if (!start)
        return {Verdict::other, 0};
    return {reach == target ? Verdict::hit : Verdict::other, start};
}

// The refs scan s expects on build b, or -1 when it names no count for b.
inline int64_t expected(const Scan &s, runtime::build_proof::Build b)
{
    for (const ScanCount &c : s.counts)
        if (c.build == b && b != runtime::build_proof::Build::unknown)
            return c.refs;
    return -1;
}

}
