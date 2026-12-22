#include "core/guards/guard.hpp"
#include "core/guards/tracks/season_track_logic.hpp"
#include "core/runtime/runtime.hpp"

#include <windows.h>

#include <swofty/mem.hpp>
#include <swofty/mixin.hpp>

#include <cstdint>

// Season document missing track guard (re/bindings/game/site_Game_SeasonDocument_MissingTrack.json and
// site_Game_SeasonDocument_EmptyTrackRow.json).
//
// Game_SeasonDocument_UnpackChampionship, which a room client runs on the host's season document while it joins,
// walks the championship's events and pushes byte 1 of each event's track record onto a byte list at document
// +0x708. It finds the record through the event's track byte (+0x278), an index into the tracks table at
// [document+0x490]+0x28 (16-byte rows, the record at +8). When the byte is past the table's end the game takes a null
// record and reads byte 1 of it: ACCESS_VIOLATION reading 0x1 at F1_25.exe+0x30a52b6 (Steam 1.0.145) or +0x3099676
// (EA 1.0.145). That happens when the host's game has more tracks than the client's, as when the host plays a track
// addon the client does not have.
//
// The same null record comes from inside the table. Rows go by track id, and an added track keeps its id while others
// are off, so a client with tracks 98 to 101 on has a 102-row table whose rows 43 to 97 are empty. A host that numbers
// its added tracks differently names one of those, and the game reads byte 1 of the empty row's null record at the same
// instruction.
//
// At site_Game_SeasonDocument_MissingTrack, the out-of-range path after it set rdi to 0, and at
// site_Game_SeasonDocument_EmptyTrackRow, the in-range path after it loaded a null record, the guard points rdi at a
// record of zeros, so that event's byte in the list is 0. An event whose track the client has runs the game's code
// unchanged.
//
// The client then has another track than the host for that event, so the session plugin is asked to end the join
// (runtime::session_host_track_missing); the unpack returns nothing, so it cannot refuse the document, and core has no
// way of its own to leave a session. With no plugin that answers, an id past the end still goes on with track 0, and an
// empty row is left to the game, which faults.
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
constexpr const char *EMPTY_MIXIN = "swofty_core.dll (season document empty track row guard)";
constexpr const char *EMPTY_SITE = "site_Game_SeasonDocument_EmptyTrackRow";
constexpr int LOG_FIRST = 8;

alignas(16) uint8_t no_track[16] = {};
guards::LogFirst<LOG_FIRST> missing{"events"}, refused{"events"};

namespace st = runtime::season_track;

void zero_event_track(SwoftyContext *c, uint64_t track)
{
    uintptr_t begin = 0, end = 0, slot = 0, event = 0;
    uint8_t stored = 0;
    if (!swofty::mem::object_like(c->rax) || !swofty::mem::read(c->rax + st::EVENTS_BEGIN, begin) ||
        !swofty::mem::read(c->rax + st::EVENTS_END, end) || !st::event_slot(begin, end, c->rbp, slot) ||
        !swofty::mem::read(slot, event) || !swofty::mem::read(event + st::EVENT_TRACK, stored) || !st::owns_track(stored, track))
        return;
    *reinterpret_cast<uint8_t *>(event + st::EVENT_TRACK) = 0;
}

uint64_t no_track_record() { return reinterpret_cast<uintptr_t>(no_track); }

void missing_track(SwoftyContext *c)
{
    uint64_t track = c->r8 & 0xff;
    st::fill_past_end(*c, no_track_record(), runtime::session_host_track_missing, [c](uint64_t t) { zero_event_track(c, t); });
    if (auto line = missing.note())
        swofty::log("[season] championship event %llu names track %llu, and this game has %llu tracks (the host has a "
                    "track this game does not); the season document lists it as track byte 0 instead of faulting%s",
                    (unsigned long long)c->rbp, (unsigned long long)track, (unsigned long long)c->rdx, line.tail);
}

void empty_row(SwoftyContext *c)
{
    uint64_t track = st::track_of_offset(c->r8);
    st::Fix fix = st::fill_empty_row(*c, no_track_record(), runtime::session_host_track_missing,
                                     [c](uint64_t t) { zero_event_track(c, t); });
    if (fix == st::Fix::none)
        return;
    if (fix == st::Fix::unanswered) {
        if (auto line = refused.note())
            swofty::log("[season] championship event %llu names track %llu, which no track of this game has, and nothing "
                        "here can end the join; the season document is left as it is%s",
                        (unsigned long long)c->rbp, (unsigned long long)track, line.tail);
        return;
    }
    if (auto line = missing.note())
        swofty::log("[season] championship event %llu names track %llu, and no track of this game has that id (the host "
                    "numbers its added tracks differently, or has one this game does not); the season document lists it "
                    "as track byte 0 instead of faulting%s",
                    (unsigned long long)c->rbp, (unsigned long long)track, line.tail);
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
                            .parts = {{
                                .set = EMPTY_MIXIN,
                                .name = "[season] empty track row guard",
                                .needs = {EMPTY_SITE},
                                .mixins = {{EMPTY_SITE, SWOFTY_MIXIN_SITE, 100, (void *)&empty_row, nullptr}},
                                .armed = "a championship event whose track id no track of this game has unpacks with an "
                                         "empty track record and track byte 0 while the session plugin ends the join, instead of "
                                         "faulting",
                            }},
                        }};

}
