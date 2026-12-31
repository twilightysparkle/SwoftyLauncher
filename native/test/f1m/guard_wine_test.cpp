// track.guard on the Windows exception system (native/f1m/core/guard_veh.hpp, the code win.cpp runs): a load through a
// null base register at a guarded instruction is answered by the stand-in entry and runs on; the same fault at an
// instruction that is not guarded, or through a register that is not null, reaches the program's own handler.
#define WIN32_LEAN_AND_MEAN
#include <windows.h>

#include <cstdio>
#include <string>

#include "crash.hpp"
#include "guard_veh.hpp"
#include "guarded_call.hpp"

extern "C" {
uint32_t guarded_load(void);
uint32_t unguarded_load(void);
uint32_t bad_base_load(void);
void guarded_site(void);
uint32_t heap_pop_rax(uint64_t *list);
uint32_t heap_pop_rsi(uint64_t *list);
uint32_t heap_owner(uint64_t ptr);
uint32_t sql_load(uint64_t *holder);
uint32_t learn_load(uint64_t base);
uint32_t learn_grow(uint64_t entry);
uint32_t learn_bits(uint64_t entry);
uint32_t heap_free_fast(uint64_t a, uint64_t ptr);
uint32_t heap_free_slow(uint64_t a, uint64_t ptr);
void heap_free_fast_site(void);
void heap_free_slow_site(void);
void sql_site(void);
uint32_t shot_last(uint64_t array, uint64_t count);
uint64_t shot_tail(uint64_t array, uint64_t count);
void shot_last_site(void);
void shot_tail_site(void);
void heap_pop_rax_site(void);
void heap_pop_rsi_site(void);
void heap_owner_site(void);
}

