// Host unit test of race.rules (native/f1m/core/race_rules.cpp) over a fake game: a name pool, an object array, the
// track component with its three DRS arrays, the race control and sim data assets with their floats.
#include <cmath>
#include <cstdint>
#include <cstring>
#include <deque>
#include <map>
#include <string>
#include <vector>

#include "race_rules.hpp"
#include "ue.hpp"

#include "check.hpp"

using check::expect;
using check::has;
using namespace f1m;

namespace {

struct World final : Platform {
    std::deque<std::vector<uint8_t>> blobs;
    std::vector<std::pair<uintptr_t, size_t>> mem;
    std::map<std::string, uint32_t> names;
    std::vector<uintptr_t> items;
    uintptr_t pool = 0, block = 0, arr = 0, chunk = 0, cls_class = 0, field_float = 0, field_array = 0;
    uint32_t cursor = 0;
    int writes = 0;

    bool call(uintptr_t, uintptr_t, uintptr_t, uintptr_t, uintptr_t *) override { return false; }
    bool call4(uintptr_t, uintptr_t, uintptr_t, uintptr_t, uintptr_t, uintptr_t *) override { return false; }
    bool call_float(uintptr_t, uintptr_t, float, uintptr_t *) override { return false; }
    bool call_float3(uintptr_t, uintptr_t, uintptr_t, float, uintptr_t, uintptr_t *) override { return false; }
    bool call6(uintptr_t, const std::array<uintptr_t, 6> &, uintptr_t *) override { return false; }
    bool try_lock(uintptr_t) override { return true; }
    void unlock(uintptr_t) override {}
    uint32_t thread_id() override { return 0; }
    std::string hook(Hook, uintptr_t, uintptr_t, bool) override { return {}; }

    uintptr_t alloc(size_t n)
    {
        blobs.emplace_back(n, 0);
        auto at = reinterpret_cast<uintptr_t>(blobs.back().data());
        mem.emplace_back(at, n);
        return at;
    }
    bool mapped(uintptr_t at, size_t n) const
    {
        for (const auto &[lo, size] : mem)
            if (at >= lo && at - lo <= size && size - (at - lo) >= n)
                return true;
        return false;
    }
    bool read(uintptr_t at, void *out, size_t n) override
    {
        if (!mapped(at, n))
            return false;
        std::memcpy(out, reinterpret_cast<const void *>(at), n);
        return true;
    }
    bool write(uintptr_t at, const void *in, size_t n) override
    {
        if (!mapped(at, n))
            return false;
        writes++;
        std::memcpy(reinterpret_cast<void *>(at), in, n);
        return true;
    }
    template <class T> void set(uintptr_t at, T v) { std::memcpy(reinterpret_cast<void *>(at), &v, sizeof v); }
    template <class T> T get(uintptr_t at) const
    {
        T v;
        std::memcpy(&v, reinterpret_cast<const void *>(at), sizeof v);
        return v;
    }
    uint32_t name(const std::string &text)
    {
        auto it = names.find(text);
        if (it != names.end())
            return it->second;
        uint32_t off = cursor;
        set<uint16_t>(block + off, static_cast<uint16_t>(text.size() << 6));
        std::memcpy(reinterpret_cast<void *>(block + off + 2), text.data(), text.size());
        cursor += static_cast<uint32_t>((2 + text.size() + 1) & ~size_t(1));
        return names[text] = off / 2;
    }
    uintptr_t object(uintptr_t cls, const std::string &nm, uint32_t flags = 0)
    {
        uintptr_t o = alloc(0x200);
        set<uint32_t>(o + ue::OBJ_FLAGS, flags);
        set<uintptr_t>(o + ue::OBJ_CLASS, cls);
        set<uint32_t>(o + ue::OBJ_NAME, name(nm));
        auto n = static_cast<uint32_t>(items.size());
        set<int32_t>(o + ue::OBJ_INDEX, static_cast<int32_t>(n));
        items.push_back(o);
        set<uintptr_t>(chunk + n * ue::ITEM_SIZE, o);
        set<int32_t>(arr + ue::ARRAY_COUNT, static_cast<int32_t>(items.size()));
        return o;
    }
    uintptr_t prop(uintptr_t owner, const std::string &nm, uintptr_t fclass, uint32_t offset, uint32_t size)
    {
        uintptr_t f = alloc(0xa0);
        set<uintptr_t>(f + ue::FIELD_CLASS, fclass);
        set<uint32_t>(f + ue::FIELD_NAME, name(nm));
        set<uint32_t>(f + ue::PROP_ELEMENT_SIZE, size);
        set<uint32_t>(f + ue::PROP_OFFSET, offset);
        set<uintptr_t>(f + ue::FIELD_NEXT, get<uintptr_t>(owner + ue::STRUCT_CHILD_PROPS));
        set<uintptr_t>(owner + ue::STRUCT_CHILD_PROPS, f);
        return f;
    }
    uintptr_t cls(const std::string &nm) { return object(cls_class, nm); }
    void set_flags(uintptr_t o, uint32_t f)
    {
        for (size_t i = 0; i < items.size(); i++)
            if (items[i] == o)
                set<uint32_t>(chunk + i * ue::ITEM_SIZE + ue::ITEM_FLAGS, f);
    }

