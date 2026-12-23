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

#define SWOFTY_F1M_GUARD_STANDIN_BYTES 0x2000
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

#define SWOFTY_F1M_LEARN_BASE_MAX 0x1000
#define SWOFTY_F1M_LEARN_INDEX_MAX 0x400
#define SWOFTY_F1M_LEARN_FAULT_MAX 0x1000

static inline int swofty_f1m_learn_modrm_ok(int op, int modrm)
{
    if (op == 0x80 || op == 0x81 || op == 0x83)
        return ((modrm >> 3) & 7) == 7;
    return 1;
}

/* Reads a load through a base register, an optional index register and a displacement (`[base+index*scale+disp]`, no
   rip-relative operand) of the forms a null read of a game struct takes: movzx, movsx, mov, movsxd, cmp, test and the
   arithmetic forms with a memory source, movss/movups/movaps. `index` is -1 and `scale` 1 without a SIB byte; a SIB
   operand is read only when `allow_sib` is set. Returns the length up to and including the displacement, or 0. */
static inline size_t swofty_f1m_learn_decode_any(const uint8_t *code, size_t n, int *base, int *index, int *scale, int32_t *disp,
                                                 int allow_sib)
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
    int idx = -1, sc = 1, bs = 0;
    if (mod == 3 || (mod == 0 && rm == 5) || !swofty_f1m_learn_modrm_ok(op, modrm))
        return 0;
    if (rm == 4) {
        if (!allow_sib || i >= n)
            return 0;
        int sib = code[i++];
        int sbase = sib & 7;
        if (mod == 0 && sbase == 5)
            return 0;
        int sidx = ((sib >> 3) & 7) | ((rex & 2) << 2);
        if (sidx != 4)
            idx = sidx;
        sc = 1 << (sib >> 6);
        bs = sbase | ((rex & 1) << 3);
    } else
        bs = rm | ((rex & 1) << 3);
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
    *base = bs;
    *index = idx;
    *scale = sc;
    *disp = d;
    return i;
}

/* The same without a SIB operand. */
static inline size_t swofty_f1m_learn_decode(const uint8_t *code, size_t n, int *base, int32_t *disp)
{
    int index = 0, scale = 0;
    return swofty_f1m_learn_decode_any(code, n, base, &index, &scale, disp, 0);
}

/* Whether the instruction is a 64-bit read or compare through a register with no index and no displacement, and the small
   address in that register is not 4-byte aligned: a damaged pointer (0x66, 0x86, 0x106), not a field of a missing entry.
   No stand-in makes such a value good. */
static inline int swofty_f1m_learn_damaged(const SwoftyF1mGuardRegs *regs, const uint8_t *code, size_t n, uint64_t fault)
{
    int base = 0, index = -1, scale = 1;
    int32_t disp = 0;
    if (fault >= SWOFTY_F1M_LEARN_FAULT_MAX || n < 1 || (code[0] & 0xf8) != 0x48 ||
        !swofty_f1m_learn_decode_any(code, n, &base, &index, &scale, &disp, 1))
        return 0;
    return index < 0 && disp == 0 && regs->reg[base] == fault && (fault & 3) != 0;
}

/* Whether the read of `fault` at `code` is a game struct read through a null or near-null pointer: the base is small
   (`< SWOFTY_F1M_LEARN_BASE_MAX`) and base + index * scale + disp is the address that faulted. Returns the base
   register, or -1. */
static inline int swofty_f1m_learn_match(const SwoftyF1mGuardRegs *regs, const uint8_t *code, size_t n, uint64_t fault)
{
    int base = 0, index = -1, scale = 1;
    int32_t disp = 0;
    if (fault >= SWOFTY_F1M_LEARN_FAULT_MAX || swofty_f1m_learn_damaged(regs, code, n, fault) ||
        !swofty_f1m_learn_decode_any(code, n, &base, &index, &scale, &disp, 1))
        return -1;
    uint64_t reach = regs->reg[base];
    if (reach >= SWOFTY_F1M_LEARN_BASE_MAX)
        return -1;
    if (index >= 0) {
        uint64_t i = regs->reg[index];
        if (i >= SWOFTY_F1M_LEARN_INDEX_MAX)
            return -1;
        reach += i * (uint64_t)scale;
    }
    if (reach + (uint64_t)(int64_t)disp != fault)
        return -1;
    return base;
}

/* The same, and then repairs it by moving the base register onto `standin`. The handler gives every instruction it
   answers a stand-in of its own: the game writes through some of them (an Add to the array of an entry it did not
   find), and an entry shared between instructions would carry those writes to another reader, which then walks them
   as a map of its own and reads past the stand-in. */
static inline int swofty_f1m_learn_repair(SwoftyF1mGuardRegs *regs, const uint8_t *code, size_t n, uint64_t fault,
                                          uint64_t standin)
{
    int base = swofty_f1m_learn_match(regs, code, n, fault);
    if (base < 0)
        return 0;
    regs->reg[base] += standin;
    return 1;
}

#define SWOFTY_F1M_SHOT_LAST_DISP (-0x45)
#define SWOFTY_F1M_SHOT_TAIL_DISP (-0x48)

static inline int swofty_f1m_shot_target(uint64_t fault)
{
    return fault == (uint64_t)(int64_t)SWOFTY_F1M_SHOT_LAST_DISP || fault == (uint64_t)(int64_t)SWOFTY_F1M_SHOT_TAIL_DISP;
}

/* CinematicsManager reads its last shot (0x78 bytes each) without checking the count, so an empty shot list faults
   just below null: `cmp byte [r14+rbx-0x45], r12b` when the list has played out, then `movsd xmm6, [rcx+rax-0x48]` as
   the cinematic is torn down. Only those two instructions, and only with both registers zero (no array, no count),
   read a zeroed stand-in; a list with shots is left alone. */