__asm__(".text\n"
        ".globl guarded_load\n"
        ".seh_proc guarded_load\n"
        "guarded_load:\n"
        "  push %r13\n"
        "  .seh_pushreg %r13\n"
        "  .seh_endprologue\n"
        "  xor %r13d, %r13d\n"
        ".globl guarded_site\n"
        "guarded_site:\n"
        "  movzbl 0x110(%r13), %eax\n"
        "  pop %r13\n"
        "  ret\n"
        ".seh_endproc\n"
        ".globl unguarded_load\n"
        ".seh_proc unguarded_load\n"
        "unguarded_load:\n"
        "  push %r13\n"
        "  .seh_pushreg %r13\n"
        "  .seh_endprologue\n"
        "  xor %r13d, %r13d\n"
        "  movzbl 0x110(%r13), %eax\n"
        "  pop %r13\n"
        "  ret\n"
        ".seh_endproc\n"
        ".globl bad_base_load\n"
        ".seh_proc bad_base_load\n"
        "bad_base_load:\n"
        "  push %r13\n"
        "  .seh_pushreg %r13\n"
        "  .seh_endprologue\n"
        "  mov $8, %r13d\n"
        ".globl bad_base_site\n"
        "bad_base_site:\n"
        "  movzbl 0x110(%r13), %eax\n"
        "  pop %r13\n"
        "  ret\n"
        ".seh_endproc\n"
        ".globl heap_pop_rax\n"
        "heap_pop_rax:\n"
        "  mov %rcx, %rdx\n"
        "  mov (%rdx), %rax\n"
        "  test %rax, %rax\n"
        "  je 1f\n"
        "  decl 8(%rdx)\n"
        ".globl heap_pop_rax_site\n"
        "heap_pop_rax_site:\n"
        "  mov (%rax), %rcx\n"
        "  mov %rcx, (%rdx)\n"
        "  mov $1, %eax\n"
        "  ret\n"
        "1:\n"
        "  mov $2, %eax\n"
        "  ret\n"
        ".globl heap_pop_rsi\n"
        "heap_pop_rsi:\n"
        "  push %rsi\n"
        "  mov (%rcx), %rsi\n"
        "  test %rsi, %rsi\n"
        "  .byte 0x0f, 0x84\n"
        "  .long 2f - . - 4\n"
        "  decl 8(%rcx)\n"
        ".globl heap_pop_rsi_site\n"
        "heap_pop_rsi_site:\n"
        "  mov (%rsi), %rax\n"
        "  mov %rax, (%rcx)\n"
        "  pop %rsi\n"
        "  mov $1, %eax\n"
        "  ret\n"
        "2:\n"
        "  pop %rsi\n"
        "  mov $2, %eax\n"
        "  ret\n"
        ".globl heap_free_fast\n"
        "heap_free_fast:\n"
        "  mov %rbx, 8(%rsp)\n"
        "  push %rdi\n"
        "  sub $0x20, %rsp\n"
        "  mov %rdx, %rbx\n"
        "  mov %rcx, %rdi\n"
        "  mov %rbx, %rdx\n"
        "  and $-65536, %rdx\n"
        "  mov $7, %eax\n"
        ".globl heap_free_fast_site\n"
        "heap_free_fast_site:\n"
        "  cmpb $0xe3, 3(%rdx)\n"
        "  mov $1, %eax\n"
        "  add $0x20, %rsp\n"
        "  pop %rdi\n"
        "  mov 8(%rsp), %rbx\n"
        "  ret\n"
        ".globl heap_free_slow\n"
        "heap_free_slow:\n"
        "  mov %rsp, %r11\n"
        "  mov %rdx, 0x10(%r11)\n"
        "  push %rbx\n"
        "  push %rbp\n"
        "  push %rsi\n"
        "  push %rdi\n"
        "  push %r12\n"
        "  push %r14\n"
        "  push %r15\n"
        "  sub $0x60, %rsp\n"
        "  mov %rdx, %rsi\n"
        "  mov %rdx, %rbx\n"
        "  and $-65536, %rbx\n"
        "  mov $0x1111, %ebp\n"
        "  mov $7, %eax\n"
        ".globl heap_free_slow_site\n"
        "heap_free_slow_site:\n"
        "  movzbl 3(%rbx), %eax\n"
        "  mov $1, %eax\n"
        "  add $0x60, %rsp\n"
        "  pop %r15\n"
        "  pop %r14\n"
        "  pop %r12\n"
        "  pop %rdi\n"
        "  pop %rsi\n"
        "  pop %rbp\n"
        "  pop %rbx\n"
        "  ret\n"
        ".globl learn_load\n"
        ".seh_proc learn_load\n"
        "learn_load:\n"
        "  push %rdi\n"
        "  .seh_pushreg %rdi\n"
        "  .seh_endprologue\n"
        "  mov %rcx, %rdi\n"
        "  movzbl -1(%rdi), %eax\n"
        "  pop %rdi\n"
        "  ret\n"
        ".seh_endproc\n"
        ".globl learn_grow\n"
        "learn_grow:\n"
        "  movslq 0x30(%rcx), %rax\n"
        "  lea 1(%rax), %edx\n"
        "  mov %edx, 0x30(%rcx)\n"
        "  movl $0x23f8aa40, 0x28(%rcx)\n"
        "  ret\n"
        ".globl learn_bits\n"
        "learn_bits:\n"
        "  push %rsi\n"
        "  mov %rcx, %rsi\n"
        "  mov 0x28(%rsi), %eax\n"
        "  pop %rsi\n"
        "  ret\n"
        ".globl shot_last\n"
        "shot_last:\n"
        "  push %rbx\n"
        "  push %r12\n"
        "  push %r14\n"
        "  mov %rcx, %rbx\n"
        "  mov %rdx, %r14\n"
        "  xor %r12d, %r12d\n"
        "  xor %eax, %eax\n"
        ".globl shot_last_site\n"
        "shot_last_site:\n"
        "  cmpb %r12b, -0x45(%r14,%rbx)\n"
        "  sete %al\n"
        "  pop %r14\n"
        "  pop %r12\n"
        "  pop %rbx\n"
        "  ret\n"
        ".globl shot_tail\n"
        "shot_tail:\n"
        "  sub $24, %rsp\n"
        "  movups %xmm6, (%rsp)\n"
        "  mov %rdx, %rax\n"
        ".globl shot_tail_site\n"
        "shot_tail_site:\n"
        "  movsd -0x48(%rcx,%rax), %xmm6\n"
        "  movq %xmm6, %rax\n"
        "  movups (%rsp), %xmm6\n"
        "  add $24, %rsp\n"
        "  ret\n"
        ".globl sql_load\n"
        "sql_load:\n"
        "  push %rdi\n"
        "  mov %rcx, %rdi\n"
        ".globl sql_site\n"
        "sql_site:\n"
        "  mov (%rdi), %rcx\n"
        "  pop %rdi\n"
        "  test %rcx, %rcx\n"
        "  mov $1, %eax\n"
        "  je 3f\n"
        "  mov $2, %eax\n"
        "3:\n"
        "  ret\n"
        ".globl heap_owner\n"
        "heap_owner:\n"
        "  mov %rcx, %rdx\n"
        "  mov %rdx, %rax\n"
        "  and $-65536, %rax\n"
        ".globl heap_owner_site\n"
        "heap_owner_site:\n"
        "  cmpb $0xe3, 3(%rax)\n"
        "  mov $1, %eax\n"
        "  ret\n");