    void slot(uintptr_t o, uintptr_t holds, int32_t serial)
    {
        auto i = static_cast<size_t>(get<int32_t>(o + ue::OBJ_INDEX));
        set<uintptr_t>(chunk + i * ue::ITEM_SIZE, holds);
        set<int32_t>(chunk + i * ue::ITEM_SIZE + ue::ITEM_SERIAL, serial);
    }

    World()
    {
        pool = alloc(0x100);
        block = alloc(0x20000);
        arr = alloc(0x40);
        chunk = alloc(0x18 * 4096);
        uintptr_t chunks = alloc(8);
        set<uintptr_t>(pool + ue::POOL_BLOCKS, block);
        set<uintptr_t>(chunks, chunk);
        set<uintptr_t>(arr + ue::ARRAY_OBJECTS, chunks);
        name("None");
        cls_class = object(0, "Class");
        set<uintptr_t>(cls_class + ue::OBJ_CLASS, cls_class);
        field_float = alloc(0x20);
        set<uint32_t>(field_float, name("FloatProperty"));
        field_array = alloc(0x20);
        set<uint32_t>(field_array, name("ArrayProperty"));
    }
    Reflection reflection() { return Reflection(*this, arr, pool); }
};

struct Game {
    World w;
    uintptr_t track = 0, track_cdo = 0, control = 0, sim = 0;
    uintptr_t zone_start = 0;

