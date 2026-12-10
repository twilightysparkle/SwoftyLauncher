#include "core/capacity/plans_pit.hpp"
#include "core/capacity/relocate.hpp"
#include "core/diagnostics/field_census.hpp"
#include "core/runtime/loader/hook_install.hpp"
#include "core/runtime/runtime.hpp"

#include <windows.h>

#include <safetyhook.hpp>
#include <swofty/mem.hpp>

#include <cstddef>
#include <cstdint>
#include <cstdio>
#include <cstring>

// SWOFTY_PIT_STREAM_TRACE=1 (test box only, off by default): trace-only hooks on the pit lane system's replay
// recordable pair, Game_PitLane_Serialize_StateToStream (slot 4, bound at its start by
// site_Game_PitLane_SerializeStateToStream) and Game_PitLane_Deserialize_StateFromStream (slot 5), which run on the
// system's base at +0x20. Each call path (the return addresses above the call) is logged the first time it is seen,
// with the stream object's first words and the bytes the call moved its cursor (+8) by, then its count at powers of
// two. A read also logs the 13 garage words the stream holds, the garage words the game uses (the grown ones once the
// system plan applied) before and after, and the crew ready flags (record +0x104) of the 27 stock records before and
// after. Each write logs the field when it changes: the vehicle list's count, the safety car's vehicle id (its record
// has garage index 99) and every record's garage index. The hooks change nothing; they go on at commit, after the
// relocation plans wrote their bytes. With SWOFTY_FIELD_CENSUS set as well, each write publishes the system's
// VehicleHelperSystem (+0x298) under the census key `vhs`, so `vhs:@vhs:0x178:0x410` watches the range lane pit's
// helper plan moves.