extern "C" void bad_base_site(void);

static std::string swallowed_lines;
static int swallowed_count = 0;
static volatile uintptr_t unmapped_address = 0x10000000000ull;

__attribute__((noinline)) static uint64_t read_unmapped() { return *reinterpret_cast<volatile uint64_t *>(unmapped_address); }

__attribute__((noinline)) static uint64_t answer_seven() { return 7; }

static void keep_line(const char *line)
{
    swallowed_lines += line;
    swallowed_count++;
}

static int fails = 0;
static int caught_count = 0;
static uintptr_t caught_at = 0;

static void check(bool ok, const char *what)
{
    std::printf("%s: %s\n", ok ? "ok  " : "FAIL", what);
    if (!ok)
        fails++;
}

static int answered = 0;

// Faults writing to 0x2000, which no guard answers, with the two given values in r10 and r11, as a damaged pointer would leave them.
extern "C" void fault_holding(uint64_t r10, uint64_t r11);
__asm__(".text\n"
        ".globl fault_holding\n"
        "fault_holding:\n"
        "  mov %rcx, %r10\n"
        "  mov %rdx, %r11\n"
        "  mov $0x2000, %eax\n"
        "  mov %eax, (%rax)\n"
        "  ret\n");

static DWORD faults_holding(uint64_t r10, uint64_t r11)
{
    DWORD code = 0;
    __try {
        fault_holding(r10, r11);
    } __except (code = GetExceptionCode(), EXCEPTION_EXECUTE_HANDLER) {
    }
    return code;
}

static std::string file_text(const std::wstring &path)
{
    HANDLE h = CreateFileW(path.c_str(), GENERIC_READ, FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE, nullptr,
                           OPEN_EXISTING, FILE_ATTRIBUTE_NORMAL, nullptr);
    std::string out;
    if (h == INVALID_HANDLE_VALUE)
        return out;
    char buf[4096];
    DWORD got = 0;
    while (ReadFile(h, buf, sizeof buf, &got, nullptr) && got)
        out.append(buf, got);
    CloseHandle(h);
    return out;
}

static uint64_t flag_bytes(const std::wstring &path)
{
    HANDLE h =
        CreateFileW(path.c_str(), FILE_READ_ATTRIBUTES | FILE_READ_DATA, FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
                    nullptr, OPEN_EXISTING, FILE_ATTRIBUTE_NORMAL, nullptr);
    if (h == INVALID_HANDLE_VALUE)
        return ~0ull;
    LARGE_INTEGER size = {};
    GetFileSizeEx(h, &size);
    CloseHandle(h);
    return static_cast<uint64_t>(size.QuadPart);
}

static DWORD faults_at(uint64_t base, uint32_t *out)
{
    DWORD code = 0;
    __try {
        *out = learn_load(base);
    } __except (code = GetExceptionCode(), EXCEPTION_EXECUTE_HANDLER) {
    }
    return code;
}

