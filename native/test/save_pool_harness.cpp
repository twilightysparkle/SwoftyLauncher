// The save temp pool guard on the game's own code, under Wine (run_save_pool_test.sh). The harness maps one F1_25.exe image
// (a PE file, or a flat dump whose file offset is the RVA) at its image base and hooks the guard's four places with
// safetyhook. The heap is the harness's object with the game's function for its largest free block; what Windows has left and
// commits is the harness's too, so that a PC short of memory can be had at will. On it run the game's own stretches that ask
// the heap, take the block and build the pool: the save step, both load paths, a career slot packed and unpacked, the two for
// career data, events and mail. A pool that made is then used through the game's allocator.
//
//   save_pool_harness.exe <label> <image> <pe|flat> <patterns.tsv>

#include "core/guards/engine/save_pool_fit.hpp"

#include <windows.h>

#include <algorithm>
#include <atomic>
#include <cstdint>
#include <cstdio>
#include <cstring>
#include <functional>
#include <map>
#include <string>
#include <thread>
#include <vector>

#include <safetyhook.hpp>

namespace sp = runtime::save_pool;

namespace {

constexpr uintptr_t IMAGE_BASE = 0x140000000;
constexpr uint64_t FULL = 512 * sp::kMiB - sp::kHeader;
constexpr size_t POOL_VT_ERROR = 0x118 / 8, POOL_VT_SLOTS = 40;
constexpr size_t POOL_START = 0x98, POOL_PARENT = 0xc0;
constexpr size_t OBJECT_FATAL = 0x512;

int fails = 0;
const char *label = "", *part = "";

void expect(bool ok, const std::string &what)
{
    std::printf("%s: %s: %s: %s\n", ok ? "ok  " : "FAIL", label, part, what.c_str());
    std::fflush(stdout);
    fails += !ok;
}

template <class T> T get(uint64_t at)
{
    T v;
    std::memcpy(&v, reinterpret_cast<const void *>(at), sizeof v);
    return v;
}

template <class T> void put(uint64_t at, T v) { std::memcpy(reinterpret_cast<void *>(at), &v, sizeof v); }

std::vector<int> parse(const std::string &text)
{
    std::vector<int> out;
    for (size_t i = 0; i < text.size();) {
        size_t end = std::min(text.find(' ', i), text.size());
        out.push_back(text[i] == '?' ? -1 : int(std::strtoul(text.substr(i, end - i).c_str(), nullptr, 16)));
        i = end + 1;
    }
    return out;
}

std::vector<uintptr_t> scan(uintptr_t from, uintptr_t to, const std::vector<int> &p)
{
    std::vector<uintptr_t> hits;
    for (auto *a = reinterpret_cast<const uint8_t *>(from); reinterpret_cast<uintptr_t>(a) + p.size() <= to; a++) {
        size_t k = 0;
        while (k < p.size() && (p[k] < 0 || a[k] == p[k]))
            k++;
        if (k == p.size())
            hits.push_back(reinterpret_cast<uintptr_t>(a));
    }
    return hits;
}

// The first match in a function; the harness stops without it.
uintptr_t in(uintptr_t from, size_t size, const char *pattern, const char *what)
{
    auto hits = scan(from, from + size, parse(pattern));
    if (hits.empty()) {
        expect(false, std::string("found in the game's code: ") + what);
        std::exit(1);
    }
    return hits[0];
}

uintptr_t target(uintptr_t rel32_at) { return rel32_at + 4 + get<int32_t>(rel32_at); }

bool map_image(const char *path, bool flat)
{
    FILE *f = std::fopen(path, "rb");
    if (!f)
        return false;
    _fseeki64(f, 0, SEEK_END);
    size_t file = size_t(_ftelli64(f));
    _fseeki64(f, 0, SEEK_SET);
    uint8_t head[0x1000];
    if (file < sizeof head || std::fread(head, 1, sizeof head, f) != sizeof head)
        return false;
    auto *nt = reinterpret_cast<const IMAGE_NT_HEADERS64 *>(head + reinterpret_cast<IMAGE_DOS_HEADER *>(head)->e_lfanew);
    size_t size = flat ? file : nt->OptionalHeader.SizeOfImage;
    auto *base = static_cast<uint8_t *>(
        VirtualAlloc(reinterpret_cast<void *>(IMAGE_BASE), size, MEM_RESERVE | MEM_COMMIT, PAGE_EXECUTE_READWRITE));
    if (base != reinterpret_cast<uint8_t *>(IMAGE_BASE))
        return false;
    bool ok = true;
    if (flat) {
        _fseeki64(f, 0, SEEK_SET);
        ok = std::fread(base, 1, file, f) == file;
    } else {
        std::memcpy(base, head, sizeof head);
        auto *s = IMAGE_FIRST_SECTION(nt);
        for (unsigned i = 0; ok && i < nt->FileHeader.NumberOfSections; i++) {
            size_t n = std::min<size_t>(s[i].SizeOfRawData, s[i].Misc.VirtualSize ? s[i].Misc.VirtualSize : s[i].SizeOfRawData);
            _fseeki64(f, s[i].PointerToRawData, SEEK_SET);
            ok = std::fread(base + s[i].VirtualAddress, 1, n, f) == n;
        }
    }
    std::fclose(f);
    return ok;
}

// The PC the game runs on, one per thread.
struct Pc {
    uint64_t left = 4096 * sp::kMiB, most = 4096 * sp::kMiB;
    int asked = 0;
};
thread_local Pc pc;

const sp::System PC = {
    [](uint64_t &bytes) {
        bytes = pc.left;
        return true;
    },
    [](uint64_t bytes) {
        pc.asked++;
        return bytes <= pc.most;
    },
    []() -> uint64_t { return 0; },
};

struct Error {
    int code;
    bool fatal;
};
thread_local std::vector<Error> errors;

int on_error(uint64_t pool, int code)
{
    errors.push_back({code, (get<uint32_t>(pool + sp::kPoolFlags) & sp::kFlagFatal) != 0});
    return code;
}

thread_local std::vector<std::string> said;

void say(const char *line) { said.push_back(line); }

struct Game {
    void *(*alloc)(uint64_t pool, uint64_t size, uint64_t align) = nullptr;
    uint64_t largest = 0;
    int (*size_check)(void *heap, uint64_t size, uint64_t align) = nullptr;
} game;

// The heap object as the game's function for the largest free block reads it: one free block, no guards.
struct Heap {
    alignas(16) uint8_t object[0x400] = {};
    alignas(16) uint8_t node[16] = {};
    void *slots[POOL_VT_SLOTS] = {};
    CRITICAL_SECTION lock;
    uint64_t took = 0;
    int allocs = 0, frees = 0;

