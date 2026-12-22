#include "core/guards/guard.hpp"
#include "core/runtime/loader/hook_install.hpp"
#include "core/runtime/runtime.hpp"
#include "core/guards/career/teamhq_track_logic.hpp"

#include <windows.h>

#include <safetyhook.hpp>
#include <swofty/mem.hpp>
#include <swofty/mixin.hpp>

#include <cstdint>
#include <cstring>
#include <mutex>
#include <string>

// Team HQ advance track guard (re/db/globals.tsv site_Career_TeamHqAdvanceTrackLoad).
//
// Career_TeamHqAdvance_BuildTrackNode (0x1419b4390, virtual slot +0x18 of the Team HQ advance node builder) builds the
// track node of one calendar event for the Team HQ screens. It takes the event's track (event +0x18) from the career's
// TrackDataSystem (CareerEntity +0xf58) into rbx (the TrackDataRecord, 0 when the track has no record) and asks
// Game_TrackData_GetTrack for the TrackDataTrack in r14, which is 0 when no TrackDataSet matches the career's mode,
// season and format. Three loads run without a check: [rbx+0x2c0] at site_Career_TeamHqAdvanceRecordHandle and
// site_Career_TeamHqAdvanceRecordNode, and [r14+0x30] at site_Career_TeamHqAdvanceTrackLoad. A career saved on an older
// Progressive and loaded on a newer one faults reading 0x30 at F1_25.exe+0x19b47ab as the second Team HQ entry opens.
//
// Each load is followed by the game's own test of rax with the empty node handle (r13) as the fallback, so a null record
// or track resumes after the load with rax 0 and the event shows no track. Each track is logged once.
//
// Career_TeamHqAdvanceVM_Initialise (0x1422bc710) has a fourth load of the same kind at site_Career_TeamHqAdvanceVMRecordNode:
// it takes the record for the event's track (event +0xb0) straight from the TrackDataSystem item vector and reads
// [rax+0x2c0] with no check, so an event whose track has no record faults reading 0x2c0 at F1_25.exe+0x22bf18d as the
// second Team HQ entry opens. The code after the load is lea rcx,[rax+8]; test rax,rax; lea rdx,[empty node]; cmovne
// rdx,rcx, so a null record resumes after the load with rax 0 and the node is the game's own empty node. That site logs
// once per track as well.
//
// Career_TeamHqMyTeamVM_Initialise (0x1423278c0, the My Team variant of that view model) has a fifth load of the same
// kind at site_Career_TeamHqMyTeamVMRecordNode, byte-identical to the fourth except that the career entity is in rbx and
// the calendar event in rdi: an event whose track has no record faults reading 0x2c0 at F1_25.exe+0x23296cf. The code after
// the load is the same lea/test/lea/cmovne fallback, so it resumes after the load with rax 0 and logs once per track.
//
// Ui_Rnd_BuildGotoDepartmentButtonA (0x1416b82c0 on Steam 1.0.145, 0x1416b6cd0 on the KB build) draws the flag of the
// race weekend an upgrade arrives at: the same unchecked item load (event +0xb0), then the child "flag_circle" of the
// record's node at +0x2e0. A weekend on a track with no record (a database edit that sets a race weekend's track to
// imola_prototype) faults reading 0x2e8 at F1_25.exe+0x1326792d as the R&D page of that department opens. At
// site_Career_RndGotoDepartmentFlag a null record skips the lookup and the flag bind, leaving the button's flag as it
// was; the game's next instruction after them needs r15 = the button index (rdi) * 0x120, which the guard sets.
//
// The sites are found by byte scan (the KB rows are L1: subsystem career is owned by career-re).
//
// SWOFTY_TEAMHQ_TRACK_GUARD=0 turns it off.

