#pragma once
// How UE4SS reads a vtable entry (ASMHelper's resolve_function_address_from_potential_jmp, RE-UE4SS 0196ef29): while
// the instruction at the address is a jump or a call, it goes where Zydis says that instruction's operand is. For
// `jmp [rip+x]` that is the slot holding the address, not the address in it, so the slot is read as code next.
#include <cstdint>

#include <Zydis.h>

// `fetch(address)` gives the bytes there, or null where there is no memory; the answer is the address the follower stops
// at, or the first one it could not read, with `*read` false.
template <class Fetch> uint64_t follow(uint64_t at, Fetch fetch, bool *read)
{
    ZydisDecoder decoder;
    ZydisDecoderInit(&decoder, ZYDIS_MACHINE_MODE_LONG_64, ZYDIS_STACK_WIDTH_64);
    for (int step = 0; step < 8; step++) {
        const uint8_t *bytes = fetch(at);
        *read = bytes != nullptr;
        if (!bytes)
            return at;
        ZydisDecodedInstruction instruction;
        ZydisDecodedOperand operands[ZYDIS_MAX_OPERAND_COUNT];
        if (!ZYAN_SUCCESS(ZydisDecoderDecodeFull(&decoder, bytes, 16, &instruction, operands)) ||
            (instruction.mnemonic != ZYDIS_MNEMONIC_JMP && instruction.mnemonic != ZYDIS_MNEMONIC_CALL))
            return at;
        ZyanU64 next = 0;
        if (!ZYAN_SUCCESS(ZydisCalcAbsoluteAddress(&instruction, &operands[0], at, &next)))
            break;
        at = next;
    }
    *read = false;
    return at;
}