    Game()
    {
        uintptr_t tc = w.cls("RaceSimTrackComponent"), rc = w.cls("RaceSimRaceControlDataAsset"), sc = w.cls("RaceSimDataAsset");
        w.prop(tc, "m_DRSDetection", w.field_array, 0x20, 16);
        w.prop(tc, "m_DRSZoneStart", w.field_array, 0x30, 16);
        w.prop(tc, "m_DRSZoneEnd", w.field_array, 0x40, 16);
        w.prop(rc, "MaxWaterOnTrackForDRS_MM", w.field_float, 0x184 - 0x100, 4);
        w.prop(sc, "ERSAccelerationMultiplier_Active", w.field_float, 0x38, 4);
        w.prop(sc, "ERSAccelerationMultiplier_Inactive", w.field_float, 0x3c, 4);
        w.prop(sc, "ERSAccelDeployBatteryRate", w.field_float, 0x44, 4);
        w.prop(sc, "ERSBrakingChargeBatteryRate", w.field_float, 0x40, 4);
        w.prop(sc, "ERSWearRate", w.field_float, 0x48, 4);
        track = w.object(tc, "RaceSimTrackComponent_0");
        track_cdo = w.object(tc, "Default__RaceSimTrackComponent", ue::RF_CLASS_DEFAULT);
        control = w.object(rc, "RaceControl");
        sim = w.object(sc, "RaceSim");
        for (uintptr_t t : {track, track_cdo})
            for (uintptr_t off : {0x20, 0x30, 0x40}) {
                w.set<uintptr_t>(t + off, 0x1000);
                w.set<int32_t>(t + off + 8, 3);
                w.set<int32_t>(t + off + 12, 4);
            }
        w.set<float>(control + 0x84, 2.5f);
        w.set<float>(sim + 0x38, 1.2f);
        w.set<float>(sim + 0x3c, 0.9f);
        w.set<float>(sim + 0x40, 7.0f);
        w.set<float>(sim + 0x44, 5.0f);
        w.set<float>(sim + 0x48, 13.0f);
    }
    int32_t zones(uintptr_t o, uintptr_t off = 0x30) { return w.get<int32_t>(o + off + 8); }
};

void drs_off_empties_the_zones_and_closes_the_water_gate()
{
    Game g;
    RaceRules r(g.w, g.w.reflection());
    std::string out;
    expect(r.set("{\"drs\":false}", &out).ok(), "set drs false is ok");
    expect(g.zones(g.track, 0x20) == 0 && g.zones(g.track, 0x30) == 0 && g.zones(g.track, 0x40) == 0,
           "the track component has no DRS detection, start or end");
    expect(g.zones(g.track_cdo) == 3, "the class default object is left alone");
    expect(g.w.get<float>(g.control + 0x84) < 0, "no water on the track is more than the DRS limit");
    expect(g.w.get<float>(g.sim + 0x38) == 1.2f, "ERS stays as it is");
    expect(has(out, "\"drs_off\":true") && has(out, "\"ers_off\":false"), "the status says drs off only");
    expect(r.restore(&out).ok(), "restore is ok");
    expect(g.zones(g.track) == 3 && g.w.get<float>(g.control + 0x84) == 2.5f, "restore puts the zones and the limit back");
}

void ers_off_makes_deployment_neutral()
{
    Game g;
    RaceRules r(g.w, g.w.reflection());
    expect(r.set("{\"ers\":false}", nullptr).ok(), "set ers false is ok");
    expect(g.w.get<float>(g.sim + 0x38) == 0.9f, "active multiplier equals inactive");
    expect(g.w.get<float>(g.sim + 0x40) == 0.0f && g.w.get<float>(g.sim + 0x44) == 0.0f, "no charge and no deploy drain");
    expect(g.w.get<float>(g.sim + 0x48) == 0.0f, "the ERS unit doesn't wear");
    expect(g.zones(g.track) == 3, "DRS stays as it is");
    expect(r.restore(nullptr).ok() && g.w.get<float>(g.sim + 0x38) == 1.2f && g.w.get<float>(g.sim + 0x44) == 5.0f &&
               g.w.get<float>(g.sim + 0x48) == 13.0f,
           "restore puts the values back");
}

void a_new_track_component_is_caught_on_the_tick()
{
    Game g;
    RaceRules r(g.w, g.w.reflection());
    r.set("{\"drs\":false}", nullptr);
    uintptr_t next = g.w.object(g.w.reflection().class_of(g.track), "RaceSimTrackComponent_1");
    for (uintptr_t off : {0x20, 0x30, 0x40}) {
        g.w.set<int32_t>(next + off + 8, 2);
    }
    r.tick(1000);
    expect(g.zones(next) == 2, "not scanned again before the interval");
    r.tick(1000 + race_rules::SCAN_MS);
    expect(g.zones(next) == 0, "a component made after the set is emptied on the next scan");
}

void the_game_putting_values_back_is_followed_and_restore_is_exact()
{
    Game g;
    RaceRules r(g.w, g.w.reflection());
    r.set("{\"drs\":false,\"ers\":false}", nullptr);
    g.w.set<float>(g.sim + 0x44, 4.0f);
    r.tick(race_rules::SCAN_MS * 2);
    expect(g.w.get<float>(g.sim + 0x44) == 0.0f, "a value the game changed is written again");
    r.restore(nullptr);
    expect(g.w.get<float>(g.sim + 0x44) == 5.0f && g.w.get<float>(g.sim + 0x38) == 1.2f, "restore gives the stock bytes");
    int before = g.w.writes;
    r.tick(race_rules::SCAN_MS * 5);
    expect(g.w.writes == before, "nothing is written once restored");
}

void probe_reads_without_writing()
{
    Game g;
    RaceRules r(g.w, g.w.reflection());
    std::string out;
    expect(r.probe("{\"class\":\"RaceSimDataAsset\",\"property\":\"ERSAccelDeployBatteryRate\"}", &out).ok() &&
               has(out, "\"float\":5"),
           "a probe reads the float");
    expect(r.probe("{\"class\":\"RaceSimTrackComponent\",\"property\":\"m_DRSZoneStart\"}", &out).ok() && has(out, "\"num\":3"),
           "a probe reads an array's count");
    expect(!r.probe("{}", &out).ok() && g.w.writes == 0, "a probe with no class is refused and nothing is written");
}

void a_set_with_both_true_writes_nothing()
{
    Game g;
    RaceRules r(g.w, g.w.reflection());
    expect(r.set("{\"drs\":true,\"ers\":true}", nullptr).ok() && g.w.writes == 0 && !r.active(), "stock rules touch nothing");
    expect(!r.set("[1]", nullptr).ok(), "a set that is not an object is refused");
}

void an_object_freed_and_its_memory_zeroed_is_not_written_on_restore()
{
    Game g;
    RaceRules r(g.w, g.w.reflection());
    r.set("{\"drs\":false,\"ers\":false}", nullptr);
    g.w.slot(g.sim, 0, 0);
    g.w.set<float>(g.sim + 0x44, 0.0f);
    g.w.slot(g.track, 0, 0);
    expect(r.restore(nullptr).ok(), "restore is ok with freed objects");
    expect(g.w.get<float>(g.sim + 0x44) == 0.0f && g.w.get<float>(g.sim + 0x40) == 0.0f, "freed asset memory stays 0");
    expect(g.zones(g.track) == 0, "freed component memory stays 0");
    expect(g.w.get<float>(g.control + 0x84) == 2.5f && g.zones(g.track_cdo) == 3, "a live object is still restored");
}

void memory_reused_by_another_object_is_not_written_on_restore()
{
    for (int change = 0; change < 4; change++) {
        Game g;
        g.w.slot(g.sim, g.sim, 5);
        RaceRules r(g.w, g.w.reflection());
        r.set("{\"ers\":false}", nullptr);
        if (change == 0)
            g.w.set<uint32_t>(g.sim + ue::OBJ_NAME, g.w.name("SomethingElse"));
        if (change == 1)
            g.w.set<uintptr_t>(g.sim + ue::OBJ_CLASS, g.w.cls("Texture2D"));
        if (change == 2)
            g.w.slot(g.sim, g.sim, 6);
        if (change == 3)
            g.w.set_flags(g.sim, ue::ITEM_GARBAGE);
        int before = g.w.writes;
        r.restore(nullptr);
        expect(g.w.writes == before && g.w.get<float>(g.sim + 0x44) == 0.0f, "another object's 0 stays 0");
    }
}

void a_serial_number_given_after_the_write_still_restores()
{
    Game g;
    RaceRules r(g.w, g.w.reflection());
    r.set("{\"ers\":false}", nullptr);
    g.w.slot(g.sim, g.sim, 9);
    r.restore(nullptr);
    expect(g.w.get<float>(g.sim + 0x44) == 5.0f, "the same object is restored");
}

// The per-track results data of sessions the game works out: a map of tracks to structs with the wear of a lap.
struct Skipped {
    static constexpr uint32_t VALUE = 8, IN_TRACK = 0x10, WEAR = 0x4, SPREAD = 0x8, SIZE = 0x40, STRIDE = 0x50;
    uintptr_t asset = 0, map = 0, tracks = 0, value = 0;

