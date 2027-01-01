#pragma once

#include "core/diagnostics/team_hq_cars_logic.hpp"
#include "core/guards/session/decal_body_logic.hpp"

#include <cstddef>
#include <cstdint>
#include <cstdio>
#include <cstring>
#include <initializer_list>

// A front end scene change that stays pending, whichever scene it is (the start page, Team HQ, any other): what it
// waits for, when a load-stall report is due for it, and the line when it gets through after all. Read only.
//
// The manager's change (+0x20) leaves ePendingSwitch once every object's current (+0xb0) and wanted (+0xb4) state is 0
// or 2: the main scene (+0x80), the objects [+0x6ff8], the car (+0x1d0), the cars [+0x6fd8], the driver (+0x6b60) and
// the drivers [+0x6fb8]. A pending camera change (a string at +0x71b8) and a pending cutscene (+0x71a0) do not hold it:
// the same pass applies them. No object's name or model path can be read, so an object is its kind, index, id and class.
//
// Its reports have a budget of their own beside the load stall's, whose two the game's deadlock warning can spend
// before the object it will wait for exists (report 11451: both 40 s before the six cars).
//
// A car's decal service in eGenerateBake (4) stays there while its decal component (service+0x8) is ready (+0x1a9) and
// has pieces pending ([+0x190,+0x198), 0x40 bytes each) or a change not yet taken (+0x1a8); without a ready component
// the game goes on to eReady (Steam 1.0.145, the service update's state 4 case). What a piece is is not known: only its
// flag (+0x18), its object (+0x10) and that object's class are printed.
//
// The component's bake job is printed with it: its update turns the request byte (+0x1d4) into a new bake and sets the
// changed flag, which it clears itself once the job ([[+0xe8]+8]) has done +0x20 of +0x3c pieces, its state +0x38 is not
// 2 and +0x18 is 1. These are read only where every one of kJobPatterns matches once, so a second report of a wait held
// by a bake is taken even when nothing the change waits on has moved: two samples show whether the job does.
//
// Each car in a decal wait also gets its livery id and its decals as set:area. In eWaitForVehicleComponent (3) the
// report says which of the four things the state waits for is unmet: the decal component found (service+0x8), ready,
// no pending piece or changed flag, and the service's "body" entry resolving. A bake job also gets its result as it is in
// memory now ([job+0x10]) beside the copy its poll callback made, and the callback's +0x39. A value that cannot be read
// is "not read", never no.
//
// The objects are read only where the manager's update and its state test match once in the running game, and the camera
// string only where its test does too; a manager whose change, main scene states or main scene class are not what they
// can be is not read at all.

