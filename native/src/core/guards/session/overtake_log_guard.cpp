#include "core/guards/session/overtake_log_guard.hpp"
#include "core/guards/session/overtake_log_logic.hpp"
#include "core/guards/session/replay_grid_logic.hpp"
#include "core/guards/guard.hpp"
#include "core/runtime/loader/hook_install.hpp"
#include "core/runtime/runtime.hpp"

#include <windows.h>

#include <safetyhook.hpp>
#include <swofty/mem.hpp>

#include <algorithm>
#include <atomic>
#include <cstdint>
#include <cstdlib>
#include <cstring>
#include <string>

// Overtake log limit and replay state buffer.
//
// Ne_Replay_WriteFrames has every recordable serialize into one static scratch buffer of 0x10080 bytes with no bounds
// check, and keeps the size in 16 bits. A frame calls the recordable's slot +0x20 and passes site_Ne_ReplayAfterRecord
// (replay_grid_guard.cpp); a keyframe calls slot +0x30 and has no check at all. OvertakeLog's frame state is one count
// per car, its keyframe state every overtake of the race: a count of the lists, then per list a count and 13 bytes per
// entry. From 5025 overtakes the size no longer fits 16 bits and the keyframe is cut short. From about 10,100 the
// state runs past the scratch buffer and the delta buffer behind it into the game's globals: a race on an oval with 22
// cars crashed at the pointer to ReplayHighlightsSystem (Steam 1.0.145 +0x2a39db, room F1-6DYZ4E).
//
// Both writers get the same limit. While every entry fits, the game's code runs on its own lists. Above that it runs on
// a copy of the list table whose counts are lowered to what fits, so the state keeps the game's format. A count means
// "the first n entries" to both readers (the keyframe reader fills the lists, the frame readers set their counts), so
// the oldest entries stay. The lists of the race itself are not shortened.
//
// The recorder writes every recordable's state into a buffer of the core's own, 4 MB, before any size check; the replay
// reader (Steam 0x1445d0240) keeps using the game's scratch buffer, which it fills itself. A keyframe state
// larger than 16 bits is left out: the game skips a recordable that wrote nothing. A frame state larger than its holder
// is replay_grid_guard.cpp's, which until now saw it after the scratch buffer was overrun.
//
// Off unless SWOFTY_OVERTAKE_LOG_GUARD=1, until a race above the limit was driven, replayed and flashed back in game.
// Steam only: the EA App build's addresses are not confirmed. SWOFTY_TEST_OVERTAKE_LOG_FILL=<n> fills the log once to n
// entries through the game's own function right before a keyframe is written, with the limit on or off, and logs the
// size of the next 40 keyframes.