    explicit Heap(const char *name = sp::kHeapName, uint64_t size = FULL + sp::kHeader)
    {
        InitializeCriticalSection(&lock);
        put<uint32_t>(uint64_t(node + 12), uint32_t(size / 16));
        put(uint64_t(object), &slots[0]);
        put(uint64_t(object + sp::kHeapNameAt), name);
        put(uint64_t(object + 0xa8), &lock);
        put(uint64_t(object + 0xf8), &node[0]);
        put<uint8_t>(uint64_t(object + 0x128), 1);
        put<Heap *>(uint64_t(object + 0x300), this);
        for (void *&s : slots)
            s = reinterpret_cast<void *>(+[]() -> uint64_t { return 1; });
        slots[0x80 / 8] = reinterpret_cast<void *>(game.largest);
        slots[0x60 / 8] = reinterpret_cast<void *>(+[](uint8_t *) -> uint64_t { return FULL + sp::kHeader; });
        slots[0x18 / 8] = reinterpret_cast<void *>(+[](uint8_t *o, uint64_t bytes, uint64_t) {
            auto *h = get<Heap *>(uint64_t(o + 0x300));
            h->allocs++;
            h->took = bytes;
            return VirtualAlloc(nullptr, bytes, MEM_RESERVE | MEM_COMMIT, PAGE_READWRITE);
        });
        slots[0x38 / 8] = reinterpret_cast<void *>(+[](uint8_t *o, void *block) {
            get<Heap *>(uint64_t(o + 0x300))->frees++;
            VirtualFree(block, 0, MEM_RELEASE);
        });
    }
    ~Heap() { DeleteCriticalSection(&lock); }
    uint64_t ask() { return reinterpret_cast<uint64_t (*)(void *, uint64_t)>(game.largest)(object, 1); }
};

struct Path {
    const char *name;
    uintptr_t from, back;
    uint64_t pool;
    // Whether the game sets the pool's fatal flag itself, whatever the save is.
    bool always_fatal;
};

thread_local std::function<void(uint64_t frame)> inside;

struct Entry {
    uintptr_t at;
    void *heap;
    uint8_t *object;
};

extern "C" void save_pool_enter(const Entry *);
extern "C" void save_pool_leave();
extern "C" __attribute__((used)) void save_pool_inside(uint64_t frame) { inside(frame); }

// Runs a stretch of a game function on a frame of its own: the serialiser in rsi, the heap in every other register one of
// them keeps it in. A jump written behind the stretch comes back through save_pool_leave, on that same frame.
asm(R"(
    .intel_syntax noprefix
    .globl save_pool_enter
save_pool_enter:
    push rbx
    push rbp
    push rdi
    push rsi
    push r12
    push r13
    push r14
    push r15
    sub rsp, 0x1000
    mov qword ptr [rsp], 0
    sub rsp, 0x1008
    mov rax, [rcx]
    mov rbx, [rcx + 8]
    mov rdi, rbx
    mov r14, rbx
    mov r15, rbx
    mov rsi, [rcx + 16]
    jmp rax
    .globl save_pool_leave
save_pool_leave:
    mov rcx, rsp
    call save_pool_inside
    add rsp, 0x2008
    pop r15
    pop r14
    pop r13
    pop r12
    pop rsi
    pop rdi
    pop rbp
    pop rbx
    ret
    .att_syntax prefix
)");

void come_back_at(uintptr_t at)
{
    put<uint8_t>(at, 0xff);
    put<uint8_t>(at + 1, 0x25);
    put<uint32_t>(at + 2, 0);
    put<uint64_t>(at + 6, reinterpret_cast<uint64_t>(&save_pool_leave));
}

// One save or load: the game builds the pool, `use` gets it, the heap gets its block back.
void run(const Path &path, Heap &heap, bool fatal, const std::function<void(uint64_t pool)> &use)
{
    alignas(16) uint8_t object[0x600] = {};
    alignas(16) uint8_t file[0x100] = {};
    object[OBJECT_FATAL] = fatal;
    put<void *>(uint64_t(object + 8), file);
    Entry entry{path.from, heap.object, object};
    inside = [&](uint64_t frame) {
        uint64_t pool = frame + path.pool;
        uint64_t table[POOL_VT_SLOTS];
        std::memcpy(table, reinterpret_cast<const void *>(get<uint64_t>(pool)), sizeof table);
        table[POOL_VT_ERROR] = reinterpret_cast<uint64_t>(&on_error);
        put<uint64_t>(pool, reinterpret_cast<uint64_t>(table));
        use(pool);
        reinterpret_cast<void (*)(void *, void *)>(heap.slots[0x38 / 8])(heap.object, get<void *>(pool + POOL_START));
    };
    save_pool_enter(&entry);
}

uint32_t flags(uint64_t pool) { return get<uint32_t>(pool + sp::kPoolFlags); }

void fresh(uint64_t left_mib)
{
    errors.clear();
    said.clear();
    pc = {left_mib * sp::kMiB, left_mib * sp::kMiB, 0};
}

// Fills the pool to its end: every block can be written to, then the game's allocator reports 0xc.
void fill(uint64_t pool, uint64_t size, bool fatal, const std::string &what)
{
    bool ok = true;
    uint64_t got = 0;
    for (uint64_t step : {8 * sp::kMiB, sp::kMiB, uint64_t(4096), uint64_t(100), uint64_t(16)})
        while (got + step <= size) {
            auto *at = static_cast<uint8_t *>(game.alloc(pool, step, 1));
            if (!at) {
                ok = false;
                break;
            }
            at[0] = at[step - 1] = 1;
            got += step;
        }
    expect(ok && errors.empty() && size - got < 16, what + ": all of it can be used");
    expect(game.alloc(pool, 64, 1) == nullptr && errors.size() == 1 && errors[0].code == 0xc,
           what + ": then the game's error 0xc");
    expect(!errors.empty() && errors[0].fatal == fatal,
           what + (fatal ? ": which ends the game" : ": which does not end the game"));
}

void unchanged(const Path &p, const char *when, uint64_t left_mib, uint64_t most_mib, bool fatal)
{
    fresh(left_mib);
    pc.most = most_mib * sp::kMiB;
    Heap heap;
    run(p, heap, fatal, [&](uint64_t pool) {
        expect(heap.allocs == 1 && heap.took == FULL && get<uint64_t>(pool + sp::kPoolSize) == FULL &&
                   get<void *>(pool + POOL_PARENT) == heap.object,
               std::string(when) + ": a pool over the whole block");
        expect((flags(pool) & sp::kFlagFatal) == uint32_t(fatal || p.always_fatal),
               std::string(when) + ": the flag is the game's");
    });
    expect(heap.frees == 1 && said.empty(), std::string(when) + ": no line");
}

void smaller(const Path &p, uint64_t left_mib, uint64_t size_mib, bool fatal)
{
    fresh(left_mib);
    Heap heap;
    uint64_t size = size_mib * sp::kMiB - sp::kHeader;
    std::string what = std::to_string(left_mib) + " MiB left" + (fatal ? "" : ", a mid-race save");
    run(p, heap, fatal, [&](uint64_t pool) {
        expect(heap.allocs == 1 && heap.took == size && get<uint64_t>(pool + sp::kPoolSize) == size,
               what + ": a pool of " + std::to_string(size_mib) + " MiB");
        fill(pool, size, true, what);
    });
    expect(said.size() == 1, what + ": " + (said.empty() ? std::string("no line") : said[0]));
    fresh(4096);
    run(p, heap, fatal, [&](uint64_t pool) {
        expect(get<uint64_t>(pool + sp::kPoolSize) == FULL && (flags(pool) & sp::kFlagFatal) == uint32_t(fatal || p.always_fatal),
               what + ": the next one with enough memory is the game's again");
    });
}

void only_the_builders()
{
    part = "callers";
    fresh(300);
    Heap heap;
    expect(heap.ask() == FULL && said.empty() && pc.asked == 0,
           "a question from another module gets the whole answer, nothing tried");
    expect(game.size_check(heap.object, 500 * sp::kMiB, 1) == 0 && said.empty() && pc.asked == 0,
           "the game's own size check still finds room for 500 MiB");
}

void other_heaps(const Path &p)
{
    part = "other heaps";
    fresh(100);
    Heap huge("SAVE_TEMP_ALLOC_HUGE");
    run(p, huge, true, [&](uint64_t) { expect(huge.took == FULL, "SAVE_TEMP_ALLOC_HUGE keeps its answer"); });
    Heap stock(sp::kHeapName, 75 * sp::kMiB);
    run(p, stock, true, [&](uint64_t) { expect(stock.took == 75 * sp::kMiB - sp::kHeader, "a heap of the game's size too"); });
    expect(said.empty() && pc.asked == 0, "nothing tried, no line");
}

// A reduced size that no pool took is not left for the next pool.
void a_size_is_not_kept(const Path &slot, const Path &save)
{
    part = "a size left over";
    fresh(337);
    Heap heap;
    run(slot, heap, true, [](uint64_t) {});
    fresh(4096);
    Heap same(sp::kHeapName, 256 * sp::kMiB);
    run(save, same, false, [&](uint64_t pool) {
        expect(same.took == 256 * sp::kMiB - sp::kHeader && !(flags(pool) & sp::kFlagFatal),
               "a full block of the same size after a career slot keeps the game's flag");
    });
}

void two_threads(const Path &p)
{
    part = "two threads";
    std::atomic<int> wrong{0};
    auto many = [&](uint64_t left_mib, uint64_t size) {
        for (int i = 0; i < 300; i++) {
            fresh(left_mib);
            Heap heap;
            run(p, heap, false, [&](uint64_t pool) {
                bool reduced = size != FULL;
                wrong += heap.took != size || bool(flags(pool) & sp::kFlagFatal) != reduced || said.size() != size_t(reduced);
            });
        }
    };
    std::thread a(many, 337, 256 * sp::kMiB - sp::kHeader), b(many, 4096, FULL);
    a.join();
    b.join();
    expect(wrong == 0, "300 reduced and 300 whole pools at once, each with its own size and flag");
}

void the_real_system()
{
    part = "the real system";
    uint64_t left = 0;
    expect(sp::windows.left(left) && left > 0, "what is left can be read: " + sp::mib(left));
    expect(sp::windows.commits(sp::kLeast) && !sp::windows.commits(uint64_t(1) << 48),
           "76 MiB commit, more than the address space does not");
    LARGE_INTEGER f, a, b;
    QueryPerformanceFrequency(&f);
    QueryPerformanceCounter(&a);
    for (int i = 0; i < 100; i++)
        sp::windows.commits(576 * sp::kMiB);
    QueryPerformanceCounter(&b);
    std::printf("      a try of 576 MiB takes %.3f ms here\n", double(b.QuadPart - a.QuadPart) * 10.0 / double(f.QuadPart));
}

safetyhook::InlineHook wrap;
safetyhook::MidHook hooks[3];

uint64_t largest(void *heap, uint64_t align)
{
    auto from = reinterpret_cast<uint64_t>(__builtin_return_address(0));
    return sp::answer(heap, wrap.call<uint64_t>(heap, align), from);
}

void on_save_ready(safetyhook::Context &c) { sp::stop_when_full(c.rsp + 0x88); }
void on_load_ready_a(safetyhook::Context &c) { sp::stop_when_full(c.rsp + 0xc8); }
void on_load_ready_b(safetyhook::Context &c) { sp::stop_when_full(c.rsp + 0x198); }

// The lock calls of the game's function are bound to the real ones: the image's import table is not.
void bind_locks()
{
    uintptr_t enter = in(game.largest, 0x40, "48 8B 89 A8 00 00 00 FF 15", "the heap function's lock") + 9;
    uintptr_t leave =
        in(game.largest, 0x140, "48 8B 8E A8 00 00 00 FF 15 ?? ?? ?? ?? 48 89 F8", "the heap function's unlock") + 9;
    put<uint64_t>(target(enter), reinterpret_cast<uint64_t>(&EnterCriticalSection));
    put<uint64_t>(target(leave), reinterpret_cast<uint64_t>(&LeaveCriticalSection));
}

LONG WINAPI on_fault(EXCEPTION_POINTERS *e)
{
    std::printf("FAIL: %s: %s: fault 0x%lx at rva 0x%llx, address 0x%llx\n", label, part, e->ExceptionRecord->ExceptionCode,
                (unsigned long long)(e->ContextRecord->Rip - IMAGE_BASE),
                (unsigned long long)e->ExceptionRecord->ExceptionInformation[1]);
    std::fflush(stdout);
    TerminateProcess(GetCurrentProcess(), 3);
    return EXCEPTION_CONTINUE_SEARCH;
}

bool hook(int i, uintptr_t at, safetyhook::MidHookFn fn)
{
    auto h = safetyhook::MidHook::create(reinterpret_cast<void *>(at), fn);
    if (h)
        hooks[i] = std::move(*h);
    return bool(h);
}

}