static DWORD faults(uint32_t (*fn)(void), uint32_t *out)
{
    DWORD code = 0;
    __try {
        *out = fn();
    } __except (code = GetExceptionCode(), EXCEPTION_EXECUTE_HANDLER) {
    }
    return code;
}

// A copy that faults on either side answers false every time and the process goes on. With the toolchain's memcpy under
// the __try, which has no unwind data, the fault was raised again without end; a copy inlined into it was not caught.
static void failed_copies()
{
    auto *pages = static_cast<uint8_t *>(VirtualAlloc(nullptr, 0x2000, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE));
    DWORD old = 0;
    VirtualProtect(pages + 0x1000, 0x1000, PAGE_NOACCESS, &old);
    uint8_t out[64] = {};
    volatile size_t n = sizeof out;
    int failed = 0;
    for (int i = 0; i < 100; i++) {
        failed += !f1m::guard::copy(out, pages + 0x1000, n);
        failed += !f1m::guard::copy(out, pages + 0x1000 - 8, n);
        failed += !f1m::guard::copy(pages + 0x1000 - 8, out, n);
        failed += !f1m::guard::copy(out, pages + 0x1000, 4);
        failed += !f1m::guard::copy(out, reinterpret_cast<const void *>(0x8000000000000000ull), n);
    }
    check(failed == 500, "a copy that faults answers false, whichever side and size, however often");
    pages[0] = 7;
    check(f1m::guard::copy(out, pages, n) && out[0] == 7, "and a good one copies");
    // The widths that are one move each: a fault on either side, whole or across the page's end, and a good copy of
    // exactly that many bytes, aligned and not.
    for (size_t width : {size_t(1), size_t(2), size_t(4), size_t(8)}) {
        volatile size_t w = width;
        bool faulted = !f1m::guard::copy(out, pages + 0x1000, w) && !f1m::guard::copy(pages + 0x1000, out, w);
        if (width > 1)
            faulted = faulted && !f1m::guard::copy(out, pages + 0x1000 - 1, w) && !f1m::guard::copy(pages + 0x1000 - 1, out, w);
        bool good = true;
        for (size_t at : {size_t(64), size_t(129)}) {
            for (size_t i = 0; i < 10; i++)
                pages[at + i] = static_cast<uint8_t>(0x40 + i);
            std::memset(out, 0, sizeof out);
            good = good && f1m::guard::copy(out, pages + at, w) && !std::memcmp(out, pages + at, width) && !out[width];
            std::memset(pages + at + 256, 0, 10);
            good = good && f1m::guard::copy(pages + at + 256, out, w) && !std::memcmp(pages + at + 256, pages + at, width) &&
                   !pages[at + 256 + width];
        }
        char what[64];
        std::snprintf(what, sizeof what, "a copy of %zu byte(s) faults to false and copies exactly that", width);
        check(faulted && good, what);
    }
    VirtualFree(pages, 0, MEM_RELEASE);
}

