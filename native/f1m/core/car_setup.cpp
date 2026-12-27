#include "car_setup.hpp"

#include <algorithm>
#include <cmath>
#include <cstring>

#include <swofty/json.hpp>

#include "orders.hpp"
#include "race.hpp"
#include "recording.hpp"

namespace f1m::car_setup {

namespace {

constexpr std::array<const char *, 5> PART_NAMES = {"toe", "camber", "anti_roll", "front_wing", "rear_wing"};
// The one of them that parc ferme leaves free.
constexpr size_t FRONT_WING = 3;
using Bytes = std::array<uint8_t, setup::SIZE>;

uintptr_t weekend_of(Platform &p, uintptr_t handlers)
{
    uintptr_t weekend = 0;
    return handlers && p.get(handlers + setup::WEEKEND, &weekend) ? weekend : 0;
}

uintptr_t car_at(uintptr_t sim, unsigned car) { return sim + sim::CARS + car * sim::CAR_STRIDE; }

Values from_bytes(const Bytes &b)
{
    Values v;
    std::memcpy(&v.fuel, b.data() + setup::FUEL, 4);
    v.tyre_type = b[setup::TYRE_TYPE];
    v.tyre_id = b[setup::TYRE_ID];
    std::memcpy(v.parts.data(), b.data() + setup::TOE, sizeof v.parts);
    return v;
}

Bytes with(Bytes b, const Values &v)
{
    std::memcpy(b.data() + setup::FUEL, &v.fuel, 4);
    b[setup::TYRE_TYPE] = v.tyre_type;
    b[setup::TYRE_ID] = v.tyre_id;
    std::memcpy(b.data() + setup::TOE, v.parts.data(), sizeof v.parts);
    return b;
}

std::optional<uint8_t> stage_of(Platform &p, uintptr_t sim)
{
    uintptr_t session = 0;
    uint8_t stage = 0;
    if (!p.get(sim + sim::SESSION, &session) || !session || !p.get(session + STAGE, &stage))
        return std::nullopt;
    return stage;
}

bool sane(const Plan &p)
{
    return p.flying >= 1 && p.flying <= MAX_PLAN_LAPS && p.extra_fuel >= -MAX_PLAN_LAPS && p.extra_fuel <= MAX_PLAN_LAPS;
}

std::optional<Plan> read_plan(Platform &p, uintptr_t at)
{
    Plan plan;
    uint8_t cooldown = 0;
    if (!p.get(at, &plan.flying) || !p.get(at + 4, &cooldown) || !p.get(at + 8, &plan.extra_fuel))
        return std::nullopt;
    plan.cooldown = cooldown != 0;
    return sane(plan) ? std::optional(plan) : std::nullopt;
}

} // namespace

std::optional<uint8_t> tyre_type(Platform &p, uintptr_t handlers, unsigned car, uint8_t id)
{
    uintptr_t weekend = weekend_of(p, handlers);
    uintptr_t at = weekend + TYRE_SETS + car * TYRE_SETS_STRIDE, sets = 0;
    int32_t count = 0;
    uint8_t type = 0;
    if (!weekend || !p.get(at, &sets) || !p.get(at + 8, &count) || !sets || id >= count ||
        !p.get(sets + id * TYRE_SET_SIZE + TYRE_SET_TYPE, &type))
        return std::nullopt;
    return type;
}

std::optional<std::vector<TyreSet>> tyre_sets(Platform &p, uintptr_t handlers, unsigned car)
{
    const uintptr_t weekend = weekend_of(p, handlers), at = weekend + TYRE_SETS + car * TYRE_SETS_STRIDE;
    uintptr_t rows = 0;
    int32_t count = 0;
    if (!weekend || car >= sim::MAX_CARS || !p.get(at, &rows) || !p.get(at + 8, &count) || !rows || count <= 0 ||
        count > MAX_TYRE_SETS)
        return std::nullopt;
    std::vector<TyreSet> sets;
    for (int32_t i = 0; i < count; i++) {
        std::array<uint8_t, TYRE_SET_SIZE> row{};
        std::array<float, 4> left{};
        if (!p.get(rows + i * TYRE_SET_SIZE, &row) || row[0] != i)
            return std::nullopt;
        std::memcpy(left.data(), &row[TYRE_SET_LEFT], sizeof left);
        if (!std::all_of(left.begin(), left.end(), [](float v) { return v >= 0 && v <= 1; }))
            return std::nullopt;
        const float least = *std::min_element(left.begin(), left.end());
        const auto percent = least < 1 ? std::min(std::lround(least * 100), 99L) : 100L;
        sets.push_back({row[0], row[TYRE_SET_TYPE], static_cast<uint8_t>(percent), row[TYRE_SET_AWAY] != 0});
    }
    return sets;
}

std::optional<bool> part_is(Platform &p, uintptr_t handlers, unsigned car, uint8_t part, bool on)
{
    uintptr_t weekend = weekend_of(p, handlers);
    uint8_t now = 0;
    if (!weekend || !p.get(setup::block(weekend, car) - STORED + REPLACED + part, &now))
        return std::nullopt;
    return (now != 0) == on;
}

bool qualifying(Platform &p, uintptr_t sim)
{
    auto stage = stage_of(p, sim);
    return stage && ((*stage >= 3 && *stage <= 5) || (*stage >= 8 && *stage <= 10));
}

std::optional<Values> read(Platform &p, uintptr_t sim, uintptr_t handlers, unsigned car)
{
    Bytes b{};
    Values v;
    if (orders::before_session(p, sim)) {
        uintptr_t weekend = weekend_of(p, handlers);
        if (!weekend)
            return std::nullopt;
        uintptr_t at = setup::block(weekend, car);
        if (!p.read(at, b.data(), b.size()))
            return std::nullopt;
        v = from_bytes(b);
        if (!p.read(at - STORED + SHOWN, v.parts.data(), sizeof v.parts))
            return std::nullopt;
    } else {
        if (!p.read(car_at(sim, car) + CAR_SETUP, b.data(), b.size()))
            return std::nullopt;
        v = from_bytes(b);
        uintptr_t at = orders::block(sim, car);
        uint8_t parts = 0, tyre = 0, fuel = 0;
        if (!p.get(at + PARTS_ON, &parts) || !p.get(at + TYRE_ON, &tyre) || !p.get(at + FUEL_ON, &fuel) ||
            (parts && !p.read(at + PARTS, v.parts.data(), sizeof v.parts)) || (tyre && !p.get(at + TYRE_ID, &v.tyre_id)) ||
            (fuel && !p.get(at + FUEL, &v.fuel)))
            return std::nullopt;
        if (tyre && !tyre_type(p, handlers, car, v.tyre_id))
            return std::nullopt;
    }
    // The set's number is what the screen goes by; the compound kept beside it can be the one of the set before.
    v.tyre_type = tyre_type(p, handlers, car, v.tyre_id).value_or(v.tyre_type);
    if (qualifying(p, sim))
        v.plan = read_plan(p, sim + PLANS + (car & 1) * PLAN_STRIDE);
    return v;
}

std::optional<Values> stored(Platform &p, uintptr_t handlers, unsigned car)
{
    Bytes b{};
    const uintptr_t weekend = weekend_of(p, handlers);
    return weekend && p.read(setup::block(weekend, car), b.data(), b.size()) ? std::optional(from_bytes(b)) : std::nullopt;
}

std::string dump(const Values &v)
{
    swofty::json::Object o;
    o["fuel"] = static_cast<double>(v.fuel);
    o["tyre"] = static_cast<int64_t>(v.tyre_id);
    o["tyre_type"] = static_cast<int64_t>(v.tyre_type);
    for (size_t i = 0; i < v.parts.size(); i++)
        o[PART_NAMES[i]] = static_cast<double>(v.parts[i]);
    if (v.plan) {
        swofty::json::Object plan;
        plan["flying"] = static_cast<int64_t>(v.plan->flying);
        plan["cooldown"] = v.plan->cooldown;
        plan["extra_fuel"] = static_cast<int64_t>(v.plan->extra_fuel);
        o["plan"] = std::move(plan);
    }
    if (v.submit)
        o["submit"] = true;
    if (!v.start_tyre)
        o["start_tyre"] = false;
    return swofty::json::dump(swofty::json::Value(std::move(o)));
}

std::optional<Values> parse(std::string_view args, std::string *why)
{
    swofty::json::Error err;
    const auto o = swofty::json::parse(args.empty() ? std::string_view("null") : args, &err);
    if (!err.ok() || !o.is_object()) {
        *why = "car_setup takes an object of args";
        return std::nullopt;
    }
    Values v;
    auto number = [&](const char *key, double max, float *out) {
        const auto &n = o[key];
        if (!n.is_number() || !(n.as_double() >= 0) || n.as_double() > max) {
            *why = std::string("car_setup: \"") + key + "\" is a number in 0.." + std::to_string(static_cast<int>(max));
            return false;
        }
        *out = static_cast<float>(n.as_double());
        return true;
    };
    auto byte = [&](const char *key, uint8_t *out) {
        const auto &n = o[key];
        if (!n.is_int() || n.as_int() < 0 || n.as_int() > 255) {
            *why = std::string("car_setup: \"") + key + "\" is a whole number 0..255";
            return false;
        }
        *out = static_cast<uint8_t>(n.as_int());
        return true;
    };
    if (!number("fuel", MAX_FUEL_KG, &v.fuel) || !byte("tyre", &v.tyre_id) || !byte("tyre_type", &v.tyre_type))
        return std::nullopt;
    for (size_t i = 0; i < v.parts.size(); i++)
        if (!number(PART_NAMES[i], 1, &v.parts[i]))
            return std::nullopt;
    if (const auto &plan = o["plan"]; !plan.is_null()) {
        auto laps = [&](const char *key) { return plan[key].is_int() && std::abs(plan[key].as_int()) <= MAX_PLAN_LAPS; };
        Plan out;
        if (plan.is_object() && laps("flying") && laps("extra_fuel") && plan["cooldown"].is_bool())
            out = {static_cast<int32_t>(plan["flying"].as_int()), static_cast<int32_t>(plan["extra_fuel"].as_int()),
                   plan["cooldown"].as_bool()};
        else
            out.flying = 0;
        if (!sane(out)) {
            *why = "car_setup: \"plan\" is {\"flying\": laps, \"cooldown\": bool, \"extra_fuel\": laps}";
            return std::nullopt;
        }
        v.plan = out;
    }
    v.submit = o["submit"].is_bool() && o["submit"].as_bool();
    v.start_tyre = !o["start_tyre"].is_bool() || o["start_tyre"].as_bool();
    return v;
}

std::optional<float> fitting_time(Platform &p, uintptr_t sim, unsigned car, const Values &v)
{
    uintptr_t session = 0;
    uint8_t team = 0, teams = 0;
    Bytes b{};
    if (!p.get(sim + sim::SESSION, &session) || !session || !p.get(session + sim::TEAM_COUNT, &teams) ||
        !p.get(car_at(sim, car) + sim::CAR_TEAM, &team) || team >= teams ||
        !p.read(car_at(sim, car) + CAR_SETUP, b.data(), b.size()))
        return std::nullopt;
    const uintptr_t record = session + sim::TEAMS + team * sim::TEAM_STRIDE;
    float fuel = 0, tyre = 0;
    std::array<float, 5> parts{};
    if (!p.get(record + TEAM_FUEL_TIME, &fuel) || !p.get(record + TEAM_TYRE_TIME, &tyre) ||
        !p.read(record + TEAM_PART_TIMES, parts.data(), sizeof parts))
        return std::nullopt;
    const Values now = from_bytes(b);
    float needs = 0;
    if (float change = std::abs(v.fuel - now.fuel); change > SAME)
        needs = change * FUEL_UNIT * fuel;
    if (v.tyre_id != now.tyre_id)
        needs = std::max(needs, tyre);
    for (size_t i = 0; i < parts.size(); i++)
        if (std::abs(v.parts[i] - now.parts[i]) > SAME)
            needs = std::max(needs, parts[i]);
    if (!(needs >= 0 && needs <= MAX_FITTING))
        return std::nullopt;
    return needs;
}

namespace {

std::optional<std::string> update(Platform &p, uintptr_t weekend, uintptr_t handlers, const Calls &calls, unsigned car,
                                  const Values &v)
{
    uintptr_t at = setup::block(weekend, car), ret = 0;
    Bytes was{}, now{};
    if (!p.read(at, was.data(), was.size()))
        return "the car's set-up does not read";
    const Bytes want = with(was, v);
    Bytes given = want;
    const bool ran = p.call(calls.update, handlers, car, reinterpret_cast<uintptr_t>(given.data()), &ret);
    const bool reads = p.read(at, now.data(), now.size());
    if (!ran)
        return reads && now == was ? "the game's own set-up change faulted"
                                   : "the game's own set-up change faulted part way, so the car may have some of it";
    if (!reads || now != want)
        return "the game did not take the set-up for this car";
    return std::nullopt;
}

uintptr_t wanted_parts(uintptr_t sim, unsigned car) { return sim + SEATS + (car & 1) * SEAT_STRIDE + SEAT_WANTED_COUNT; }

// Why the game's check can't run, asked before anything changes. It works on the weekend (rva 0x2232540 hands it
// [handlers+0x38] too), goes through these objects of it without a look, and its sim is the one the car is in.
std::optional<std::string> no_pit_lane_check(Platform &p, uintptr_t sim, uintptr_t weekend, unsigned car)
{
    uintptr_t own = 0, rules = 0, parts = 0;
    int32_t count = 0;
    if (!p.get(weekend + recording::WEEKEND_SIM, &own) || own != sim || !p.get(weekend + WEEKEND_PARTS, &parts) || !parts ||
        !p.get(weekend + WEEKEND_RULES, &rules) || !rules)
        return "the weekend is not there yet for the game's check for a pit lane start";
    if (!p.get(wanted_parts(sim, car), &count) || !p.put(wanted_parts(sim, car), count))
        return "the game's part lists do not read";
    return std::nullopt;
}

// The game looks for a pit lane start when its player moves a slider, which another player's change never does. It asks
// by seat for parts still to be fitted as well, which are this game's player's: his list counts as empty meanwhile.
bool check_pit_lane(Platform &p, uintptr_t sim, uintptr_t weekend, const Calls &calls, unsigned car)
{
    const uintptr_t wanted = wanted_parts(sim, car);
    int32_t count = 0;
    if (!p.get(wanted, &count) || !p.put(wanted, int32_t(0)))
        return false;
    const std::array<uint8_t, 2> one = {static_cast<uint8_t>(car), 1};
    uintptr_t ret = 0;
    const bool ran = p.call(calls.pit_lane, weekend, reinterpret_cast<uintptr_t>(one.data()), 0, &ret);
    return p.put(wanted, count) && ran;
}

// Parc ferme holds everything but the front wing between a qualifying and its race. Without the game's check nothing would
// send the car to the pit lane for a change there, so those parts stay as they are and the rest of the set-up counts.
std::optional<std::string> keep_locked_parts(Platform &p, uintptr_t handlers, unsigned car, Values *v, std::string *note)
{
    const auto has = stored(p, handlers, car);
    if (!has)
        return "the car's set-up does not read";
    for (size_t i = 0; i < v->parts.size(); i++) {
        if (i == FRONT_WING || std::abs(v->parts[i] - has->parts[i]) <= SAME)
            continue;
        v->parts[i] = has->parts[i];
        *note = "only the fuel, tyres and front wing changed: this version of the game can't check a car that breaks parc ferme";
    }
    return std::nullopt;
}

// Another player's car between two runs. The game's own confirm goes through the records of its player's two cars and
// past them for any other (rva 0x2288160); this is what it does to the car itself, and the time its crew needs.
std::optional<std::string> between_runs(Platform &p, uintptr_t sim, uintptr_t weekend, uintptr_t handlers, const Calls &calls,
                                        unsigned car, const Values &v)
{
    if (!calls.session || !calls.pit_lane)
        return "this game version can't set up another player's car during a session";
    const uintptr_t at = car_at(sim, car);
    uint8_t run = 0, leaving = 0;
    float ready = 0, session = 0, stage = 0;
    if (!p.get(at + orders::CAR_PIT_RUN, &run) || !p.get(orders::block(sim, car) + orders::RELEASE, &leaving) ||
        !p.get(at + CAR_READY, &ready) || !p.get(sim + sim::SECOND, &session) || !p.get(sim + STAGE_CLOCK, &stage))
        return "the car's pit state does not read";
    if (run != orders::IN_GARAGE || leaving)
        return "the car is not in its garage";
    const float now = stage + session;
    if (now < ready)
        return "the car's last set-up is still being fitted";
    auto needs = fitting_time(p, sim, car, v);
    if (!needs)
        return "the time the car's crew needs does not read";
    if (!p.put(at + CAR_READY, now + *needs))
        return "the car does not take the time its crew needs";
    auto why = update(p, weekend, handlers, calls, car, v);
    if (why)
        p.put(at + CAR_READY, ready);
    return why;
}

} // namespace

std::optional<std::string> apply(Platform &p, uintptr_t sim, uintptr_t handlers, const Calls &calls, unsigned car,
                                 const Values &wanted, std::string *note)
{
    Values v = wanted;
    uintptr_t weekend = weekend_of(p, handlers);
    if (!weekend)
        return "the weekend's set-ups are not there yet";
    auto type = tyre_type(p, handlers, car, v.tyre_id);
    if (!type)
        return "the car does not have that tyre set";
    if (*type != v.tyre_type)
        return "that tyre set is another compound in the host's game";
    bool before = orders::before_session(p, sim);
    if (!before && !v.submit)
        return "the session had already started";
    const auto stage = stage_of(p, sim);
    const bool race = stage == RACE || stage == SPRINT;
    if (!before && (!stage || race))
        return "the fuel and set-up of a car do not change during a race";
    const bool own = orders::own_car(p, sim, car), checked = calls.pit_lane && !own;
    if (checked)
        if (auto why = no_pit_lane_check(p, sim, weekend, car))
            return why;
    if (before && race && !own && !checked)
        if (auto why = keep_locked_parts(p, handlers, car, &v, note))
            return why;
    if (before) {
        if (auto why = update(p, weekend, handlers, calls, car, v))
            return why;
    } else if (!own) {
        if (auto why = between_runs(p, sim, weekend, handlers, calls, car, v))
            return why;
    } else {
        uintptr_t at = orders::block(sim, car), ret = 0;
        uint8_t waiting = 0;
        if (!p.get(at + SUBMITTED, &waiting))
            return "the car's orders do not read";
        if (waiting)
            return "the car's last set-up is still being fitted";
        bool wrote = p.put(at + FUEL, v.fuel) && p.put(at + TYRE_ID, v.tyre_id);
        for (size_t i = 0; i < v.parts.size(); i++)
            wrote = wrote && p.put(at + PARTS + i * 4, v.parts[i]);
        for (uintptr_t on : {PARTS_ON, TYRE_ON, FUEL_ON})
            wrote = wrote && p.put(at + on, uint8_t(1));
        if (!wrote)
            return "the car's orders do not take a write";
        if (!p.call(calls.submit, handlers, car, 0, &ret))
            return "the game's own set-up confirm faulted";
        if (!p.get(at + SUBMITTED, &waiting) || !waiting)
            return "the game did not take the set-up for this car";
    }
    // The car has the set-up from here on, so nothing below refuses the order.
    if (checked && !check_pit_lane(p, sim, weekend, calls, car))
        *note = "the set-up is on the car, but the game's check for a pit lane start failed";
    if (v.plan && qualifying(p, sim)) {
        uintptr_t at = car_at(sim, car) + CAR_PLAN;
        if (!p.put(at, v.plan->flying) || !p.put(at + 4, static_cast<uint8_t>(v.plan->cooldown)) ||
            !p.put(at + 8, v.plan->extra_fuel) || read_plan(p, at) != v.plan)
            *note += std::string(note->empty() ? "" : "; ") + "the set-up is on the car, but the game did not take its run plan";
    }
    return std::nullopt;
}

std::optional<std::string> settle(Platform &p, uintptr_t sim, uintptr_t handlers, const Calls &calls, unsigned car,
                                  const Values &v, bool taken)
{
    uintptr_t weekend = weekend_of(p, handlers);
    if (!weekend)
        return "the weekend's set-ups are not there yet";
    if (!orders::own_car(p, sim, car))
        return "only a car of this game's own player waits for an answer";
    if (!v.submit || orders::before_session(p, sim))
        return std::nullopt;
    const uintptr_t at = orders::block(sim, car), stored = setup::block(weekend, car), record = stored - STORED;
    uint8_t parts_on = 0, tyre_on = 0, fuel_on = 0, tyre = 0;
    float fuel = 0;
    std::array<float, 5> parts{};
    Bytes has{};
    if (!p.get(at + PARTS_ON, &parts_on) || !p.get(at + TYRE_ON, &tyre_on) || !p.get(at + FUEL_ON, &fuel_on) ||
        !p.read(at + PARTS, parts.data(), sizeof parts) || !p.get(at + TYRE_ID, &tyre) || !p.get(at + FUEL, &fuel) ||
        !p.read(stored, has.data(), has.size()))
        return "the car's orders do not read";
    if (taken && tyre_type(p, handlers, car, v.tyre_id) != v.tyre_type)
        return "the car does not have that tyre set";
    auto same = [](float a, float b) { return std::abs(a - b) <= SAME; };
    const bool new_parts = parts_on && !std::equal(parts.begin(), parts.end(), v.parts.begin(), same);
    const bool new_tyre = tyre_on && tyre != v.tyre_id, new_fuel = fuel_on && !same(fuel, v.fuel);
    // A refused one gives the car what it has, and with it the screen.
    const Values now = taken ? v : from_bytes(has);
    if (auto why = update(p, weekend, handlers, calls, car, now))
        return why;
    bool wrote = p.put(at + SUBMITTED, uint8_t(0));
    wrote = (new_parts || p.put(at + PARTS_ON, uint8_t(0))) && wrote;
    wrote = (new_tyre || p.put(at + TYRE_ON, uint8_t(0))) && wrote;
    wrote = (new_fuel || p.put(at + FUEL_ON, uint8_t(0))) && wrote;
    // The game's own change leaves the sliders alone for a car without a tried set-up (rva 0x2262fc0).
    for (size_t i = 0; i < parts.size(); i++) {
        wrote = p.put(record + SHOWN + i * 4, new_parts ? parts[i] : now.parts[i]) && wrote;
        wrote = (new_parts || p.put(record + PART_TIMES + i * 4, 0.0f)) && wrote;
    }
    if (!new_tyre)
        wrote = p.put(record + LOOKED_AT_TYRE, int32_t(-1)) && wrote;
    wrote = p.put(record + CHANGED, uint8_t(1)) && wrote;
    return wrote ? std::nullopt : std::optional<std::string>("the car's orders do not take a write");
}

} // namespace f1m::car_setup