namespace runtime::scene_change {

namespace th = runtime::team_hq;
namespace ms = runtime::menu_scene;
namespace sl = runtime::session_loader;

inline constexpr th::Pattern kUpdatePattern = {"the scene manager's update", "49 89 CC 8B 41 20 8D 48 FF 83 F9 03"};
inline constexpr th::Pattern kStateTestPattern = {
    "the pending switch's state test", "41 F7 84 24 30 01 00 00 FD FF FF FF 75 ?? 41 F7 84 24 34 01 00 00 FD FF FF FF 0F 84"};
inline constexpr th::Pattern kCameraPattern = {"the pending camera change",
                                               "4D 8B 84 24 B8 71 00 00 4D 85 C0 0F 84 ?? ?? ?? ?? 41 80 38 00 0F 84"};

inline constexpr th::Pattern kBakePattern = {
    "the decal service's bake wait",
    "48 8B 4E 08 48 85 C9 0F 84 ?? ?? ?? ?? 80 B9 A9 01 00 00 00 0F 84 ?? ?? ?? ?? 48 8B 81 90 01 00 00 48 3B 81 98 01 00 "
    "00 0F 85 ?? ?? ?? ?? 80 B9 A8 01 00 00 00 0F 85"};

// The decal component's update (Steam 1.0.145 0x142a980b0), in the parts that name each field printed below.
inline constexpr th::Pattern kJobPatterns[] = {
    {"the decal component's bake request", "41 80 BC 24 D4 01 00 00 00 0F 84 ?? ?? ?? ?? 48 83 78 08 00 74"},
    {"the decal component's bake flags", "41 C6 84 24 A8 01 00 00 01 41 F6 84 24 D0 01 00 00 04"},
    {"the decal component's applied byte", "41 C6 84 24 A8 01 00 00 00 41 C6 84 24 D5 01 00 00 00 80 3D ?? ?? ?? ?? 01"},
    {"the decal component's vehicle",
     "45 0F B6 84 24 81 00 00 00 48 8D 0D ?? ?? ?? ?? 48 8D 15 ?? ?? ?? ?? E8 ?? ?? ?? ?? 41 C6 84 24 D4 01 00 00 00 41 80 "
     "BC 24 A8 01 00 00 00"},
    {"the decal bake job's progress",
     "49 8B 84 24 E8 00 00 00 48 8B 40 08 48 8B 48 20 8B 50 3C 48 39 D1 75 ?? 0F B6 48 38 80 F9 02 74 ?? 8B 78 1C F7 C7 EF "
     "FF FF FF"},
    {"the decal bake job's end", "0F B6 48 38 80 F9 02 74 ?? 80 78 18 01 75 ?? 41 C6 84 24 A8 01 00 00 00"},
};

// What state 3 waits for, in the decal service's update (Steam 1.0.145 0x141436bcf), and its "body" lookup
// (0x141437f90). Each matched once on Steam 1.0.141 and 1.0.145.
inline constexpr th::Pattern kPartPatterns[] = {
    {"the decal service's component wait",
     "4C 8B 4E 08 4D 85 C9 0F 84 ?? ?? ?? ?? 41 80 B9 80 00 00 00 00 0F 84 ?? ?? ?? ?? 41 80 B9 A9 01 00 00 00 0F 84"},
    {"the decal service's pending pieces wait", "49 8B B9 90 01 00 00 4D 8B B1 98 01 00 00 41 0F B6 99 A8 01 00 00"},
};
inline constexpr th::Pattern kBodyPattern = {
    "the decal service's body lookup",
    "48 8B 81 E8 01 00 00 48 85 C0 0F 84 ?? ?? ?? ?? 48 8B 40 28 48 85 C0 0F 84 ?? ?? ?? ?? 48 8B 70 30 48 85 F6 0F 84 ?? ?? "
    "?? ?? 48 8D 0D"};
// Its name argument, `lea rcx, ["body"]`.
constexpr uint64_t kBodyNameLea = 42;
// The game's table of names, in the function that turns a name into the number the lookup compares.
inline constexpr th::Pattern kNamesPattern = {"the game's name table", "4C 8B 1D ?? ?? ?? ?? 89 C9 49 0F AF 4B 10 48 89 D6"};
// From kTicketPatterns[0] to the `lea rax, [poll callback]` of the same function.
constexpr uint64_t kPollLea = 0x21;

// The bake's start (Steam 1.0.145 0x143c796a0): it sets the job's state 2, counts the submission at +0x3c and may make a
// completion object with an event at +0x8, which the component keeps at +0x1b0. Each matched once on Steam
// 1.0.141 and 1.0.145. Who then sets the job's end flag has not been read.
inline constexpr th::Pattern kTicketPatterns[] = {
    {"the decal bake's start state", "B0 02 86 41 38 84 C0 74"},
    {"the decal bake's submission count", "B8 01 00 00 00 F0 0F C1 43 3C FF C0"},
    {"the decal bake's completion event",
     "BA 38 00 00 00 41 B8 08 00 00 00 4C 89 E1 FF 50 18 49 89 C6 48 85 C0 74 ?? 48 8D 05 ?? ?? ?? ?? 49 89 06 31 C9 BA 01 00 "
     "00 00 45 31 C0 45 31 C9 FF 15 ?? ?? ?? ?? 49 89 46 08"},
    {"the decal component's completion object", "49 8B BC 24 B8 01 00 00 C4 C1 78 29 84 24 B0 01 00 00"},
};

constexpr uint64_t kComponentFence = 0x1b0;
constexpr uint64_t kFenceEvent = 0x8;
constexpr uint64_t kFenceQueued = 0x10;
constexpr uint64_t kFenceWord = 0x30;
constexpr size_t kJobWords = 8;

constexpr uint64_t kCamera = 0x71b8;
constexpr uint8_t kStatePreload = 2;
constexpr uint8_t kStatePart = 3;
constexpr uint8_t kStateBake = 4;
constexpr uint64_t kServiceComponent = 0x8;
constexpr uint64_t kComponentChanged = 0x1a8;
constexpr uint64_t kComponentReady = 0x1a9;
constexpr uint64_t kPendingBegin = 0x190;
constexpr uint64_t kPendingStride = 0x40;
constexpr uint64_t kPieceObject = 0x10;
constexpr uint64_t kPieceFlag = 0x18;
constexpr uint64_t kComponentVehicle = 0x81;
constexpr uint64_t kComponentFlags = 0x1d0;
constexpr uint64_t kComponentRequest = 0x1d4;
constexpr uint64_t kComponentApplied = 0x1d5;
constexpr uint64_t kComponentBaker = 0xe8;
constexpr uint64_t kBakerJob = 0x8;
constexpr uint64_t kServiceBodies = 0x1e8;
constexpr uint64_t kBodiesOwner = 0x28;
constexpr uint64_t kBodiesMap = 0x30;
constexpr uint64_t kMapBegin = 0x28;
constexpr uint64_t kMapInfo = 0x30;
constexpr uint64_t kMaxBodies = 4096;
constexpr uint64_t kNamesBegin = 0x18;
constexpr uint64_t kNamesEnd = 0x20;
constexpr uint64_t kMaxNames = 1u << 20;
constexpr size_t kNameChunk = 256;
constexpr int kNameChain = 16;
constexpr uint64_t kJobResult = 0x10;
constexpr uint64_t kJobPolled = 0x39;
constexpr uint64_t kJobFlag = 0x18;
constexpr uint64_t kJobError = 0x1c;
constexpr uint64_t kJobDone = 0x20;
constexpr uint64_t kJobState = 0x38;
constexpr uint64_t kJobTotal = 0x3c;
constexpr size_t kMaxPending = 256;
constexpr size_t kShownPieces = 8;
// The pieces a poll reads; the rest are for the report.
constexpr size_t kPolledPieces = 3;
constexpr uint64_t kPendingMs = 30000;
constexpr uint64_t kGapMs = 30000;
constexpr int kReportsPerChange = 2;
constexpr int kMaxReports = 4;
constexpr size_t kItems = 12;
constexpr size_t kCameraMax = 47;
constexpr size_t kMissingPaths = 3;
constexpr size_t kPathMax = 95;
constexpr size_t kLineMax = 512;

enum class Kind : uint8_t { main_scene, object, car, driver };

struct Item {
    Kind kind = Kind::main_scene;
    bool single = false;
    size_t index = 0;
    th::Part part;
    int car = -1;
};

struct Piece {
    bool read = false;
    uint8_t flag = 0;
    uint64_t object = 0, vtable = 0;
};

struct Job {
    bool wanted = false, fields = false, linked = false, read = false;
    uint8_t vehicle = 0, request = 0, applied = 0, state = 0, flag = 0;
    uint32_t flags = 0, total = 0, error = 0;
    uint64_t at = 0, done = 0;
    // The job's and its baker's first words, for its owner and listeners, and the completion object.
    bool extra = false, words_read = false, fence_read = false;
    uint64_t baker = 0, words[kJobWords] = {}, vtables[kJobWords] = {};
    bool pointer[kJobWords] = {};
    uint64_t fence = 0, event = 0, queued = 0;
    uint32_t word = 0;
    int signalled = -1;
    // The poll callback's +0x39, and the result it copies to +0x18, +0x1c and +0x20, read where it is now.
    bool polled_read = false, live_read = false;
    uint8_t polled = 0;
    uint32_t live_done = 0, live_error = 0;
    uint64_t live_submission = 0;
};

// The game log's count of one vehicle's bake lines, or -1 where it is not known.
struct Bake {
    Job job;
    int64_t skipped = -1, errors = -1;
    bool read = false;
    uint64_t component = 0;
    uint8_t ready = 0, changed = 0;
    size_t pending = 0;
    Piece piece[kShownPieces];
    // 1 yes, 0 no, -1 not read.
    int found = -1, body = -1;
    char material[runtime::decal_body::NAME_MAX_CHARS] = {};
    runtime::decal_body::Handle resource;
};

enum class Camera { unavailable, unread, none, pending };

struct Look {
    bool report = false;
    bool read = false;
    uint32_t change = 0;
    int fade_required = -1, cutscene = -1;
    th::Fade fade = th::Fade::unread;
    uint32_t fade_state = 0;
    Camera camera = Camera::unavailable;
    char camera_name[kCameraMax + 1] = {};
    size_t unread = 0, busy = 0, got = 0, cars_got = 0;
    Item item[kItems];
    th::Car cars[th::kShownCars];
    Bake bake[th::kShownCars];
    // The name table is read once a look: -1 not yet, 0 not read, 1 `body_id` holds.
    int body_name = -1;
    uint32_t body_id = 0;
};

// What of the reading this copy of the game has proven.
struct Copy {
    th::Image image;
    bool camera = false, cars = false, decals = false, bake = false, job = false, ticket = false, ticket_unmatched = false;
    bool parts = false, live = false;
    // Where the game's name table pointer is, and the number it gives "body".
    uint64_t names = 0;
};

// The address a `disp32` at `at + before` points at, for an instruction that ends with it; 0 where it cannot be read.
template <class Read> uint64_t rip_target(Read &read, uint64_t at, uint64_t before)
{
    int32_t disp = 0;
    return at && ms::fetch(read, at + before, disp) ? at + before + 4 + int64_t(disp) : 0;
}

// Whether the `lea` at `at` leads, through its jump, to the poll callback that copies the 16 bytes at [job+0x10] to
// job+0x18 (Steam 1.0.145 0x151e27b20, outside the section patterns are scanned in).
template <class Read> bool poll_proven(Read &read, uint64_t at)
{
    uint8_t lea[3] = {}, jump = 0, code[34] = {};
    if (!ms::fetch(read, at, lea) || lea[0] != 0x48 || lea[1] != 0x8d || lea[2] != 0x05)
        return false;
    const uint64_t thunk = rip_target(read, at, 3);
    if (!thunk || !ms::fetch(read, thunk, jump) || jump != 0xe9)
        return false;
    const uint64_t body = rip_target(read, thunk, 1);
    if (!body || !ms::fetch(read, body, code))
        return false;
    constexpr int want[34] = {0x48, 0x83, 0xec, 0x28, 0x48, 0x8b, 0x41, 0x10, 0xc5, 0xf8, 0x10, 0x00,
                              0xc5, 0xf8, 0x11, 0x41, 0x18, 0x48, 0x8b, 0x41, 0x20, 0x8b, 0x51, 0x3c,
                              0x48, 0x39, 0xd0, 0x75, -1,   0x44, 0x0f, 0xb6, 0x41, 0x39};
    for (size_t i = 0; i < sizeof code; i++)
        if (want[i] >= 0 && code[i] != want[i])
            return false;
    return true;
}

constexpr uint32_t name_hash(const char *text)
{
    uint32_t h = 5381;
    for (; *text; text++)
        h = h * 33 + uint8_t(*text);
    return h;
}

// The number the game's name table (`names` holds its pointer) gives "body"; false where it cannot be read or has none.
template <class Read> bool read_body_id(Read &read, uint64_t names, uint32_t &id)
{
    struct Entry {
        uint32_t hash, pad;
        uint64_t node;
    };
    struct Node {
        uint64_t next;
        uint32_t id;
        char name[5];
    };
    uint64_t table = 0, begin = 0, end = 0;
    if (!names || !ms::fetch(read, names, table) || !table || !ms::fetch(read, table + kNamesBegin, begin) ||
        !ms::fetch(read, table + kNamesEnd, end) || !begin || end < begin || (end - begin) % sizeof(Entry) ||
        (end - begin) / sizeof(Entry) > kMaxNames)
        return false;
    const uint64_t total = (end - begin) / sizeof(Entry);
    Entry chunk[kNameChunk];
    for (uint64_t first = 0; first < total; first += kNameChunk) {
        const size_t n = size_t(total - first < kNameChunk ? total - first : kNameChunk);
        if (!read(begin + first * sizeof(Entry), chunk, n * sizeof(Entry)))
            return false;
        for (size_t i = 0; i < n; i++) {
            if (chunk[i].hash != name_hash("body"))
                continue;
            uint64_t at = chunk[i].node;
            for (int step = 0; at && step < kNameChain; step++) {
                Node node{};
                if (!read(at, &node, offsetof(Node, name) + sizeof node.name))
                    break;
                if (!std::memcmp(node.name, "body", sizeof node.name)) {
                    id = node.id;
                    return true;
                }
                at = node.next;
            }
        }
    }
    return false;
}

// The material's bodies behind the service, and whether its lookup of "body" gives an entry, as the game's does: a
// missing link in the chain is no. Without an id only the slots are counted.
template <class Read> runtime::decal_body::Bodies read_bodies(Read &read, uint64_t service, const uint32_t *id)
{
    runtime::decal_body::Bodies out;
    uint64_t at = 0;
    for (uint64_t offset : {kServiceBodies, kBodiesOwner, kBodiesMap}) {
        if (!ms::fetch(read, (offset == kServiceBodies ? service : at) + offset, at))
            return out;
        if (!at) {
            out.entry = 0;
            out.counted = true;
            return out;
        }
    }
    uint64_t begin = 0, end = 0;
    if (!ms::fetch(read, at + kMapBegin, begin) || !ms::fetch(read, at + kMapInfo, end) || end < begin || (!begin && end) ||
        (end - begin) % 8 || (end - begin) / 8 > kMaxBodies)
        return out;
    out.map = true;
    out.slots = uint32_t((end - begin) / 8);
    bool found = false;
    for (uint64_t i = 0; i < (end - begin) / 8; i++) {
        uint8_t used = 0;
        uint64_t entry = 0, value = 0;
        uint32_t key = 0;
        if (!ms::fetch(read, end + i, used))
            return out;
        if (!used)
            continue;
        out.used++;
        if (found || !id)
            continue;
        if (!ms::fetch(read, begin + i * 8, entry) || !entry || !ms::fetch(read, entry, key))
            return out;
        if (key != *id)
            continue;
        found = true;
        if (ms::fetch(read, entry + 8, value))
            out.entry = value != 0;
    }
    out.counted = true;
    if (id && !found)
        out.entry = 0;
    return out;
}

template <class Read> int read_body(Read &read, uint64_t service, uint32_t id) { return read_bodies(read, service, &id).entry; }

template <class Read> void read_live(Read &read, Job &j)
{
    struct {
        uint32_t done, error;
        uint64_t submission;
    } result{};
    uint64_t at = 0;
    j.polled_read = ms::fetch(read, j.at + kJobPolled, j.polled);
    j.live_read = ms::fetch(read, j.at + kJobResult, at) && at && ms::fetch(read, at, result);
    if (j.live_read) {
        j.live_done = result.done;
        j.live_error = result.error;
        j.live_submission = result.submission;
    }
}

template <class Read> void read_ticket(Read &read, uint64_t component, Job &j)
{
    j.extra = true;
    j.words_read = j.at && ms::fetch(read, j.at, j.words);
    for (size_t i = 0; j.words_read && i < kJobWords; i++) {
        const uint64_t v = j.words[i];
        j.pointer[i] = v >= 0x10000 && v < 0x800000000000 && !(v % 8) && ms::fetch(read, v, j.vtables[i]);
    }
    j.fence_read =
        ms::fetch(read, component + kComponentFence, j.fence) &&
        (!j.fence || (ms::fetch(read, j.fence + kFenceEvent, j.event) && ms::fetch(read, j.fence + kFenceQueued, j.queued) &&
                      ms::fetch(read, j.fence + kFenceWord, j.word)));
}

template <class Read> void read_job(Read &read, uint64_t component, Job &j)
{
    j.wanted = true;
    j.fields =
        ms::fetch(read, component + kComponentVehicle, j.vehicle) && ms::fetch(read, component + kComponentFlags, j.flags) &&
        ms::fetch(read, component + kComponentRequest, j.request) && ms::fetch(read, component + kComponentApplied, j.applied);
    uint64_t baker = 0;
    j.linked = ms::fetch(read, component + kComponentBaker, baker) && (!baker || ms::fetch(read, baker + kBakerJob, j.at));
    j.baker = baker;
    j.read = j.linked && j.at && ms::fetch(read, j.at + kJobDone, j.done) && ms::fetch(read, j.at + kJobTotal, j.total) &&
             ms::fetch(read, j.at + kJobState, j.state) && ms::fetch(read, j.at + kJobFlag, j.flag) &&
             ms::fetch(read, j.at + kJobError, j.error);
}

template <class Read>
void read_bake(Read &read, uint64_t service, bool job, Bake &b, bool ticket = false, size_t shown = kPolledPieces)
{
    b = Bake{};
    uint64_t begin = 0, end = 0;
    if (!ms::fetch(read, service + kServiceComponent, b.component))
        return;
    b.found = b.component != 0;
    if (!b.component || !ms::fetch(read, b.component + kComponentReady, b.ready) ||
        !ms::fetch(read, b.component + kComponentChanged, b.changed) || !ms::fetch(read, b.component + kPendingBegin, begin) ||
        !ms::fetch(read, b.component + kPendingBegin + 8, end) || end < begin || (end - begin) % kPendingStride ||
        (end - begin) / kPendingStride > kMaxPending)
        return;
    b.read = true;
    if (job)
        read_job(read, b.component, b.job);
    if (job && ticket)
        read_ticket(read, b.component, b.job);
    b.pending = size_t((end - begin) / kPendingStride);
    for (size_t i = 0; i < b.pending && i < shown; i++) {
        Piece &p = b.piece[i];
        const uint64_t at = begin + i * kPendingStride;
        p.read = ms::fetch(read, at + kPieceFlag, p.flag) && ms::fetch(read, at + kPieceObject, p.object);
        if (p.read && p.object)
            ms::fetch(read, p.object, p.vtable);
    }
}

template <class Read>
void add_item(Read &read, const Copy &copy, Kind kind, bool single, size_t index, uint64_t at, const th::Part &p, Look &l)
{
    if (!th::busy(p))
        return;
    l.busy++;
    if (l.got == kItems)
        return;
    Item &item = l.item[l.got++];
    item = Item{kind, single, index, p, -1};
    if (kind != Kind::car || !copy.cars || l.cars_got == th::kShownCars)
        return;
    th::Car &c = l.cars[l.cars_got];
    c = th::Car{};
    c.index = index;
    c.single = single;
    th::read_car(read, at, copy.decals, c);
    Bake &b = l.bake[l.cars_got];
    b = Bake{};
    if (copy.bake && c.decal.service_read && c.decal.state == kStateBake) {
        read_bake(read, c.decal.service, copy.job, b, copy.ticket, l.report ? kShownPieces : kPolledPieces);
        if (l.report && copy.live && b.job.read)
            read_live(read, b.job);
    } else if (l.report && copy.parts && c.decal.service_read && c.decal.state == kStatePart) {
        read_bake(read, c.decal.service, false, b, false, kShownPieces);
        auto typed = [&](uint64_t at, auto &to) { return ms::fetch(read, at, to); };
        runtime::decal_body::material(typed, c.decal.service, b.material);
        b.resource = runtime::decal_body::handle(typed, c.decal.service);
        if (l.body_name < 0)
            l.body_name = read_body_id(read, copy.names, l.body_id) ? 1 : 0;
        if (l.body_name == 1)
            b.body = read_body(read, c.decal.service, l.body_id);
    }
    item.car = int(l.cars_got++);
}

template <class Read> void add_single(Read &read, const Copy &copy, Kind kind, uint64_t at, Look &l)
{
    th::Part p;
    th::read_part(read, at, kind != Kind::main_scene, p);
    if (!p.read)
        l.unread++;
    else
        add_item(read, copy, kind, true, 0, at, p, l);
}

template <class Read> void add_list(Read &read, const Copy &copy, Kind kind, uint64_t field, uint64_t stride, Look &l)
{
    uint64_t begin = 0, end = 0;
    if (!ms::fetch(read, field, begin) || !ms::fetch(read, field + 8, end) || end < begin || (!begin && end) ||
        (end - begin) % stride || (end - begin) / stride > th::kMaxParts) {
        l.unread++;
        return;
    }
    for (size_t i = 0; i < size_t((end - begin) / stride); i++) {
        th::Part p;
        th::read_part(read, begin + i * stride, true, p);
        if (!p.read)
            l.unread++;
        else
            add_item(read, copy, kind, false, i, begin + i * stride, p, l);
    }
}

template <class Read> void read_camera(Read &read, uint64_t manager, Look &l)
{
    uint64_t text = 0;
    char c = 0;
    l.camera = Camera::unread;
    if (!ms::fetch(read, manager + kCamera, text))
        return;
    if (!text || (ms::fetch(read, text, c) && !c)) {
        l.camera = Camera::none;
        return;
    }
    size_t n = 0;
    while (n < kCameraMax && ms::fetch(read, text + n, c) && c)
        l.camera_name[n++] = c >= 0x20 && c < 0x7f && c != '"' ? c : '?';
    l.camera_name[n] = 0;
    if (n)
        l.camera = Camera::pending;
}

// False where the change, the main scene's states or its class are not what a scene manager's can be.
template <class Read> bool read_manager(Read &read, uint64_t manager, const th::Image &image, uint32_t &change, th::Part &main)
{
    th::read_part(read, manager + th::kMainPart, false, main);
    return ms::fetch(read, manager + ms::kChange, change) && change <= th::kFadeOut && main.read && main.state <= 3 &&
           main.wanted <= 3 && main.vtable_read && main.vtable >= image.base && main.vtable - image.base < image.size;
}

template <class Read> bool switch_pending(Read &&read, uint64_t manager, const th::Image &image)
{
    uint32_t change = 0;
    th::Part main;
    return image.proven && manager && read_manager(read, manager, image, change, main) && change == th::kPendingSwitch;
}

// `report` is set only for the look a report is written from: a poll makes none of the decal wait's extra reads.
template <class Read> void read_look(Read &&read, uint64_t manager, const Copy &copy, Look &l, bool report = false)
{
    l = Look{};
    l.report = report;
    if (!copy.image.proven || !manager)
        return;
    th::Part main;
    if (!read_manager(read, manager, copy.image, l.change, main))
        return;
    l.read = true;
    l.fade_required = ms::byte_at(read, manager + th::kFadeRequired);
    l.cutscene = ms::byte_at(read, manager + th::kPendingCutscene);
    uint64_t owner = 0, fade = 0;
    if (ms::fetch(read, manager + th::kFadeOwner, owner) && owner && ms::fetch(read, owner + th::kFade, fade)) {
        if (!fade)
            l.fade = th::Fade::none;
        else if (ms::fetch(read, fade + th::kFadeState, l.fade_state))
            l.fade = th::Fade::read;
    }
    if (copy.camera)
        read_camera(read, manager, l);
    add_item(read, copy, Kind::main_scene, true, 0, manager + th::kMainPart, main, l);
    add_list(read, copy, Kind::object, manager + th::kObjects, th::kObjectStride, l);
    add_single(read, copy, Kind::car, manager + th::kCarPart, l);
    add_list(read, copy, Kind::car, manager + th::kCars, th::kCarStride, l);
    add_single(read, copy, Kind::driver, manager + th::kDriverPart, l);
    add_list(read, copy, Kind::driver, manager + th::kDrivers, th::kDriverStride, l);
}

// `count(vehicle, skipped, errors)` answers from the game log, false where it has no count.
template <class Count> void add_counts(Look &l, Count &&count)
{
    for (size_t i = 0; i < l.cars_got; i++) {
        Bake &b = l.bake[i];
        uint32_t skipped = 0, errors = 0;
        if (b.read && b.job.wanted && b.job.fields && count(uint32_t(b.job.vehicle), skipped, errors)) {
            b.skipped = skipped;
            b.errors = errors;
        }
    }
}

constexpr int event_code(bool auto_reset, bool signalled) { return (auto_reset ? 2 : 0) + (signalled ? 1 : 0); }

// `signalled(handle)` is the event_code of the event, or -1 where it cannot say or the handle is no event. It must not
// wait: a wait takes an auto reset event's signal from whoever it was meant for.
template <class Signalled> void add_events(Look &l, Signalled &&signalled)
{
    for (size_t i = 0; i < l.cars_got; i++) {
        Job &j = l.bake[i].job;
        if (l.bake[i].read && j.extra && j.fence_read && j.fence && j.event)
            j.signalled = signalled(j.event);
    }
}

// The job's first words name its owner and listeners by their classes; no other bytes are shown.
inline void ticket_detail(stall_order::Out &o, const Job &j, const th::Image &image)
{
    if (!j.extra)
        return;
    o.put("\n        bake job owner: baker 0x%llx", (unsigned long long)j.baker);
    if (!j.words_read)
        o.put(", job words not readable");
    else
        for (size_t i = 0; i < kJobWords; i++) {
            o.put(", +0x%zx", i * 8);
            th::parameter_text(o, j.words[i], j.pointer[i]);
            const uint64_t vtable = j.vtables[i];
            if (j.pointer[i] && vtable >= image.base && vtable - image.base < image.size)
                o.put(" (F1_25.exe+0x%llx)", (unsigned long long)(vtable - image.base));
        }
    o.put("\n        bake completion [component+0x1b0]: ");
    if (!j.fence_read)
        o.put("not readable");
    else if (!j.fence)
        o.put("none");
    else
        o.put("0x%llx, event 0x%llx %s, +0x10 0x%llx, +0x30 %u", (unsigned long long)j.fence, (unsigned long long)j.event,
              j.signalled == 0   ? "(manual reset) not signalled: the step it waits on has not finished"
              : j.signalled == 1 ? "(manual reset) signalled"
              : j.signalled == 2 ? "(auto reset) not signalled"
              : j.signalled == 3 ? "(auto reset) signalled"
                                 : "state not known",
              (unsigned long long)j.queued, j.word);
}

inline void job_detail(stall_order::Out &o, const Bake &b)
{
    const Job &j = b.job;
    if (!j.wanted)
        return;
    if (j.fields)
        o.put(", vehicle +0x81 %u, request +0x1d4 %u, +0x1d5 %u, +0x1d0 0x%x", unsigned(j.vehicle), unsigned(j.request),
              unsigned(j.applied), unsigned(j.flags));
    else
        o.put(", request fields not readable");
    if (!j.linked)
        o.put(", job [[+0xe8]+8] not readable");
    else if (!j.at)
        o.put(", job [[+0xe8]+8] none");
    else if (!j.read)
        o.put(", job [[+0xe8]+8] 0x%llx not readable", (unsigned long long)j.at);
    else
        o.put(", job [[+0xe8]+8] 0x%llx: +0x20 %llu, +0x3c %u, +0x38 %u, +0x18 %u, +0x1c 0x%x", (unsigned long long)j.at,
              (unsigned long long)j.done, j.total, unsigned(j.state), unsigned(j.flag), j.error);
    if (b.skipped >= 0)
        o.put(", log lines since the game started: Bake skipped %lld, getLastError %lld", (long long)b.skipped,
              (long long)b.errors);
}

inline const char *yes_no(int v) { return v < 0 ? "not read" : v ? "yes" : "no"; }

// A decal car's livery and decals, and in state 3 what that state still waits for.
inline void decal_lines(stall_order::Out &o, const th::Car &c, const Bake &b)
{
    const sl::DecalWait &d = c.decal;
    if (!d.service_read || d.state < kStatePreload || d.state > kStateBake)
        return;
    o.put("      livery id %u, decals as set:area:", unsigned(d.livery));
    if (!d.list_read)
        o.put(" not read");
    else if (!d.total)
        o.put(" none listed");
    for (size_t i = 0; d.list_read && i < d.read; i++) {
        if (!d.decal[i].read) {
            o.put(" not read");
            continue;
        }
        uint16_t set = 0;
        uint32_t area = 0;
        sl::decal_ids(d.decal[i], set, area);
        if (set == sl::kNoDecalSet)
            o.put(" none:%u", unsigned(area));
        else
            o.put(" %u:%u", unsigned(set), unsigned(area));
    }
    if (d.list_read && d.read < d.total)
        o.put(" and %zu more", d.total - d.read);
    o.put("\n");
    if (d.state != kStatePart)
        return;
    o.put("      state 3 waits for: decal component found: %s; ready +0x1a9: %s; no pending piece or changed flag: ",
          yes_no(b.found), yes_no(b.read ? b.ready != 0 : -1));
    o.put("%s", yes_no(b.read ? !b.pending && !b.changed : -1));
    o.put("; \"body\" entry resolves: %s\n", yes_no(b.body));
    if (b.material[0])
        o.put("      material '%s', handle +0x1e8 0x%llx, handle+0x28 0x%llx\n", b.material,
              (unsigned long long)b.resource.handle, (unsigned long long)b.resource.resource);
}

// Which of the car's own decals a pending piece's object is, where it is one of them.
inline void piece_decal(stall_order::Out &o, const th::Car &c, uint64_t object)
{
    const sl::DecalWait &d = c.decal;
    for (size_t i = 0; object && d.list_read && i < d.read; i++)
        if (d.decal[i].read && d.decal[i].object == object) {
            uint16_t set = 0;
            uint32_t area = 0;
            sl::decal_ids(d.decal[i], set, area);
            if (set == sl::kNoDecalSet)
                o.put(", decal #%zu (set:area none:%u)", i, unsigned(area));
            else
                o.put(", decal #%zu (set:area %u:%u)", i, unsigned(set), unsigned(area));
            return;
        }
}

inline void live_detail(stall_order::Out &o, const Job &j)
{
    if (!j.wanted || !j.read)
        return;
    o.put("      bake result now [job+0x10]: ");
    if (j.live_read)
        o.put("done %u, error 0x%x, submission %llu", j.live_done, j.live_error, (unsigned long long)j.live_submission);
    else
        o.put("not read");
    o.put("; poll +0x39: ");
    if (j.polled_read)
        o.put("%u\n", unsigned(j.polled));
    else
        o.put("not read\n");
}

inline void item_name(stall_order::Out &o, const Item &item)
{
    constexpr const char *names[] = {"main scene", "object", "car", "driver"};
    const char *name = names[size_t(item.kind)];
    if (item.kind == Kind::main_scene)
        o.put("the %s", name);
    else if (item.single)
        o.put("the single %s", name);
    else
        o.put("%s #%zu", name, item.index);
    if (item.part.id >= 0)
        o.put(" (id %d)", item.part.id);
}

inline void item_wait(stall_order::Out &o, const Look &l, const Item &item)
{
    const th::Car *c = item.car >= 0 ? &l.cars[item.car] : nullptr;
    const char *words = c && c->decal.service_read ? th::decal_wait_words(c->decal.state) : nullptr;
    const Bake *b = item.car >= 0 ? &l.bake[item.car] : nullptr;
    if (words)
        o.put("its decal service is %s", words);
    else if (c && c->decal.service_read && c->decal.state == kStateBake) {
        o.put("its decal service is baking the stickers");
        if (b->read && b->ready && b->pending)
            o.put(", %zu piece(s) still pending", b->pending);
        else if (b->read && b->ready && b->changed)
            o.put(", a change not yet taken");
    } else if (c && c->request_read)
        o.put("its vehicle request is in state %u %s", unsigned(c->request_state), sl::request_state_text(c->request_state));
    else if (c && c->object_read)
        o.put("its load is %s", th::load_name(c->load));
    else
        o.put("state %u %s, wanted %u %s", item.part.state, th::part_state_name(item.part.state), item.part.wanted,
              th::part_state_name(item.part.wanted));
}

// The distinct paths of the game's "Asset group not found" lines. A path with anything but a game path's characters is
// not kept.
struct Missing {
    size_t got = 0;
    bool more = false;
    bool busy = false; // the list was being written when a report asked for it
    char path[kMissingPaths][kPathMax + 1] = {};

