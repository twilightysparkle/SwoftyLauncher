#pragma once
#include <atomic>
#include <cstddef>
#include <cstdint>

// The crash context: when the game takes an access violation (or another hard fault), the core writes a compact text
// record in the game's Saved/Swofty (crash-context.log, which Send Logs picks up with the other logs): the exception,
// the faulting module+offset, the return addresses on the stack as module+offset, the registers, and what the core knew
// of the session (build, a hash of arm.json, game day, engine ticks, bridge requests), so triage can symbolize a
// report without the minidump. It only observes: the exception filter always continues the search, so the game's own
// crash report still runs. Everything the filter touches is preallocated; nothing in it allocates or takes a lock.
// This file is the portable half (the record, its text, the throttle and the guard table); crash_win.cpp is the
// Windows filter.
namespace f1m::crash {

inline constexpr size_t MAX_FRAMES = 24;
inline constexpr size_t MODULE_NAME = 32;
inline constexpr size_t TEXT_CAP = 8192;
inline constexpr size_t MAX_RECORDS = 4;
inline constexpr size_t GUARD_SLOTS = 16;
inline constexpr size_t PEEK_BYTES = 32;
// What reserve_stack keeps free on a thread for the handlers of its own stack overflow.
inline constexpr uint32_t STACK_RESERVE = 64 * 1024;
// Off until a real game has run with it; SWOFTY_F1M_STACK_RESERVE=1 turns it on for one start.
inline constexpr bool STACK_RESERVE_ON = false;
// Whether the crash context names who touched a guard page. It needs no reserve.
inline constexpr bool GUARD_PAGE_LINES_ON = true;
inline constexpr size_t WRITTEN_SLOTS = 8192;
inline constexpr size_t MAX_SWALLOWED = 16;
inline constexpr size_t WRITTEN_LINES = 8;
inline constexpr uint64_t WRITTEN_BEFORE = 0x40;
inline constexpr uint64_t WRITTEN_AFTER = 0x200;

// The ranges of the game's memory the core has written, so a record can say whether a damaged object is one of them.
// `part` must be a string that lives as long as the process. A fixed table: recording and looking take no lock and
// allocate nothing; when a range's slots are taken it replaces an older one, which the record counts.
void wrote(uint64_t at, size_t n, const char *part);

// Names the calling thread's writes for as long as it lives.
class Writing {
public:
    explicit Writing(const char *part);
    ~Writing();
    Writing(const Writing &) = delete;
    Writing &operator=(const Writing &) = delete;

private:
    const char *before_;
};
const char *writing_part();

// The line for a read track.guard leaves to the game because the pointer itself is damaged.
size_t format_damaged(uint64_t rva, uint64_t value, char *out, size_t cap);

// Windows only (crash_win.cpp): a file the exception handler writes a byte to when it admits a hard fault.
void arm_fault_flag(const wchar_t *path);
void disarm_fault_flag(const wchar_t *path);

// Asks, for a fault about to count against the car looks, whether the instruction at `rip` reading `target` is one the
// track guard already answers; such a fault is a missing track entry, not a look, and is left off the flag.
using BlameExempt = bool (*)(uint64_t rip, uint64_t target);
void set_blame_exempt(BlameExempt exempt);

// Takes back the flag byte the calling thread's last fault wrote, for a fault a guard then answered and the game ran on.
void retract_fault_flag();

struct Place {
    uint64_t address = 0;
    uint64_t base = 0;
    char module[MODULE_NAME] = {};
};

// Names the step the calling thread's calls into the game belong to for as long as it lives; `name` must be a literal.
class Step {
public:
    explicit Step(const char *name);
    ~Step();
    Step(const Step &) = delete;
    Step &operator=(const Step &) = delete;

private:
    const char *before_;
};

// Claims the line for a fault a guarded call into the game swallowed, on raw addresses, so a repeat looks nothing up:
// the line's number from 1, or 0 when this step, callee and faulting address were claimed before or MAX_SWALLOWED were.
size_t claim_swallowed(uint64_t at, uint64_t callee);

// The claimed line, its step the thread's Step, else its Writing part.
size_t format_swallowed(uint32_t code, const Place &at, const Place &callee, size_t seq, char *out, size_t cap);

struct Fault {
    uint32_t code = 0;
    uint32_t thread = 0;
    // 0 read, 1 write, 8 execute; -1 when the exception carries no access.
    int access = -1;
    uint64_t target = 0;
    uint64_t regs[16] = {};
    // What the registers that point at readable memory point at, PEEK_BYTES of it each (peek_len[i] bytes, 0 when the
    // register is not a readable pointer): the allocator's free-list head or the block a bad copy started from tells
    // what overwrote it.
    uint8_t peek[16][PEEK_BYTES] = {};
    uint8_t peek_len[16] = {};
    Place rip;
    Place frames[MAX_FRAMES];
    size_t frame_count = 0;
    // For a stack overflow: how much of the thread's stack is in use, all it can have, and the first distinct return
    // addresses from the stack's base inwards. `frames` ends in whatever repeats; these say how the thread got there.
    uint64_t stack_used = 0;
    uint64_t stack_size = 0;
    Place outer[MAX_FRAMES];
    size_t outer_count = 0;
};

// The register order of Fault::regs.
inline constexpr const char *REGISTER_NAMES[16] = {"rax", "rcx", "rdx", "rbx", "rsp", "rbp", "rsi", "rdi",
                                                   "r8",  "r9",  "r10", "r11", "r12", "r13", "r14", "r15"};

// The line for a read or write of the page that lets a thread's stack grow, by another thread: `f` has the place and
// the stack of the one that did it.
size_t format_guard_page(const Fault &f, uint32_t thread, bool game_thread, char *out, size_t cap);

struct Context {
    char build[48] = "unknown";
    char exe_sha[17] = {};
    char arm_hash[17] = {};
    char caps[160] = {};
    char slots[96] = {};
    std::atomic<int32_t> day{-1};
    std::atomic<uint64_t> ticks{0};
    std::atomic<uint64_t> bridge_requests{0};
    std::atomic<uint64_t> guarded_faults{0};
    std::atomic<const char *> screen{"none"};
    std::atomic<int32_t> session_state{-1};
    std::atomic<uint32_t> game_thread{0}; // the engine's thread, 0 until its first tick
    uint64_t start_ms = 0;
};

Context &context();

void set_text(char *to, size_t cap, const char *from);

// Whether to write the record for this fault, with its place in the file: not for a fault inside one of the core's own
// guarded reads and writes (the core probes memory on purpose; those are counted), not twice for the same fault, and
// at most MAX_RECORDS per run. `seq` is the record's number from 1.
bool admit(const Fault &fault, bool guarded, size_t *seq);
void reset();

// The record as text; returns the length (without a terminator), cut at `cap` - 1.
size_t format(const Fault &fault, const Context &context, size_t seq, uint64_t now_ms, char *out, size_t cap);

// A candidate return address: the bytes before it end a call instruction (E8 rel32, FF /2 in its encodings). `read`
// returns whether the byte at the address could be read.
bool after_call(uint64_t address, bool (*read)(uint64_t at, uint8_t *byte, void *user), void *user);

// The core's own guarded regions (win.cpp's reads, writes and calls under SEH): a thread inside one is expected to
// fault. A table of thread ids so the filter can look without a lock.
void guard_enter(uint32_t thread);
void guard_exit(uint32_t thread);
bool guarded(uint32_t thread);

#if defined(_WIN32)
// Opens `file` (the previous run's moves to `previous` first when given), writes its head, and puts the filter in
// front of the process's exception handlers. False when the file did not open or the filter did not go in.
bool install(const wchar_t *file, const wchar_t *previous);

// Has Windows report the calling thread's stack overflow while `bytes` of its stack are still free, so this record and
// the handlers after it have room to run. Only ever raises what the thread has. False when it did not go in. Without it
// a stack overflow is recorded as if none of this were here.
bool reserve_stack(uint32_t bytes);

// Starts the guard page lines, with the calling thread as the game thread.
void watch_guard_pages();

// The return addresses on the stack from `rsp` up, into `out`'s frames. Lock-free, so safe at process exit.
void stack_from(uint64_t rsp, Fault *out);

// The module `address` is in, from the loader's list without its lock.
void place_of(uint64_t address, Place *out);

// Adds format_damaged's line to the file, once per instruction. Safe inside an exception handler.
void damaged_pointer(uint64_t rva, uint64_t value);
#endif

inline void note_tick() { context().ticks.fetch_add(1, std::memory_order_relaxed); }
// `screen` must be a string that lives as long as the process (screen_name's).
inline void note_state(const char *screen, int32_t session_state)
{
    context().screen.store(screen, std::memory_order_relaxed);
    context().session_state.store(session_state, std::memory_order_relaxed);
}
inline void note_day(int32_t day) { context().day.store(day, std::memory_order_relaxed); }
inline void note_bridge_request() { context().bridge_requests.fetch_add(1, std::memory_order_relaxed); }

} // namespace f1m::crash
