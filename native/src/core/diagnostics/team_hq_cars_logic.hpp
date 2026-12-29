#pragma once

#include "core/diagnostics/session_loader_logic.hpp"
#include "core/diagnostics/team_hq_logic.hpp"

#include <cstddef>
#include <cstdint>

// The front end cars of the load-stall report's Team HQ section (team_hq.cpp). Read only.
//
// The cars are the scene manager's vector at +0x6fd8 and the single part at +0x1d0 (team_hq_parts_logic.hpp). A car part
// that is not unloaded holds its scene (+0x98) and a u16 handle (+0xc0, 0xffff none) into the scene's map: entries of 0x18 bytes
// (u16 key at +0, the car object at +0x10) from [scene+0xf80] up to the control bytes at [scene+0xf88], one byte an
// entry, 0 for an empty one. The car object holds its load state (+0x94: 0 idle, 1 loading, 2 loaded, 3 unloading), the
// state wanted (+0x95), its vehicle id in the vehicle spawning system (u8 +0x96, 0xff none) and that system (+0x80).
// The car manager's update acts on a car in state 0, 2 or 3 only, so one whose load never ends holds its part for ever
// (report 11368). The vehicle's request is found in the system's map as the session load report does, and prints the
// same decal service fields.
//
// Each pattern matched once on Steam 1.0.141 (KB), EA App 1.0.141, Steam 1.0.145 and EA App 1.0.145. The decal pattern
// stands alone: where it does not match, only the decal fields are left out. No name of the car's model or livery is
// known. Of the part's car parameters (+0xd0) only numbers and pointers are printed, never raw bytes, which could hold
// a name the player typed; the decal objects' bytes are left out for the same reason.