namespace {

namespace guards = swofty_core::guards;
namespace mem = swofty::mem;

const runtime::Sig S_RECORD_HANDLE{
    "site_Career_TeamHqAdvanceRecordHandle", "45 31 F6 48 8B 83 C0 02 00 00 48 8D 50 08", 0x19b44e8, runtime::Sig::addr, 0, 3, 0};
const runtime::Sig S_RECORD_NODE{
    "site_Career_TeamHqAdvanceRecordNode", "E8 ?? ?? ?? ?? 48 8B 83 C0 02 00 00", 0x19b478d, runtime::Sig::addr, 0, 5, 0};
const runtime::Sig S_TRACK_LOAD{
    "site_Career_TeamHqAdvanceTrackLoad", "E8 ?? ?? ?? ?? 49 8B 46 30 48 8D 48 08", 0x19b47ab, runtime::Sig::addr, 0, 5, 0};

const runtime::Sig S_VM_RECORD_NODE{"site_Career_TeamHqAdvanceVMRecordNode",
                                    "48 8B 8F 58 0F 00 00 48 8B 49 28 48 C1 E0 04 48 8B 44 01 08 48 8B 80 C0 02 00 00",
                                    0x22bf18d,
                                    runtime::Sig::addr,
                                    0,
                                    0x14,
                                    0};

const runtime::Sig S_MYTEAM_VM_RECORD_NODE{"site_Career_TeamHqMyTeamVMRecordNode",
                                           "48 8B 8B 58 0F 00 00 48 8B 49 28 48 C1 E0 04 48 8B 44 01 08 48 8B 80 C0 02 00 00",
                                           0x23296cf,
                                           runtime::Sig::addr,
                                           0,
                                           0x14,
                                           0};

const runtime::Sig S_RND_FLAG{"site_Career_RndGotoDepartmentFlag",
                              "41 0F B6 87 B0 00 00 00 48 8B 4A 28 48 8B 52 30 48 29 CA 48 C1 FA 04 48 39 C2 76 0B 48 C1 "
                              "E0 04 48 8B 4C 01 08 EB 02 31 C9 48 8B BC 24 C0 00 00 00 48 81 C1 E0 02 00 00 48 8D 15",
                              0x16b88a8,
                              runtime::Sig::addr,
                              0,
                              0x31,
                              0};

constexpr size_t RND_BIND_LEN = 0x2e;
constexpr size_t RND_BUTTON_STRIDE = 0x120;
constexpr size_t VM_EVENT_TRACK = 0xb0;
constexpr size_t EVENT_TRACK = 0x18;
constexpr size_t RECORD_INDEX = 0x1;
constexpr size_t RECORD_LOAD_LEN = 7;
constexpr size_t TRACK_LOAD_LEN = 0xf;

uintptr_t handle_next = 0, node_next = 0, track_next = 0, vm_next = 0, myteam_next = 0, rnd_next = 0;
guards::FirstBytes seen, vm_seen, myteam_seen, rnd_seen;
std::mutex seen_lock;
safetyhook::MidHook h_handle, h_node, h_track, h_vm, h_myteam, h_rnd;

using runtime::teamhq_track::Load;

void say(Load load, uint64_t record, uint64_t track_ref, uint8_t id)
{
    bool first;
    {
        std::lock_guard<std::mutex> hold(seen_lock);
        first = runtime::teamhq_track::says(load, record, track_ref, seen, id);
    }
    if (first)
        swofty::log("[career] teamhq: track %u has no track data; the event shows no track", unsigned(id));
}

void say_vm(uint64_t record, uint8_t id)
{
    bool first;
    {
        std::lock_guard<std::mutex> hold(seen_lock);
        first = runtime::teamhq_track::says(Load::record, record, 0, vm_seen, id);
    }
    if (first)
        swofty::log("[career] teamhq: advance view model track %u has no track data; the event shows no track", unsigned(id));
}

void say_myteam(uint64_t record, uint8_t id)
{
    bool first;
    {
        std::lock_guard<std::mutex> hold(seen_lock);
        first = runtime::teamhq_track::says(Load::record, record, 0, myteam_seen, id);
    }
    if (first)
        swofty::log("[career] teamhq: my team view model track %u has no track data; the event shows no track", unsigned(id));
}

void say_rnd(uint8_t id)
{
    bool first;
    {
        std::lock_guard<std::mutex> hold(seen_lock);
        first = runtime::teamhq_track::says(Load::record, 0, 0, rnd_seen, id);
    }
    if (first)
        swofty::log("[career] teamhq: R&D arrival track %u has no track data; the button shows no flag", unsigned(id));
}

void rnd_flag(safetyhook::Context &c)
{
    if (!runtime::teamhq_track::skips(Load::record, c.rcx, 0))
        return;
    uint8_t id = 0;
    if (mem::read(c.r15 + VM_EVENT_TRACK, id))
        say_rnd(id);
    c.r15 = c.rdi * RND_BUTTON_STRIDE;
    c.rip = rnd_next;
}

void myteam_record_node(safetyhook::Context &c)
{
    if (!runtime::teamhq_track::skips(Load::record, c.rax, 0))
        return;
    c.rip = myteam_next;
    uint8_t id = 0;
    if (mem::read(c.rdi + VM_EVENT_TRACK, id))
        say_myteam(c.rax, id);
}

void vm_record_node(safetyhook::Context &c)
{
    if (!runtime::teamhq_track::skips(Load::record, c.rax, 0))
        return;
    c.rip = vm_next;
    uint8_t id = 0;
    if (mem::read(c.r15 + VM_EVENT_TRACK, id))
        say_vm(c.rax, id);
}

void record_handle(safetyhook::Context &c)
{
    if (!runtime::teamhq_track::skips(Load::record, c.rbx, 0))
        return;
    c.rax = 0;
    c.rip = handle_next;
    uint8_t id = 0;
    if (mem::read(c.rdi + EVENT_TRACK, id))
        say(Load::record, c.rbx, 0, id);
}

void record_node(safetyhook::Context &c)
{
    if (!runtime::teamhq_track::skips(Load::record, c.rbx, 0))
        return;
    c.rax = 0;
    c.rip = node_next;
}

void track_load(safetyhook::Context &c)
{
    if (!runtime::teamhq_track::skips(Load::track, c.rbx, c.r14))
        return;
    c.rax = 0;
    c.rcx = c.r13;
    c.rip = track_next;
    uint8_t id = 0;
    if (c.rbx && mem::read(c.rbx + RECORD_INDEX, id))
        say(Load::track, c.rbx, c.r14, id);
}

uintptr_t arm(safetyhook::MidHook &slot, const runtime::Sig &s, void (*fn)(safetyhook::Context &), uintptr_t &next, size_t len)
{
    uintptr_t at = runtime::find(s, "career", "career");
    if (!at)
        return 0;
    next = at + len;
    runtime::loader::Installed r = runtime::loader::install(slot, at, s.what, fn);
    if (!r) {
        swofty::log("[career] teamhq track guard: %s: the hook failed: %s", s.what, r.error.c_str());
        return 0;
    }
    return at;
}

void setup()
{
    char v[16] = {};
    if (guards::env_off("SWOFTY_TEAMHQ_TRACK_GUARD", v)) {
        swofty::log("[career] teamhq track guard off (SWOFTY_TEAMHQ_TRACK_GUARD=%s)", v);
        return;
    }
    uintptr_t track = arm(h_track, S_TRACK_LOAD, track_load, track_next, TRACK_LOAD_LEN),
              handle = arm(h_handle, S_RECORD_HANDLE, record_handle, handle_next, RECORD_LOAD_LEN),
              node = arm(h_node, S_RECORD_NODE, record_node, node_next, RECORD_LOAD_LEN),
              vm = arm(h_vm, S_VM_RECORD_NODE, vm_record_node, vm_next, RECORD_LOAD_LEN),
              myteam = arm(h_myteam, S_MYTEAM_VM_RECORD_NODE, myteam_record_node, myteam_next, RECORD_LOAD_LEN),
              rnd = arm(h_rnd, S_RND_FLAG, rnd_flag, rnd_next, RND_BIND_LEN);
    if (track && handle && node && vm && myteam && rnd)
        swofty::log("[career] teamhq track guard armed: a Team HQ event whose track has no track data shows no track "
                    "instead of faulting");
    else
        swofty::log("[career] teamhq track guard: not hooked: %s%s%s%s%s", track ? "" : "track load ",
                    handle ? "" : "record handle ", node ? "" : "record node ", vm ? "" : "view model record node ",
                    rnd ? "" : "R&D arrival flag");
}

}

SWOFTY_HOOK_GUARD(teamhq_track, "teamhq track guard", setup)
