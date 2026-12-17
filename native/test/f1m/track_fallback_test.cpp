// Host unit test of track.fallback (native/f1m/core/track_fallback.hpp): a fake sim with the two TSets laid out as the
// game's getters walk them, a fake getter that answers 8 on a miss as the game's do, and the fallback to key 28.
#include "track_fallback.hpp"

#include <thread>
#include <vector>

#include "check.hpp"

using check::expect;
using check::has;
using namespace f1m;

namespace {

struct Set {
    std::vector<uint8_t> object = std::vector<uint8_t>(0x300);
    std::vector<uint8_t> elements;
    std::vector<int32_t> buckets;
    size_t stride;
    int32_t count = 0;

    Set(size_t stride_, int32_t hash_size, std::initializer_list<uint8_t> keys, bool secondary) : stride(stride_)
    {
        buckets.assign(static_cast<size_t>(hash_size), -1);
        elements.assign(keys.size() * stride, 0);
        for (uint8_t k : keys) {
            auto *e = elements.data() + static_cast<size_t>(count) * stride;
            e[0] = k;
            e[8] = k;
            int32_t chain = static_cast<int32_t>(k & (hash_size - 1));
            int32_t next = buckets[static_cast<size_t>(chain)];
            std::memcpy(e + stride - 8, &next, 4);
            buckets[static_cast<size_t>(chain)] = count++;
        }
        put<uintptr_t>(tset::ELEMENTS, reinterpret_cast<uintptr_t>(elements.data()));
        put<int32_t>(tset::COUNT, count);
        put<int32_t>(tset::FREE, 0);
        put<int32_t>(tset::HASH_SIZE, hash_size);
        if (secondary)
            put<uintptr_t>(tset::HASH, reinterpret_cast<uintptr_t>(buckets.data()));
        else
            std::memcpy(object.data() + tset::INLINE_HASH, buckets.data(), buckets.size() * 4 < 8 ? buckets.size() * 4 : 8);
    }
    template <class T> void put(size_t off, T v) { std::memcpy(object.data() + off, &v, sizeof v); }
    uintptr_t entry_of(uint8_t k) const
    {
        for (int32_t i = 0; i < count; i++)
            if (elements[static_cast<size_t>(i) * stride] == k)
                return reinterpret_cast<uintptr_t>(elements.data() + static_cast<size_t>(i) * stride + 8);
        return 0;
    }
};

struct Sim {
    std::vector<uint8_t> mem = std::vector<uint8_t>(0x5e000);
    std::vector<uint8_t> owner = std::vector<uint8_t>(0x500);
    Set data, autogen;

