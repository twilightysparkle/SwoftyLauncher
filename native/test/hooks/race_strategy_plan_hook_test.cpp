#include "core/guards/session/race_strategy_plan_logic.hpp"

#include <safetyhook.hpp>

#include <cstdint>
#include <cstdio>
#include <cstring>

namespace rsp = runtime::race_strategy_plan;

extern "C" {
extern const uint8_t plan_fn_loaded[];
extern const uint8_t plan_fn_age[];
extern const uint8_t plan_fn_wear[];
void call_plan_fn(void *strategy, uint64_t *seen);
}

asm(R"(
.intel_syntax noprefix
.text
.p2align 4
plan_fn:
    push r15
    push r14
    push r13
    push r12
    push rsi
    push rdi
    push rbp
    push rbx
    sub rsp, 0x28
    mov rsi, rcx
    mov r13, qword ptr [rsi+0x128]
.globl plan_fn_loaded
plan_fn_loaded:
    lea rdi, [rsi+0xc8]
    mov rax, qword ptr [rsi+0xd0]
    mov rbx, 1
    mov rbp, 2
    mov r12, 3
    mov r14, 4
    mov r15, 5
.globl plan_fn_age
plan_fn_age:
    mov dword ptr [rax+0x14], 0
.globl plan_fn_wear
plan_fn_wear:
    vmovss dword ptr [rax+0x30], xmm0
    add rsp, 0x28
    pop rbx
    pop rbp
    pop rdi
    pop rsi
    pop r12
    pop r13
    pop r14
    pop r15
    ret

.p2align 4
.globl call_plan_fn
call_plan_fn:
    push rbx
    push rbp
    push r12
    push r13
    push r14
    push r15
    push rsi
    mov rcx, rdi
    mov qword ptr [rip+seen_at], rsi
    mov qword ptr [rip+stack_at], rsp
    mov rbx, 0x1111
    mov rbp, 0x2222
    mov rdi, 0x3333
    mov rsi, 0x4444
    mov r12, 0x5555
    mov r13, 0x6666
    mov r14, 0x7777
    mov r15, 0x8888
    sub rsp, 8
    call plan_fn
    add rsp, 8
    mov rax, qword ptr [rip+seen_at]
    mov qword ptr [rax], rbx
    mov qword ptr [rax+8], rbp
    mov qword ptr [rax+16], rdi
    mov qword ptr [rax+24], rsi
    mov qword ptr [rax+32], r12
    mov qword ptr [rax+40], r13
    mov qword ptr [rax+48], r14
    mov qword ptr [rax+56], r15
    mov rcx, rsp
    sub rcx, qword ptr [rip+stack_at]
    mov qword ptr [rax+64], rcx
    pop rsi
    pop r15
    pop r14
    pop r13
    pop r12
    pop rbp
    pop rbx
    ret
.data
seen_at:
    .quad 0
stack_at:
    .quad 0
.text
.att_syntax
)");

namespace {

int failed = 0;

#define CHECK(c, what)                                                                                                           \
    do {                                                                                                                         \
        bool ok = (c);                                                                                                           \
        std::printf("%s: %s\n", ok ? "ok  " : "FAIL", what);                                                                     \
        failed += !ok;                                                                                                           \
    } while (0)

alignas(16) uint64_t empty_plan[4] = {};
int unwinds = 0, stores_skipped = 0;
rsp::Action last = rsp::Action::none;

bool mem_read(uint64_t address, void *out, size_t n, void *)
{
    if (address < 0x10000)
        return false;
    std::memcpy(out, reinterpret_cast<const void *>(address), n);
    return true;
}

bool mem_write(uint64_t address, const void *in, size_t n, void *)
{
    std::memcpy(reinterpret_cast<void *>(address), in, n);
    return true;
}

void on_loaded(safetyhook::Context &c)
{
    rsp::Regs r = rsp::regs_of(c);
    rsp::Outcome o = rsp::on_plan_loaded(r, empty_plan, mem_read, mem_write, nullptr);
    if (o.action == rsp::Action::none)
        return;
    rsp::store_regs(c, r);
    last = o.action;
    unwinds += o.action == rsp::Action::unwound;
}

template <const uint8_t *Site, uint64_t Length> void on_store(safetyhook::Context &c)
{
    rsp::Regs r = rsp::regs_of(c);
    if (rsp::on_stint_store(r, reinterpret_cast<uint64_t>(Site), Length)) {
        c.rip = r.rip;
        stores_skipped++;
    }
}

bool preserved(const uint64_t *seen)
{
    const uint64_t want[8] = {0x1111, 0x2222, 0x3333, 0x4444, 0x5555, 0x6666, 0x7777, 0x8888};
    return std::memcmp(seen, want, sizeof want) == 0 && seen[8] == 0;
}

}

int main()
{
    auto loaded = safetyhook::create_mid(const_cast<uint8_t *>(plan_fn_loaded), on_loaded);
    auto age = safetyhook::create_mid(const_cast<uint8_t *>(plan_fn_age), on_store<plan_fn_age, rsp::STINT_AGE_STORE_LEN>);
    auto wear = safetyhook::create_mid(const_cast<uint8_t *>(plan_fn_wear), on_store<plan_fn_wear, rsp::STINT_WEAR_STORE_LEN>);
    CHECK(loaded && age && wear, "the three hooks install on the function");

    static uint64_t strategy[0x200 / 8], view[0x100 / 8], system[0x40 / 8], table[20], entry[4], component[2], plan[4];
    auto at = [](void *p) { return reinterpret_cast<uint64_t>(p); };
    strategy[rsp::SESSION_VIEW / 8] = at(view);
    view[rsp::VEHICLE_SYSTEM / 8] = at(system);
    system[rsp::VEHICLE_TABLE / 8] = at(table);
    system[rsp::VEHICLE_TABLE_END / 8] = at(table + 20);
    table[3] = at(entry);
    entry[rsp::VEHICLE_COMPONENT / 8] = at(component);
    strategy[rsp::PLAN_TABLE / 8] = at(plan);
    auto *car = reinterpret_cast<uint8_t *>(strategy) + rsp::CAR_INDEX;

    uint64_t seen[9] = {};
    *car = 20;
    call_plan_fn(strategy, seen);
    CHECK(unwinds == 1 && preserved(seen), "a car past the vehicle table returns to the caller with its registers and stack");

    *car = 3;
    std::memset(seen, 0, sizeof seen);
    call_plan_fn(strategy, seen);
    CHECK(last == rsp::Action::left_empty && stores_skipped == 2 && preserved(seen),
          "a car with no plan runs past both null stores and returns");

    return failed ? 1 : 0;
}