static inline int swofty_f1m_shot_repair(SwoftyF1mGuardRegs *regs, const uint8_t *code, size_t n, uint64_t fault,
                                         uint64_t standin)
{
    static const uint8_t last[] = {0x45, 0x38, 0x64, 0x1e, 0xbb};
    static const uint8_t tail[] = {0xf2, 0x0f, 0x10, 0x74, 0x01, 0xb8};
    int base, index, disp;
    if (n >= sizeof last && memcmp(code, last, sizeof last) == 0) {
        base = 14;
        index = 3;
        disp = SWOFTY_F1M_SHOT_LAST_DISP;
    } else if (n >= sizeof tail && memcmp(code, tail, sizeof tail) == 0) {
        base = 1;
        index = 0;
        disp = SWOFTY_F1M_SHOT_TAIL_DISP;
    } else
        return 0;
    if (regs->reg[base] != 0 || regs->reg[index] != 0 || fault != (uint64_t)(int64_t)disp)
        return 0;
    regs->reg[base] = standin + (uint64_t)(-disp);
    return 1;
}

#define SWOFTY_F1M_LOOP_LIMIT 256
#define SWOFTY_F1M_LOOP_WINDOW_MS 500
#define SWOFTY_F1M_LOOP_NONE 0
#define SWOFTY_F1M_LOOP_ABANDON 2

/* What a learned instruction's last fault looked like. A chain walk through a map whose element array is a small
   address (a cleared or freed map) never ends on a stand-in: its next index reads garbage, so it walks the stand-in
   again and faults again with the very registers it just had. */
typedef struct {
    SwoftyF1mGuardRegs regs;
    uint64_t tid;
    uint64_t since;
    uint32_t same;
} SwoftyF1mLearnLoop;

/* Notes one more fault of a learned instruction on thread `tid` at `now_ms`, with the registers the game had when it
   faulted. A fault with the registers of the one before it, again and again within the window, is a loop that no
   stand-in ends: at SWOFTY_F1M_LOOP_LIMIT of them the fault must be left to the game, which ends there with the real
   access violation instead of running on with an entry made up by the guard. */
static inline int swofty_f1m_learn_loop(SwoftyF1mLearnLoop *l, uint64_t tid, uint64_t now_ms, const SwoftyF1mGuardRegs *regs)
{
    if (l->same && l->tid == tid && now_ms - l->since <= SWOFTY_F1M_LOOP_WINDOW_MS && memcmp(&l->regs, regs, sizeof *regs) == 0) {
        l->same++;
    } else {
        l->regs = *regs;
        l->tid = tid;
        l->since = now_ms;
        l->same = 1;
    }
    if (l->same >= SWOFTY_F1M_LOOP_LIMIT)
        return SWOFTY_F1M_LOOP_ABANDON;
    return SWOFTY_F1M_LOOP_NONE;
}

/* The register a `cmp [base], reg` or `cmp reg, [base]` (39 or 3B, mod 00, optional REX) compares the memory it reads
   against: the key of a map chain walk. -1 for any other instruction. */
static inline int swofty_f1m_learn_key(const uint8_t *code, size_t n)
{
    size_t i = 0;
    int rex = 0;
    if (i < n && (code[i] & 0xf0) == 0x40)
        rex = code[i++];
    if (i + 1 >= n || (code[i] != 0x39 && code[i] != 0x3b) || (code[i + 1] & 0xc0) != 0)
        return -1;
    return ((code[i + 1] >> 3) & 7) | ((rex & 4) ? 8 : 0);
}

/* Whether the write of `fault` at `code` is a store of a game struct field through a null or near-null pointer: movss or
   movups to memory (0F 11), mov to memory (88 or 89) or mov of an immediate to memory (C6 or C7, a 66 prefix making the
   immediate 16 bits wide), with a base register, no index and a displacement, base +
   displacement being the address that faulted. Returns the instruction's length, which the handler steps over (the
   store is dropped), or 0. */
static inline size_t swofty_f1m_learn_store_skip(const SwoftyF1mGuardRegs *regs, const uint8_t *code, size_t n, uint64_t fault)
{
    size_t i = 0;
    int rex = 0, imm = 0, opsize = 0;
    if (fault >= SWOFTY_F1M_LEARN_FAULT_MAX)
        return 0;
    if (i < n && (code[i] == 0xf3 || code[i] == 0x66))
        opsize = code[i++] == 0x66;
    if (i < n && code[i] >= 0x40 && code[i] <= 0x4f)
        rex = code[i++];
    if (i + 2 > n)
        return 0;
    if (code[i] == 0x0f && code[i + 1] == 0x11)
        i += 2;
    else if (code[i] == 0x88 || code[i] == 0x89)
        i += 1;
    else if (code[i] == 0xc6 || code[i] == 0xc7) {
        imm = code[i] == 0xc6 ? 1 : (opsize ? 2 : 4);
        i += 1;
    } else
        return 0;
    if (i >= n)
        return 0;
    int modrm = code[i++];
    int mod = modrm >> 6, rm = modrm & 7;
    if (mod == 3 || rm == 4 || (mod == 0 && rm == 5))
        return 0;
    if (imm && ((modrm >> 3) & 7) != 0)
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
    if (i + (size_t)imm > n)
        return 0;
    i += (size_t)imm;
    uint64_t base = regs->reg[rm | ((rex & 1) << 3)];
    if (base >= SWOFTY_F1M_LEARN_BASE_MAX || base + (uint64_t)(int64_t)d != fault)
        return 0;
    return i;
}
