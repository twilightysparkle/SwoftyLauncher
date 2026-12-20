#include "core/guards/guard.hpp"
#include "core/guards/tracks/season_track_logic.hpp"
#include "core/runtime/runtime.hpp"

#include <windows.h>

#include <swofty/mem.hpp>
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
// The event keeps its own track byte, and the game reads it again after the unpack without a bound: Game_Read_TrackInfoConfig
// (the season track list the room lobby UI shows, called as the document lands) looks the event's track up in the same
// table and reads the set name at +0x78 of what it finds, so a byte past the table made strcmp read a garbage pointer on
// a worker thread ten milliseconds after the unpack (ACCESS_VIOLATION reading 0xffffffffffffffff at F1_25.exe+0x536021b,
// Ne_Crt_Strcmp, called from Game_Read_TrackInfoConfig +0x76f, Steam 1.0.145 build 26566308). The guard therefore also
// writes 0 into the event's track byte, so every reader finds a record. The event is [rax + 0x288][rbp]: rax still holds
// the championship the loop walks, and the write is made only when that event's byte is the one the loop just read.
//
// SWOFTY_SEASON_TRACK_GUARD=0 turns it off.

namespace {

namespace guards = swofty_core::guards;

constexpr const char *MIXIN = "swofty_core.dll (season document missing track guard)";
constexpr const char *SITE = "site_Game_SeasonDocument_MissingTrack";
constexpr int LOG_FIRST = 8;

alignas(16) uint8_t no_track[16] = {};
guards::LogFirst<LOG_FIRST> missing{"events"};

namespace st = runtime::season_track;

void zero_event_track(SwoftyContext *c)
{
    uintptr_t begin = 0, end = 0, slot = 0, event = 0;
    uint8_t stored = 0;
    if (!swofty::mem::object_like(c->rax) || !swofty::mem::read(c->rax + st::EVENTS_BEGIN, begin) ||
        !swofty::mem::read(c->rax + st::EVENTS_END, end) || !st::event_slot(begin, end, c->rbp, slot) ||
        !swofty::mem::read(slot, event) || !swofty::mem::read(event + st::EVENT_TRACK, stored) || !st::owns_track(stored, c->r8))
        return;
    *reinterpret_cast<uint8_t *>(event + st::EVENT_TRACK) = 0;
}

void missing_track(SwoftyContext *c)
{
    c->rdi = reinterpret_cast<uintptr_t>(no_track);
    zero_event_track(c);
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
                                     "track record and track byte 0 instead of faulting",
                        }};

}
