#include "car_setup.hpp"

#include <cmath>
#include <cstring>

#include <swofty/json.hpp>

#include "orders.hpp"
#include "race.hpp"

namespace f1m::car_setup {

namespace {

constexpr std::array<const char *, 5> PART_NAMES = {"toe", "camber", "anti_roll", "front_wing", "rear_wing"};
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
        if (tyre) {
            auto type = tyre_type(p, handlers, car, v.tyre_id);
            if (!type)
                return std::nullopt;
            v.tyre_type = *type;
        }
    }
    if (qualifying(p, sim))
        v.plan = read_plan(p, sim + PLANS + (car & 1) * PLAN_STRIDE);
    return v;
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
    return v;
}

std::optional<std::string> apply(Platform &p, uintptr_t sim, uintptr_t handlers, const Calls &calls, unsigned car,
                                 const Values &v)
{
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
    // The game's own confirm goes through the records of its player's two cars, and past them for any other (rva 0x2288160).
    if (!before && !orders::own_car(p, sim, car))
        return "another player's car can't be set up during a session yet";
    if (auto stage = stage_of(p, sim); !before && (!stage || *stage == RACE || *stage == SPRINT))
        return "the fuel and set-up of a car do not change during a race";
    if (before) {
        uintptr_t at = setup::block(weekend, car), ret = 0;
        Bytes now{};
        if (!p.read(at, now.data(), now.size()))
            return "the car's set-up does not read";
        const Bytes want = with(now, v);
        Bytes given = want;
        if (!p.call(calls.update, handlers, car, reinterpret_cast<uintptr_t>(given.data()), &ret))
            return "the game's own set-up change faulted";
        if (!p.read(at, now.data(), now.size()) || now != want)
            return "the game did not take the set-up for this car";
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
    if (v.plan && qualifying(p, sim)) {
        uintptr_t at = car_at(sim, car) + CAR_PLAN;
        if (!p.put(at, v.plan->flying) || !p.put(at + 4, static_cast<uint8_t>(v.plan->cooldown)) ||
            !p.put(at + 8, v.plan->extra_fuel) || read_plan(p, at) != v.plan)
            return "the game did not take the run plan for this car";
    }
    return std::nullopt;
}

} // namespace f1m::car_setup
