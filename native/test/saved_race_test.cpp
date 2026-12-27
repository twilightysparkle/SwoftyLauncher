// Host-native unit test for the core's saved race log (native/src/core/guards/session/saved_race_logic.hpp), on made-up
// car records. Built and run by native/test/run_tests.sh saved_race.

#include "core/guards/env.hpp"
#include "core/guards/session/saved_race_logic.hpp"

#include <algorithm>
#include <cstdint>
#include <cstdio>
#include <map>
#include <random>
#include <string>
#include <vector>

namespace sr = runtime::saved_race;

static int failures;

static void check(bool ok, const char *what)
{
    printf("%s: %s\n", ok ? "ok  " : "FAIL", what);
    failures += !ok;
}

using Raw = std::vector<uint8_t>;

static std::mt19937 rng(7);

static uint32_t below(uint32_t n) { return std::uniform_int_distribution<uint32_t>(0, n - 1)(rng); }

template <class T> static void put(Raw &out, T v)
{
    auto *p = reinterpret_cast<const uint8_t *>(&v);
    out.insert(out.end(), p, p + sizeof v);
}

static void junk(Raw &out, size_t n)
{
    while (n--)
        out.push_back(uint8_t(below(256)));
}

static void put_turn(Raw &out)
{
    std::normal_distribution<float> d;
    float q[4], sum = 0;
    for (float &v : q) {
        v = d(rng);
        sum += v * v;
    }
    for (float v : q)
        put(out, int16_t(v / std::sqrt(sum) * 32767.0f));
}

constexpr uint32_t SAVED_PARTS = 60;

static sr::Shape shape(uint8_t version = 12)
{
    return {.version = version, .values = 37, .body = true, .tyres = true, .body_parts = 3, .body_pieces = {3, 0, 4}};
}

// A record as the game writes it, with the parts named by their place in the saved list and how gone each is.
static Raw record(const std::map<uint32_t, uint8_t> &off, uint8_t wheels, uint8_t version = 12)
{
    const sr::Shape s = shape();
    Raw out(13);
    put_turn(out);
    out.resize(0x21);
    put_turn(out);
    junk(out, 8);
    for (float v : {float(below(4000)) - 2000.0f, 12.5f, float(below(4000)) - 2000.0f, 1.0f})
        put(out, v);
    junk(out, sr::FIXED + s.values - out.size());
    uint32_t masks[32] = {}, used = 0;
    for (auto [part, gone] : off) {
        masks[part / 32] |= 1u << (part % 32);
        used |= 1u << (part / 32);
    }
    put(out, used);
    for (uint32_t m : masks)
        if (m)
            put(out, m);
    for (auto it = off.begin(); it != off.end();) {
        auto one = it++, two = it;
        out.push_back(uint8_t(one->second | (two != off.end() ? two->second << 4 : 0)));
        junk(out, one->second == sr::NO_PLACE ? 0 : sr::PLACE);
        if (two == off.end())
            break;
        junk(out, two->second == sr::NO_PLACE ? 0 : sr::PLACE);
        it++;
    }
    out.push_back(uint8_t(s.body_parts));
    for (uint32_t i = 0; i < s.body_parts; i++)
        junk(out, 2 + s.body_pieces[i]);
    out.push_back(wheels);
    junk(out, sr::TYRES);
    for (int w = 0; w < 4 && wheels; w++) {
        uint8_t n = wheels >> w & 1 ? 0 : 50;
        out.push_back(n);
        junk(out, n ? sr::PLACE + n * sr::PARTICLE : 0);
    }
    junk(out, version > 11 ? 5 : 1);
    return out;
}

// A car out of the race: a few parts gone and one of the last four of the saved list, a wheel, off.
static Raw retired_car()
{
    std::map<uint32_t, uint8_t> off;
    for (uint32_t i = below(9); i; i--)
        off[below(SAVED_PARTS - 4)] = uint8_t(below(16));
    off[SAVED_PARTS - 1 - below(4)] = uint8_t(below(16));
    return record(off, uint8_t(1 + below(15)));
}

