#include "practice.hpp"

#include <swofty/json.hpp>

#include "car_setup.hpp"
#include "race.hpp"
#include "recording.hpp"

namespace f1m::practice {

namespace {

constexpr uint32_t FNV_START = 2166136261u, FNV_PRIME = 16777619u;
constexpr size_t MAX_TEAMS = 64, MAX_SEED = 256;
constexpr int32_t MAX_MORE_DRIVERS = 124;
constexpr uint8_t PRE_SESSION = 0;

uint32_t mix(uint32_t h, uint8_t byte) { return (h ^ byte) * FNV_PRIME; }

} // namespace

std::optional<std::optional<Choice>> parse(std::string_view json, std::string *why)
{
    swofty::json::Error err;
    const auto v = swofty::json::parse(json, &err);
    if (err.ok() && v.is_null())
        return std::optional<Choice>();
    const auto *teams = err.ok() && v.if_object() ? v["teams"].if_array() : nullptr;
    if (!teams || teams->size() > MAX_TEAMS || !v["seed"].is_string() || v["seed"].as_string().empty() ||
        v["seed"].as_string().size() > MAX_SEED) {
        *why = "practice_drivers takes {\"teams\": [team_id, ...], \"seed\": \"<text>\"} or null";
        return std::nullopt;
    }
    Choice c;
    for (const auto &t : *teams) {
        if (!t.is_int()) {
            *why = "a team id is a whole number";
            return std::nullopt;
        }
        c.teams.insert(t.as_int());
    }
    c.seed = v["seed"].as_string();
    return c;
}

uint32_t dice(std::string_view seed, uint8_t track, int64_t team)
{
    uint32_t h = FNV_START;
    for (char c : seed)
        h = mix(h, static_cast<uint8_t>(c));
    h = mix(h, track);
    for (int i = 0; i < 8; i++)
        h = mix(h, static_cast<uint8_t>(static_cast<uint64_t>(team) >> (8 * i)));
    // FNV's high bits, which the game's dice show first, change little with the last bytes.
    h ^= h >> 16;
    h *= 0x85ebca6bu;
    h ^= h >> 13;
    return h ? h : FNV_START;
}

Held begin(Platform &p, uintptr_t manager, uint8_t index, const Choice &choice)
{
    Held held;
    uintptr_t state = 0;
    uint8_t stage = 0, count = 0, track = 0;
    int64_t team = -1;
    if (!manager || !p.get(manager + MANAGER_STATE, &state) || !state || !p.get(state + car_setup::STAGE, &stage) ||
        stage != FIRST_PRACTICE || !p.get(state + sim::TEAM_COUNT, &count) || index >= count ||
        !p.get(state + recording::SESSION_TRACK_ID, &track) || !p.get(state + sim::TEAMS + index * sim::TEAM_STRIDE, &team) ||
        team <= 0)
        return held;
    if (choice.teams.count(team)) {
        const uintptr_t at = manager + MANAGER_OWN_TEAM;
        if (!p.get(at, &held.own) || !p.put(at, index))
            return held;
        held.own_at = at;
        held.kept = true;
    } else {
        uintptr_t stream = 0;
        if (!p.get(manager + MANAGER_DICE, &stream) || !stream || !p.get(stream + DICE_SEED, &held.dice) ||
            !p.put(stream + DICE_SEED, dice(choice.seed, track, team)))
            return held;
        held.dice_at = stream + DICE_SEED;
    }
    held.team = team;
    return held;
}

void finish(Platform &p, const Held &held)
{
    if (held.own_at)
        p.put(held.own_at, held.own);
    if (held.dice_at)
        p.put(held.dice_at, held.dice);
}

int64_t driver(Platform &p, uintptr_t manager, uintptr_t car)
{
    uintptr_t state = 0;
    uint8_t row = 0;
    int32_t count = 0;
    int64_t id = -1;
    if (!car || !p.get(manager + MANAGER_STATE, &state) || !state || !p.get(car + CAR_DRIVER, &row) ||
        !p.get(state + STATE_DRIVER_COUNT, &count) || row >= count || !p.get(state + STATE_DRIVERS + row * DRIVER_ROW, &id))
        return -1;
    return id;
}

std::optional<std::vector<Seat>> parse_line_up(std::string_view json, std::string *why)
{
    swofty::json::Error err;
    const auto v = swofty::json::parse(json, &err);
    const auto *cars = err.ok() && v.if_object() ? v["cars"].if_array() : nullptr;
    std::vector<Seat> out;
    std::set<int64_t> seen_cars, seen_drivers;
    bool good = cars && !cars->empty() && cars->size() <= sim::MAX_CARS;
    for (size_t i = 0; good && i < cars->size(); i++) {
        const auto *pair = (*cars)[i].if_array();
        good = pair && pair->size() == 2 && (*pair)[0].is_int() && (*pair)[1].is_int() && (*pair)[0].as_int() >= 0 &&
               (*pair)[0].as_int() < static_cast<int64_t>(sim::MAX_CARS) && (*pair)[1].as_int() > 0 &&
               seen_cars.insert((*pair)[0].as_int()).second && seen_drivers.insert((*pair)[1].as_int()).second;
        if (good)
            out.emplace_back(static_cast<unsigned>((*pair)[0].as_int()), (*pair)[1].as_int());
    }
    if (!good) {
        *why = "line_up takes {\"cars\": [[car, driver id], ...]}, no car and no driver twice";
        return std::nullopt;
    }
    return out;
}

std::optional<int64_t> parse_driver(std::string_view json, std::string *why)
{
    swofty::json::Error err;
    const auto v = swofty::json::parse(json.empty() ? std::string_view("null") : json, &err);
    if (!err.ok() || !v.if_object() || !v["driver"].is_int() || v["driver"].as_int() <= 0) {
        *why = "car_driver takes {\"driver\": <driver id>}";
        return std::nullopt;
    }
    return v["driver"].as_int();
}

namespace {

// The ids of the session's drivers by the row a car names them with; -1 past the end or when one doesn't read.
int64_t row_driver(Platform &p, uintptr_t state, int32_t count, uintptr_t more, int32_t more_count, unsigned row)
{
    int64_t id = -1;
    const auto first = static_cast<unsigned>(count);
    const uintptr_t at = row < FIRST_ROWS ? state + STATE_DRIVERS + row * DRIVER_ROW : more + (row - FIRST_ROWS) * DRIVER_ROW;
    if (row < FIRST_ROWS ? row >= first : row - FIRST_ROWS >= static_cast<unsigned>(more_count))
        return -1;
    return p.get(at, &id) ? id : -1;
}

struct Table {
    uintptr_t state = 0, more = 0;
    int32_t count = 0, more_count = 0;
    bool ok = false;
};

Table table(Platform &p, uintptr_t sim)
{
    Table t;
    t.ok = sim && p.get(sim + sim::SESSION, &t.state) && t.state && p.get(t.state + STATE_DRIVER_COUNT, &t.count) &&
           t.count >= 0 && t.count <= FIRST_ROWS;
    // The second block is only read once the first is full, as the game itself numbers its rows on from there.
    if (t.ok && t.count == FIRST_ROWS &&
        (!p.get(t.state + STATE_MORE_DRIVERS, &t.more) || !p.get(t.state + STATE_MORE_COUNT, &t.more_count) || !t.more ||
         t.more_count < 0 || t.more_count > MAX_MORE_DRIVERS))
        t.more_count = 0;
    return t;
}

} // namespace

int64_t seated(Platform &p, uintptr_t sim, unsigned car)
{
    const Table t = table(p, sim);
    uint8_t row = 0;
    if (!t.ok || car >= car_count(p, sim) || !p.get(car_block(sim, car) + CAR_DRIVER, &row))
        return -1;
    return row_driver(p, t.state, t.count, t.more, t.more_count, row);
}

bool known(Platform &p, uintptr_t sim, int64_t driver)
{
    const Table t = table(p, sim);
    for (int32_t i = 0; t.ok && i < t.count + t.more_count; i++)
        if (row_driver(p, t.state, t.count, t.more, t.more_count, static_cast<unsigned>(i)) == driver)
            return true;
    return false;
}

std::optional<unsigned> own_seat(Platform &p, uintptr_t sim, int64_t seat)
{
    uint8_t slot = 0, team = 0;
    if (!sim || seat < 1 || seat > 2 || !p.get(sim + sim::PLAYER_TEAM, &slot))
        return std::nullopt;
    // Two cars for each team, in the order of the team table (rva 0x2329ab0).
    const unsigned car = slot * 2u + static_cast<unsigned>(seat - 1);
    if (car >= car_count(p, sim) || !p.get(car_block(sim, car) + sim::CAR_TEAM, &team) || team != slot)
        return std::nullopt;
    return car;
}

bool open(Platform &p, uintptr_t sim)
{
    uintptr_t state = 0;
    uint8_t stage = 0, type = 0;
    return sim && p.get(sim + sim::SESSION, &state) && state && p.get(state + car_setup::STAGE, &stage) &&
           stage == FIRST_PRACTICE && p.get(sim + sim::SESSION_TYPE, &type) && type == PRE_SESSION;
}

std::optional<std::string> put(Platform &p, uintptr_t sim, uintptr_t handlers, const Calls &calls, const std::vector<Seat> &seats)
{
    uintptr_t db = 0;
    if (!handlers || !p.get(handlers + HANDLER_DB, &db) || !db)
        return "the race's command handlers are not captured yet (they are when a race weekend's screen registers its events)";
    const auto teams = car_teams(p, sim);
    std::vector<Seat> todo;
    for (const auto &[car, driver] : seats) {
        if (seated(p, sim, car) == driver)
            continue;
        // The sim's own function finds the team by one byte.
        if (car >= teams.size() || teams[car] < 1 || teams[car] > 255)
            return "the team of car " + std::to_string(car) + " does not read";
        if (!known(p, sim, driver))
            return "driver " + std::to_string(driver) + " is not in this session";
        todo.emplace_back(car, driver);
    }
    for (const auto &[car, driver] : todo) {
        uintptr_t ret = 0;
        const auto id = static_cast<uintptr_t>(driver), team = static_cast<uintptr_t>(teams[car]), seat = uintptr_t{car % 2 + 1};
        if (!p.call4(calls.assign, db, id, team, seat, &ret) || !p.call4(calls.seat, sim, team, id, seat, &ret))
            return "the game's driver pick faulted";
    }
    for (const auto &[car, driver] : seats)
        if (seated(p, sim, car) != driver)
            return "car " + std::to_string(car) + " has another driver after it";
    return std::nullopt;
}

} // namespace f1m::practice
