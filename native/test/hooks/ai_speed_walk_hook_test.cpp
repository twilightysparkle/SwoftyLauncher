#include "core/guards/ai/ai_speed_walk_logic.hpp"

#include <safetyhook.hpp>

#include <cstdint>
#include <cstdio>

namespace sw = runtime::ai_speed_walk;

extern "C" {
extern const uint8_t speed_walk_start[];
extern const uint8_t speed_walk_test[];
uint64_t call_speed_walk(float start, float target, float gain, uint64_t limit, float *speed);
}

// The control flow of the game's walk (F1_25.exe+0x617584 to +0x6177b1): xmm10 is the walked speed, xmm11 the one to
// reach, and each segment adds `gain`. `limit` stops the test when nothing else does.
asm(R"(
.intel_syntax noprefix
.text
.p2align 4
.globl call_speed_walk
call_speed_walk:
    push r12
    push rsi
    sub rsp, 24
    vmovaps xmm9, xmm0
    vmovaps xmm12, xmm1
    vmovaps xmm13, xmm2
    mov r8, rdi
    xor eax, eax
    xor esi, esi
    vxorps xmm15, xmm15, xmm15
.globl speed_walk_start
speed_walk_start:
    vmovaps xmm10, xmm9
    mov qword ptr [rsp+8], rdi
    jmp speed_walk_segment
speed_walk_next:
    mov esi, r12d
    movsxd rdx, esi
    mov rdi, qword ptr [rsp+8]
.globl speed_walk_test
speed_walk_test:
    vucomiss xmm11, xmm10
    jbe speed_walk_end
speed_walk_segment:
    mov r12d, esi
    inc rax
    cmp rax, r8
    jae speed_walk_end
    vaddss xmm0, xmm10, xmm13
    vmovaps xmm11, xmm12
    vucomiss xmm11, xmm0
    jbe speed_walk_reached
    vmovaps xmm10, xmm0
    jmp speed_walk_next
speed_walk_reached:
    vmovaps xmm10, xmm11
    jmp speed_walk_next
speed_walk_end:
    add rsp, 24
    pop rsi
    vmovss dword ptr [rsi], xmm10
    pop r12
    ret
.att_syntax
)");

namespace {

int failed = 0;
thread_local sw::Walk current;

void expect(bool ok, const char *what)
{
    std::printf("%s: %s\n", ok ? "ok  " : "FAIL", what);
    failed += !ok;
}

void on_start(safetyhook::Context &) { current = {}; }

void on_test(safetyhook::Context &c)
{
    if (sw::give_up(current, c.xmm10.f32[0], c.xmm11.f32[0]))
        c.xmm10.f32[0] = c.xmm11.f32[0];
}

}

int main()
{
    constexpr uint64_t LIMIT = 100000;
    float speed = 0;
    expect(call_speed_walk(2, 89.4f, 0, LIMIT, &speed) == LIMIT, "without the hooks a walk with no gain never ends");
    uint64_t plain = call_speed_walk(1, 80, 2, LIMIT, &speed);
    expect(plain == 40 && speed == 80, "without the hooks a car that gains 2 m/s a segment reaches 80 in 40");

    auto start = safetyhook::create_mid(const_cast<uint8_t *>(speed_walk_start), on_start);
    auto test = safetyhook::create_mid(const_cast<uint8_t *>(speed_walk_test), on_test);
    expect(start && test, "both hooks install on the walk");

    expect(call_speed_walk(2, 89.4f, 0, LIMIT, &speed) == sw::STALLED_SEGMENTS + 1 && speed == 89.4f,
           "with them it ends after 64 segments with no gain, at the speed it had to reach");
    bool same = true;
    for (int i = 0; i < 50; i++)
        same &= call_speed_walk(1, 80, 2, LIMIT, &speed) == plain && speed == 80;
    expect(same, "walks that get there are unchanged, each counted from its own start");

    return failed ? 1 : 0;
}