namespace {

namespace guards = swofty_core::guards;
namespace ol = runtime::overtake_log;

const runtime::Sig S_FRAME{"Sess_OvertakeLog_WriteEntryHeads",
                           "56 49 89 D0 4C 8B 49 30 4C 8B 51 28 4C 89 C8 4C 29 D0 48 BA 67 66 66 66 66 66 66 66", 0x3379070};
const runtime::Sig S_KEYFRAME{"Sess_OvertakeLog_WriteEntries",
                              "56 57 53 49 89 D0 4C 8B 51 30 4C 8B 59 28 4C 89 D0 4C 29 D8 48 BA 67 66 66 66 66 66 66 66",
                              0x10260f00,
                              runtime::Sig::addr,
                              0,
                              0,
                              0,
                              ".data1"};
const runtime::Sig S_ADD{"Sess_OvertakeLog_AddEntry",
                         "41 57 41 56 41 55 41 54 56 57 55 53 48 81 EC 58 01 00 00 4C 89 C6 48 89 CF 80 3D ?? ?? ?? ?? 01 0F B6 "
                         "DA 0F 85 ?? ?? ?? ?? 89 D5",
                         0x1026e7b0,
                         runtime::Sig::addr,
                         0,
                         0,
                         0,
                         ".data1"};
const runtime::Sig S_FRAME_BUFFER{"site_Ne_ReplayBeforeRecord",
                                  "C6 84 24 B3 00 00 00 00 48 8B 84 24 48 01 00 00 48 8B 48 10 48 8B 01 48 8D 94 24 90 00 00 00 "
                                  "FF 50 20",
                                  0x45d16f8,
                                  runtime::Sig::addr,
                                  0,
                                  8,
                                  0};
const runtime::Sig S_BEFORE{"site_Ne_ReplayBeforeKeyframeRecord",
                            "C6 84 24 D3 01 00 00 00 48 8B 4E 10 48 8B 01 48 8D 94 24 B0 01 00 00 FF 50 30 8B 84 24 B8 01 00 00 "
                            "3B 84 24 C0 01 00 00",
                            0x45d13c0,
                            runtime::Sig::addr,
                            0,
                            8,
                            0};
const runtime::Sig S_AFTER{"site_Ne_ReplayAfterKeyframeRecord",
                           "C6 84 24 D3 01 00 00 00 48 8B 4E 10 48 8B 01 48 8D 94 24 B0 01 00 00 FF 50 30 8B 84 24 B8 01 00 00 "
                           "3B 84 24 C0 01 00 00",
                           0x45d13d2,
                           runtime::Sig::addr,
                           0,
                           26,
                           0};

constexpr uintptr_t FRAME_POS = 0x98, FRAME_BASE = 0xa0, KEY_POS = 0x1b8, KEY_BASE = 0x1c0, ENTRY_NAME = 8;
constexpr uintptr_t LISTS_BEGIN = 0x28, LISTS_END = 0x30, LOG_FROM_RECORDABLE = 0x20;
constexpr size_t BUFFER_BYTES = 4u << 20;
constexpr uint32_t DROPPED_LINES = 16, TEST_LINES = 40;
constexpr uintptr_t STREAM_POS = 8, STREAM_BASE = 0x10;

safetyhook::InlineHook h_frame, h_keyframe;
safetyhook::MidHook h_frame_buffer, h_before, h_after;
uint8_t *buffer = nullptr;
uintptr_t add_at = 0;
bool limits = false;
std::atomic<uint64_t> fill_to{0};
std::atomic<uint32_t> dropped{0}, shown{0};
ol::Once limited;

// The part of a recordable the two writers read: the table of lists at +0x28.
struct Shadow {
    uint8_t head[LISTS_BEGIN] = {};
    ol::List *begin = nullptr, *end = nullptr;
};
static_assert(offsetof(Shadow, begin) == LISTS_BEGIN && offsetof(Shadow, end) == LISTS_END);

void fill(uintptr_t log, ol::List *lists, size_t n)
{
    const uint64_t want = fill_to.load(std::memory_order_relaxed);
    if (!want || !add_at || !ol::readable_shape(n))
        return;
    uint64_t entries = 0;
    const ol::Entry *found = nullptr;
    for (size_t i = 0; i < n; i++) {
        entries += lists[i].count;
        if (!found && lists[i].count && ol::held(lists[i]))
            found = lists[i].begin;
    }
    const int64_t known = runtime::replay_grid::session_vehicles.load();
    if (!found || known <= 0 || !fill_to.exchange(0, std::memory_order_relaxed))
        return;
    const ol::Entry entry = *found;
    const size_t cars = std::min(size_t(known), n);
    using Add = void (*)(uintptr_t, uint32_t, const ol::Entry *);
    for (size_t i = 0; entries < want; i++, entries++) {
        const size_t car = i % cars;
        reinterpret_cast<Add>(add_at)(log - LOG_FROM_RECORDABLE, uint32_t(car), &entry);
        lists[car].count = ol::held(lists[car]);
    }
    shown = TEST_LINES;
    swofty::log("[replay] test: SWOFTY_TEST_OVERTAKE_LOG_FILL filled the overtake log of %zu cars to %llu entries", cars,
                static_cast<unsigned long long>(entries));
}

void show(const ol::List *lists, size_t n, uintptr_t stream)
{
    if (!shown.load(std::memory_order_relaxed))
        return;
    shown.fetch_sub(1, std::memory_order_relaxed);
    uint64_t entries = 0;
    for (size_t i = 0; i < n; i++)
        entries += lists[i].count;
    swofty::log("[replay] test: a keyframe of %llu overtakes wrote %llu bytes", static_cast<unsigned long long>(entries),
                static_cast<unsigned long long>(*reinterpret_cast<uint64_t *>(stream + STREAM_POS) -
                                                *reinterpret_cast<uint64_t *>(stream + STREAM_BASE)));
}

uint64_t write(safetyhook::InlineHook &game, uintptr_t log, uintptr_t stream, bool keyframe)
{
    auto *lists = *reinterpret_cast<ol::List **>(log + LISTS_BEGIN);
    auto *end = *reinterpret_cast<ol::List **>(log + LISTS_END);
    const size_t n = lists && end > lists ? size_t(end - lists) : 0;
    if (keyframe)
        fill(log, lists, n);
    ol::List table[ol::MAX_LISTS];
    uint64_t entries = 0, per_car = 0;
    if (!limits || !ol::limit(lists, n, table, entries, per_car)) {
        limited.leave();
        const uint64_t r = game.call<uint64_t>(log, stream);
        if (keyframe)
            show(lists, n, stream);
        return r;
    }
    if (limited.enter())
        swofty::log("%s", ol::limited_line(entries, n, per_car).c_str());
    Shadow shadow;
    shadow.begin = table;
    shadow.end = table + n;
    const uint64_t r = game.call<uint64_t>(reinterpret_cast<uintptr_t>(&shadow), stream);
    if (keyframe) {
        ol::trim(lists, n);
        show(lists, n, stream);
    }
    return r;
}

uint64_t write_frame(uintptr_t log, uintptr_t stream) { return write(h_frame, log, stream, false); }
uint64_t write_keyframe(uintptr_t log, uintptr_t stream) { return write(h_keyframe, log, stream, true); }

uint64_t &slot(safetyhook::Context &c, uintptr_t off) { return *reinterpret_cast<uint64_t *>(c.rsp + off); }

void before_frame(safetyhook::Context &c) { slot(c, FRAME_POS) = slot(c, FRAME_BASE) = reinterpret_cast<uint64_t>(buffer); }

void before_keyframe(safetyhook::Context &c) { slot(c, KEY_POS) = slot(c, KEY_BASE) = reinterpret_cast<uint64_t>(buffer); }

void after_keyframe(safetyhook::Context &c)
{
    const uint64_t pos = slot(c, KEY_POS), base = slot(c, KEY_BASE);
    if (!ol::too_large(pos, base))
        return;
    slot(c, KEY_POS) = base;
    if (dropped.fetch_add(1, std::memory_order_relaxed) >= DROPPED_LINES)
        return;
    uintptr_t at = 0;
    char name[64] = {};
    if (swofty::mem::read(c.rsi + ENTRY_NAME, at) && at)
        for (size_t i = 0; i + 1 < sizeof name; i++)
            if (!swofty::mem::read(at + i, name[i]) || name[i] < 0x20 || name[i] > 0x7e) {
                name[i] = 0;
                break;
            }
    swofty::log("%s", ol::dropped_line(name, pos - base, runtime::replay_grid::session_vehicles.load()).c_str());
}

void remove_all()
{
    h_after = {};
    h_before = {};
    h_frame_buffer = {};
    h_keyframe = {};
    h_frame = {};
}

}