namespace {

namespace cap = swofty_core::capacity;
namespace pit = swofty_core::capacity::pit;

constexpr const char *WRITE = "site_Game_PitLane_SerializeStateToStream";
constexpr const char *READ = "Game_PitLane_Deserialize_StateFromStream";
constexpr USHORT FRAMES = 6;
constexpr int PATHS = 32;
constexpr uint32_t WORDS = 13;
constexpr uint32_t RECORDS = 27;
constexpr uint32_t BASE_OFFSET = 0x20;
constexpr uint32_t SYSTEM_MANAGER = 0x48;
constexpr uint32_t CREW_READY = 0x104;
constexpr uint32_t READ_LINES = 16;
constexpr uint32_t VEHICLE_LIST = 0x2a8;
constexpr uint32_t GARAGE_INDEX = 0xe0;
constexpr int32_t SAFETY_CAR_GARAGE = 99;
constexpr uint32_t HELPER = 0x298;

safetyhook::InlineHook h_write;
safetyhook::InlineHook h_read;

struct Path {
    uint64_t key;
    uint32_t count;
};

Path paths[2][PATHS];
SRWLOCK lock = SRWLOCK_INIT;
uintptr_t exe = 0;
uint32_t reads = 0;
uint64_t field_seen = ~0ull;
bool census = false;

uint8_t *bytes(void *p) { return static_cast<uint8_t *>(p); }

template <class T> T at(const void *base, size_t offset)
{
    T v;
    std::memcpy(&v, static_cast<const uint8_t *>(base) + offset, sizeof v);
    return v;
}

uint64_t rva(void *p)
{
    uintptr_t a = reinterpret_cast<uintptr_t>(p);
    return a >= exe ? a - exe : a;
}

uintptr_t cursor(void *stream) { return at<uintptr_t>(stream, 8); }

void note(int kind, void *stream, uintptr_t before)
{
    void *frames[FRAMES] = {};
    USHORT n = RtlCaptureStackBackTrace(1, FRAMES, frames, nullptr);
    uint64_t key = 1469598103934665603ull;
    for (USHORT i = 0; i < n; i++)
        key = (key ^ rva(frames[i])) * 1099511628211ull;
    int slot = -1;
    uint32_t count = 0;
    AcquireSRWLockExclusive(&lock);
    for (int i = 0; i < PATHS; i++) {
        Path &p = paths[kind][i];
        if (p.key && p.key != key)
            continue;
        p.key = key;
        count = ++p.count;
        slot = i;
        break;
    }
    ReleaseSRWLockExclusive(&lock);
    if (slot < 0 || (count & (count - 1)))
        return;
    char chain[FRAMES * 24] = {};
    size_t used = 0;
    for (USHORT i = 0; i < n && used < sizeof chain; i++) {
        unsigned long long from = rva(frames[i]);
        used += std::snprintf(chain + used, sizeof chain - used, "%s0x%llx", i ? " < " : "", from);
    }
    swofty::log("[pit] stream %s path %d call %u: cursor moved %lld bytes; stream +0 0x%llx, +0x10 0x%llx, +0x18 0x%llx, "
                "+0x20 0x%llx; from %s",
                kind ? "read" : "write", slot, count, (long long)(cursor(stream) - before),
                (unsigned long long)rva(at<void *>(stream, 0)), (unsigned long long)at<uint64_t>(stream, 0x10),
                (unsigned long long)at<uint64_t>(stream, 0x18), (unsigned long long)at<uint64_t>(stream, 0x20), chain);
}

uint32_t records_at()
{
    return cap::applied(pit::manager_plan) ? cap::offset_of(pit::manager_plan, pit::MANAGER_PAIRS_OLD + 8)
                                           : pit::MANAGER_PAIRS_OLD + 8;
}

uint32_t crew_flags(uint8_t *sys)
{
    void *mgr = at<void *>(sys, SYSTEM_MANAGER);
    if (!mgr)
        return 0;
    uint32_t records = records_at();
    uint32_t flags = 0;
    for (uint32_t v = 0; v < RECORDS; v++) {
        void *record = at<void *>(mgr, records + v * pit::PAIR);
        if (record && at<uint8_t>(record, CREW_READY))
            flags |= 1u << v;
    }
    return flags;
}

void words_text(char *out, size_t size, const uint32_t *w)
{
    size_t used = 0;
    for (uint32_t i = 0; i < WORDS && used < size; i++)
        used += std::snprintf(out + used, size - used, "%s%u", i ? "," : "", w[i]);
}

void field(uint8_t *sys)
{
    void *list = at<void *>(sys, VEHICLE_LIST);
    void *mgr = at<void *>(sys, SYSTEM_MANAGER);
    if (!list || !mgr)
        return;
    uint32_t count = uint32_t((at<uintptr_t>(list, 0x30) - at<uintptr_t>(list, 0x28)) >> 4);
    uint32_t n = cap::applied(pit::manager_plan) ? cap::VEHICLES : RECORDS;
    uint32_t records = records_at();
    int32_t garage[cap::VEHICLES];
    int safety_car = -1;
    uint64_t key = count;
    for (uint32_t v = 0; v < n; v++) {
        void *record = at<void *>(mgr, records + v * pit::PAIR);
        garage[v] = record ? at<int32_t>(record, GARAGE_INDEX) : -1;
        if (garage[v] == SAFETY_CAR_GARAGE)
            safety_car = int(v);
        key = (key ^ uint32_t(garage[v])) * 1099511628211ull;
    }
    if (key == field_seen)
        return;
    field_seen = key;
    char text[cap::VEHICLES * 12] = {};
    size_t used = 0;
    for (uint32_t v = 0; v < n && used < sizeof text; v++)
        used += std::snprintf(text + used, sizeof text - used, "%s%d", v ? "," : "", garage[v]);
    swofty::log("[pit] stream field: %u vehicles in the list, safety car vehicle id %d (record +0xe0 = 99); record "
                "garage indices by vehicle id: %s",
                count, safety_car, text);
}

uint64_t write_entry(void *self, void *stream)
{
    if (!self || !stream)
        return h_write.call<uint64_t>(self, stream);
    uintptr_t before = cursor(stream);
    uint64_t r = h_write.call<uint64_t>(self, stream);
    note(0, stream, before);
    field(bytes(self) - BASE_OFFSET);
    if (census)
        runtime::field_census::publish("vhs", at<void *>(bytes(self) - BASE_OFFSET, HELPER));
    return r;
}

uint64_t read_entry(void *self, void *stream)
{
    if (!self || !stream)
        return h_read.call<uint64_t>(self, stream);
    uint8_t *sys = bytes(self) - BASE_OFFSET;
    bool grown = cap::applied(pit::system_plan);
    uint32_t garage = grown ? cap::offset_of(pit::system_plan, pit::SYSTEM_GARAGE_OLD) : pit::SYSTEM_GARAGE_OLD;
    uintptr_t before = cursor(stream);
    uint32_t held[WORDS], was[WORDS], now[WORDS];
    std::memcpy(held, reinterpret_cast<const void *>(before), sizeof held);
    std::memcpy(was, sys + garage, sizeof was);
    uint32_t crew_was = crew_flags(sys);
    uint64_t r = h_read.call<uint64_t>(self, stream);
    std::memcpy(now, sys + garage, sizeof now);
    uint32_t crew_now = crew_flags(sys);
    note(1, stream, before);
    uint32_t n = InterlockedIncrement(reinterpret_cast<volatile LONG *>(&reads));
    if (n > READ_LINES && (n & (n - 1)))
        return r;
    char a[WORDS * 12], b[WORDS * 12], c[WORDS * 12];
    words_text(a, sizeof a, held);
    words_text(b, sizeof b, was);
    words_text(c, sizeof c, now);
    swofty::log("[pit] stream read %u: garage words %s (sys +0x%x): stream %s, before %s, after %s; crew ready flags before "
                "0x%07x, after 0x%07x",
                n, std::memcmp(held, now, sizeof now) ? "NOT restored" : "restored", garage, a, b, c, crew_was, crew_now);
    return r;
}

bool place(safetyhook::InlineHook &h, const char *what, void *detour)
{
    uintptr_t where = swofty::api->resolve(what);
    if (!where) {
        swofty::log("[pit] stream trace: %s does not resolve on this build", what);
        return false;
    }
    runtime::loader::Installed r = runtime::loader::install(h, where, what, detour);
    if (!r)
        swofty::log("[pit] stream trace: %s", r.why.c_str());
    return bool(r);
}

}

namespace runtime {

void pit_stream_trace_setup()
{
    char v[8] = {};
    DWORD n = GetEnvironmentVariableA("SWOFTY_PIT_STREAM_TRACE", v, sizeof v);
    if (!n || n >= sizeof v || std::strcmp(v, "1"))
        return;
    exe = reinterpret_cast<uintptr_t>(GetModuleHandleW(nullptr));
    census = runtime::field_census::requested();
    bool w = place(h_write, WRITE, reinterpret_cast<void *>(&write_entry));
    bool r = place(h_read, READ, reinterpret_cast<void *>(&read_entry));
    swofty::log("[pit] stream trace (SWOFTY_PIT_STREAM_TRACE=1): write %s, read %s; system plan %s, manager plan %s; "
                "census key vhs %s",
                w ? "on" : "off", r ? "on" : "off", cap::applied(pit::system_plan) ? "applied" : "not applied",
                cap::applied(pit::manager_plan) ? "applied" : "not applied", census ? "published" : "off");
}

}
