#include "race.hpp"
#include "practice.hpp"
#include "crash.hpp"

#include "orders.hpp"

#include <algorithm>
#include <array>
#include <cmath>
#include <cstring>

#include <swofty/json.hpp>

namespace f1m {

const char *controller_name(Controller c)
{
    switch (c) {
    case Controller::player:
        return "player";
    case Controller::ai:
        return "ai";
    case Controller::remote:
        return "remote";
    }
    return "ai";
}

uint8_t controller_value(Controller c, uint8_t car) { return static_cast<uint8_t>((car & 1) + (c == Controller::ai ? 3 : 1)); }

std::optional<Controllers> parse_controllers(std::string_view json, std::string *why)
{
    swofty::json::Error err;
    const auto v = swofty::json::parse(json, &err);
    const auto *obj = err.ok() ? v.if_object() : nullptr;
    if (!obj) {
        *why = "set_controllers takes {\"<car index>\": \"player\" | \"ai\" | \"remote\"}, or the same by team in \"teams\"";
        return std::nullopt;
    }
    Controllers out;
    const auto &by_team = v["teams"];
    bool teams = by_team.is_object();
    if (teams && obj->size() != 1) {
        *why = "set_controllers takes cars or teams, not both";
        return std::nullopt;
    }
    for (const auto &[key, mode] : teams ? *by_team.if_object() : *obj) {
        size_t used = 0;
        int id = -1;
        try {
            id = std::stoi(key, &used);
        } catch (...) {
        }
        if (teams && (used != key.size() || id <= 0)) {
            *why = "\"" + key + "\" is not a career team id";
            return std::nullopt;
        }
        if (!teams && (used != key.size() || id < 0 || id >= static_cast<int>(sim::MAX_CARS))) {
            *why = "\"" + key + "\" is not a car index (0.." + std::to_string(sim::MAX_CARS - 1) + ")";
            return std::nullopt;
        }
        std::string m(mode.as_string());
        Controller c = Controller::ai;
        if (m == "player")
            c = Controller::player;
        else if (m == "remote")
            c = Controller::remote;
        else if (m != "ai") {
            *why = (teams ? "team " : "car ") + key + ": \"" + m + "\" is not player, ai or remote";
            return std::nullopt;
        }
        if (teams)
            out.teams[id] = c;
        else
            out.cars[static_cast<uint8_t>(id)] = c;
    }
    return out;
}

std::vector<int64_t> car_teams(Platform &p, uintptr_t sim)
{
    uintptr_t session = 0;
    uint8_t teams = 0, player_slot = 0;
    int64_t player = 0;
    unsigned cars = car_count(p, sim);
    if (!cars || !p.get(sim + sim::SESSION, &session) || !session || !p.get(session + sim::TEAM_COUNT, &teams) || !teams ||
        teams > sim::MAX_CARS / 2 || cars > teams * 2u || !p.get(session + sim::PLAYER_TEAM_ID, &player) ||
        !p.get(sim + sim::PLAYER_TEAM, &player_slot) || player_slot >= teams)
        return {};
    std::vector<int64_t> ids(teams);
    for (unsigned i = 0; i < teams; i++)
        if (!p.get(session + sim::TEAMS + i * sim::TEAM_STRIDE, &ids[i]) || ids[i] <= 0 ||
            std::find(ids.begin(), ids.begin() + i, ids[i]) != ids.begin() + i)
            return {};
    if (ids[player_slot] != player)
        return {};
    std::vector<int64_t> out(cars);
    for (unsigned i = 0; i < cars; i++) {
        uint8_t index = 0, slot = 0;
        if (!p.get(car_block(sim, i) + sim::CAR_INDEX, &index) || !p.get(car_block(sim, i) + sim::CAR_TEAM, &slot) ||
            index != i || slot >= teams)
            return {};
        out[i] = ids[slot];
    }
    return out;
}

std::vector<uint8_t> pause_layers_named(std::string_view name)
{
    if (name == "pit_options")
        return {PAUSE_PIT_OPTIONS_UI};
    if (name == "strategy")
        return {PAUSE_EDIT_STRATEGY_UI, PAUSE_SCENARIO_EDIT};
    if (name == "notifications")
        return {PAUSE_NOTIFICATIONS};
    if (name == "car_modals")
        return {PAUSE_CAR1_MODAL, PAUSE_CAR2_MODAL};
    return {};
}

std::optional<std::vector<uint8_t>> parse_layers(std::string_view json, std::string *why)
{
    swofty::json::Error err;
    const auto v = swofty::json::parse(json, &err);
    const auto *arr = err.ok() ? v.if_array() : nullptr;
    if (!arr) {
        *why = "no_pause_layers takes [layer, ...]";
        return std::nullopt;
    }
    std::vector<uint8_t> out;
    for (const auto &l : *arr) {
        if (const auto *name = l.if_string()) {
            auto layers = pause_layers_named(*name);
            if (layers.empty()) {
                *why = "\"" + *name + "\" is not a pause layer name (pit_options, strategy, notifications, car_modals)";
                return std::nullopt;
            }
            out.insert(out.end(), layers.begin(), layers.end());
            continue;
        }
        if (!l.is_int() || l.as_int() < 0 || l.as_int() > 255) {
            *why = "a layer is a name (pit_options, strategy, notifications, car_modals) or a whole number 0..255";
            return std::nullopt;
        }
        out.push_back(static_cast<uint8_t>(l.as_int()));
    }
    return out;
}

void TimeScaleFilter::set(const std::vector<uint8_t> &layers)
{
    std::lock_guard<std::mutex> lock(m_);
    listed_.fill(false);
    for (auto l : layers)
        listed_[l] = true;
}

std::vector<uint8_t> TimeScaleFilter::layers() const
{
    std::lock_guard<std::mutex> lock(m_);
    std::vector<uint8_t> out;
    for (size_t i = 0; i < listed_.size(); i++)
        if (listed_[i])
            out.push_back(static_cast<uint8_t>(i));
    return out;
}

bool TimeScaleFilter::push(uint8_t layer, bool on, float scale) const
{
    std::lock_guard<std::mutex> lock(m_);
    return !(on && scale == 0.0f && listed_[layer]);
}

const std::vector<Command> &commands()
{
    static const std::vector<Command> list = {
        {"pace", "race.cmd.pace", CommandArgs::car_value, nullptr},
        {"ers", "race.cmd.ers", CommandArgs::car_value, nullptr},
        {"lift_coast", "race.cmd.lift_coast", CommandArgs::car_value, nullptr},
        {"clear_air", "race.cmd.clear_air", CommandArgs::car_value, nullptr},
        {"kerbs", "race.cmd.kerbs", CommandArgs::car_value, nullptr},
        {"defend", "race.cmd.defend", CommandArgs::car_value, nullptr},
        {"attack", "race.cmd.attack", CommandArgs::car_value, nullptr},
        {"ers_overtake", "race.cmd.ers_overtake", CommandArgs::car_value, nullptr},
        {"team_orders", "race.cmd.team_orders", CommandArgs::car_toggle, nullptr},
        {"strategy", "race.cmd.strategy_set_active", CommandArgs::car_value, nullptr},
        {"delegation", "race.cmd.delegation", CommandArgs::car_toggle, "race.sim.delegation"},
        {"pit_call_in", "race.cmd.pit_call_in", CommandArgs::call_in, "race.sim.pit_call_in"},
        {"pit_cancel", "race.cmd.pit_call_in", CommandArgs::car_only, nullptr},
        {"delay_pit", "race.cmd.delay_pit", CommandArgs::car_toggle, "race.sim.delay_pit"},
        {"delay_pit_if_infront", "race.cmd.delay_pit_if_infront", CommandArgs::car_toggle, "race.sim.delay_pit_if_infront"},
        {"pit_on_sc", "race.cmd.pit_on_sc", CommandArgs::car_toggle, "race.sim.pit_on_sc"},
        {"retire", "race.cmd.retire", CommandArgs::car_toggle, "race.sim.retire", 1},
        {"pit_release", "race.cmd.pit_release", CommandArgs::car_toggle, nullptr},
        {"pit_request", "race.cmd.pit_request", CommandArgs::pit_stop, nullptr},
        {"tyre_select", "race.cmd.tyre_select", CommandArgs::car_value, nullptr},
        {"fuel_load", "race.cmd.fuel_load", CommandArgs::fuel_load, nullptr},
        {"setup_update", "race.cmd.args", CommandArgs::setup, nullptr},
        {"car_setup", "race.cmd.setup_update", CommandArgs::car_setup, nullptr},
        {"auto_stop", "race.cmd.setup_submit", CommandArgs::car_only, nullptr},
        {"setup_submit", "race.cmd.setup_submit", CommandArgs::car_only, nullptr},
        {"quali_replace_part", "race.cmd.quali_replace_part", CommandArgs::part_toggle, nullptr},
        {"radio", "race.cmd.comms_response", CommandArgs::radio, nullptr},
        {"playback_rate", "race.cmd.set_playback_rate", CommandArgs::session_rate, nullptr},
        {"pause", "race.cmd.sim_pause", CommandArgs::session_pause, nullptr},
    };
    return list;
}

const Command *command(std::string_view name)
{
    for (const auto &c : commands())
        if (c.name == name)
            return &c;
    return nullptr;
}

std::optional<float> command_rate(std::string_view args, std::string *why)
{
    swofty::json::Error err;
    const auto v = swofty::json::parse(args.empty() ? std::string_view("null") : args, &err);
    const swofty::json::Value *value = v.is_object() ? &v["value"] : &v;
    if (!err.ok() || !value->is_number() || !(value->as_double() > 0) || value->as_double() > MAX_PLAYBACK_RATE) {
        *why = "playback_rate takes {\"value\": r}, 0 < r <= " + std::to_string(static_cast<int>(MAX_PLAYBACK_RATE));
        return std::nullopt;
    }
    return static_cast<float>(value->as_double());
}

std::optional<bool> command_pause(std::string_view args, std::string *why)
{
    swofty::json::Error err;
    const auto v = swofty::json::parse(args.empty() ? std::string_view("null") : args, &err);
    const swofty::json::Value *value = v.is_object() ? &v["value"] : &v;
    if (!err.ok() || !value->is_bool()) {
        *why = "pause takes {\"value\": true | false}";
        return std::nullopt;
    }
    return value->as_bool();
}

std::optional<bool> layer_pauses(Platform &p, uintptr_t map, uint8_t layer)
{
    const auto scale = layer_scale(p, map, layer);
    return scale ? std::optional(*scale == 0.0f) : std::nullopt;
}

bool screen_pauses(Platform &p, uintptr_t map, uint8_t layer)
{
    bool on = false;
    return layer_scale(p, map, layer, &on) == 0.0f && on;
}

std::optional<float> layer_scale(Platform &p, uintptr_t map, uint8_t layer, bool *on)
{
    constexpr float NONE = -1;
    constexpr uintptr_t NUM = 0x8, FREE = 0x34, INLINE_HASH = 0x38, HASH = 0x40, HASH_SIZE = 0x48;
    constexpr uintptr_t ELEMENT = 0x14, SCALE = 0x4, ON = 0x8, NEXT_ID = 0xc;
    constexpr int32_t MAX_LAYERS = 256;
    uintptr_t elements = 0, hash = 0;
    int32_t num = 0, unused = 0, buckets = 0, id = -1;
    if (!p.get(map, &elements) || !p.get(map + NUM, &num) || !p.get(map + FREE, &unused) || num < 0 || num > MAX_LAYERS ||
        unused < 0 || unused > num)
        return std::nullopt;
    if (num == unused)
        return NONE;
    if (!p.get(map + HASH, &hash) || !p.get(map + HASH_SIZE, &buckets) || buckets < 1 || buckets > MAX_LAYERS * 2 ||
        (buckets & (buckets - 1)))
        return std::nullopt;
    if (!p.get((hash ? hash : map + INLINE_HASH) + static_cast<uintptr_t>(layer & (buckets - 1)) * sizeof id, &id))
        return std::nullopt;
    for (int32_t seen = 0; id != -1; seen++) {
        uint8_t key = 0;
        const uintptr_t at = elements + static_cast<uintptr_t>(id) * ELEMENT;
        if (seen == num || id < 0 || id >= num || !p.get(at, &key))
            return std::nullopt;
        if (key == layer) {
            float scale = 0;
            uint8_t set = 0;
            if (!p.get(at + SCALE, &scale) || (on && !p.get(at + ON, &set)))
                return std::nullopt;
            if (on)
                *on = set != 0;
            return scale;
        }
        if (!p.get(at + NEXT_ID, &id))
            return std::nullopt;
    }
    return NONE;
}

std::optional<uint8_t> command_value(const Command &c, std::string_view args, std::string *why)
{
    if (c.args == CommandArgs::car_only)
        return 0;
    swofty::json::Error err;
    const auto v = swofty::json::parse(args.empty() ? std::string_view("null") : args, &err);
    if (!err.ok()) {
        *why = "the args are not JSON";
        return std::nullopt;
    }
    const swofty::json::Value *value = &v;
    if (v.is_object())
        value = &v["value"];
    if (value->is_null()) {
        if (c.args == CommandArgs::car_toggle)
            return 1;
        *why = std::string(c.name) + " needs {\"value\": n}";
        return std::nullopt;
    }
    if (value->is_bool())
        return value->as_bool() ? 1 : 0;
    if (!value->is_int() || value->as_int() < 0 || value->as_int() > 255) {
        *why = std::string(c.name) + ": the value is a whole number 0..255";
        return std::nullopt;
    }
    return static_cast<uint8_t>(value->as_int());
}

namespace {

std::optional<uintptr_t> byte_field(const swofty::json::Value &o, std::string_view key, std::optional<uintptr_t> absent,
                                    const char *name, std::string *why)
{
    const auto *v = o.find(key);
    if (!v || v->is_null()) {
        if (!absent)
            *why = std::string(name) + " needs \"" + std::string(key) + "\"";
        return absent;
    }
    if (v->is_bool())
        return v->as_bool() ? 1 : 0;
    if (!v->is_int() || v->as_int() < 0 || v->as_int() > 255) {
        *why = std::string(name) + ": \"" + std::string(key) + "\" is a whole number 0..255";
        return std::nullopt;
    }
    return static_cast<uintptr_t>(v->as_int());
}

} // namespace

std::optional<CommandParams> command_params(const Command &c, std::string_view args, std::string *why)
{
    CommandParams out;
    if (c.args == CommandArgs::car_setup) {
        out.car = car_setup::parse(args, why);
        return out.car ? std::optional(out) : std::nullopt;
    }
    if (c.args != CommandArgs::pit_stop && c.args != CommandArgs::fuel_load && c.args != CommandArgs::part_toggle &&
        c.args != CommandArgs::radio && c.args != CommandArgs::setup && c.args != CommandArgs::call_in) {
        auto v = command_value(c, args, why);
        if (!v)
            return std::nullopt;
        out.rest[0] = *v;
        return out;
    }
    swofty::json::Error err;
    const auto v = swofty::json::parse(args.empty() ? std::string_view("{}") : args, &err);
    if (!err.ok() || !v.is_object()) {
        *why = std::string(c.name) + " takes an object of args";
        return std::nullopt;
    }
    if (c.args == CommandArgs::call_in) {
        auto reason = byte_field(v, "reason", 0, c.name, why);
        if (!reason)
            return std::nullopt;
        if (*reason > orders::MAX_PIT_REASON) {
            *why = "pit_call_in: \"reason\" is a PitLaneReason, 0..8";
            return std::nullopt;
        }
        out.rest[0] = *reason;
        return out;
    }
    if (c.args == CommandArgs::pit_stop) {
        auto tyre = byte_field(v, "tyre", 0, c.name, why);
        auto parts = byte_field(v, "parts", 0, c.name, why);
        auto penalty = byte_field(v, "penalty", 0, c.name, why);
        if (!tyre || !parts || !penalty)
            return std::nullopt;
        bool tyres = v.find("tyre") && !v["tyre"].is_null();
        if (!tyres && !*parts && !*penalty) {
            *why = "pit_request needs a tyre set, parts or a penalty to serve, as the game's own pit screen sends it";
            return std::nullopt;
        }
        out.rest = {tyres ? 1u : 0u, *tyre, *parts ? 1u : 0u, *penalty ? 1u : 0u};
        out.count = 4;
        return out;
    }
    if (c.args == CommandArgs::radio) {
        const auto *accept = v.find("accept");
        auto dilemma = byte_field(v, "dilemma", std::nullopt, c.name, why);
        if (!accept || !accept->is_bool()) {
            *why = "radio needs {\"accept\": true | false, \"dilemma\": 1..7}";
            return std::nullopt;
        }
        if (!dilemma || *dilemma < 1 || *dilemma > MAX_DILEMMA) {
            *why = "radio: \"dilemma\" is an ECommsDilemma, 1..7";
            return std::nullopt;
        }
        out.rest = {accept->as_bool() ? 1u : 0u, *dilemma};
        out.count = 2;
        return out;
    }
    if (c.args == CommandArgs::setup) {
        SetupArgs parsed;
        for (const auto &[key, value] : *v.if_object()) {
            if (key == "locked" || key == "agree_break") {
                if (!value.is_bool()) {
                    *why = "setup_update: \"" + key + "\" is true or false";
                    return std::nullopt;
                }
                (key == "locked" ? parsed.locked : parsed.agree_break) = value.as_bool();
                continue;
            }
            size_t i = 0;
            while (i < setup::KEYS.size() && key != setup::KEYS[i].name)
                i++;
            if (i == setup::KEYS.size()) {
                *why = "setup_update: \"" + key + "\" is not a setup key";
                return std::nullopt;
            }
            if (value.is_null())
                continue;
            if (!value.is_number() || !std::isfinite(value.as_double()) || value.as_double() < 0 || value.as_double() > 1) {
                *why = std::string("setup_update: \"") + key + "\" is the slider's place, a number in 0..1";
                return std::nullopt;
            }
            parsed.values[i] = static_cast<float>(value.as_double());
        }
        bool any = std::any_of(parsed.values.begin(), parsed.values.end(), [](const auto &x) { return x.has_value(); });
        if (!any) {
            *why = "setup_update needs at least one of the setup keys";
            return std::nullopt;
        }
        out.setup = parsed;
        out.count = 1;
        return out;
    }
    if (c.args == CommandArgs::part_toggle) {
        auto part = byte_field(v, "part", std::nullopt, c.name, why);
        auto replace = byte_field(v, "replace", 1, c.name, why);
        if (!part || !replace)
            return std::nullopt;
        if (*part >= car_setup::PARTS_COUNT) {
            *why = "quali_replace_part's part is an EPartType, 0.." + std::to_string(car_setup::PARTS_COUNT - 1);
            return std::nullopt;
        }
        out.rest = {*part, *replace ? 1u : 0u};
        out.count = 2;
        return out;
    }
    const auto *fuel = v.find("fuel");
    if (!fuel || !fuel->is_number() || fuel->as_double() < 0 || fuel->as_double() > MAX_FUEL_KG) {
        *why = "fuel_load needs {\"fuel\": kg}, 0..200";
        return std::nullopt;
    }
    const auto *laps = v.find("laps");
    if (laps && !laps->is_null() && (!laps->is_number() || laps->as_double() < 0 || laps->as_double() > 1000)) {
        *why = "fuel_load: \"laps\" is 0..1000";
        return std::nullopt;
    }
    out.fuel = static_cast<float>(fuel->as_double());
    out.rest[0] = laps && !laps->is_null() ? static_cast<uintptr_t>(laps->as_double()) : 0;
    return out;
}

uintptr_t setup::block(uintptr_t weekend, unsigned car)
{
    return weekend + BLOCK + static_cast<uintptr_t>(car >> 1) * TEAM_STRIDE + static_cast<uintptr_t>(car & 1) * CAR_STRIDE +
           IN_BLOCK;
}

std::optional<std::array<uint8_t, setup::SIZE>> apply_setup(const std::array<uint8_t, setup::SIZE> &current,
                                                            const SetupArgs &args, std::string *why)
{
    std::array<uint8_t, setup::SIZE> out = current;
    bool changes_locked_part = false;
    for (size_t i = 0; i < setup::KEYS.size(); i++) {
        if (!args.values[i])
            continue;
        float before = 0;
        std::memcpy(&before, current.data() + setup::KEYS[i].offset, sizeof before);
        if (*args.values[i] != before && i != setup::FREE_WHILE_LOCKED)
            changes_locked_part = true;
        std::memcpy(out.data() + setup::KEYS[i].offset, &*args.values[i], sizeof(float));
    }
    if (args.locked && changes_locked_part && !args.agree_break) {
        *why = "the car's parc ferme is locked: only the front wing can change (agree_break sends the car to the pit lane start)";
        return std::nullopt;
    }
    return out;
}

std::vector<uintptr_t> incident_rows(Platform &p, uintptr_t sim, const IsA &is_a)
{
    using namespace incidents;
    std::vector<uintptr_t> rows;
    uintptr_t session = 0, data = 0, control = 0;
    if (!sim || !p.get(sim + sim::SESSION, &session) || !session || !p.get(session + SESSION_DATA, &data) || !data ||
        !p.get(data + DATA_RACE_CONTROL, &control) || !control || !is_a(control, "RaceSimRaceControlDataAsset"))
        return rows;
    for (uintptr_t response : RESPONSES) {
        uintptr_t table = 0, elements = 0, secondary = 0;
        int32_t num = 0, num_bits = 0;
        if (!p.get(control + response, &table) || !table || !is_a(table, "DataTable"))
            continue;
        uintptr_t map = table + TABLE_ROW_MAP;
        if (!p.get(map + MAP_DATA, &elements) || !p.get(map + MAP_NUM, &num) || !p.get(map + MAP_SECONDARY_BITS, &secondary) ||
            !p.get(map + MAP_NUM_BITS, &num_bits) || !elements || num < 0 || static_cast<size_t>(num) > MAX_ROWS ||
            num_bits < num || (!secondary && static_cast<size_t>(num) > INLINE_BITS))
            continue;
        uintptr_t bits = secondary ? secondary : map + MAP_INLINE_BITS;
        for (int32_t i = 0; i < num; i++) {
            uint32_t word = 0;
            uintptr_t row = 0;
            if (!p.get(bits + static_cast<uintptr_t>(i / 32) * 4, &word) || !((word >> (i % 32)) & 1))
                continue;
            if (p.get(elements + static_cast<uintptr_t>(i) * MAP_ELEMENT + MAP_VALUE, &row) && row &&
                std::find(rows.begin(), rows.end(), row) == rows.end())
                rows.push_back(row);
        }
    }
    return rows;
}

std::optional<std::string> pit_release_refusal(uint32_t sim_flags, uint8_t car_hold)
{
    if (sim_flags & sim::RELEASE_BLOCKED)
        return std::string("the session's pit release block is on (the game ignores a release while it is)");
    if (car_hold)
        return std::string("the car's own release hold is on (the game ignores a release while it is)");
    return std::nullopt;
}

unsigned car_count(Platform &p, uintptr_t sim)
{
    uintptr_t session = 0;
    uint8_t n = 0;
    if (!sim || !p.get(sim + sim::SESSION, &session) || !session || !p.get(session + sim::COUNT, &n))
        return 0;
    return n <= sim::MAX_CARS ? n : 0;
}

uintptr_t car_block(uintptr_t sim, unsigned car) { return sim + sim::CARS + car * sim::CAR_STRIDE; }

namespace {

template <class T> T at(const uint8_t *data, uintptr_t offset)
{
    T v;
    std::memcpy(&v, data + offset, sizeof v);
    return v;
}

swofty::json::Value doubles(const uint8_t *data, uintptr_t offset, int n)
{
    swofty::json::Array a;
    for (int i = 0; i < n; i++)
        a.emplace_back(at<double>(data, offset + static_cast<uintptr_t>(i) * 8));
    return swofty::json::Value(std::move(a));
}

bool read_car_data(Platform &p, uintptr_t sim, unsigned car, uint8_t (&d)[cardata::SIZE])
{
    using namespace cardata;
    uintptr_t actor = 0;
    uint8_t id = 0;
    return car < MAX_ACTORS && p.get(sim + CAR_ACTORS + car * 8, &actor) && actor && p.get(actor + ACTOR_SIM_ID, &id) &&
           id == car && p.read(actor + CAR_DATA, d, sizeof d);
}

void car_fields(Platform &p, uintptr_t sim, unsigned car, swofty::json::Object &c)
{
    using namespace cardata;
    using swofty::json::Value;
    uint8_t d[SIZE];
    if (!read_car_data(p, sim, car, d))
        return;
    auto i64 = [](auto v) { return Value(static_cast<int64_t>(v)); };
    auto f64 = [](float v) { return Value(static_cast<double>(v)); };
    // The game counts places from 0 and adds 1 for its screens.
    c["position"] = i64(at<int32_t>(d, RACE_POS) + 1);
    c["lap"] = i64(at<int32_t>(d, LAP_COUNT));
    c["lap_progress"] = f64(at<float>(d, LAP_PROGRESS));
    c["complete"] = i64(d[COMPLETE]);
    c["disqualified"] = d[DISQUALIFIED] != 0;
    c["pit_state"] = i64(d[PIT_STATE]);
    c["gap_to_leader"] = f64(at<float>(d, GAP_TO_LEADER));
    c["laps_lapped"] = i64(at<int32_t>(d, LAPS_LAPPED));
    c["fuel"] = f64(at<float>(d, FUEL));
    c["damage"] = i64(d[DAMAGE]);
    swofty::json::Object tyre;
    tyre["type"] = i64(d[TYRE_TYPE]);
    tyre["compound"] = i64(d[TYRE_COMPOUND]);
    tyre["set"] = i64(d[TYRE_SET]);
    tyre["wear"] = i64(d[TYRE_WEAR]);
    tyre["lowest_wear"] = i64(d[TYRE_LOWEST_WEAR]);
    tyre["temperature"] = i64(d[TYRE_TEMPERATURE]);
    c["tyre"] = std::move(tyre);
    swofty::json::Object ers;
    ers["percent"] = i64(at<int32_t>(d, ERS_PERCENT));
    ers["charge"] = f64(at<float>(d, ERS_CHARGE));
    ers["deploy"] = f64(at<float>(d, ERS_DEPLOY));
    ers["state"] = i64(d[ERS_STATE]);
    c["ers"] = std::move(ers);
    swofty::json::Object wear;
    wear["engine"] = i64(d[ENGINE_WEAR]);
    wear["gearbox"] = i64(d[GEARBOX_WEAR]);
    wear["ers"] = i64(d[ERS_WEAR]);
    c["wear"] = std::move(wear);
    swofty::json::Object times;
    times["best_lap"] = f64(at<float>(d, BEST_LAP));
    times["last_lap"] = f64(at<float>(d, LAST_LAP));
    times["current_lap"] = f64(at<float>(d, CURRENT_LAP));
    swofty::json::Array sectors;
    for (uintptr_t s = 0; s < 3; s++) {
        swofty::json::Object sector;
        sector["time"] = f64(at<float>(d, SECTOR_TIMES + s * SECTOR_STRIDE));
        sector["state"] = i64(d[SECTOR_TIMES + s * SECTOR_STRIDE + SECTOR_STATE]);
        sectors.emplace_back(std::move(sector));
    }
    times["sectors"] = std::move(sectors);
    c["times"] = std::move(times);
    swofty::json::Object penalty;
    penalty["seconds"] = f64(at<float>(d, PENALTY_SECONDS));
    penalty["grid"] = i64(at<int32_t>(d, GRID_PENALTY));
    c["penalty"] = std::move(penalty);
    swofty::json::Object pose;
    pose["position"] = doubles(d, POSITION, 3);
    pose["orientation"] = doubles(d, ORIENTATION, 4);
    pose["velocity_kph"] = doubles(d, VELOCITY_KPH, 3);
    pose["speed_kph"] = i64(at<int32_t>(d, SPEED_KPH));
    c["pose"] = std::move(pose);
}

} // namespace

std::optional<Battery> battery(Platform &p, uintptr_t sim, unsigned car)
{
    constexpr uintptr_t ERS_MODE = 0x5;
    uint8_t d[cardata::SIZE];
    Battery b;
    if (!read_car_data(p, sim, car, d) || !p.get(sim + sim::DRIVER_COMMANDS + car * sim::COMMAND_STRIDE + ERS_MODE, &b.mode))
        return std::nullopt;
    b.lap = at<int32_t>(d, cardata::LAP_COUNT);
    b.percent = at<int32_t>(d, cardata::ERS_PERCENT);
    return b;
}

std::string poses_json(Platform &p, uintptr_t sim)
{
    float clock = 0;
    p.get(sim + sim::CLOCK, &clock);
    auto at = static_cast<int64_t>(static_cast<double>(clock) * 1000.0 + 0.5);
    unsigned n = car_count(p, sim);
    swofty::json::Array poses;
    for (unsigned i = 0; i < n; i++) {
        uint8_t d[cardata::SIZE];
        if (!read_car_data(p, sim, i, d))
            continue;
        swofty::json::Object o;
        o["car"] = static_cast<int64_t>(i);
        o["at"] = at;
        o["position"] = doubles(d, cardata::POSITION, 3);
        o["orientation"] = doubles(d, cardata::ORIENTATION, 4);
        poses.emplace_back(std::move(o));
    }
    swofty::json::Object out;
    out["poses"] = std::move(poses);
    return swofty::json::dump(swofty::json::Value(std::move(out)));
}

std::string frame_json(Platform &p, uintptr_t sim, const std::map<uint8_t, Controller> &applied,
                       const std::string &fields_missing, const std::string &recording, uintptr_t handlers)
{
    using swofty::json::Value;
    swofty::json::Object o;
    float second = 0;
    uint8_t player_team = 0, session_type = 0;
    unsigned n = car_count(p, sim);
    o["sim_second"] = p.get(sim + sim::SECOND, &second) ? Value(static_cast<double>(second)) : Value();
    o["player_team"] = p.get(sim + sim::PLAYER_TEAM, &player_team) ? Value(static_cast<int64_t>(player_team)) : Value();
    o["session_type"] = p.get(sim + sim::SESSION_TYPE, &session_type) ? Value(static_cast<int64_t>(session_type)) : Value();
    o["car_count"] = static_cast<int64_t>(n);
    swofty::json::Array cars;
    const auto career = car_teams(p, sim);
    for (unsigned i = 0; i < n; i++) {
        uintptr_t car = car_block(sim, i);
        uint8_t index = 0, team = 0, controller = 0;
        swofty::json::Object c;
        if (!p.get(car + sim::CAR_INDEX, &index) || !p.get(car + sim::CAR_TEAM, &team) ||
            !p.get(car + sim::CAR_CONTROLLER, &controller))
            break;
        c["index"] = static_cast<int64_t>(index);
        c["team"] = static_cast<int64_t>(team);
        c["team_id"] = i < career.size() ? Value(career[i]) : Value();
        if (const int64_t driver = practice::seated(p, sim, i); driver > 0)
            c["driver"] = driver;
        c["controller"] = static_cast<int64_t>(controller);
        auto it = applied.find(static_cast<uint8_t>(i));
        c["control"] = std::string(it != applied.end() ? controller_name(it->second)
                                                       : (controller == 1 || controller == 2 ? "player" : "ai"));
        uint8_t block[sim::COMMAND_STRIDE];
        if (p.read(sim + sim::DRIVER_COMMANDS + i * sim::COMMAND_STRIDE, block, sizeof block)) {
            swofty::json::Object d;
            for (const auto &b : sim::DRIVER_BYTES)
                d[b.name] = static_cast<int64_t>(block[b.offset]);
            c["driver_commands"] = std::move(d);
        }
        if (fields_missing.empty())
            car_fields(p, sim, i, c);
        if (const auto sets =
                it != applied.end() && it->second == Controller::remote ? car_setup::tyre_sets(p, handlers, i) : std::nullopt) {
            swofty::json::Array rows;
            for (const auto &set : *sets) {
                swofty::json::Array row;
                for (int64_t v : {int64_t(set.id), int64_t(set.type), int64_t(set.left), int64_t(set.away)})
                    row.emplace_back(v);
                rows.emplace_back(std::move(row));
            }
            c["tyre_sets"] = std::move(rows);
        }
        cars.emplace_back(std::move(c));
    }
    o["cars"] = std::move(cars);
    swofty::json::Object missing;
    if (!fields_missing.empty())
        missing["fields"] = fields_missing;
    o["unavailable"] = std::move(missing);
    std::string out = swofty::json::dump(Value(std::move(o)));
    if (!recording.empty())
        out.insert(out.size() - 1, ",\"recording\":" + recording);
    return out;
}

} // namespace f1m

