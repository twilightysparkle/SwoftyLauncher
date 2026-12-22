#include "practice.hpp"

#include <swofty/json.hpp>

#include "car_setup.hpp"
#include "race.hpp"
#include "recording.hpp"

namespace f1m::practice {

namespace {

constexpr uint32_t FNV_START = 2166136261u, FNV_PRIME = 16777619u;
constexpr size_t MAX_TEAMS = 64, MAX_SEED = 256;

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

} // namespace f1m::practice
