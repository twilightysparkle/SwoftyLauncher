#pragma once

#include "core/diagnostics/crash/stall_order_logic.hpp"

#include <algorithm>
#include <cstddef>
#include <cstdint>
#include <cstdio>
#include <cstring>

// The game's asset file loader and the PC's memory, for the load-stall report (asset_loader.cpp).
//
// A global holds the resource module and its +0x58 the loader (Game_EgoErpLoader). The loader's thread "NeERPLoader" steps
// through +0x3f0: 1 reads a file, 2 waits and then tries the same resource again, 3 has nothing in hand, 4 is a failed read.
//
// State 2 without a swap (+0x3f8) has no memory for the resource at +0x368. With the resource's status (+0x22) at 0 its own
// memory has not come. At 1 that is there, and the temporary memory (+0x0, EGO_ERP_TEMP) has no room for its pieces. An
// answer that says the memory was refused is dropped by the game, so the status stays 0. With a swap, the request at +0x3f8 names the resource at its +0x8. While that resource's status
// is not 0, its old data is still being released; once it is 0, the swap waits for memory as well. The game takes all
// temporary pieces of a resource or none, and writes no line while it waits.
//
// A message that wakes the loader while the old data is still being released makes it 0. A swap that ends with the message
// that its memory is there makes it 3. Neither takes the next request from the list +0x318..+0x320. A request goes to that
// list while a file (+0x330) or a swap is in hand, and else starts at once, so a list that is not empty with nothing in hand
// stays as it is until another request comes.
//
// A file in hand has the hash of its archive's path at +0x0 and its resources at +0x18 (+0x10 of them, +0x358 of the loader is
// the one in work). Files read whose resources are not all made yet are at +0x3d0..+0x3d8. Their +0x30 counts from the first
// resource on and stops at the first that is not ready, so it is that one's place and not the number that is ready.
//
// A resource has its name at +0x8, +0x20 pieces of 0x20 bytes from +0x38: memory, size (+0x8), kind (+0x10) and alignment
// (+0x14); the kinds 'temp', 'tmp0' and 'tmp1' go to the temporary memory. Its +0x10 points past the 16
// characters of its type's name. The status is 0 without memory, 1 with it, 2 with its data read, 3 when it is ready, 4
// while it is unloaded and 5 after that. A resource the game could not make stays at 2: its error is dropped without a line.
//
// The manifest behind a second global names the archives: a robin-hood map at +0x1f8 from the hash to the place of the path's
// first token, the tokens at +0x1d8 (a word's place and the separator after it) and the words at +0x1c0 (assets.cpp).
//
// The manifest's map at +0x10 is from an asset group's hash to the place of its archives in the array at +0x58 (hashes at
// +0x8, their count at +0x18), the first in the low 32 bits and their number in the next 24 (assets.cpp). While the boot's
// load job runs, the resources not ready of that group's archives are listed, from the files the loader has in hand or has
// not finished. Requests that still wait have no decoded layout and are only counted.
//
// The temporary memory's size is +0xd8, its use +0x110 and +0x120 together (up to 16 KB too much on one kind of heap), and its
// largest free piece is in the root of the free tree (+0xf8), less the game's header (+0x108). It is not made before its first
// use (+0x128).
//
// The functions these fields were read from are the same, apart from call targets and rip-relative displacements, on
// Steam 1.0.141 (KB), EA App 1.0.141, Steam 1.0.145 and EA App 1.0.145.