int main()
{
    failed_copies();
    auto &st = f1m::guard::state();
    st.standin[0x110] = 0x5a;
    uint32_t got = 0;
    check(faults(guarded_load, &got) == EXCEPTION_ACCESS_VIOLATION,
          "before the guard is in, the null load is the game's own crash");
    auto why = f1m::guard::add_site(reinterpret_cast<uintptr_t>(&guarded_site), [](uintptr_t at) {
        caught_count++;
        caught_at = at;
    });
    check(why.empty(), "a site goes in");
    got = 0;
    check(faults(guarded_load, &got) == 0 && got == 0x5a,
          "a null base at the guarded instruction reads the stand-in entry and runs on");
    check(caught_count == 1 && caught_at == reinterpret_cast<uintptr_t>(&guarded_site),
          "the catch is reported with the site's address");
    got = 0;
    check(faults(guarded_load, &got) == 0 && got == 0x5a && caught_count == 2, "it answers every time");
    check(faults(unguarded_load, &got) == EXCEPTION_ACCESS_VIOLATION, "the same fault at another instruction is not answered");
    check(faults(bad_base_load, &got) == EXCEPTION_ACCESS_VIOLATION, "a base register that is not null is not answered");
    check(caught_count == 2, "only the guarded fault was counted");
    check(!f1m::guard::add_site(0, nullptr).empty(), "no site at address 0");
    int heap_caught = 0;
    static int *counter;
    counter = &heap_caught;
    auto on_heap = [](uintptr_t, int) { ++*counter; };
    check(f1m::guard::add_heap_site(reinterpret_cast<uintptr_t>(&heap_pop_rax_site), SWOFTY_F1M_HEAP_POP_RAX, on_heap).empty() &&
              f1m::guard::add_heap_site(reinterpret_cast<uintptr_t>(&heap_pop_rsi_site), SWOFTY_F1M_HEAP_POP_RSI, on_heap)
                  .empty() &&
              f1m::guard::add_heap_site(reinterpret_cast<uintptr_t>(&heap_owner_site), SWOFTY_F1M_HEAP_OWNER, on_heap).empty(),
          "the three allocator sites go in");
    alignas(16) static uint64_t list[4];
    uint64_t block[2] = {0, 0};
    list[0] = reinterpret_cast<uint64_t>(block);
    list[1] = 5;
    check(heap_pop_rax(list) == 1 && list[0] == 0 && list[1] == 4, "a good head is popped as the game does");
    list[0] = 0x66;
    list[1] = 5;
    check(heap_pop_rax(list) == 2 && list[0] == 0 && heap_caught == 1, "a head of 0x66 empties the list and takes the slow path");
    list[0] = reinterpret_cast<uint64_t>(block);
    list[1] = 5;
    check(heap_pop_rsi(list) == 1, "the second pop works on a good head");
    list[0] = 0x3;
    check(heap_pop_rsi(list) == 2 && list[0] == 0 && heap_caught == 2, "the second pop takes the slow path on a head of 3");
    check(heap_owner(0x66) == 0 && heap_caught == 3, "an owner query on 0x66 answers not owned and returns");
    check(f1m::guard::add_heap_site(reinterpret_cast<uintptr_t>(&heap_free_fast_site), SWOFTY_F1M_HEAP_FREE_FAST, on_heap)
                  .empty() &&
              f1m::guard::add_heap_site(reinterpret_cast<uintptr_t>(&heap_free_slow_site), SWOFTY_F1M_HEAP_FREE_SLOW, on_heap)
                  .empty(),
          "the two free sites go in");
    int before_free = heap_caught;
    check(heap_free_fast(1, 0x66) == 7 && heap_caught == before_free + 1, "a fast free of 0x66 returns to the caller as a no-op");
    check(heap_free_slow(1, 0x66) == 7 && heap_caught == before_free + 2, "a slow free of 0x66 unwinds its frame and returns");
    list[0] = 0x66;
    list[1] = 9;
    check(heap_pop_rax(list) == 2 && list[1] == 0, "a damaged list's count is reset with its head");
    int learned = 0;
    static int *lc;
    f1m::guard::on_answered([] { ++answered; });
    lc = &learned;
    f1m::guard::state().standin[0x28] = 0x5c;
    check(faults_at(0x29, &got) == EXCEPTION_ACCESS_VIOLATION, "before learning is on, a null+0x29 read is the game's own crash");
    {
        auto base = reinterpret_cast<uintptr_t>(GetModuleHandleW(nullptr));
        auto *nt =
            reinterpret_cast<const IMAGE_NT_HEADERS64 *>(base + reinterpret_cast<const IMAGE_DOS_HEADER *>(base)->e_lfanew);
        f1m::guard::learn(base, nt->OptionalHeader.SizeOfImage, [](uintptr_t) { ++*lc; });
    }
    got = 0xff;
    check(faults_at(0x29, &got) == 0 && got == 0 && learned == 1,
          "with learning on, a near-null read by the program's own code reads an empty entry of its own and is reported "
          "once");
    got = 0xff;
    check(faults_at(0x29, &got) == 0 && got == 0 && learned == 1, "the same instruction is not reported again");
    check(answered >= 2, "every fault the handler answers tells the crash context to take its flag byte back");
    check(!f1m::guard::is_site(0, 0x29) && !f1m::guard::is_site(reinterpret_cast<uintptr_t>(&guarded_site), 0x1000) &&
              f1m::guard::is_site(reinterpret_cast<uintptr_t>(&guarded_site), 0x110),
          "a guarded site is one in the first page, and no other address is");
    check(faults_at(0x7ff600000000ull, &got) == EXCEPTION_ACCESS_VIOLATION, "a real address is the game's own crash");
    check(learn_grow(0) == 0 && learned == 2,
          "an Add to the array of an entry the game did not find (the pit stop loader, +11a1cf88) grows an entry of its own");
    check(learn_grow(0) == 1 && learned == 2, "that instruction keeps its entry and what it wrote to it");
    check(learn_bits(0) == 0 && learned == 3,
          "another instruction's missing entry (the part design effects map, +1f0b30b) is still empty, so its map has no "
          "bits to walk");
    check(f1m::guard::state().standin[0x28] == 0x5c && f1m::guard::state().standin[0x30] == 0,
          "the circuit info stand-in is not written through either");
    int sql_caught = 0;
    static int *sc;
    sc = &sql_caught;
    check(f1m::guard::add_site(reinterpret_cast<uintptr_t>(&sql_site), [](uintptr_t) { ++*sc; }).empty(),
          "the statement load goes in beside the circuit info one");
    uint64_t statement = 0x1234;
    uint64_t holder = reinterpret_cast<uint64_t>(&statement);
    check(sql_load(&holder) == 2 && sql_caught == 0, "a holder with a statement is read as the game does");
    check(sql_load(nullptr) == 1 && sql_caught == 1, "a null holder reads the stand-in: no statement, and the catch is reported");
    got = 0;
    check(faults(guarded_load, &got) == 0 && got == 0x5a && sql_caught == 1 && caught_count == 3,
          "each site reports to its own callback");
    int shot_caught = 0;
    static int *shc;
    shc = &shot_caught;
    auto on_shot = [](uintptr_t) { ++*shc; };
    check(f1m::guard::add_site(reinterpret_cast<uintptr_t>(&shot_last_site), on_shot).empty() &&
              f1m::guard::add_site(reinterpret_cast<uintptr_t>(&shot_tail_site), on_shot).empty(),
          "the shot list reads go in");
    static uint8_t shots[0x78 * 2];
    shots[0x78 + 0x33] = 1;
    check(shot_last(reinterpret_cast<uint64_t>(shots), sizeof shots) == 0 && shot_caught == 0,
          "a list with shots is read as the game does");
    check(shot_last(0, 0) == 1 && shot_caught == 1, "an empty list's last shot reads as zero");
    check(shot_tail(0, 0) == 0 && shot_caught == 2, "and so does its teardown read");
    DWORD code = 0;
    __try {
        shot_last(0, 0x78);
    } __except (code = GetExceptionCode(), EXCEPTION_EXECUTE_HANDLER) {
    }
    check(code == EXCEPTION_ACCESS_VIOLATION && shot_caught == 2, "a count with no array is the game's own fault");
    wchar_t tmp[MAX_PATH];
    GetTempPathW(MAX_PATH, tmp);
    std::wstring dir = std::wstring(tmp) + L"swofty-guard-wine-" + std::to_wstring(GetCurrentProcessId());
    CreateDirectoryW(dir.c_str(), nullptr);
    std::wstring flag = dir + L"\\looks-fault.flag";
    check(f1m::crash::install((dir + L"\\crash-context.log").c_str(), nullptr), "the crash context installs ahead of the guard");
    f1m::guard::on_answered([] { f1m::crash::retract_fault_flag(); });
    f1m::crash::arm_fault_flag(flag.c_str());
    check(flag_bytes(flag) == 0, "the fault flag starts empty");
    got = 0xff;
    check(faults_at(0x29, &got) == 0 && got == 0 && flag_bytes(flag) == 0,
          "a fault the guard answers leaves the fault flag empty");
    check(faults_at(0x2000ull, &got) == EXCEPTION_ACCESS_VIOLATION && flag_bytes(flag) == 1,
          "a fault nothing answers writes the fault flag");
    f1m::crash::arm_fault_flag(flag.c_str());
    f1m::crash::set_blame_exempt([](uint64_t, uint64_t target) { return target >= 0x1000; });
    check(faults_at(0x2000ull, &got) == EXCEPTION_ACCESS_VIOLATION && flag_bytes(flag) == 0,
          "a fault the blame filter exempts is left off the fault flag");
    f1m::crash::set_blame_exempt([](uint64_t, uint64_t) { return false; });
    check(faults_at(0x2000ull, &got) == EXCEPTION_ACCESS_VIOLATION && flag_bytes(flag) == 1,
          "and one it does not exempt is written");
    f1m::crash::disarm_fault_flag(flag.c_str());
    {
        f1m::crash::reset();
        auto *pages = static_cast<uint8_t *>(VirtualAlloc(nullptr, 0x2000, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE));
        DWORD old = 0;
        VirtualProtect(pages + 0x1000, 0x1000, PAGE_NOACCESS, &old);
        const std::wstring log = dir + L"\\crash-context.log";
        const size_t before = file_text(log).size();
        check(faults_holding(0x10000000000ull, reinterpret_cast<uint64_t>(pages + 0x1000 - 8)) == EXCEPTION_ACCESS_VIOLATION,
              "a fault with an unmapped pointer in a register reaches the game's own handler");
        const std::string first = file_text(log).substr(before);
        check(first.find("r10=0x10000000000") != std::string::npos && first.find("[r10]") == std::string::npos,
              "its record is written, with nothing peeked through the unmapped pointer");
        check(first.find("[r11] 0000000000000000\n") != std::string::npos, "a pointer at a page's end is peeked up to it");
        check(faults_at(0x3000ull, &got) == EXCEPTION_ACCESS_VIOLATION && file_text(log).size() > before + first.size(),
              "and the next fault is recorded too");
        VirtualFree(pages, 0, MEM_RELEASE);
    }
    {
        f1m::crash::reset();
        uint64_t ret = 1;
        auto call = [&](uint64_t (*fn)()) {
            return f1m::seh::call(reinterpret_cast<uintptr_t>(fn), [&] { ret = fn(); }, keep_line);
        };
        check(call(answer_seven) && ret == 7 && swallowed_count == 0, "a call that returns gives its value and no line");
        check(!call(read_unmapped) && ret == 7 && swallowed_count == 1, "a call that faults answers false, with one line");
        check(swallowed_lines.find("EXCEPTION_ACCESS_VIOLATION (0xc0000005) at guard_wine_test.exe+0x") != std::string::npos &&
                  swallowed_lines.find(" in the core, calling guard_wine_test.exe+0x") != std::string::npos,
              "the line names the module and offset, the step and the function called");
        check(!call(read_unmapped) && swallowed_count == 1, "the same fault again gives no line");
        f1m::crash::reset();
        swallowed_count = 0;
        {
            f1m::crash::Step unreadable(reinterpret_cast<const char *>(unmapped_address));
            auto &faulted = f1m::crash::context().guarded_faults;
            const uint64_t before = faulted.load();
            check(!call(read_unmapped) && ret == 7 && swallowed_count == 0 && faulted.load() == before + 2,
                  "a fault in the report's lookup or format gives no line, the result the same");
            check(!call(read_unmapped) && swallowed_count == 0 && faulted.load() == before + 3,
                  "and the report is not tried again");
        }
        check(!f1m::crash::guarded(GetCurrentThreadId()), "the thread is not left guarded");
    }
    std::printf("f1m track guard (wine): %s\n", fails ? "FAILED" : "all passed");
    return fails ? 1 : 0;
}