// Where the game stops when the car it has now lists only `parts` parts: the bits past them count for nothing.
static size_t game_read(const uint8_t *data, size_t size, uint32_t parts)
{
    Raw copy(data, data + size);
    size_t at = sr::FIXED + shape().values;
    uint32_t used;
    std::memcpy(&used, copy.data() + at, 4);
    at += 4;
    std::vector<uint32_t> bits;
    for (uint32_t w = 0; w <= parts / 32; w++) {
        if (!(used >> w & 1))
            continue;
        uint32_t m;
        std::memcpy(&m, copy.data() + at, 4);
        at += 4;
        for (uint32_t b = 0; b < 32; b++)
            if (m >> b & 1 && w * 32 + b < parts)
                bits.push_back(b);
    }
    uint8_t pair = 0;
    for (size_t i = 0; i < bits.size() && at < size; i++) {
        pair = i % 2 ? uint8_t(pair >> 4) : copy[at++];
        at += (pair & 0xf) == sr::NO_PLACE ? 0 : sr::PLACE;
    }
    Raw rest(sr::FIXED + shape().values + 4);
    if (at < size)
        rest.insert(rest.end(), copy.begin() + std::ptrdiff_t(at), copy.end());
    sr::Record r = sr::record_of(rest.data(), rest.size(), shape());
    return r.length ? at + r.length - (sr::FIXED + shape().values + 4) : at;
}

struct Race {
    Raw bytes;
    std::vector<size_t> starts;
    std::vector<bool> out;
};

static Race race(size_t cars, int retired)
{
    Race r;
    for (size_t i = 0; i < cars; i++) {
        r.starts.push_back(r.bytes.size());
        r.out.push_back(int(below(uint32_t(cars))) < retired);
        Raw one =
            r.out.back()
                ? retired_car()
                : record(below(3) ? std::map<uint32_t, uint8_t>{} : std::map<uint32_t, uint8_t>{{3, 0}, {9, 15}, {40, 7}}, 0);
        r.bytes.insert(r.bytes.end(), one.begin(), one.end());
    }
    return r;
}

struct Tally {
    int cars = 0, right = 0, found = 0, wrong = 0;
};

// Reads every car of `r` from its true start with a list of `parts` parts and asks where the next one starts.
static void follow(const Race &r, uint32_t parts, Tally &t)
{
    for (size_t i = 0; i + 1 < r.starts.size(); i++) {
        const uint8_t *data = r.bytes.data() + r.starts[i];
        size_t size = r.bytes.size() - r.starts[i], next = r.starts[i + 1] - r.starts[i];
        size_t read = game_read(data, size, parts);
        sr::Found f = sr::next_car(data, size, read);
        t.cars++;
        t.right += f.next == sr::Next::right;
        t.found += f.next == sr::Next::moved && f.at == next;
        t.wrong += (f.next == sr::Next::right) != (read == next) || (f.next != sr::Next::lost && f.at != next);
    }
}

