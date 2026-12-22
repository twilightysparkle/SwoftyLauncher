#include "core/guards/career/leverage_event_logic.hpp"
#include "core/guards/mid_hook.hpp"
#include "core/runtime/runtime.hpp"

#include <windows.h>

#include <safetyhook.hpp>
#include <swofty/mem.hpp>
#include <swofty/mixin.hpp>

#include <cstdint>

// Leverage event guard (the renown weight handler at F1_25.exe+0xf775a0 on Steam build 26566308, F1_25.exe+0xf76a20 on the
// KB build).
//
// Career_LeverageComponent_ProcessEntries (+0xf71530) hands each leverage entry whose mask matches to this handler, which
// asks the game mode's sub-object (+0x1030, vtable +0x1c8) for the season's list of calendar events and looks the entry's
// current event up in it: the event key is the dword at [[this+8]+0x10], the low byte compared with the byte at +0x50 of
// each list item and the high 16 bits with the word at +0x52. The walk is a do-while with no end test. A season whose list
// does not hold the event, such as a My Team career resumed at the start of a new season before its race weekends exist
// (the season index not ready, 0 race weekends, "custom_track_list loaded ... 16 stored entries" with no weekends on the
// career calendar), runs past the last pointer into stale memory and faults on a non-canonical item pointer reading
// 0xffffffffffffffff at F1_25.exe+0xf77667, right after Advance on the my_team_season_transition_track_select screen
// (Career_MyTeamSetup_AdvanceFadeOut > the game modes' event advance > the leverage listeners).
//
// At the first item's key test (the key already split into r8b and r9w) core walks the list the same way with every item
// pointer and every item's key bytes read through checked reads, and stops at the first pointer that does not read. A list
// that holds the event runs the game's code unchanged. A list that does not sends the handler to the code that releases the
// list object and returns (+0x76 from the site), which leaves the entry's weight as it was, so Advance goes on. The first
// skips are logged.
//
// The site is found by byte scan; the resume point is checked against its bytes. SWOFTY_LEVERAGE_EVENT_GUARD=0 turns it off.

namespace {

namespace le = runtime::leverage_event;
namespace mem = swofty::mem;

const runtime::Sig S_KEY_TEST{"site_Career_LeverageEntry_EventKeyTest",
                              "48 8B 0A 66 44 39 49 52 75 06 44 38 41 50 74 1B 4C 8D 52 08 0F 1F 00 49 8B 0A 49 83 C2 08 66 44 "
                              "39 49 52 75 F2 44 38 41 50 75 EC 44 0F B7 41 5A 41 81 F8 FF 3F 00 00",
                              0xf76ac9,
                              runtime::Sig::addr,
                              0,
                              0,
                              0};

struct Game {
    bool u64(uint64_t a, uint64_t &out) { return mem::read(static_cast<uintptr_t>(a), out); }

    bool u16(uint64_t a, uint16_t &out) { return mem::read(static_cast<uintptr_t>(a), out); }

    bool u8(uint64_t a, uint8_t &out) { return mem::read(static_cast<uintptr_t>(a), out); }
};

le::Tally tally;
safetyhook::MidHook h_key;
uintptr_t resume_at = 0;

void key_test(safetyhook::Context &c)
{
    uint32_t key = static_cast<uint32_t>(c.r8);
    Game game;
    le::Search s = le::find(game, c.rdx, key);
    if (s.found)
        return;
    c.rip = resume_at;
    if (tally.first())
        swofty::log("[career] %s", le::skipped(key, s.read).c_str());
}

uintptr_t site()
{
    uintptr_t at = runtime::find(S_KEY_TEST, "leverage event guard", "career");
    if (!at) {
        swofty::log("[career] leverage event guard off: needs %s, which this build does not resolve", S_KEY_TEST.what);
        return 0;
    }
    uint8_t code[sizeof le::RESUME_CODE] = {};
    if (!mem::read(at + le::RESUME, code) || !le::resume_matches(code)) {
        swofty::log("[career] leverage event guard off: the handler's exit is not where it was proven to be (0x%llx)",
                    (unsigned long long)(at + le::RESUME));
        return 0;
    }
    resume_at = at + le::RESUME;
    return at;
}

const swofty_core::guards::MidHookSpec spec{
    .name = "[career] leverage event guard",
    .env = "SWOFTY_LEVERAGE_EVENT_GUARD",
    .site = site,
    .destination = key_test,
    .hook = h_key,
    .armed = "a leverage entry whose event is not on the season's calendar list is skipped instead of walking off the list",
};

}

SWOFTY_MID_HOOK_GUARD(leverage_event, "leverage event guard", spec)
