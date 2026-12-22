#include "core/guards/mid_hook.hpp"
#include "core/guards/session/replay_page_logic.hpp"
#include "core/guards/skips.hpp"
#include "core/runtime/runtime.hpp"

#include <windows.h>

#include <safetyhook.hpp>
#include <swofty/mixin.hpp>

#include <cstdint>

// Replay page write guard (the page write of Ne_PagedFileStorage, F1_25.exe+0x146b4180 on Steam 26566308).
//
// The replay recorder keeps its file in pages. A full page is queued as a write job, and one low priority worker runs
// the jobs in the order they were queued. Each job first waits, with no limit, until the job of the page before it has
// run (+0x146bfa90). That is only safe while pages are queued in order. When the recorder goes back to the start of the
// file, as under Game_MidSession_SaveReplaySnapshot, it queues page 0 again. If page 1's job is still in the queue, it
// then waits for page 0's job, which is behind it on the same worker. The recorder waits for page 0 (+0x45dc1af), the
// main thread waits for the recorder, and the game's watchdog ends the game. The dumps of reports 1584258229192364163
// and 1584207523848654878 both show page 1's job waiting on the worker and page 0's in its queue.
//
// Where the write is about to mark the page's own job as not run, the hook waits until the job of the page after it has
// run. No queued job then waits for one queued later. The wait ends after WAIT_MS, and the first ten are logged.
//
// The site is found by byte scan in .data1 (plaintext on the Steam build; a packed build does not resolve it, and the
// guard stays off there). SWOFTY_REPLAY_PAGE_GUARD=0 turns it off.

namespace {

const runtime::Sig S_WRITE{
    "site_Ne_PagedFileStorage_WriteWaitOwnJob",
    "4C 89 F9 BA FF FF FF FF E8 ?? ?? ?? ?? 4C 89 F9 E8 ?? ?? ?? ?? 48 8B 86 70 01 00 00 4A 89 84 36 48 04 "
    "00 00 4A 89 9C 36 30 04 00 00 42 89 AC 36 28 04 00 00 4A 89 BC 36 20 04 00 00",
    0x146b429a,
    runtime::Sig::addr,
    0,
    0,
    0,
    ".data1"};

constexpr DWORD WAIT_MS = 10000;

safetyhook::MidHook h_write;
swofty_core::guards::LogFirst<10> notes{"waits"};

void before_write(safetyhook::Context &c)
{
    auto event = reinterpret_cast<HANDLE>(runtime::replay_page::dependent_event(c.rsi, c.r12));
    if (!event || WaitForSingleObject(event, 0) != WAIT_TIMEOUT)
        return;
    ULONGLONG from = GetTickCount64();
    bool ran = WaitForSingleObject(event, WAIT_MS) == WAIT_OBJECT_0;
    auto line = notes.note();
    if (!line)
        return;
    swofty::log("[replay] page write: page %u is written again while the next page's write is still queued; waited %llu ms "
                "for it%s%s",
                unsigned(c.r12), (unsigned long long)(GetTickCount64() - from), ran ? "" : ", and it did not run", line.tail);
}

uintptr_t site()
{
    uintptr_t at = runtime::find(S_WRITE, "page write guard", "replay");
    if (!at)
        swofty::log("[replay] page write guard off: needs %s, which this build does not resolve", S_WRITE.what);
    return at;
}

const swofty_core::guards::MidHookSpec spec{
    .name = "[replay] page write guard",
    .env = "SWOFTY_REPLAY_PAGE_GUARD",
    .site = site,
    .destination = before_write,
    .hook = h_write,
    .armed = "a replay page written again waits for the next page's queued write instead of hanging the game",
};

}

SWOFTY_MID_HOOK_GUARD(replay_page, "replay page write guard", spec)