int main(int argc, char **argv)
{
    if (argc < 5) {
        std::printf("usage: %s <label> <image> <pe|flat> <patterns.tsv>\n", argv[0]);
        return 2;
    }
    label = argv[1];
    part = "set-up";
    SetUnhandledExceptionFilter(&on_fault);
    if (!map_image(argv[2], !std::strcmp(argv[3], "flat"))) {
        std::printf("FAIL: %s: could not map %s\n", label, argv[2]);
        return 1;
    }
    auto *nt = reinterpret_cast<IMAGE_NT_HEADERS64 *>(IMAGE_BASE + reinterpret_cast<IMAGE_DOS_HEADER *>(IMAGE_BASE)->e_lfanew);
    std::map<std::string, uintptr_t> at;
    FILE *f = std::fopen(argv[4], "r");
    char line[1024];
    while (f && std::fgets(line, sizeof line, f)) {
        std::string l = line;
        l.erase(l.find_last_not_of("\r\n") + 1);
        size_t a = l.find('\t'), b = l.find('\t', a + 1);
        std::string name = l.substr(0, a);
        std::vector<uintptr_t> hits;
        auto *s = IMAGE_FIRST_SECTION(nt);
        for (unsigned i = 0; i < nt->FileHeader.NumberOfSections; i++)
            if (s[i].Characteristics & IMAGE_SCN_MEM_EXECUTE)
                for (uintptr_t h : scan(IMAGE_BASE + s[i].VirtualAddress,
                                        IMAGE_BASE + s[i].VirtualAddress + s[i].Misc.VirtualSize, parse(l.substr(b + 1))))
                    hits.push_back(h);
        expect(hits.size() == 1, name + " matches once");
        if (hits.size() == 1)
            at[name] = hits[0] + std::strtoul(l.substr(a + 1, b - a - 1).c_str(), nullptr, 16);
    }
    if (f)
        std::fclose(f);
    if (fails || at.size() != 5)
        return 1;
    game.alloc = reinterpret_cast<void *(*)(uint64_t, uint64_t, uint64_t)>(at["Ne_TempPool_Alloc"]);
    game.largest = at["Ne_MemoryHeap_GetLargestFreeBlock"];
    game.size_check = reinterpret_cast<int (*)(void *, uint64_t, uint64_t)>(
        in(game.largest - 0x1000, 0x1000, "41 56 56 57 55 53 48 83 EC 20 4C 89 C3 48 89 D7 48 89 CE 48 8B 89 A8 00 00 00",
           "the size check"));
    bind_locks();

    // Each stretch starts where the heap is asked and ends once the pool has its parent. The three for career data and events
    // are the same code, so they match three times, in this order. `back` is the first instruction 14 bytes or more behind the
    // site, past the longest jump a hook writes there.
    auto everywhere = [&](const char *pattern) {
        std::vector<uintptr_t> hits;
        auto *s = IMAGE_FIRST_SECTION(nt);
        for (unsigned i = 0; i < nt->FileHeader.NumberOfSections; i++)
            if (s[i].Characteristics & IMAGE_SCN_MEM_EXECUTE)
                for (uintptr_t h : scan(IMAGE_BASE + s[i].VirtualAddress,
                                        IMAGE_BASE + s[i].VirtualAddress + s[i].Misc.VirtualSize, parse(pattern)))
                    hits.push_back(h);
        return hits;
    };
    // The three that take the fatal flag from the serialiser start where they read it, just before.
    const char *ASK = "0F B6 AE 12 05 00 00 48 8B ?? BA 01 00 00 00";
    auto step = [&](const char *name, const char *site, uint64_t pool, size_t back) {
        uintptr_t ready = at[site], ask = 0;
        for (uintptr_t h : scan(ready - 0x200, ready, parse(ASK)))
            ask = h;
        expect(ask, std::string(name) + ": where it asks the heap");
        return Path{name, ask, ready + back, pool, false};
    };
    std::vector<Path> paths = {
        step("save", "site_Game_SavePool_Ready", 0x88, 18),
        step("load, compressed", "site_Game_LoadPool_ReadyA", 0xc8, 14),
        step("load, plain", "site_Game_LoadPool_ReadyB", 0x198, 20),
    };
    const struct {
        const char *ask, *parent;
        uint64_t pool;
        std::vector<const char *> names;
    } others[] = {
        {"49 8B 06 BA 01 00 00 00 4C 89 F1 FF 90 80 00 00 00 49 89 C7 49 8B 06 41 B8 10 00 00 00 4C 89 F1 4C 89 FA FF 50 18",
         "4C 89 B4 24 70 01 00 00 48 8D 84 24 B0 00 00 00",
         0xb0,
         {"career slot packed (reports 10458)"}},
        {"48 8B 03 BA 01 00 00 00 48 89 D9 FF 90 80 00 00 00 49 89 C6 48 8B 03 41 B8 10 00 00 00 48 89 D9 4C 89 F2 FF 50 18 C7 "
         "84 "
         "24 88 00 00 00",
         "48 89 9C 24 40 01 00 00",
         0x80,
         {"career slot unpacked"}},
        {"49 8B 07 BA 01 00 00 00 4C 89 F9 FF 90 80 00 00 00 49 89 C6 49 8B 07 41 B8 10 00 00 00 4C 89 F9 4C 89 F2 FF 50 18",
         "4C 89 BC 24 50 01 00 00 48 8D 84 24 90 00 00 00",
         0x90,
         {"career data", "career data, the second", "events"}},
        {"49 8B 07 BA 01 00 00 00 4C 89 F9 FF 90 80 00 00 00 49 89 C4", "4C 89 BC 24 10 02 00 00", 0x150, {"mail"}},
    };
    for (auto &o : others) {
        auto hits = everywhere(o.ask);
        expect(hits.size() == o.names.size(), std::string(o.names[0]) + ": found " + std::to_string(hits.size()) + " time(s)");
        for (size_t i = 0; i < hits.size() && i < o.names.size(); i++)
            paths.push_back({o.names[i], hits[i], in(hits[i], 0x300, o.parent, o.names[i]) + 8, o.pool, true});
    }
    if (fails || paths.size() != 9)
        return 1;

    auto h = safetyhook::InlineHook::create(reinterpret_cast<void *>(game.largest), reinterpret_cast<void *>(&largest));
    if (h)
        wrap = std::move(*h);
    bool hooked = h && hook(0, at["site_Game_SavePool_Ready"], &on_save_ready) &&
                  hook(1, at["site_Game_LoadPool_ReadyA"], &on_load_ready_a) &&
                  hook(2, at["site_Game_LoadPool_ReadyB"], &on_load_ready_b);
    expect(hooked, "safetyhook hooks the function and the three sites");
    if (!hooked)
        return 1;
    for (const Path &p : paths)
        come_back_at(p.back);

    the_real_system();
    sp::windows = PC;
    for (const Path &p : paths) {
        part = p.name;
        unchanged(p, "the guard is off", 100, 100, true);
    }
    sp::arm(IMAGE_BASE, game.largest, &say);
    for (const Path &p : paths) {
        part = p.name;
        for (bool fatal : {true, false}) {
            unchanged(p, "enough memory", 4096, 4096, fatal);
            unchanged(p, "a page file that can grow", 337, 4096, fatal);
            smaller(p, 337, 256, fatal);
            smaller(p, 60, 76, fatal);
        }
    }
    only_the_builders();
    other_heaps(paths[0]);
    a_size_is_not_kept(paths[3], paths[0]);
    two_threads(paths[0]);
    std::printf("%s: %s\n", fails ? "FAILED" : "all passed", label);
    std::fflush(stdout);
    TerminateProcess(GetCurrentProcess(), fails ? 1 : 0);
}