    Sim(std::initializer_list<uint8_t> data_keys, std::initializer_list<uint8_t> autogen_keys)
        : data(TRACK_STRIDE, 64, data_keys, true), autogen(AUTOGEN_STRIDE, 32, autogen_keys, true)
    {
        auto data_obj = reinterpret_cast<uintptr_t>(data.object.data());
        auto autogen_obj = reinterpret_cast<uintptr_t>(autogen.object.data());
        std::memcpy(data.object.data() + TRACK_DATA_AUTOGEN, &autogen_obj, 8);
        std::memcpy(owner.data() + OWNER_TRACK_DATA, &data_obj, 8);
        auto o = reinterpret_cast<uintptr_t>(owner.data());
        std::memcpy(mem.data() + SIM_OWNER, &o, 8);
    }
    uintptr_t self() { return reinterpret_cast<uintptr_t>(mem.data()); }
    void track(uint8_t id) { mem[SIM_TRACK_ID] = id; }
};

uintptr_t game_getter(Sim &s, TrackGetter g)
{
    uintptr_t r = tset::find(g == TrackGetter::data ? s.data.object.data() : s.autogen.object.data(), s.mem[SIM_TRACK_ID],
                             g == TrackGetter::data ? TRACK_STRIDE : AUTOGEN_STRIDE);
    return r ? r : TRACK_MISS;
}

uintptr_t hooked(TrackFallback &f, Sim &s, TrackGetter g)
{
    auto r = game_getter(s, g);
    return r >= TRACK_FOUND_MIN ? r : f.on_miss(g, s.self(), r);
}

void walk()
{
    Sim s({1, 2, 28, 65, 129}, {1, 2, 28, 65});
    s.track(2);
    expect(game_getter(s, TrackGetter::data) == s.data.entry_of(2) &&
               game_getter(s, TrackGetter::autogen) == s.autogen.entry_of(2),
           "the fake getter finds a key in both sets");
    s.track(65);
    expect(game_getter(s, TrackGetter::data) == s.data.entry_of(65),
           "a key that shares a bucket with another is found down the chain");
    s.track(5);
    expect(game_getter(s, TrackGetter::data) == TRACK_MISS && game_getter(s, TrackGetter::autogen) == TRACK_MISS,
           "a key with no element answers 8");
    Set small(TRACK_STRIDE, 2, {3, 4}, false);
    expect(tset::find(small.object.data(), 4, TRACK_STRIDE) == small.entry_of(4) &&
               tset::find(small.object.data(), 3, TRACK_STRIDE) == small.entry_of(3) &&
               tset::find(small.object.data(), 5, TRACK_STRIDE) == 0,
           "a set with no secondary hash array reads its inline buckets");
    expect(tset::find(nullptr, 1, TRACK_STRIDE) == 0, "no set is a miss");
}

void fallback()
{
    Sim s({1, 2, 28}, {1, 28});
    std::vector<std::string> lines;
    TrackFallback f;
    f.set_log([&](const std::string &l) { lines.push_back(l); });
    s.track(2);
    expect(hooked(f, s, TrackGetter::data) == s.data.entry_of(2) && f.misses() == 0 && lines.empty(),
           "a found track is untouched and silent");
    s.track(27);
    expect(hooked(f, s, TrackGetter::data) == s.data.entry_of(28), "a missing id answers the Hungaroring in the track data");
    expect(hooked(f, s, TrackGetter::autogen) == s.autogen.entry_of(28), "and in the autogenerated data");
    expect(lines.size() == 1 && lines[0] == "track.getter: id 27 has no data, using Hungaroring",
           "one line for the id, whichever getter missed first");
    for (int i = 0; i < 1000; i++)
        hooked(f, s, TrackGetter::data);
    expect(lines.size() == 1 && f.misses() == 1002 && f.fallbacks() == 1002, "later misses of the id are counted and not logged");
    s.track(200);
    hooked(f, s, TrackGetter::data);
    s.track(127);
    hooked(f, s, TrackGetter::autogen);
    s.track(200);
    hooked(f, s, TrackGetter::autogen);
    expect(lines.size() == 3 && has(lines[1], "id 200 ") && has(lines[2], "id 127 "),
           "each id is logged once, across the whole byte range");
    expect(s.mem[SIM_TRACK_ID] == 200, "the sim's track byte is never written");
}

void without_fallback()
{
    Sim s({1, 2}, {1, 2, 28});
    std::vector<std::string> lines;
    TrackFallback f;
    f.set_log([&](const std::string &l) { lines.push_back(l); });
    s.track(9);
    expect(hooked(f, s, TrackGetter::data) == TRACK_MISS && f.fallbacks() == 0,
           "no key 28 in the map: the miss stands as the game answers it");
    hooked(f, s, TrackGetter::data);
    expect(lines.size() == 1 && has(lines[0], "has none either"), "logged once for the getter");
    expect(hooked(f, s, TrackGetter::autogen) == s.autogen.entry_of(28), "the other getter still falls back");
    s.track(28);
    TrackFallback g;
    expect(g.on_miss(TrackGetter::autogen, s.self(), TRACK_MISS) == TRACK_MISS, "a miss of 28 itself does not loop on itself");
    Sim none({}, {});
    TrackFallback h;
    expect(h.on_miss(TrackGetter::data, none.self(), TRACK_MISS) == TRACK_MISS, "an empty set answers the miss");
    expect(h.on_miss(TrackGetter::data, 0, TRACK_MISS) == TRACK_MISS, "no sim answers the miss");
    std::fill(s.mem.begin() + SIM_OWNER, s.mem.begin() + SIM_OWNER + 8, uint8_t{0});
    expect(h.on_miss(TrackGetter::data, s.self(), TRACK_MISS) == TRACK_MISS, "a sim with no owner answers the miss");
}

void threads()
{
    Sim s({1, 28}, {1, 28});
    std::atomic<int> lines{0};
    TrackFallback f;
    f.set_log([&](const std::string &) { lines++; });
    std::atomic<int> wrong{0};
    std::vector<std::thread> pool;
    for (int t = 0; t < 8; t++)
        pool.emplace_back([&] {
            for (int i = 0; i < 20000; i++) {
                auto g = i & 1 ? TrackGetter::data : TrackGetter::autogen;
                auto want = g == TrackGetter::data ? s.data.entry_of(28) : s.autogen.entry_of(28);
                if (f.on_miss(g, s.self(), TRACK_MISS) != want)
                    wrong++;
            }
        });
    for (auto &t : pool)
        t.join();
    expect(wrong == 0 && lines == 1 && f.misses() == 160000, "eight threads: every answer right, the id logged once");
}

} // namespace

int main()
{
    walk();
    fallback();
    without_fallback();
    threads();
    return check::done("f1m track fallback");
}