int main()
{
    Raw one = record({{3, 0}, {9, 15}, {40, 7}}, 0);
    sr::Record r = sr::record_of(one.data(), one.size(), shape());
    check(r.length == one.size() && r.parts_off == 3 && r.last_part == 40 && r.body_parts == 3 && !r.tyre_wheels,
          "a car's record is followed to its end");
    Raw out = record({{2, 15}, {58, 4}}, 0x4);
    r = sr::record_of(out.data(), out.size(), shape());
    check(r.length == out.size() && r.last_part == 58 && r.tyre_wheels == 4 && r.particles == 150,
          "a wheel that is off counts, also when the car's own list is shorter");
    check(!sr::record_of(out.data(), out.size() - 1, shape()).length, "a record cut short has no length");
    sr::Shape bare = shape();
    bare.body = false;
    check(!sr::record_of(out.data(), out.size(), bare).length, "body damage on a car without any has no length");

    for (uint8_t version : {uint8_t(11), uint8_t(12)}) {
        Raw state;
        std::vector<size_t> starts;
        for (int i = 0; i < 6; i++) {
            starts.push_back(state.size());
            Raw car = i == 3 ? record({{2, 15}, {58, 4}}, 0x4, version) : record({}, 0, version);
            state.insert(state.end(), car.begin(), car.end());
        }
        bool own = true, other = true;
        for (size_t i = 0; i + 1 < starts.size(); i++) {
            const uint8_t *data = state.data() + starts[i];
            size_t size = state.size() - starts[i], length = starts[i + 1] - starts[i];
            own &= sr::record_of(data, size, shape(version)).length == length &&
                   sr::next_car(data, size, length).next == sr::Next::right;
            size_t wrong = sr::record_of(data, size, shape(version == 11 ? 12 : 11)).length;
            sr::Found next = sr::next_car(data, size, wrong);
            other &= wrong == (version == 11 ? length + 4 : length - 4) && next.next == sr::Next::moved && next.at == length;
        }
        check(own, version == 11 ? "every car of a 1.0.141 state is right" : "every car of a 1.0.145 state is right");
        check(other, "read as the other game version's, every car is 4 bytes off, from the first one on");
    }

    Tally same, longer, shorter;
    for (int i = 0; i < 400; i++) {
        Race race_now = race(2 + below(21), int(below(4)));
        follow(race_now, SAVED_PARTS, same);
        follow(race_now, 70, longer);
        follow(race_now, SAVED_PARTS - 4, shorter);
    }
    check(same.cars > 1000 && same.right == same.cars && !same.wrong, "with the saved list every car is right");
    check(longer.right == longer.cars && !longer.wrong, "with a longer list every car is right");
    check(shorter.found > 100 && !shorter.wrong && shorter.found + shorter.right == shorter.cars,
          "with a shorter list each car after a lost wheel is found again");
    Race three = race(3, 0);
    sr::Found f = sr::next_car(three.bytes.data(), three.bytes.size(), three.starts[2]);
    check(f.next == sr::Next::moved && f.at == three.starts[1], "a wrong end on a later car's start is no right one");

    int false_starts = 0;
    size_t places = 0;
    for (int i = 0; i < 20; i++) {
        Race now = race(22, 3);
        for (size_t at = 0; at < now.bytes.size(); at++, places++)
            false_starts += sr::starts_here(now.bytes.data() + at, now.bytes.size() - at) &&
                            std::find(now.starts.begin(), now.starts.end(), at) == now.starts.end();
    }
    check(places > 100000 && !false_starts, "no other place looks like the start of a car");
    Raw zeros(0x400);
    check(!sr::starts_here(zeros.data(), zeros.size()), "zeros are no start of a car");

    for (int i = 0; i < 20000; i++) {
        Raw noise;
        junk(noise, below(0x300));
        if (noise.size() > 0x9b && i % 2)
            std::fill_n(noise.begin() + 0x9b, 4, uint8_t(i % 4 == 1 ? 1 : 0));
        sr::Record any = sr::record_of(noise.data(), noise.size(), shape());
        sr::Found f = sr::next_car(noise.data(), noise.size(), below(0x400));
        if (any.length > noise.size() || (f.next != sr::Next::lost && f.at > noise.size())) {
            check(false, "broken bytes are never followed past their end");
            break;
        }
    }

    sr::Window w;
    check(w.at(5) == sr::Window::Now::closed, "without a load no state counts as the restored race");
    w.loaded(0x50, 10);
    check(w.at(11) == sr::Window::Now::closed, "a load that failed restores nothing");
    w.loaded(0, 1000);
    check(w.at(1000 + sr::Window::MOST_MS) == sr::Window::Now::open, "the states after a load count");
    w.state_done();
    w.state_done();
    check(w.at(1001) == sr::Window::Now::closed, "only the first two states count");
    w.loaded(0, 1000);
    check(w.at(1001 + sr::Window::MOST_MS) == sr::Window::Now::ran_out &&
              w.at(1002 + sr::Window::MOST_MS) == sr::Window::Now::closed,
          "a replay long after a load isn't the restored race, and that is told once");
    w.loaded(0, 1000);
    constexpr sr::Holds FIXED_ALONE = sr::Holds::fixed_alone, ALL_BUT_FIXED = sr::Holds::all_but_fixed;
    check(w.first(FIXED_ALONE) && !w.first(FIXED_ALONE) && w.first(ALL_BUT_FIXED) && !w.first(ALL_BUT_FIXED) &&
              !w.first(sr::Holds::whole),
          "each kind of state that isn't whole is told once per load");
    w.loaded(0, 2000);
    check(w.first(FIXED_ALONE) && w.first(ALL_BUT_FIXED), "and again after the next load");
    check(sr::holds(0, 0) == sr::Holds::whole && sr::holds(0, 1) == sr::Holds::whole && sr::holds(1, 0) == ALL_BUT_FIXED &&
              sr::holds(1, 1) == FIXED_ALONE,
          "a marked record is everything but the fixed fields, or in a full state those alone");

    sr::State s;
    check(s.add(100, 150) && !s.add(150, 180) && s.cars() == 2 && s.start(150) == 50, "cars that follow on are one state");
    check(s.add(184, 200) && s.cars() == 1 && !s.start(184), "a gap starts a new state");
    for (uint64_t i = 1; i < sr::MOST_CARS; i++)
        s.add(200 + (i - 1), 200 + i);
    check(s.cars() == sr::MOST_CARS && !s.follows(200 + sr::MOST_CARS - 1), "a state holds at most 64 cars");

    sr::Car car{.id = 8,
                .retired = true,
                .start = 9000,
                .length = 1691,
                .parts = {.count = 56},
                .record = sr::record_of(out.data(), out.size(), shape())};
    car.record.length = 1711;
    std::string line = sr::wrong_line(car, {sr::Next::moved, 1711});
    check(line == "car 8 (retired): 1691 bytes from 9000, 2 of 56 parts off (last 58), 3 body parts, tyres off or flat 0x4 (150 "
                  "points), but its record has 1711; the next car starts at 10711",
          "a wrong car's line says where it went wrong");
    check(sr::lengths({{.length = 700}, {.start = 700, .length = 800}}) == "2 cars, 1500 bytes (700 800)",
          "the summary has every length");

    auto with = [](int id, uint32_t count, uint32_t tyres, uint32_t model) {
        return sr::Car{.id = id, .parts = {.count = count, .tyres = tyres, .model = model}};
    };
    check(sr::lists({with(0, 62, 4, 0xab), with(1, 58, 0, 0xab), with(2, 62, 4, 0xab)}) ==
              "62 parts, 4 of them tyres, model 000000ab: 0 2; 58 parts, 0 of them tyres, model 000000ab: 1",
          "cars with the same list of parts are named together");
    check(sr::add_place(sr::add_place(0, 3), 7) != sr::add_place(sr::add_place(0, 7), 3), "the order of the parts counts");
    check(sr::saved_line({.id = 6, .retired = true, .parts = {.count = 62, .off = 3, .last_off = 59}}) ==
              "car 6 (retired): 3 of 62 parts off (last 59)",
          "a saved car's line");

    int asked = 0;
    auto layout = [&] { return ++asked > 0; };
    for (const char *value : {static_cast<const char *>(nullptr), "", "0", "off", "on"})
        check(!sr::armed(swofty_core::guards::switch_on(value), layout), "without SWOFTY_SAVED_RACE_LOG=1 nothing is hooked");
    check(!asked, "and the layout isn't looked up");
    check(sr::armed(swofty_core::guards::switch_on("1"), layout), "SWOFTY_SAVED_RACE_LOG=1 turns the log on");
    check(!sr::armed(true, [] { return false; }), "but not on a build whose layout doesn't hold");

    printf("%s\n", failures ? "FAILED" : "all passed");
    return failures ? 1 : 0;
}
