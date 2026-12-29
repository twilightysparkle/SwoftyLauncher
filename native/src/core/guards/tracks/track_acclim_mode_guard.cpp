#include "core/guards/mid_hook.hpp"
#include "core/guards/tracks/track_acclim_logic.hpp"
#include "core/runtime/runtime.hpp"

#include <safetyhook.hpp>
#include <swofty/mixin.hpp>

#include <atomic>
#include <cstdint>
#include <cstring>

// Track Acclimatisation settings without a game mode (the loader of a .taprogram resource, F1_25.exe+0x29ca250 on Steam
// build 26566308, 0x29c7e90 on 1.0.141).
//
// The loader reads the programme's 13 scoring and gate settings from "<folder>.track_acclimatisation.*", where <folder>
// is the current game mode's, and reads the mode without a check. An addon that brings a .taprogram in with the opening
// screen loads it before any mode exists: ACCESS_VIOLATION reading 0x260 at F1_25.exe+0x29ca2a7.
//
// With no mode the hook skips the read of the mode's season and hands the folder lookup an empty one. The lookup then
// returns the practice programmes' default folder, the one for a mode with no season, so the loader builds the whole
// resource with those settings.
//
// SWOFTY_ACCLIM_GUARD=0 turns it off, with the other acclimatisation guards.

namespace {

namespace ta = runtime::track_acclim;

const runtime::Sig S_MODE{"site_Game_AcclimSettings_ModeRead",
                          "48 8B 80 88 00 00 00 48 8B 88 60 02 00 00 48 8B 01 48 8D B4 24 A0 02 00 00 48 89 F2 FF 90 "
                          "C8 00 00 00 48 89 F1 E8 ?? ?? ?? ?? 48 89 44 24 20",
                          0x29c7ee7,
                          runtime::Sig::addr,
                          0,
                          0x7,
                          0};

safetyhook::MidHook h_mode;
uintptr_t folder_lookup = 0;
std::atomic<bool> told{false};

void mode_read(safetyhook::Context &c)
{
    if (c.rax)
        return;
    const uintptr_t season = c.rsp + ta::SEASON_AT;
    std::memset(reinterpret_cast<void *>(season), 0, ta::SEASON_BYTES);
    c.rsi = season;
    c.rip = folder_lookup;
    if (!told.exchange(true))
        swofty::log("[acclim] a Track Acclimatisation programme loaded before any game mode; its settings are read for no "
                    "season");
}

uintptr_t site()
{
    const uintptr_t at = runtime::find(S_MODE, "track acclimatisation mode guard", "acclim");
    if (!at)
        swofty::log("[acclim] track acclimatisation mode guard off: this build does not resolve the settings read");
    folder_lookup = at + ta::FOLDER_LOOKUP_AT;
    return at;
}

const swofty_core::guards::MidHookSpec spec{
    .name = "[acclim] track acclimatisation mode guard",
    .env = "SWOFTY_ACCLIM_GUARD",
    .site = site,
    .destination = mode_read,
    .hook = h_mode,
    .armed = "a programme loaded before any game mode is read without one instead of faulting",
};

}

SWOFTY_MID_HOOK_GUARD(acclim_mode, "track acclimatisation mode guard", spec)
