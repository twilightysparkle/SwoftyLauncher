#pragma once

#include "core/runtime/build_proof.hpp"

#include <algorithm>
#include <bit>
#include <cmath>
#include <cstddef>
#include <cstdint>
#include <cstdio>
#include <cstring>
#include <string>
#include <utility>
#include <vector>

// The race recorder's state of the cars, as Car_TyreDeformation_CheckParticles writes it and Car_State_Read_Snapshot
// reads it (saved_race_guard.cpp): a count, then one record per car with no length and no mark between them. A record
// starts with a byte 0 and 0x75 bytes of fixed fields; the values registered for recording, the parts off the car, the
// damage of the body and of the tyres follow, and what each of them holds decides the record's length. This header
// follows those rules over the bytes alone, with no Windows calls, for the host unit test.
namespace runtime::saved_race {

namespace bp = build_proof;

inline constexpr const char *ENV = "SWOFTY_SAVED_RACE_LOG";

// Whether the hooks go in: only when turned on, and then when the build's layout holds.
template <class Layout> bool armed(bool on, Layout &&layout_holds) { return on && layout_holds(); }

inline constexpr bp::Proof LAYOUT{"the recorded car state (CarLive +0x2e0, +0x5d8, +0x5e0 and its record)",
                                  bp::bit(bp::Build::kb) | bp::bit(bp::Build::steam_1_0_145)};

inline constexpr size_t FIXED = 0x76;
inline constexpr size_t MOST_CARS = 64;
inline constexpr size_t MOST_BODY_PARTS = 32;
// The largest state the recorder has a holder for.
inline constexpr size_t MOST_BYTES = 0x10000;
inline constexpr size_t MOST_RECORD = 0x4000;
inline constexpr size_t MOST_PARTS = 0x400;
inline constexpr uint32_t NO_PLACE = 0xf;
inline constexpr size_t PLACE = 20, PARTICLE = 12, TYRES = 52;

// What the length of a car's record depends on beside its own bytes.
struct Shape {
    // Stored with the state, not the running game's: 11 from 1.0.141, 12 from 1.0.145, whose records are 4 bytes longer.
    uint8_t version = 0;
    // Bytes of the registered values.
    uint32_t values = 0;
    bool body = false, tyres = false;
    uint32_t body_parts = 0;
    uint32_t body_pieces[MOST_BODY_PARTS] = {};
};

struct Record {
    // 0 when the bytes end before the record does, or hold more than a car can have.
    size_t length = 0;
    uint32_t parts_off = 0;
    int last_part = -1;
    uint32_t body_parts = 0;
    uint32_t tyre_wheels = 0;
    uint32_t particles = 0;
};

class Bytes {
public:
    Bytes(const uint8_t *data, size_t size) : data_(data), size_(size) {}

    template <class T> T take()
    {
        T v{};
        if (skip(sizeof v))
            std::memcpy(&v, data_ + at_ - sizeof v, sizeof v);
        return v;
    }

    bool skip(size_t n)
    {
        if (n > size_ - at_)
            ok_ = false;
        if (ok_)
            at_ += n;
        return ok_;
    }