namespace runtime::asset_loader {

// mov rax, [module]; mov rcx, [rax+18h]; lea rdx, ..; xor r9d, r9d; call ..; mov rax, rsi; add rsp, 20h
constexpr const char *kPattern =
    "48 8B 05 ?? ?? ?? ?? 48 8B 48 18 48 8D 15 ?? ?? ?? ?? 45 31 C9 E8 ?? ?? ?? ?? 48 89 F0 48 83 C4 20";
constexpr uint64_t kKbModule = 0x6ca5e28;

// mov [rcx+8], 104h; mov [rcx+10h], rdi; mov [rcx+18h], 0; lea rax, ..; mov [rcx], rax; mov r14, [manifest]; mov rax, [r14+208h]
constexpr const char *kManifestPattern = "48 C7 41 08 04 01 00 00 48 89 79 10 C6 41 18 00 48 8D 05 ?? ?? ?? ?? 48 89 01 4C 8B 35 "
                                         "?? ?? ?? ?? 49 8B 86 08 02 00 00";
constexpr uint64_t kKbManifest = 0x628f690;

constexpr uint64_t kLoader = 0x58;

constexpr uint64_t kTemp = 0x0;
constexpr uint64_t kThread = 0x210;
constexpr uint64_t kQueue = 0x318;
constexpr uint64_t kQueueEnd = 0x320;
constexpr uint64_t kFile = 0x330;
constexpr uint64_t kIndex = 0x358;
constexpr uint64_t kBlocked = 0x368;
constexpr uint64_t kPending = 0x3d0;
constexpr uint64_t kPendingEnd = 0x3d8;
constexpr uint64_t kState = 0x3f0;
constexpr uint64_t kSwap = 0x3f8;
constexpr uint64_t kSwapResource = 0x8;

constexpr uint64_t kArchive = 0x0;
constexpr uint64_t kResources = 0x10;
constexpr uint64_t kResourceList = 0x18;
constexpr uint64_t kDone = 0x30;

constexpr uint64_t kResourceName = 0x8;
constexpr uint64_t kResourceType = 0x10;
constexpr uint64_t kTypeEntry = 0x10;
constexpr uint64_t kPieces = 0x20;
constexpr uint64_t kStatus = 0x22;
constexpr uint64_t kPiece = 0x38;
constexpr uint64_t kPieceStep = 0x20;
constexpr uint64_t kPieceSize = 0x8;
constexpr uint64_t kPieceKind = 0x10;

constexpr uint64_t kHeapSize = 0xd8;
constexpr uint64_t kHeapTree = 0xf8;
constexpr uint64_t kHeapHeader = 0x108;
constexpr uint64_t kHeapUsed = 0x110;
constexpr uint64_t kHeapUsedMore = 0x120;
constexpr uint64_t kHeapMade = 0x128;

constexpr uint64_t kWords = 0x1c0;
constexpr uint64_t kTokens = 0x1d8;
constexpr uint64_t kTokenCount = 0x1e8;
constexpr uint64_t kNames = 0x1f8;
constexpr uint64_t kGroups = 0x10;
constexpr uint64_t kErps = 0x58;
constexpr uint64_t kErpData = 0x8;
constexpr uint64_t kErpCount = 0x18;

constexpr uint32_t kStopped = 0, kReading = 1, kWaiting = 2, kIdle = 3, kFailed = 4;
constexpr size_t kMaxPending = 4;
constexpr const char *kBootGroup = "asset_groups/ui_package/flow_boot.assetgroup";
constexpr size_t kMaxGroupArchives = 64;
constexpr size_t kMaxGroupFiles = 256;
constexpr size_t kMaxGroupLines = 20;
constexpr size_t kNameMax = 96;
constexpr size_t kTypeMax = 16;
constexpr size_t kArchiveMax = 200;
constexpr uint32_t kMaxResources = 65536;
constexpr uint8_t kReady = 3;

struct Files {
    bool read = false;
    uint64_t total = 0;
};

struct Resource {
    bool read = false;
    uint8_t status = 0;
    char name[kNameMax + 1] = {}, type[kTypeMax + 1] = {};
};

struct File {
    bool read = false, all_ready = false;
    uint32_t resources = 0, first = 0;
    char archive[kArchiveMax + 1] = {};
    Resource missing;
};

struct Heap {
    bool read = false, made = false;
    uint64_t size = 0, used = 0, largest = 0;
};

struct Blocked {
    bool sized = false;
    Resource resource;
    size_t pieces = 0, own_pieces = 0;
    uint64_t sum = 0, biggest = 0, own = 0;
};

enum Wait : uint8_t { Unknown, NoMemory, SwapNoMemory, SwapRelease };

struct Loader {
    bool read = false;
    uint32_t state = 0;
    uint64_t swap = 0, thread = 0;
    unsigned long thread_id = 0;
    Files queue, pending;
    File file, waiting[kMaxPending];
    bool file_read = false, in_hand = false;
    size_t shown = 0;
    Heap heap;
    Wait wait = Unknown;
    Blocked blocked;
};

template <class T, class Read> bool fetch(Read &read, uint64_t at, T &v)
{
    return at && at + sizeof(T) > at && read(at, &v, sizeof(T));
}

template <class Read> Files files(Read &read, uint64_t from, uint64_t to, uint64_t &begin)
{
    Files f;
    uint64_t end = 0;
    f.read = fetch(read, from, begin) && fetch(read, to, end) && end >= begin && (end - begin) % 8 == 0;
    f.total = f.read ? (end - begin) / 8 : 0;
    return f;
}

template <size_t N, class Read> void read_text(Read &read, uint64_t at, char (&out)[N])
{
    size_t n = 0;
    if (at)
        for (char c = 0; n + 1 < N && fetch(read, at + n, c) && c; n++)
            out[n] = c >= 0x20 && c < 0x7f ? c : '?';
    out[n] = 0;
}

template <class Read> Resource resource(Read &read, uint64_t at)
{
    Resource r;
    uint64_t name = 0, type = 0;
    r.read = fetch(read, at + kStatus, r.status);
    if (!r.read)
        return r;
    if (fetch(read, at + kResourceName, name))
        read_text(read, name, r.name);
    if (fetch(read, at + kResourceType, type) && type > kTypeEntry)
        read_text(read, type - kTypeEntry, r.type);
    return r;
}

// The value of a hash in one of the manifest's maps. A map keeps the distance from a key's own place in one byte per slot
// and sorts by it, so a smaller one ends the search, after 256 slots at the latest.
template <class Read> bool map_value(Read &read, uint64_t map, uint64_t hash, uint64_t &value)
{
    uint64_t mult = 0, slots = 0, info = 0, mask = 0;
    uint32_t inc = 0, shift = 0;
    if (!fetch(read, map + 0x10, mult) || !fetch(read, map + 0x18, slots) || !fetch(read, map + 0x20, info) ||
        !fetch(read, map + 0x30, mask) || !fetch(read, map + 0x40, inc) || !fetch(read, map + 0x44, shift) || !slots || !info ||
        !inc)
        return false;
    uint64_t h = hash * mult;
    h ^= h >> 33;
    uint64_t at = (h >> 5) & mask;
    uint32_t want = inc + ((uint32_t(h) & 0x1f) >> (shift & 0x1f));
    for (size_t i = 0; i < 256; i++, at++, want += inc) {
        uint8_t here = 0;
        uint64_t slot[2] = {};
        if (!fetch(read, info + at, here) || want > here)
            return false;
        if (want != here)
            continue;
        if (!fetch(read, slots + at * sizeof slot, slot))
            return false;
        if (slot[0] == hash) {
            value = slot[1];
            return true;
        }
    }
    return false;
}

// The archive's place in the token list, from the manifest's name map.
template <class Read> bool archive_token(Read &read, uint64_t manifest, uint64_t hash, uint32_t &token)
{
    uint64_t value = 0;
    if (!manifest || !map_value(read, manifest + kNames, hash, value))
        return false;
    token = uint32_t(value) & 0xffffff;
    return true;
}

template <class Read> bool archive_path(Read &read, uint64_t manifest, uint64_t hash, char (&out)[kArchiveMax + 1])
{
    uint32_t token = 0, count = 0;
    uint64_t tokens = 0, words = 0;
    if (!archive_token(read, manifest, hash, token) || !fetch(read, manifest + kTokens, tokens) || !tokens ||
        !fetch(read, manifest + kTokenCount, count) || !fetch(read, manifest + kWords, words) || !words)
        return false;
    size_t n = 0;
    for (; token < count && n < kArchiveMax; token++) {
        uint16_t t = 0;
        if (!fetch(read, tokens + uint64_t(token) * 2, t))
            return false;
        uint64_t word = words + uint64_t(t & 0x3fff) * 8;
        for (char c = 0; n < kArchiveMax; n++, word++) {
            if (!fetch(read, word, c))
                return false;
            if (!c)
                break;
            out[n] = c >= 0x20 && c < 0x7f ? c : '?';
        }
        if (t >> 14 == 3)
            return n != 0;
        if (n < kArchiveMax)
            out[n++] = "/._"[t >> 14];
    }
    return n == kArchiveMax;
}

template <class Read> void archive_name(Read &read, uint64_t manifest, uint64_t hash, char (&out)[kArchiveMax + 1])
{
    std::memset(out, 0, sizeof out);
    if (archive_path(read, manifest, hash, out))
        return;
    std::memset(out, 0, sizeof out);
    std::snprintf(out, sizeof out, "archive x%016llx", (unsigned long long)hash);
}

// The file's first resource that is not ready, looked for from where the game's own count stopped.
template <class Read> File file(Read &read, uint64_t manifest, uint64_t at)
{
    File f;
    uint64_t hash = 0, list = 0;
    if (!fetch(read, at + kArchive, hash))
        return f;
    archive_name(read, manifest, hash, f.archive);
    f.read = fetch(read, at + kResources, f.resources) && f.resources <= kMaxResources && fetch(read, at + kDone, f.first) &&
             f.first <= f.resources && fetch(read, at + kResourceList, list) && (list || !f.resources);
    if (!f.read)
        return f;
    for (; f.first < f.resources; f.first++) {
        uint64_t r = 0;
        uint8_t status = 0;
        if (!fetch(read, list + uint64_t(f.first) * 8, r) || !fetch(read, r + kStatus, status))
            return f;
        if (status != kReady) {
            f.missing = resource(read, r);
            return f;
        }
    }
    f.all_ready = true;
    return f;
}

template <class Read> Heap heap(Read &read, uint64_t at)
{
    Heap h;
    uint8_t made = 0;
    uint64_t more = 0, tree = 0, header = 0, free = 0;
    if (!fetch(read, at + kHeapMade, made))
        return h;
    if (!made) {
        h.read = true;
        return h;
    }
    h.made = true;
    h.read = fetch(read, at + kHeapSize, h.size) && fetch(read, at + kHeapUsed, h.used) &&
             fetch(read, at + kHeapUsedMore, more) && fetch(read, at + kHeapTree, tree) &&
             fetch(read, at + kHeapHeader, header) && (!tree || fetch(read, tree + 8, free));
    h.used += more;
    free = uint32_t(free >> 0x1c) & 0xfffffff0u;
    uint64_t lost = header + ((header + 15) & ~uint64_t(15)) + 16;
    h.largest = free > lost ? free - lost : 0;
    return h;
}

inline bool temporary(uint32_t kind) { return kind == 0x706d6574 || kind == 0x30706d74 || kind == 0x31706d74; }

template <class Read> void read_pieces(Read &read, uint64_t resource, Blocked &b)
{
    uint8_t pieces = 0;
    if (!fetch(read, resource + kPieces, pieces))
        return;
    for (uint64_t i = 0; i < pieces; i++) {
        uint64_t at = resource + kPiece + i * kPieceStep, size = 0;
        uint32_t kind = 0;
        if (!fetch(read, at + kPieceSize, size) || !fetch(read, at + kPieceKind, kind))
            return;
        if (!temporary(kind)) {
            b.own_pieces++;
            b.own += size;
            continue;
        }
        b.pieces++;
        b.sum += size;
        b.biggest = std::max(b.biggest, size);
    }
    b.sized = true;
}

// The resource at +0x368, and its pieces when the file in hand still names the same resource.
template <class Read> Blocked blocked(Read &read, uint64_t loader, uint64_t in_hand)
{
    Blocked b;
    uint64_t head[2] = {}, same[2] = {}, index = 0, list = 0, resource = 0;
    if (!fetch(read, loader + kBlocked, head))
        return b;
    read_text(read, head[1], b.resource.name);
    if (in_hand && fetch(read, loader + kIndex, index) && index < 0x100000 && fetch(read, in_hand + kResourceList, list) &&
        list && fetch(read, list + index * 8, resource) && resource && fetch(read, resource, same) &&
        std::memcmp(head, same, sizeof head) == 0) {
        b.resource = asset_loader::resource(read, resource);
        read_pieces(read, resource, b);
    }
    return b;
}

template <class Read> Wait swap_wait(Read &read, uint64_t swap, Blocked &b)
{
    uint64_t resource = 0;
    if (!fetch(read, swap + kSwapResource, resource) || !resource)
        return Unknown;
    b.resource = asset_loader::resource(read, resource);
    if (!b.resource.read)
        return Unknown;
    if (b.resource.status)
        return SwapRelease;
    read_pieces(read, resource, b);
    return SwapNoMemory;
}

// Reads the loader behind the module global, and the archives' names from the manifest behind the other one, which may be 0. A
// field that is not readable leaves its part unread.
template <class Read> void capture(Read &&read, uint64_t global, uint64_t manifest_global, Loader &l)
{
    l = Loader{};
    uint64_t manifest = 0;
    fetch(read, manifest_global, manifest);
    uint64_t module = 0, at = 0, temp = 0, in_hand = 0, begin = 0;
    if (!fetch(read, global, module) || !module || !fetch(read, module + kLoader, at) || !at ||
        !fetch(read, at + kState, l.state) || l.state > kFailed || !fetch(read, at + kSwap, l.swap))
        return;
    l.read = true;
    fetch(read, at + kThread, l.thread);
    l.queue = files(read, at + kQueue, at + kQueueEnd, begin);
    l.file_read = fetch(read, at + kFile, in_hand);
    l.in_hand = l.file_read && in_hand;
    if (l.in_hand)
        l.file = file(read, manifest, in_hand);
    l.pending = files(read, at + kPending, at + kPendingEnd, begin);
    for (uint64_t i = 0; i < l.pending.total && l.shown < kMaxPending; i++) {
        uint64_t info = 0;
        if (!fetch(read, begin + i * 8, info) || !info)
            break;
        l.waiting[l.shown++] = file(read, manifest, info);
    }
    if (fetch(read, at + kTemp, temp) && temp)
        l.heap = heap(read, temp);
    if (l.swap)
        l.wait = swap_wait(read, l.swap, l.blocked);
    else if (l.state == kWaiting) {
        l.wait = NoMemory;
        l.blocked = blocked(read, at, in_hand);
    }
}

inline const char *state_text(const Loader &l)
{
    switch (l.state) {
    case kStopped:
        return l.swap ? "stands still after a look at a swap that was not ready" : "stands still";
    case kReading:
        return "reads a file";
    case kWaiting:
        switch (l.wait) {
        case NoMemory:
            return "no memory for a resource: temporary memory or its own";
        case SwapNoMemory:
            return "no memory for a resource it swaps: temporary memory or its own";
        case SwapRelease:
            return "waits for the old data of a resource it swaps";
        default:
            return "waits, the reason is not readable";
        }
    case kIdle:
        return "has nothing in hand";
    case kFailed:
        return "had a failed read";
    default:
        return "not known";
    }
}

// Requests in the list and nothing in hand: the loader takes none of them before another request comes.
inline bool left_behind(const Loader &l) { return l.file_read && !l.in_hand && !l.swap && l.queue.read && l.queue.total; }

inline double mib(uint64_t bytes) { return double(bytes) / (1024.0 * 1024.0); }
inline double gib(uint64_t bytes) { return mib(bytes) / 1024.0; }

inline void files_text(stall_order::Out &o, const char *what, const Files &f)
{
    if (f.read)
        o.put("; %s %llu", what, (unsigned long long)f.total);
    else
        o.put("; %s not readable", what);
}

inline const char *status_text(uint8_t status)
{
    switch (status) {
    case 0:
        return "no memory of its own yet";
    case 1:
        return "has its own memory, its data is not read";
    case 2:
        return "its data is read, it is not made";
    case kReady:
        return "ready";
    case 4:
        return "being unloaded";
    case 5:
        return "unloaded";
    default:
        return "not known";
    }
}

inline void resource_text(stall_order::Out &o, const Resource &r)
{
    o.put("%s", r.name[0] ? r.name : "(no name)");
    if (r.read)
        o.put(", type %s, status %u (%s)", r.type[0] ? r.type : "not readable", r.status, status_text(r.status));
}

inline void file_text(stall_order::Out &o, const char *what, const File &f)
{
    o.put("    %s: %s, ", what, f.archive[0] ? f.archive : "(no name)");
    if (!f.read)
        o.put("its resources are not readable\n");
    else if (f.all_ready)
        o.put("all %u resources ready\n", f.resources);
    else {
        o.put("first resource not ready is %u of %u: ", f.first + 1, f.resources);
        if (f.missing.read)
            resource_text(o, f.missing);
        else
            o.put("not readable");
        o.put("\n");
    }
}

inline void text(stall_order::Out &o, const Loader &l)
{
    if (!l.read) {
        o.put("  asset loader: not readable\n");
        return;
    }
    o.put("  asset loader: state %u (%s)", l.state, state_text(l));
    if (l.thread_id)
        o.put(", thread %lu", l.thread_id);
    files_text(o, "waiting requests", l.queue);
    files_text(o, "files read but not finished", l.pending);
    o.put("\n");
    if (l.in_hand)
        file_text(o, "file in hand", l.file);
    for (size_t i = 0; i < l.shown; i++)
        file_text(o, "not finished", l.waiting[i]);
    if (l.shown && l.shown < l.pending.total)
        o.put("    not finished: %llu more not shown\n", (unsigned long long)(l.pending.total - l.shown));
    if (left_behind(l))
        o.put("    requests wait although nothing is in hand: none is taken before another request comes\n");
    if (l.wait != Unknown && (l.blocked.resource.name[0] || l.blocked.sized)) {
        o.put("    waits with resource ");
        resource_text(o, l.blocked.resource);
        if (l.blocked.sized) {
            o.put(
                "; its own memory: %zu pieces, together %.2f MB; temporary memory: %zu pieces, together %.2f MB, biggest %.2f MB",
                l.blocked.own_pieces, mib(l.blocked.own), l.blocked.pieces, mib(l.blocked.sum), mib(l.blocked.biggest));
            if (l.heap.read && l.heap.made)
                o.put(", largest free piece %.2f MB", mib(l.heap.largest));
        }
        o.put("\n");
    }
    if (!l.heap.read)
        o.put("    temporary memory: not readable\n");
    else if (!l.heap.made)
        o.put("    temporary memory: not made yet\n");
    else
        o.put("    temporary memory: %.2f of %.2f MB used, largest free piece %.2f MB\n", mib(l.heap.used), mib(l.heap.size),
              mib(l.heap.largest));
}

// The archives an asset group lists. 0 when the manifest or the group is not readable.
template <class Read>
size_t group_archives(Read &read, uint64_t manifest_global, uint64_t group, uint64_t (&out)[kMaxGroupArchives], uint32_t &listed)
{
    uint64_t manifest = 0, value = 0, data = 0;
    uint32_t total = 0;
    listed = 0;
    if (!fetch(read, manifest_global, manifest) || !manifest || !map_value(read, manifest + kGroups, group, value) ||
        !fetch(read, manifest + kErps + kErpData, data) || !data || !fetch(read, manifest + kErps + kErpCount, total))
        return 0;
    uint32_t start = uint32_t(value), count = uint32_t(value >> 32) & 0xffffff;
    if (uint64_t(start) + count > total)
        return 0;
    listed = count;
    size_t n = 0;
    for (; n < count && n < kMaxGroupArchives; n++)
        if (!fetch(read, data + (uint64_t(start) + n) * 8, out[n]))
            break;
    return n;
}

template <class Read, class Ours>
void group_text(stall_order::Out &o, Read &&read, uint64_t global, uint64_t manifest_global, uint64_t group, Ours &&ours)
{
    o.put("  the boot job's asset group, flow_boot:");
    uint64_t archives[kMaxGroupArchives] = {};
    uint32_t listed = 0;
    size_t known = group_archives(read, manifest_global, group, archives, listed);
    uint64_t module = 0, at = 0, in_hand = 0, begin = 0, manifest = 0;
    if (!known || !fetch(read, global, module) || !module || !fetch(read, module + kLoader, at) || !at) {
        o.put(" its archives or the loader are not readable\n");
        return;
    }
    fetch(read, manifest_global, manifest);
    o.put(" %u archive(s); resources not ready in files the loader has in hand or has not finished (waiting requests are not "
          "listed)\n",
          listed);
    fetch(read, at + kFile, in_hand);
    Files pending = files(read, at + kPending, at + kPendingEnd, begin);
    size_t lines = 0;
    uint64_t more = 0;
    for (uint64_t i = 0; i <= pending.total && i <= kMaxGroupFiles; i++) {
        uint64_t info = in_hand, hash = 0, list = 0;
        if (i && !fetch(read, begin + (i - 1) * 8, info))
            break;
        uint32_t resources = 0, first = 0;
        if (!info || (i && info == in_hand) || !fetch(read, info + kArchive, hash) ||
            std::find(archives, archives + known, hash) == archives + known || !fetch(read, info + kResources, resources) ||
            resources > kMaxResources || !fetch(read, info + kDone, first) || !fetch(read, info + kResourceList, list) || !list)
            continue;
        char archive[kArchiveMax + 1];
        archive_name(read, manifest, hash, archive);
        bool overlay = ours(hash);
        for (; first < resources; first++) {
            uint64_t entry = 0;
            uint8_t status = 0;
            if (!fetch(read, list + uint64_t(first) * 8, entry) || !fetch(read, entry + kStatus, status))
                break;
            if (status == kReady)
                continue;
            if (lines == kMaxGroupLines) {
                more++;
                continue;
            }
            o.put("    ");
            resource_text(o, resource(read, entry));
            o.put(", from %s%s\n", archive, overlay ? " (our overlay)" : "");
            lines++;
        }
    }
    if (more)
        o.put("    %llu more not shown\n", (unsigned long long)more);
    else if (!lines)
        o.put("    none found\n");
}

// The files the loader had in hand or had not finished, each with the first resource it waited for.
struct Mark {
    uint32_t state = 0;
    size_t files = 0;
    struct {
        uint32_t first = 0, resources = 0;
        char archive[kArchiveMax + 1] = {};
    } file[kMaxPending + 1];
};

inline Mark mark(const Loader &l)
{
    Mark m;
    if (!l.read)
        return m;
    m.state = l.state;
    auto add = [&](const File &f) {
        if (!f.read || f.all_ready)
            return;
        auto &to = m.file[m.files++];
        to.first = f.first;
        to.resources = f.resources;
        std::memcpy(to.archive, f.archive, sizeof to.archive);
    };
    if (l.in_hand)
        add(l.file);
    for (size_t i = 0; i < l.shown; i++)
        add(l.waiting[i]);
    return m;
}

// A loader with no unfinished file is never the same: it waits for nothing.
inline bool same(const Mark &a, const Mark &b)
{
    if (!a.files || a.files != b.files || a.state != b.state)
        return false;
    for (size_t i = 0; i < a.files; i++)
        if (a.file[i].first != b.file[i].first || a.file[i].resources != b.file[i].resources ||
            std::strcmp(a.file[i].archive, b.file[i].archive))
            return false;
    return true;
}

// One process of the PC while its memory is summed. No name is kept: the report holds sums only.
struct Process {
    enum Kind : uint8_t { other, launcher, webview };
    unsigned long pid = 0, parent = 0;
    Kind kind = other;
};

inline bool begins(const char *name, const char *with)
{
    for (; *with; name++, with++)
        if ((*name >= 'A' && *name <= 'Z' ? char(*name + 32) : *name) != *with)
            return false;
    return true;
}

inline Process::Kind kind_of(const char *exe)
{
    if (begins(exe, "swofty") || begins(exe, "f1op"))
        return Process::launcher;
    return begins(exe, "msedgewebview2.exe") ? Process::webview : Process::other;
}

// A web view counts as the launcher's when the launcher, or a web view that counts, started it.
inline void adopt(Process *p, size_t n)
{
    for (bool more = true; more;) {
        more = false;
        for (size_t i = 0; i < n; i++) {
            if (p[i].kind != Process::webview)
                continue;
            for (size_t k = 0; k < n && p[i].kind == Process::webview; k++)
                if (p[k].kind == Process::launcher && p[k].pid == p[i].parent)
                    p[i].kind = Process::launcher, more = true;
        }
    }
}

struct Memory {
    bool system = false, game_read = false, launcher_read = false;
    uint64_t limit = 0, free = 0, game = 0, launcher = 0;
    size_t processes = 0, unread = 0;
};

inline void text(stall_order::Out &o, const Memory &m)
{
    if (!m.system) {
        o.put("  memory: not readable\n");
        return;
    }
    uint64_t used = m.limit > m.free ? m.limit - m.free : 0, known = 0;
    o.put("  memory Windows has promised: %.1f of %.1f GB", gib(used), gib(m.limit));
    if (m.game_read) {
        o.put("; game %.1f GB", gib(m.game));
        known += m.game;
    } else
        o.put("; game not readable");
    if (!m.launcher_read)
        o.put(", launcher not readable");
    else if (!m.processes)
        o.put(", launcher not seen");
    else {
        o.put(", launcher with its helpers %.1f GB (%zu processes", gib(m.launcher), m.processes);
        if (m.unread)
            o.put(", %zu not readable", m.unread);
        o.put(")");
        known += m.launcher;
    }
    if (m.game_read && m.launcher_read && m.processes)
        o.put(", everything else %.1f GB", gib(used > known ? used - known : 0));
    o.put("\n");
}

}