namespace f1m {

std::string incidents_json(Platform &p, uintptr_t sim, const IsA &is_a)
{
    using namespace incidents;
    swofty::json::Array rows;
    for (uintptr_t row : incident_rows(p, sim, is_a)) {
        uint8_t head[ROW_RESPONSES + RESPONSE_COUNT] = {};
        if (!p.read(row, head, sizeof head))
            continue;
        swofty::json::Object o;
        o["severity"] = static_cast<int64_t>(head[8]);
        o["location"] = static_cast<int64_t>(head[9]);
        o["practice"] = static_cast<int64_t>(head[ROW_RESPONSES]);
        o["qualifying"] = static_cast<int64_t>(head[ROW_RESPONSES + 1]);
        o["race"] = static_cast<int64_t>(head[ROW_RESPONSES + 2]);
        rows.emplace_back(std::move(o));
    }
    swofty::json::Object o;
    o["rows"] = swofty::json::Value(std::move(rows));
    return swofty::json::dump(swofty::json::Value(std::move(o)));
}

std::optional<unsigned> apply_incidents(Platform &p, uintptr_t sim, std::string_view json, const IsA &is_a, std::string *why)
{
    crash::Writing writing("race");
    using namespace incidents;
    swofty::json::Error err;
    const swofty::json::Value v = swofty::json::parse(json, &err);
    const swofty::json::Value *list = err.ok() && v.is_object() ? v.find("rows") : nullptr;
    if (!list || !list->if_array()) {
        *why = "incidents take {\"rows\": [...]}";
        return std::nullopt;
    }
    auto rows = incident_rows(p, sim, is_a);
    if (rows.size() != list->if_array()->size()) {
        *why = "the host has " + std::to_string(list->if_array()->size()) + " incident rows, this game has " +
               std::to_string(rows.size());
        return std::nullopt;
    }
    std::vector<std::array<uint8_t, RESPONSE_COUNT>> want;
    for (size_t i = 0; i < rows.size(); i++) {
        const swofty::json::Value &e = (*list->if_array())[i];
        uint8_t head[ROW_RESPONSES + RESPONSE_COUNT] = {};
        if (!p.read(rows[i], head, sizeof head))
            continue;
        auto sev = e.find("severity");
        auto loc = e.find("location");
        if (!sev || !sev->is_number() || !loc || !loc->is_number() || head[8] != sev->as_int() || head[9] != loc->as_int()) {
            *why = "incident row " + std::to_string(i) + " is not the same row on this game";
            return std::nullopt;
        }
        std::array<uint8_t, RESPONSE_COUNT> r{};
        const char *keys[RESPONSE_COUNT] = {"practice", "qualifying", "race"};
        for (size_t k = 0; k < RESPONSE_COUNT; k++) {
            auto n = e.find(keys[k]);
            if (!n || !n->is_number() || n->as_int() < 0 || n->as_int() > 8) {
                *why = std::string("incident row ") + std::to_string(i) + " has a bad " + keys[k];
                return std::nullopt;
            }
            r[k] = static_cast<uint8_t>(n->as_int());
        }
        want.push_back(r);
    }
    unsigned written = 0;
    for (size_t i = 0; i < rows.size() && i < want.size(); i++)
        if (p.write(rows[i] + ROW_RESPONSES, want[i].data(), want[i].size()))
            written++;
    return written;
}

} // namespace f1m