    size_t at() const { return at_; }
    bool ok() const { return ok_; }

private:
    const uint8_t *data_;
    size_t size_;
    size_t at_ = 0;
    bool ok_ = true;
};

// The record the bytes start with, as long as its own bytes say, whatever list of parts the car has now.
inline Record record_of(const uint8_t *data, size_t size, const Shape &shape)
{
    Record r;
    Bytes in(data, size);
    in.skip(FIXED + shape.values);
    uint32_t used = in.take<uint32_t>(), masks[32] = {};
    for (uint32_t i = 0; i < 32; i++)
        if (used >> i & 1)
            masks[i] = in.take<uint32_t>();
    uint8_t pair = 0;
    for (uint32_t i = 0; i < MOST_PARTS && in.ok(); i++) {
        if (!(masks[i / 32] >> (i % 32) & 1))
            continue;
        pair = r.parts_off % 2 ? uint8_t(pair >> 4) : in.take<uint8_t>();
        if ((pair & 0xf) != NO_PLACE)
            in.skip(PLACE);
        r.parts_off++;
        r.last_part = int(i);
    }
    r.body_parts = in.take<uint8_t>();
    if (r.body_parts > (shape.body ? shape.body_parts : 0))
        return r;
    for (uint32_t i = 0; i < r.body_parts; i++)
        in.skip(2 + (shape.version > 3 ? shape.body_pieces[i] : 0));
    r.tyre_wheels = in.take<uint8_t>();
    if (shape.tyres)
        in.skip(TYRES);
    if (r.tyre_wheels > 0xf || (r.tyre_wheels && !shape.tyres))
        return r;
    for (int wheel = 0; wheel < 4 && r.tyre_wheels; wheel++) {
        uint32_t n = in.take<uint8_t>();
        r.particles += n;
        in.skip(n ? PLACE + PARTICLE * n : 0);
    }
    in.skip((shape.version > 9 ? 1 : 0) + (shape.version > 11 ? 4 : 0));
    r.length = in.ok() ? in.at() : 0;
    return r;
}

inline bool turn(const uint8_t *at)
{
    int16_t q[4];
    std::memcpy(q, at, sizeof q);
    float sum = 0;
    for (int16_t v : q)
        sum += float(v) * float(v);
    return std::fabs(std::sqrt(sum) / 32767.0f - 1.0f) < 0.002f;
}

// Whether a car's record starts here: 13 bytes of 0, the car's turn, 12 bytes of 0, its second turn and a position on
// the ground, which the writer puts there for every car.
inline bool starts_here(const uint8_t *data, size_t size)
{
    if (size < FIXED)
        return false;
    auto zero = [&](size_t from, size_t to) { return std::all_of(data + from, data + to, [](uint8_t b) { return !b; }); };
    if (!zero(0, 0xd) || !turn(data + 0xd) || !zero(0x15, 0x21) || !turn(data + 0x21))
        return false;
    float at[3];
    std::memcpy(at, data + 0x31, sizeof at);
    return std::all_of(at, at + 3, [](float v) { return std::fabs(v) < 1e5f; });
}

// A car's own list of parts that can come off: how many there are, how many of them are tyres, and a number made from
// each part's place in the car's model, the same for two cars of one model.
struct Parts {
    uint32_t count = 0;
    uint32_t tyres = 0;
    uint32_t model = 0;
    uint32_t off = 0;
    int last_off = -1;