    void clear() { *this = Missing{}; }

    static bool names_one(const char *text)
    {
        return text && !std::strncmp(text, "[game] ", 7) && std::strstr(text + 7, "Asset group not found");
    }

    void line(const char *text)
    {
        constexpr const char *kKey = "requested-path=\"";
        if (!names_one(text))
            return;
        const char *at = std::strstr(text + 7, kKey);
        if (!at)
            return;
        at += std::strlen(kKey);
        char found[kPathMax + 1] = {};
        size_t n = 0;
        for (; *at && *at != '"'; at++) {
            const char c = *at;
            const bool plain = (c >= 'a' && c <= 'z') || (c >= 'A' && c <= 'Z') || (c >= '0' && c <= '9') || c == '_' ||
                               c == '.' || c == '/' || c == '-';
            if (!plain)
                return;
            if (n < kPathMax)
                found[n++] = c;
        }
        if (*at != '"')
            return;
        if (!n)
            std::snprintf(found, sizeof found, "(an empty path)");
        for (size_t i = 0; i < got; i++)
            if (!std::strcmp(path[i], found))
                return;
        if (got == kMissingPaths)
            more = true;
        else
            std::memcpy(path[got++], found, sizeof found);
    }
};

// The line support quotes; false and an empty line where no change is pending. A car is named before any other object.
// waited_ms 0 leaves the time out.
inline bool summary(const Look &l, const char *scene, const Missing &missing, uint64_t waited_ms, char *out, size_t cap)
{
    stall_order::Out o(out, cap);
    if (!l.read || !l.change)
        return false;
    const Item *first = nullptr;
    for (size_t i = 0; i < l.got; i++)
        if (!first || (l.item[i].kind == Kind::car && first->kind != Kind::car))
            first = &l.item[i];
    o.put("%s waits for ", scene);
    if (first) {
        item_name(o, *first);
        o.put(": ");
        item_wait(o, l, *first);
        o.put(" (%zu object(s) not ready)", l.busy);
    } else
        o.put("%s: every object read is ready (change %u %s)", l.unread ? "something not readable" : "no object", l.change,
              th::transition_name(l.change));
    if (waited_ms)
        o.put(" after %llu s", (unsigned long long)(waited_ms / 1000));
    o.put("; asset groups not found:");
    for (size_t i = 0; i < missing.got; i++)
        o.put("%s %s", i ? "," : "", missing.path[i]);
    if (missing.busy)
        o.put(" busy");
    else if (!missing.got)
        o.put(" none seen");
    if (missing.more)
        o.put(" and more");
    return true;
}

inline size_t text(const Look &l, const Copy &copy, char *out, size_t cap)
{
    stall_order::Out o(out, cap);
    o.put("\n== Front end scene change (any scene's; read while the game runs)\n");
    if (!copy.image.proven) {
        o.put("  not available on this copy\n");
        return o.size();
    }
    if (!l.read) {
        o.put("  the scene manager is not readable\n");
        return o.size();
    }
    o.put("  change +0x20: %u %s, fade required +0x78: %d, fade state: ", l.change, th::transition_name(l.change),
          l.fade_required);
    if (l.fade == th::Fade::read)
        o.put("%u", l.fade_state);
    else
        o.put("%s", l.fade == th::Fade::none ? "no fade object" : "not readable");
    o.put("\n  pending cutscene +0x71a0: %d (does not hold the change)\n", l.cutscene);
    o.put("  pending camera change +0x71b8: ");
    if (l.camera == Camera::pending)
        o.put("\"%s\" (does not hold the change)\n", l.camera_name);
    else
        o.put("%s\n", l.camera == Camera::none     ? "none"
                      : l.camera == Camera::unread ? "not readable"
                                                   : "not available on this copy");
    o.put("  objects not ready: %zu", l.busy);
    if (l.unread)
        o.put(", %zu not readable", l.unread);
    o.put("\n");
    for (size_t i = 0; i < l.got; i++) {
        const Item &item = l.item[i];
        o.put("    ");
        item_name(o, item);
        o.put(": ");
        th::part_detail(o, item.part, copy.image);
        o.put("; waits: ");
        item_wait(o, l, item);
        o.put("\n");
        const Bake *b = item.car >= 0 ? &l.bake[item.car] : nullptr;
        if (b)
            decal_lines(o, l.cars[item.car], *b);
        if (!b || !b->read)
            continue;
        o.put("      decal component 0x%llx: ready +0x1a9 %u, changed +0x1a8 %u, pending +0x190: %zu",
              (unsigned long long)b->component, unsigned(b->ready), unsigned(b->changed), b->pending);
        job_detail(o, *b);
        ticket_detail(o, b->job, copy.image);
        o.put("\n");
        live_detail(o, b->job);
        for (size_t k = 0; k < b->pending && k < kShownPieces; k++) {
            const Piece &p = b->piece[k];
            if (!p.read) {
                o.put("        piece #%zu: not readable\n", k);
                continue;
            }
            o.put("        piece #%zu: flag +0x18 %u, object 0x%llx", k, unsigned(p.flag), (unsigned long long)p.object);
            if (p.vtable >= copy.image.base && p.vtable - copy.image.base < copy.image.size)
                o.put(", class F1_25.exe+0x%llx", (unsigned long long)(p.vtable - copy.image.base));
            piece_decal(o, l.cars[item.car], p.object);
            o.put("\n");
        }
    }
    if (l.got < l.busy)
        o.put("    (%zu more not ready)\n", l.busy - l.got);
    if (copy.ticket_unmatched)
        o.put("    bake job owner and completion: not available on this build\n");
    return o.size();
}

enum class Result { nothing, report, passed };

// Takes every look at the manager, from one thread. A look that could not read the manager changes nothing.
class Wait {
public:
    Result look(const Look &l, const Copy &copy, const char *scene, uint64_t now)
    {
        if (!l.read)
            return Result::nothing;
        if (!l.change) {
            const bool was_long = since_ && now - since_ >= kPendingMs;
            if (was_long)
                passed_ms_ = now - since_;
            since_ = 0;
            seen_count_ = 0;
            return was_long ? Result::passed : Result::nothing;
        }
        if (!since_) {
            since_ = now;
            reports_ = 0;
            seen_count_ = 0;
            last_[0] = 0;
        }
        std::snprintf(scene_, sizeof scene_, "%s", scene);
        Seen next[kItems];
        uint64_t signature = l.change;
        bool settled = false, baking = false;
        stall_order::Out names(l.got ? last_ : nullptr, sizeof last_);
        for (size_t i = 0; i < l.got; i++) {
            const Item &item = l.item[i];
            Seen &s = next[i];
            s.key = uint64_t(item.kind) << 48 | uint64_t(item.single) << 40 | uint64_t(item.index) << 16 | uint16_t(item.part.id);
            s.since = now;
            for (size_t k = 0; k < seen_count_; k++)
                if (seen_[k].key == s.key)
                    s.since = seen_[k].since;
            if (now - s.since >= kPendingMs) {
                settled = true;
                const th::Car *c = item.car >= 0 ? &l.cars[item.car] : nullptr;
                const Bake *b = item.car >= 0 ? &l.bake[item.car] : nullptr;
                baking = baking || (b && b->read && b->job.wanted && b->ready && b->changed);
                for (uint64_t v :
                     {s.key, uint64_t(b && b->read ? b->pending : 0), uint64_t(b && b->read ? b->changed : 0),
                      uint64_t(item.part.state), uint64_t(item.part.wanted), uint64_t(c && c->object_read ? c->load : 0xff),
                      uint64_t(c && c->request_read ? c->request_state : 0xff),
                      uint64_t(c && c->decal.service_read ? c->decal.state : 0xff)})
                    signature = (signature ^ v) * 1099511628211u;
            }
            if (i < 4) {
                names.put("%s", i ? ", " : "");
                item_name(names, item);
                if (item.part.vtable_read && item.part.vtable >= copy.image.base &&
                    item.part.vtable - copy.image.base < copy.image.size)
                    names.put(" of class F1_25.exe+0x%llx", (unsigned long long)(item.part.vtable - copy.image.base));
            }
        }
        for (size_t i = 0; i < l.got; i++)
            seen_[i] = next[i];
        seen_count_ = l.got;
        now_signature_ = signature;
        if (now - since_ < kPendingMs || reports_ >= kReportsPerChange || total_ >= kMaxReports)
            return Result::nothing;
        if (!reports_ || (now - taken_at_ >= kGapMs && (baking || (settled && signature != signature_))))
            return Result::report;
        return Result::nothing;
    }

    void taken(uint64_t now)
    {
        reports_++;
        total_++;
        taken_at_ = now;
        signature_ = now_signature_;
    }

    // Forgets the change being timed: a running session has no front end.
    void reset()
    {
        since_ = 0;
        seen_count_ = 0;
    }

    int index() const { return reports_ + 1; }

    uint64_t pending(uint64_t now) const { return since_ ? now - since_ : 0; }

    // closed: the game was closing, which ends a change that never got through.
    size_t passed_line(char *out, size_t cap, bool closed) const
    {
        stall_order::Out o(out, cap);
        o.put("[stall] scene change %s after %llu s%s (%s); last not ready: %s", closed ? "still waiting" : "got through",
              (unsigned long long)(passed_ms_ / 1000), closed ? " when the game was closed" : "", scene_,
              last_[0] ? last_ : "no object was seen");
        return o.size();
    }

private:
    struct Seen {
        uint64_t key = 0, since = 0;
    };
    Seen seen_[kItems] = {};
    size_t seen_count_ = 0;
    uint64_t since_ = 0, passed_ms_ = 0, taken_at_ = 0, signature_ = 0, now_signature_ = 0;
    int reports_ = 0, total_ = 0;
    char last_[320] = {};
    char scene_[32] = {};
};

}
