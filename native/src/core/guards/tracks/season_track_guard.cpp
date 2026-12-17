#include "core/guards/guard.hpp"
#include "core/runtime/runtime.hpp"

#include <windows.h>

#include <swofty/mixin.hpp>

#include <cstdint>

// Season document missing track guard (re/bindings/game/site_Game_SeasonDocument_MissingTrack.json).
//
// Game_SeasonDocument_UnpackChampionship, which a room client runs on the host's season document while it joins,
// walks the championship's events and pushes byte 1 of each event's track record onto a byte list at document
// +0x708. It finds the record through the event's track byte (+0x278), an index into the tracks table at
// [document+0x490]+0x28 (16-byte rows, the record at +8). When the byte is past the table's end the game takes a null
// record and reads byte 1 of it: ACCESS_VIOLATION reading 0x1 at F1_25.exe+0x30a52b6 (Steam 1.0.145) or +0x3099676
// (EA 1.0.145). That happens when the host's game has more tracks than the client's, as when the host plays a track
// addon the client does not have.
//
// At site_Game_SeasonDocument_MissingTrack, the out-of-range path after it set rdi to 0, the guard points rdi at a
// record of zeros, so that event's byte in the list is 0 and the join goes on. An event whose track the client has
// runs the game's code unchanged.
//
// SWOFTY_SEASON_TRACK_GUARD=0 turns it off.

namespace {

namespace guards = swofty_core::guards;

constexpr const char *MIXIN = "swofty_core.dll (season document missing track guard)";
constexpr const char *SITE = "site_Game_SeasonDocument_MissingTrack";
constexpr int LOG_FIRST = 8;

alignas(16) uint8_t no_track[16] = {};
guards::LogFirst<LOG_FIRST> missing{"events"};

void missing_track(SwoftyContext *c)
{
    c->rdi = reinterpret_cast<uintptr_t>(no_track);
    if (auto line = missing.note())
        swofty::log("[season] championship event %llu names track %llu, and this game has %llu tracks (the host has a "
                    "track this game does not); the season document lists it as track byte 0 instead of faulting%s",
                    (unsigned long long)c->rbp, (unsigned long long)(c->r8 & 0xff), (unsigned long long)c->rdx, line.tail);
}

guards::SiteGuard guard{guards::CoreSetId::season_track,
                        {
                            .set = MIXIN,
                            .name = "[season] missing track guard",
                            .env = "SWOFTY_SEASON_TRACK_GUARD",
                            .needs = {SITE},
                            .mixins = {{SITE, SWOFTY_MIXIN_SITE, 100, (void *)&missing_track, nullptr}},
                            .armed = "a championship event whose track this game does not have unpacks with an empty "
                                     "track record instead of faulting",
                        }};

}