void swofty_core::guards::setup_overtake_log()
{
    char on[16] = {}, test[24] = {};
    limits = GetEnvironmentVariableA("SWOFTY_OVERTAKE_LOG_GUARD", on, sizeof on) == 1 && on[0] == '1';
    const DWORD asked = GetEnvironmentVariableA("SWOFTY_TEST_OVERTAKE_LOG_FILL", test, sizeof test);
    const uint64_t want = asked && asked < sizeof test ? strtoull(test, nullptr, 10) : 0;
    if (!limits && !want)
        return;
    if (runtime::build_distribution() != "steam") {
        swofty::log("[replay] overtake log guard off: its addresses are confirmed on the Steam build only");
        return;
    }
    const uintptr_t frame_at = runtime::find(S_FRAME, "replay", "replay");
    const uintptr_t keyframe_at = runtime::find(S_KEYFRAME, "replay", "replay");
    const uintptr_t before_at = runtime::find(S_BEFORE, "replay", "replay");
    const uintptr_t after_at = runtime::find(S_AFTER, "replay", "replay");
    const uintptr_t frame_buffer_at = runtime::find(S_FRAME_BUFFER, "replay", "replay");
    if (!frame_at || !keyframe_at || !frame_buffer_at || !before_at || !after_at) {
        swofty::log("[replay] overtake log guard off: this build does not resolve its sites");
        return;
    }
    if (want) {
        add_at = runtime::find(S_ADD, "replay", "replay");
        fill_to = want;
    }
    if (limits)
        buffer = static_cast<uint8_t *>(VirtualAlloc(nullptr, BUFFER_BYTES, MEM_RESERVE | MEM_COMMIT, PAGE_READWRITE));
    using runtime::loader::install;
    runtime::loader::Installed r = install(h_frame, frame_at, S_FRAME.what, reinterpret_cast<void *>(&write_frame));
    if (r)
        r = install(h_keyframe, keyframe_at, S_KEYFRAME.what, reinterpret_cast<void *>(&write_keyframe));
    if (r && buffer)
        r = install(h_frame_buffer, frame_buffer_at, S_FRAME_BUFFER.what, before_frame);
    if (r && buffer)
        r = install(h_before, before_at, S_BEFORE.what, before_keyframe);
    if (r && buffer)
        r = install(h_after, after_at, S_AFTER.what, after_keyframe);
    if (!r) {
        remove_all();
        swofty::log("[replay] overtake log guard off: a hook failed, the ones placed are removed: %s", r.error.c_str());
        return;
    }
    if (limits)
        swofty::log("[replay] overtake log guard armed: more overtakes than a replay can hold no longer overwrite the game's "
                    "memory%s",
                    buffer ? "" : " (no buffer of its own: the other recordables are not checked)");
}
