#include "core/guards/mid_hook.hpp"
#include "core/guards/session/compound_notice_logic.hpp"
#include "core/runtime/runtime.hpp"

#include <windows.h>

#include <safetyhook.hpp>
#include <swofty/mixin.hpp>

#include <cstdint>
#include <cstring>

// Tyre and compound notice guard (F1_25.exe+0x187f690 on the EA App build 1.0.145, +0x1885140 on Steam 26566308).
//
// A HUD handler (F1_25.exe+0x1517c30 on EA) runs on the lap recorded message that Sess_LapTimes_OnNewSector posts for a
// sector. It reads the viewed car's tyre list (the vehicle record's +0x9c60 object) for the current compound with
// a lookup (Steam 0x142ea1290) that fills a 24 byte message {id, ..., entry pointer at +0x10} and, when
// the list has no entry for the compound or for the fallback compounds 1 and 4, fills it with id -1 and zeros. The
// handler passes the message to the notice builder, which reads [[message+0x10]+0x20] (or [message+8] when the view
// model's mode at +0x88 is 0) for the "TYRE" and "COMPOUND" arguments of lng_tyre_and_compound with no check. A room
// race with Vector Karts (F2 rows) faulted there reading 0x20 with rax 0, called from Sess_LapTimes_OnNewSector.
//
// At the builder's test of the mode a message that holds no entry sends the builder to its own epilogue, so the notice
// is not shown and the HUD goes on. A message with an entry runs the game's code unchanged. The first skip is logged.
//
// The site and the epilogue are found by byte scan. SWOFTY_COMPOUND_NOTICE_GUARD=0 turns it off.

namespace {

const runtime::Sig S_MODE{"site_Hud_TyreCompoundNotice_ModeTest",
                          "83 BE 88 00 00 00 00 0F 84 ?? ?? ?? ?? 48 8B 47 10 48 8B 40 20 48 8B 50 10 45 31 F6 48 8D 4C 24 38 "
                          "45 31 C0 45 31 C9 E8 ?? ?? ?? ?? 48 8B 8E 80 00 00 00 E8 ?? ?? ?? ?? 44 0F B6 B8 20 01 00 00",
                          0x18839af,
                          runtime::Sig::addr,
                          0,
                          0,
                          0};

runtime::compound_notice::Tally tally;
safetyhook::MidHook h_mode;
uintptr_t epilogue_at = 0;

void mode_test(safetyhook::Context &c)
{
    uint32_t mode = 0;
    std::memcpy(&mode, reinterpret_cast<const void *>(c.rsi + 0x88), sizeof mode);
    if (!runtime::compound_notice::message_unreadable(reinterpret_cast<const void *>(c.rdi), mode))
        return;
    c.rax = 0;
    c.rip = epilogue_at;
    if (tally.first())
        swofty::log("[hud] tyre notice: the viewed car's tyre list has no entry for its compound; the tyre and compound "
                    "notice is skipped for it");
}

uintptr_t site()
{
    uintptr_t at = runtime::find(S_MODE, "tyre notice guard", "hud");
    if (!at) {
        swofty::log("[hud] tyre notice guard off: needs %s, which this build does not resolve", S_MODE.what);
        return 0;
    }
    size_t off = runtime::compound_notice::epilogue_offset(reinterpret_cast<const uint8_t *>(at),
                                                           runtime::compound_notice::EPILOGUE_SEARCH);
    if (off == SIZE_MAX) {
        swofty::log("[hud] tyre notice guard off: %s is not followed by the builder's epilogue", S_MODE.what);
        return 0;
    }
    epilogue_at = at + off;
    return at;
}

const swofty_core::guards::MidHookSpec spec{
    .name = "[hud] tyre notice guard",
    .env = "SWOFTY_COMPOUND_NOTICE_GUARD",
    .site = site,
    .destination = mode_test,
    .hook = h_mode,
    .armed = "a tyre and compound notice whose tyre list has no entry for the car's compound is skipped instead of "
             "faulting",
};

}

SWOFTY_MID_HOOK_GUARD(compound_notice, "tyre notice guard", spec)