    bool same_list(const Parts &o) const { return count == o.count && tyres == o.tyres && model == o.model; }
};

inline uint32_t add_place(uint32_t model, uint32_t place) { return (model ^ place) * 0x01000193u; }

enum class Next : uint8_t { right, moved, lost };

// Where the next car's record starts, when the read car's record starts at data and the game went on at `read`: the first
// start there is, as an end that is wrong can be the start of a car further on.
struct Found {
    Next next = Next::right;
    size_t at = 0;
};

inline Found next_car(const uint8_t *data, size_t size, size_t read)
{
    auto here = [&](size_t at) { return at <= size && starts_here(data + at, size - at); };
    size_t at = FIXED;
    while (at + FIXED <= size && !here(at))
        at++;
    if (!here(at))
        return {Next::lost, 0};
    return {at == read ? Next::right : Next::moved, at};
}

struct Car {
    int id = -1;
    bool retired = false;
    size_t start = 0;
    size_t length = 0;
    Parts parts;
    Record record;
};

inline const char *plural(size_t n) { return n == 1 ? "" : "s"; }

inline std::string car_line(const Car &c)
{
    char buf[256];
    int n = snprintf(buf, sizeof buf, "car %d%s: %zu bytes from %zu", c.id, c.retired ? " (retired)" : "", c.length, c.start);
    const Record &r = c.record;
    if (!r.length)
        return std::string(buf, size_t(n)) + ", its record can't be followed";
    snprintf(buf + n, sizeof buf - size_t(n), ", %u of %u parts off (last %d), %u body parts, tyres off or flat 0x%x (%u points)",
             r.parts_off, c.parts.count, r.last_part, r.body_parts, r.tyre_wheels, r.particles);
    return buf;
}

inline std::string wrong_line(const Car &c, const Found &f)
{
    std::string out = car_line(c);
    if (c.record.length && c.record.length != c.length)
        out += ", but its record has " + std::to_string(c.record.length);
    if (f.next == Next::moved)
        out += "; the next car starts at " + std::to_string(c.start + f.at);
    return f.next == Next::lost ? out + "; no next car was found" : out;
}

inline std::string lengths(const std::vector<Car> &cars)
{
    std::string out;
    size_t end = 0;
    for (const Car &c : cars) {
        out += (out.empty() ? "" : " ") + std::to_string(c.length);
        end = c.start + c.length;
    }
    return std::to_string(cars.size()) + " car" + plural(cars.size()) + ", " + std::to_string(end) + " bytes (" + out + ")";
}

inline std::string parts_text(const Parts &p)
{
    char buf[96];
    snprintf(buf, sizeof buf, "%u parts, %u of them tyres, model %08x", p.count, p.tyres, p.model);
    return buf;
}

// Each list of parts the cars have, with the cars that have it.
inline std::string lists(const std::vector<Car> &cars)
{
    std::string out;
    std::vector<bool> told(cars.size());
    for (size_t i = 0; i < cars.size(); i++) {
        if (told[i])
            continue;
        out += (out.empty() ? "" : "; ") + parts_text(cars[i].parts) + ":";
        for (size_t j = i; j < cars.size(); j++)
            if (cars[j].parts.same_list(cars[i].parts)) {
                told[j] = true;
                out += " " + std::to_string(cars[j].id);
            }
    }
    return out;
}

inline std::string saved_line(const Car &c)
{
    return "car " + std::to_string(c.id) + " (retired): " + std::to_string(c.parts.off) + " of " + std::to_string(c.parts.count) +
           " parts off (last " + std::to_string(c.parts.last_off) + ")";
}

// What of each car's record a state holds. A marked record is either everything but the fixed fields (its first byte is
// still there) or, in a full state, the fixed fields alone. Only a whole one can be followed: the others lack what a
// start is known by, or what gives the length.
enum class Holds : uint8_t { whole, all_but_fixed, fixed_alone };

inline Holds holds(uint8_t marked, uint8_t full)
{
    return !marked ? Holds::whole : full ? Holds::fixed_alone : Holds::all_but_fixed;
}

inline const char *holds_text(Holds h)
{
    return h == Holds::fixed_alone ? "only the fixed fields of each car, not its parts"
                                   : "each car's parts and damage without the fixed fields a car's start is known by";
}

// Which states the recorder reads count as the restored race: the first few after a load that worked, and only for a
// while, so a replay played later is never taken for it.
class Window {
public:
    static constexpr int STATES = 2;
    static constexpr uint64_t MOST_MS = 120'000;

    void loaded(uint32_t result, uint64_t now)
    {
        left_ = result ? 0 : STATES;
        since_ = now;
        told_ = 0;
    }

    enum class Now : uint8_t { closed, open, ran_out };

    // ran_out once, when the time is over and not every state came.
    Now at(uint64_t now)
    {
        if (left_ <= 0)
            return Now::closed;
        if (now - since_ <= MOST_MS)
            return Now::open;
        left_ = 0;
        return Now::ran_out;
    }

    void state_done() { left_--; }
    int left() const { return left_; }

    // True once per load for each kind of state that isn't whole.
    bool first(Holds h)
    {
        uint8_t bit = uint8_t(1u << uint8_t(h));
        return h != Holds::whole && !(std::exchange(told_, uint8_t(told_ | bit)) & bit);
    }

private:
    int left_ = 0;
    uint64_t since_ = 0;
    uint8_t told_ = 0;
};

// The cars of one state, in the order the game's loop hands them over: a car whose record doesn't start where the last
// one ended starts a new state.
class State {
public:
    bool follows(uint64_t begin) const { return cars_ && cars_ < MOST_CARS && begin == end_; }

    // True when the car starts a new state.
    bool add(uint64_t begin, uint64_t end)
    {
        bool fresh = !follows(begin);
        if (fresh) {
            begin_ = begin;
            cars_ = 0;
        }
        cars_++;
        end_ = end;
        return fresh;
    }

    size_t start(uint64_t begin) const { return size_t(begin - begin_); }
    size_t cars() const { return cars_; }
    void clear() { *this = State{}; }

private:
    uint64_t begin_ = 0, end_ = 0;
    size_t cars_ = 0;
};

}