    explicit Skipped(Game &g)
    {
        World &w = g.w;
        const auto type = [&](const char *name) {
            uintptr_t f = w.alloc(0x20);
            w.set<uint32_t>(f, w.name(name));
            return f;
        };
        const uintptr_t structs = type("StructProperty"), maps = type("MapProperty"), enums = type("EnumProperty");
        uintptr_t cls = w.cls("AutogeneratedRaceTrackDataAsset"), track = w.cls("AutogeneratedRaceTrackData"),
                  skip = w.cls("AutogeneratedSkipSessionData"), pair = w.cls("Pair");
        w.set<int32_t>(track + ue::STRUCT_MIN_ALIGNMENT, 8);
        w.prop(skip, "EngineWearPerLap", w.field_float, 0, 4);
        w.prop(skip, "ERSWearPerLap", w.field_float, WEAR, 4);
        w.prop(skip, "PlusMinusERSWearPerlap", w.field_float, SPREAD, 4);
        w.set<uintptr_t>(w.prop(track, "SkipSessionData", structs, IN_TRACK, 0x10) + ue::PROP_INNER, skip);
        uintptr_t key = w.prop(pair, "TrackDataMap_Key", enums, 0, 1);
        value = w.prop(pair, "TrackDataMap", structs, VALUE, SIZE);
        w.set<uintptr_t>(value + ue::PROP_INNER, track);
        uintptr_t field = w.prop(cls, "TrackDataMap", maps, 0x30, ue::MAP_SIZE);
        w.set<uintptr_t>(field + ue::PROP_INNER, key);
        w.set<uintptr_t>(field + ue::PROP_MAP_VALUE, value);
        asset = w.object(cls, "AutogeneratedRaceTrackDataAsset");
        map = asset + 0x30;
        tracks = fill(w);
        w.set<uintptr_t>(map + ue::MAP_DATA, tracks);
        w.set<int32_t>(map + ue::MAP_NUM, 3);
        w.set<uint32_t>(map + ue::MAP_BITS_INLINE, 0b101);
        w.set<int32_t>(map + ue::MAP_BITS_NUM, 3);
    }
    static uintptr_t fill(World &w)
    {
        uintptr_t at = w.alloc(STRIDE * 3);
        for (uintptr_t i = 0; i < 3; i++) {
            uintptr_t skip = at + i * STRIDE + VALUE + IN_TRACK;
            w.set<float>(skip, 0.5f);
            w.set<float>(skip + WEAR, 0.25f + float(i));
            w.set<float>(skip + SPREAD, 0.05f);
        }
        return at;
    }
    float at(World &w, uintptr_t i, uint32_t field) const { return w.get<float>(tracks + i * STRIDE + VALUE + IN_TRACK + field); }
};

// The laps a unit can still do before a simulated race, as the game works them out: twice the laps less a half, rounded to
// an int (the lowest one when it doesn't fit), halved, and 16 bits of it kept.
uint16_t laps_left(float condition, float wear)
{
    const float twice = condition / wear * 2.0f - 0.5f;
    const int32_t whole = std::fabs(twice) < 2147483648.0f ? static_cast<int32_t>(std::lrint(twice)) : INT32_MIN;
    return static_cast<uint16_t>(whole >> 1);
}

bool laps_right(float condition, float wear)
{
    const uint16_t laps = laps_left(condition, wear);
    return laps > 0 && std::fabs(double(laps) - double(condition) / wear) <= 1;
}

void the_wear_of_simulated_sessions_gives_laps_the_game_can_count()
{
    expect(laps_left(1.0f, 0.0f) == 0, "no wear at all comes out as no laps");
    expect(!laps_right(1.0f, 0.00001f), "too little wear comes out as a wrong number of laps");
    // The game multiplies the wear by a factor of the car; under 0.31 the laps of a new unit no longer fit.
    for (float car : {0.31f, 0.5f, 1.0f, 2.0f})
        for (float condition : {1.0f, 0.5f, 0.01f})
            expect(laps_right(condition, race_rules::SKIPPED_WEAR * car), "every car has the laps of its unit's condition");
}

void ers_off_almost_stops_the_wear_of_simulated_sessions()
{
    Game g;
    Skipped s(g);
    RaceRules r(g.w, g.w.reflection());
    r.set("{\"drs\":false}", nullptr);
    expect(s.at(g.w, 0, s.WEAR) == 0.25f, "a rule for DRS leaves the wear");
    r.set("{\"ers\":false}", nullptr);
    for (uintptr_t i : {0, 2})
        expect(s.at(g.w, i, s.WEAR) == race_rules::SKIPPED_WEAR && s.at(g.w, i, s.SPREAD) == 0 &&
                   laps_right(1.0f, s.at(g.w, i, s.WEAR)),
               "every track has a little ERS wear, never none");
    expect(g.w.get<float>(g.sim + 0x48) == 0.0f, "the race itself has no ERS wear");
    expect(s.at(g.w, 1, s.WEAR) == 1.25f, "a free element of the map is left alone");
    expect(s.at(g.w, 0, 0) == 0.5f && s.at(g.w, 2, 0) == 0.5f, "the engine wears as before");
    int before = g.w.writes;
    r.tick(race_rules::SCAN_MS * 2);
    expect(g.w.writes == before, "a second look writes nothing");
    expect(r.restore(nullptr).ok() && s.at(g.w, 0, s.WEAR) == 0.25f && s.at(g.w, 2, s.WEAR) == 2.25f &&
               s.at(g.w, 2, s.SPREAD) == 0.05f,
           "restore puts the wear back");
}

void the_wear_of_simulated_sessions_can_be_left_to_the_game()
{
    Game g;
    Skipped s(g);
    RaceRules r(g.w, g.w.reflection());
    r.stock_skipped_wear(true);
    r.set("{\"ers\":false}", nullptr);
    expect(s.at(g.w, 0, s.WEAR) == 0.25f && s.at(g.w, 2, s.SPREAD) == 0.05f, "every track keeps the game's wear");
    expect(g.w.get<float>(g.sim + 0x48) == 0.0f, "the race itself still has no ERS wear");
}

void a_map_that_moved_is_written_anew_and_its_old_memory_left_alone()
{
    Game g;
    Skipped s(g);
    RaceRules r(g.w, g.w.reflection());
    r.set("{\"ers\":false}", nullptr);
    const uintptr_t old = s.tracks;
    s.tracks = Skipped::fill(g.w);
    g.w.set<uintptr_t>(s.map + ue::MAP_DATA, s.tracks);
    r.tick(race_rules::SCAN_MS * 2);
    expect(s.at(g.w, 0, s.WEAR) == race_rules::SKIPPED_WEAR, "the moved map has the low ERS wear");
    expect(r.restore(nullptr).ok() && s.at(g.w, 0, s.WEAR) == 0.25f, "restore puts the moved map back");
    expect(g.w.get<float>(old + s.VALUE + s.IN_TRACK + s.WEAR) == race_rules::SKIPPED_WEAR,
           "the memory it had before is not written again");
}

void a_map_of_another_layout_is_left_alone()
{
    for (int change = 0; change < 3; change++) {
        Game g;
        Skipped s(g);
        if (change == 0)
            g.w.set<uint32_t>(s.value + ue::PROP_OFFSET, 4);
        if (change == 1)
            g.w.set<uint32_t>(s.value + ue::PROP_ELEMENT_SIZE, s.SIZE - 4);
        if (change == 2)
            g.w.set<int32_t>(s.map + ue::MAP_BITS_NUM, 1);
        RaceRules r(g.w, g.w.reflection());
        expect(r.set("{\"ers\":false}", nullptr).ok() && s.at(g.w, 0, s.WEAR) == 0.25f, "nothing of the map is written");
        expect(g.w.get<float>(g.sim + 0x48) == 0.0f, "the race itself still has no ERS wear");
    }
}

} // namespace

int main()
{
    drs_off_empties_the_zones_and_closes_the_water_gate();
    ers_off_makes_deployment_neutral();
    a_new_track_component_is_caught_on_the_tick();
    the_game_putting_values_back_is_followed_and_restore_is_exact();
    probe_reads_without_writing();
    a_set_with_both_true_writes_nothing();
    an_object_freed_and_its_memory_zeroed_is_not_written_on_restore();
    memory_reused_by_another_object_is_not_written_on_restore();
    a_serial_number_given_after_the_write_still_restores();
    the_wear_of_simulated_sessions_gives_laps_the_game_can_count();
    ers_off_almost_stops_the_wear_of_simulated_sessions();
    the_wear_of_simulated_sessions_can_be_left_to_the_game();
    a_map_that_moved_is_written_anew_and_its_old_memory_left_alone();
    a_map_of_another_layout_is_left_alone();
    return check::done("f1m race rules");
}
