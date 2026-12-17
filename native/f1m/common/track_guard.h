#pragma once
#include <stddef.h>
#include <stdint.h>
#include <string.h>

/* track.guard (STD-native.md): the circuit-info builder looks TrackDataMap[TrackID] up and reads the entry's
   compounds at +0x110, +0x111 and +0x112 without a null check, so a calendar track the map has no key for (a save's
   own track id whose mod is off, a mod's asset that lost the mount order, an edited calendar) takes the game down at
   startup. The core catches that one access violation, at the instruction the build's row names, points the base
   register of the load at a zeroed stand-in entry (a default-constructed FRaceTrackData) and lets the load run again.
   Plain C that also compiles as C++, with no Windows calls, so the unit test runs on the host. */

#define SWOFTY_F1M_GUARD_STANDIN_BYTES 0x400
#define SWOFTY_F1M_GUARD_DISP_MAX 0x1d0
#define SWOFTY_F1M_GUARD_REGS 16

/* The integer registers in the order of x64 encoding (and of CONTEXT from Rax to R15). */
typedef struct {
    uint64_t reg[SWOFTY_F1M_GUARD_REGS];
} SwoftyF1mGuardRegs;

/* Reads the load at `code`: [REX] 0F B6 or 0F B7 (movzx) or 8B (mov), then a ModRM with a base register and no index,
   no SIB and no rip-relative operand, and the displacement. Returns the instruction's length, or 0 when it is not one
   of these. */
static inline size_t swofty_f1m_guard_decode(const uint8_t *code, size_t n, int *base, uint32_t *disp)
{
    size_t i = 0;
    int rex = 0;
    if (n < 3)
        return 0;
    if (code[i] >= 0x40 && code[i] <= 0x4f)
        rex = code[i++];
    if (i + 2 > n)
        return 0;
    if (code[i] == 0x0f && i + 3 <= n && (code[i + 1] == 0xb6 || code[i + 1] == 0xb7))
        i += 2;
    else if (code[i] == 0x8b)
        i += 1;
    else
        return 0;
    if (i >= n)
        return 0;
    int modrm = code[i++];
    int mod = modrm >> 6, rm = modrm & 7;
    if (mod == 3 || rm == 4 || (mod == 0 && rm == 5))
        return 0;
    uint32_t d = 0;
    if (mod == 1) {
        if (i + 1 > n || (code[i] & 0x80))
            return 0;
        d = code[i++];
    } else if (mod == 2) {
        if (i + 4 > n)
            return 0;
        memcpy(&d, code + i, 4);
        i += 4;
    }
    *base = rm | ((rex & 1) << 3);
    *disp = d;
    return i;
}

/* Whether the access violation at the instruction `code` (which read `fault`) is the guarded one: a load of a small
   offset of a register that holds null, the offset being the address it faulted on. Then the register points at
   `standin`, and 1 is returned; otherwise nothing changes and 0 is returned. */
static inline int swofty_f1m_guard_repair(SwoftyF1mGuardRegs *regs, const uint8_t *code, size_t n, uint64_t fault,
                                          uint64_t standin)
{
    int base = 0;
    uint32_t disp = 0;
    if (!swofty_f1m_guard_decode(code, n, &base, &disp))
        return 0;
    if (disp >= SWOFTY_F1M_GUARD_DISP_MAX || regs->reg[base] != 0 || fault != disp)
        return 0;
    regs->reg[base] = standin;
    return 1;
}

#define SWOFTY_F1M_LEARN_BASE_MAX 0x100
#define SWOFTY_F1M_LEARN_FAULT_MAX 0x300

static inline int swofty_f1m_learn_modrm_ok(int op, int modrm)
{
    if (op == 0x80 || op == 0x81 || op == 0x83)
        return ((modrm >> 3) & 7) == 7;
    return 1;
}

/* Reads a load through a base register and a displacement (`[base+disp]`, no index, no rip-relative operand) of the
   forms a null read of a game struct takes: movzx, movsx, mov, movsxd, cmp, test and the arithmetic forms with a memory
   source, movss/movups/movaps. Returns the length up to and including the displacement, or 0. */
static inline size_t swofty_f1m_learn_decode(const uint8_t *code, size_t n, int *base, int32_t *disp)
{
    size_t i = 0;
    int rex = 0, op = 0;
    while (i < n && (code[i] == 0x66 || code[i] == 0xf2 || code[i] == 0xf3))
        i++;
    if (i < n && code[i] >= 0x40 && code[i] <= 0x4f)
        rex = code[i++];
    if (i + 2 > n)
        return 0;
    if (code[i] == 0x0f) {
        int b = code[i + 1];
        if (b != 0xb6 && b != 0xb7 && b != 0xbe && b != 0xbf && b != 0x10 && b != 0x28 && b != 0x6f && b != 0x2e && b != 0x2f &&
            b != 0x58 && b != 0x59 && b != 0x5c && b != 0x5e)
            return 0;
        op = 0x100 | b;
        i += 2;
    } else {
        int b = code[i];
        switch (b) {
        case 0x8b:
        case 0x3b:
        case 0x3a:
        case 0x03:
        case 0x2b:
        case 0x0b:
        case 0x23:
        case 0x33:
        case 0x63:
        case 0x84:
        case 0x85:
        case 0x38:
        case 0x39:
        case 0x80:
        case 0x81:
        case 0x83:
            break;
        default:
            return 0;
        }
        op = b;
        i += 1;
    }
    if (i >= n)
        return 0;
    int modrm = code[i++];
    int mod = modrm >> 6, rm = modrm & 7;
    if (mod == 3 || rm == 4 || (mod == 0 && rm == 5) || !swofty_f1m_learn_modrm_ok(op, modrm))
        return 0;
    int32_t d = 0;
    if (mod == 1) {
        if (i + 1 > n)
            return 0;
        d = (int8_t)code[i++];
    } else if (mod == 2) {
        if (i + 4 > n)
            return 0;
        memcpy(&d, code + i, 4);
        i += 4;
    }
    *base = rm | ((rex & 1) << 3);
    *disp = d;
    return i;
}

/* Whether the read of `fault` at `code` is a game struct read through a null or near-null pointer, and then repairs it
   by moving the base register onto `standin`: the base is small (`< SWOFTY_F1M_LEARN_BASE_MAX`) and base + disp is the
   address that faulted. */
static inline int swofty_f1m_learn_repair(SwoftyF1mGuardRegs *regs, const uint8_t *code, size_t n, uint64_t fault,
                                          uint64_t standin)
{
    int base = 0;
    int32_t disp = 0;
    if (fault >= SWOFTY_F1M_LEARN_FAULT_MAX || !swofty_f1m_learn_decode(code, n, &base, &disp))
        return 0;
    if (regs->reg[base] >= SWOFTY_F1M_LEARN_BASE_MAX || regs->reg[base] + (uint64_t)(int64_t)disp != fault)
        return 0;
    regs->reg[base] += standin;
    return 1;
}