namespace runtime::team_hq {

namespace sl = runtime::session_loader;

inline constexpr Pattern kCarPatterns[] = {
    {"the front end car's lookup in its scene's map",
     "48 8B B1 98 00 00 00 44 0F B7 81 C0 00 00 00 4C 89 C1 48 0F AF 8E 78 0F 00 00 48 89 C8 48 C1 E8 21 48 31 C8 44 8B 8E "
     "A8 0F 00 00 89 C3 83 E3 1F 0F B6 8E AC 0F 00 00 48 D3 EB 45 8D 14 19 48 C1 E8 05 4C 8B 9E 98 0F 00 00 4C 21 D8 48 8B "
     "96 80 0F 00 00 48 8B 8E 88 0F 00 00"},
    {"the front end car's map entry", "48 8D 04 40 48 8D 04 C2 48 39 C8 74 ?? 48 8B 40 10 0F B6 88 94 00 00 00 0A 88 95 00 00 "
                                      "00 0F 94 C0"},
    {"the car manager's load states", "41 0F B6 85 94 00 00 00 83 F8 03 0F 84 ?? ?? ?? ?? 83 F8 02 0F 84 ?? ?? ?? ?? 85 C0 "
                                      "0F 85"},
    {"the car's spawning system", "49 8B 8D 80 00 00 00 48 8D 94 24 ?? ?? ?? ?? E8 ?? ?? ?? ?? 41 C6 85 94 00 00 00 03"},
    {"the car's vehicle id", "49 8B 8D 80 00 00 00 48 85 C9 0F 84 ?? ?? ?? ?? 45 0F B6 85 96 00 00 00"},
    {"the car's dropped vehicle id", "41 C6 85 96 00 00 00 FF 41 C6 85 94 00 00 00 00"},
};

inline constexpr Pattern kDecalPattern = {
    "the vehicle request's decal wait",
    "48 8B 83 F8 68 00 00 48 85 C0 74 ?? 0F B6 88 D8 00 00 00 80 F1 09 0A 88 60 01 00 00 74 ?? 80 BB 68 68 00 00 00 0F 85"};

constexpr uint64_t kPartScene = 0x98;
constexpr uint64_t kPartHandle = 0xc0;
constexpr uint64_t kPartParameters = 0xd0;
constexpr uint16_t kNoHandle = 0xffff;

constexpr uint64_t kSceneCars = 0xf80;
constexpr uint64_t kSceneCarInfo = 0xf88;
constexpr uint64_t kCarEntry = 0x18;
constexpr uint64_t kCarEntryObject = 0x10;

constexpr uint64_t kCarLoader = 0x8;
constexpr uint64_t kCarSystem = 0x80;
constexpr uint64_t kCarLoad = 0x94;
constexpr uint64_t kCarLoadWanted = 0x95;
constexpr uint64_t kCarVehicle = 0x96;
constexpr uint8_t kNoVehicle = 0xff;

constexpr size_t kShownCars = 8;
constexpr uint64_t kMaxCarEntries = 4096;
constexpr size_t kParameterWords = 8;

enum class Lookup { unread, unloaded, no_handle, not_in_map, found };

struct Car {
    size_t index = 0;
    bool single = false;
    Part part;
    bool handle_read = false;
    uint16_t handle = 0;
    bool parameters_read = false;
    uint64_t parameters[kParameterWords] = {};
    bool pointer[kParameterWords] = {};
    Lookup lookup = Lookup::unread;
    uint64_t object = 0;
    bool object_read = false;
    uint8_t load = 0, wanted = 0, vehicle = kNoVehicle;
    uint64_t system = 0, loader = 0;
    sl::Where request_where = sl::Unread;
    bool request_read = false;
    uint8_t request_state = 0;
    sl::DecalWait decal;
};

struct Cars {
    bool read = false, decals = false;
    size_t total = 0, got = 0;
    Car car[kShownCars + 1];
};

template <class Read> Lookup find_car(Read &read, uint64_t scene, uint16_t handle, uint64_t &object)
{
    uint64_t begin = 0, end = 0;
    if (!ms::fetch(read, scene + kSceneCars, begin) || !ms::fetch(read, scene + kSceneCarInfo, end) || !begin || end < begin ||
        (end - begin) % kCarEntry || (end - begin) / kCarEntry > kMaxCarEntries)
        return Lookup::unread;
    for (uint64_t i = 0; i < (end - begin) / kCarEntry; i++) {
        uint8_t used = 0;
        uint16_t key = 0;
        if (!ms::fetch(read, end + i, used))
            return Lookup::unread;
        if (!used)
            continue;
        if (!ms::fetch(read, begin + i * kCarEntry, key))
            return Lookup::unread;
        if (key == handle)
            return ms::fetch(read, begin + i * kCarEntry + kCarEntryObject, object) && object ? Lookup::found : Lookup::unread;
    }
    return Lookup::not_in_map;
}

template <class Read> void read_car(Read &read, uint64_t part, bool decals, Car &c)
{
    read_part(read, part, true, c.part);
    c.handle_read = ms::fetch(read, part + kPartHandle, c.handle);
    c.parameters_read = ms::fetch(read, part + kPartParameters, c.parameters);
    for (size_t i = 0; c.parameters_read && i < kParameterWords; i++) {
        const uint64_t v = c.parameters[i];
        uint8_t first = 0;
        c.pointer[i] = v >= 0x10000 && v < 0x800000000000 && !(v % 8) && ms::fetch(read, v, first);
    }
    if (!c.part.read)
        return;
    if (!c.part.state) {
        c.lookup = Lookup::unloaded;
        return;
    }
    if (!c.handle_read)
        return;
    if (c.handle == kNoHandle) {
        c.lookup = Lookup::no_handle;
        return;
    }
    uint64_t scene = 0;
    if (!ms::fetch(read, part + kPartScene, scene) || !scene)
        return;
    c.lookup = find_car(read, scene, c.handle, c.object);
    if (c.lookup != Lookup::found)
        return;
    c.object_read = ms::fetch(read, c.object + kCarLoad, c.load) && ms::fetch(read, c.object + kCarLoadWanted, c.wanted) &&
                    ms::fetch(read, c.object + kCarVehicle, c.vehicle) && ms::fetch(read, c.object + kCarSystem, c.system) &&
                    ms::fetch(read, c.object + kCarLoader, c.loader);
    if (!c.object_read || !c.system || c.vehicle == kNoVehicle)
        return;
    uint64_t node = 0, request = 0;
    c.request_where = sl::find_node(read, sl::kSpawnMap, c.system, c.vehicle, node);
    if (c.request_where != sl::Found || !ms::fetch(read, node + sl::kNodeRequest, request) || !request)
        return;
    c.request_read = ms::fetch(read, request, c.request_state);
    c.decal.request = request;
    if (c.request_read && decals)
        sl::read_decal_wait(read, request, c.decal);
}

// The first kShownCars cars of the vector, then the single car part when it is not unloaded.
template <class Read> void read_cars(Read &&read, uint64_t manager, bool decals, const Image &image, Cars &cars)
{
    cars = Cars{};
    cars.decals = decals;
    uint64_t begin = 0, end = 0;
    if (!image.proven || !manager)
        return;
    if (ms::fetch(read, manager + kCars, begin) && ms::fetch(read, manager + kCars + 8, end) && end >= begin &&
        !(!begin && end) && !((end - begin) % kCarStride) && (end - begin) / kCarStride <= kMaxParts) {
        cars.read = true;
        cars.total = size_t((end - begin) / kCarStride);
        for (size_t i = 0; i < cars.total && i < kShownCars; i++) {
            Car &c = cars.car[cars.got++];
            c.index = i;
            read_car(read, begin + i * kCarStride, decals, c);
        }
    }
    Part single;
    read_part(read, manager + kCarPart, true, single);
    if (single.read && single.state) {
        Car &c = cars.car[cars.got++];
        c.single = true;
        read_car(read, manager + kCarPart, decals, c);
    }
}

inline const char *load_name(uint8_t state)
{
    constexpr const char *names[] = {"idle", "loading", "loaded", "unloading"};
    return state < 4 ? names[state] : "unknown";
}

// A parameter word as a pointer, a number, or two numbers of its halves; anything else could be text and is not shown.
inline void parameter_text(stall_order::Out &o, uint64_t v, bool pointer)
{
    const uint32_t low = uint32_t(v), high = uint32_t(v >> 32);
    if (pointer)
        o.put(" pointer 0x%llx", (unsigned long long)v);
    else if (low < 0x100 && !high)
        o.put(" %u", low);
    else if (low < 0x100 && high < 0x100)
        o.put(" %u,%u", low, high);
    else
        o.put(" -");
}

// The two decal service states a car is seen to wait in, in words, or null for any other.
inline const char *decal_wait_words(uint8_t state)
{
    if (state == 2)
        return "loading stickers";
    if (state == 3)
        return "waiting for the car's parts";
    return nullptr;
}

inline void car_text(stall_order::Out &o, const Car &c, bool decals, const Image &image)
{
    if (c.single)
        o.put("    car part +0x1d0: ");
    else
        o.put("    car #%zu: ", c.index);
    if (c.part.read)
        part_detail(o, c.part, image);
    else
        o.put("not readable");
    if (c.handle_read)
        o.put(", handle %u", unsigned(c.handle));
    o.put("\n");
    if (c.parameters_read) {
        o.put("      parameters +0xd0:");
        for (size_t i = 0; i < kParameterWords; i++)
            parameter_text(o, c.parameters[i], c.pointer[i]);
        o.put("\n");
    }
    if (c.lookup == Lookup::unloaded)
        o.put("      no car (state 0 unloaded)\n");
    else if (c.lookup == Lookup::no_handle)
        o.put("      no car (handle 0xffff)\n");
    else if (c.lookup == Lookup::not_in_map)
        o.put("      its handle is not in the scene's map\n");
    else if (c.lookup != Lookup::found || !c.object_read)
        o.put("      its car object is not readable\n");
    else {
        o.put("      car 0x%llx: load +0x94 %u %s, wanted +0x95 %u %s, vehicle id +0x96 ", (unsigned long long)c.object,
              unsigned(c.load), load_name(c.load), unsigned(c.wanted), load_name(c.wanted));
        if (c.vehicle == kNoVehicle)
            o.put("none");
        else
            o.put("%u", unsigned(c.vehicle));
        o.put(", spawning system +0x80 0x%llx, +0x8 0x%llx\n", (unsigned long long)c.system, (unsigned long long)c.loader);
        if (!c.system || c.vehicle == kNoVehicle)
            return;
        if (c.request_where == sl::Missing)
            o.put("      vehicle request: not in the system's map\n");
        else if (!c.request_read)
            o.put("      vehicle request: not readable\n");
        else {
            o.put("      vehicle request 0x%llx: state %u %s", (unsigned long long)c.decal.request, unsigned(c.request_state),
                  sl::request_state_text(c.request_state));
            if (decals) {
                sl::decal_detail_text(o, c.decal, false);
                if (const char *words = c.decal.service_read ? decal_wait_words(c.decal.state) : nullptr)
                    o.put("      its decal service is %s\n", words);
            } else
                o.put(" (its decal fields are not known for this build)\n");
        }
    }
}

inline size_t cars_text(const Cars &cars, const Image &image, char *out, size_t cap)
{
    stall_order::Out o(out, cap);
    o.put("  front end cars (+0x94 is the load state; 1 loading never leaves it without the load-complete callback)\n");
    if (cars.read)
        o.put("    %zu in [+0x6fd8], the first %zu shown\n", cars.total, cars.total < kShownCars ? cars.total : kShownCars);
    else
        o.put("    [+0x6fd8]: not readable\n");
    for (size_t i = 0; i < cars.got; i++)
        car_text(o, cars.car[i], cars.decals, image);
    return o.size();
}

}
