#pragma once
#include <stddef.h>
#include <stdint.h>
#include <string.h>

#include "track_guard.h"

#define SWOFTY_F1M_HEAP_LIMIT 0x10000

enum {
    SWOFTY_F1M_HEAP_POP_RAX = 1,
    SWOFTY_F1M_HEAP_POP_RSI = 2,
    SWOFTY_F1M_HEAP_OWNER = 3,
    SWOFTY_F1M_HEAP_FREE_FAST = 4,
    SWOFTY_F1M_HEAP_FREE_SLOW = 5,
};

enum {
    SWOFTY_F1M_RAX = 0,
    SWOFTY_F1M_RCX = 1,
    SWOFTY_F1M_RDX = 2,
    SWOFTY_F1M_RBX = 3,
    SWOFTY_F1M_RSP = 4,
    SWOFTY_F1M_RSI = 6,
};

typedef struct {
    int kind;
    uint64_t rip;
    uint64_t clear;
    int return_false;
    int unwind;
    int clear_count;
} SwoftyF1mHeapFix;

static inline int swofty_f1m_heap_repair(int kind, const SwoftyF1mGuardRegs *regs, const uint8_t *before, size_t n_before,
                                         const uint8_t *code, size_t n, uint64_t at, uint64_t fault, SwoftyF1mHeapFix *fix)
{
    memset(fix, 0, sizeof *fix);
    fix->kind = kind;
    if (kind == SWOFTY_F1M_HEAP_POP_RAX) {
        static const uint8_t LOAD[] = {0x48, 0x8b, 0x08};
        if (n < sizeof LOAD || memcmp(code, LOAD, sizeof LOAD) || n_before < 5 || before[n_before - 5] != 0x74 ||
            before[n_before - 3] != 0xff || before[n_before - 2] != 0x4a || before[n_before - 1] != 0x08)
            return 0;
        if (regs->reg[SWOFTY_F1M_RAX] >= SWOFTY_F1M_HEAP_LIMIT || fault != regs->reg[SWOFTY_F1M_RAX])
            return 0;
        fix->clear = regs->reg[SWOFTY_F1M_RDX];
        fix->clear_count = 1;
        fix->rip = at - 3 + (uint64_t)(int64_t)(int8_t)before[n_before - 4];
        return fix->clear != 0;
    }
    if (kind == SWOFTY_F1M_HEAP_POP_RSI) {
        static const uint8_t LOAD[] = {0x48, 0x8b, 0x06};
        int32_t rel;
        if (n < sizeof LOAD || memcmp(code, LOAD, sizeof LOAD) || n_before < 9 || before[n_before - 9] != 0x0f ||
            before[n_before - 8] != 0x84 || before[n_before - 3] != 0xff || before[n_before - 2] != 0x49 ||
            before[n_before - 1] != 0x08)
            return 0;
        if (regs->reg[SWOFTY_F1M_RSI] >= SWOFTY_F1M_HEAP_LIMIT || fault != regs->reg[SWOFTY_F1M_RSI])
            return 0;
        memcpy(&rel, before + n_before - 7, 4);
        fix->clear = regs->reg[SWOFTY_F1M_RCX];
        fix->clear_count = 1;
        fix->rip = at - 3 + (uint64_t)(int64_t)rel;
        return fix->clear != 0;
    }
    if (kind == SWOFTY_F1M_HEAP_OWNER) {
        static const uint8_t CMP[] = {0x80, 0x78, 0x03, 0xe3};
        if (n < sizeof CMP || memcmp(code, CMP, sizeof CMP))
            return 0;
        if (regs->reg[SWOFTY_F1M_RDX] >= SWOFTY_F1M_HEAP_LIMIT || fault != 3)
            return 0;
        fix->return_false = 1;
        return 1;
    }
    if (kind == SWOFTY_F1M_HEAP_FREE_FAST) {
        static const uint8_t CMP[] = {0x80, 0x7a, 0x03, 0xe3};
        if (n < sizeof CMP || memcmp(code, CMP, sizeof CMP))
            return 0;
        if (regs->reg[SWOFTY_F1M_RDX] != 0 || regs->reg[SWOFTY_F1M_RBX] >= SWOFTY_F1M_HEAP_LIMIT || fault != 3)
            return 0;
        fix->unwind = 1;
        return 1;
    }
    if (kind == SWOFTY_F1M_HEAP_FREE_SLOW) {
        static const uint8_t MOVZX[] = {0x0f, 0xb6, 0x43, 0x03};
        if (n < sizeof MOVZX || memcmp(code, MOVZX, sizeof MOVZX))
            return 0;
        if (regs->reg[SWOFTY_F1M_RBX] != 0 || regs->reg[SWOFTY_F1M_RSI] >= SWOFTY_F1M_HEAP_LIMIT || fault != 3)
            return 0;
        fix->unwind = 2;
        return 1;
    }
    return 0;
}
