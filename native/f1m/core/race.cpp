#include "race.hpp"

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

std::optional<std::map<uint8_t, Controller>> parse_controllers(std::string_view json, std::string *why)
{
    swofty::json::Error err;
    auto v = swofty::json::parse(json, &err);
    const auto *obj = err.ok() ? v.if_object() : nullptr;
    if (!obj) {
        *why = "set_controllers takes {\"<car index>\": \"player\" | \"ai\" | \"remote\"}";
        return std::nullopt;
    }
    std::map<uint8_t, Controller> out;
    for (const auto &[key, mode] : *obj) {
        size_t used = 0;
        int car = -1;
        try {
            car = std::stoi(key, &used);
        } catch (...) {
        }
        if (used != key.size() || car < 0 || car >= static_cast<int>(sim::MAX_CARS)) {
            *why = "\"" + key + "\" is not a car index (0.." + std::to_string(sim::MAX_CARS - 1) + ")";
            return std::nullopt;
        }
        std::string m(mode.as_string());
        if (m == "player")
            out[static_cast<uint8_t>(car)] = Controller::player;
        else if (m == "ai")
            out[static_cast<uint8_t>(car)] = Controller::ai;
        else if (m == "remote")
            out[static_cast<uint8_t>(car)] = Controller::remote;
        else {
            *why = "car " + key + ": \"" + m + "\" is not player, ai or remote";
            return std::nullopt;
        }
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
    auto v = swofty::json::parse(json, &err);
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

bool TimeScaleFilter::push(uint8_t layer, bool on, float scale)
{
    std::lock_guard<std::mutex> lock(m_);
    if (on && scale == 0.0f && listed_[layer]) {
        skipped_[layer] = true;
        return false;
    }
    return true;
}

bool TimeScaleFilter::pop(uint8_t layer)
{
    std::lock_guard<std::mutex> lock(m_);
    if (skipped_[layer]) {
        skipped_[layer] = false;
        return false;
    }
    return true;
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
        {"pit_call_in", "race.cmd.pit_call_in", CommandArgs::car_toggle, "race.sim.pit_call_in"},
        {"delay_pit", "race.cmd.delay_pit", CommandArgs::car_toggle, "race.sim.delay_pit"},
        {"delay_pit_if_infront", "race.cmd.delay_pit_if_infront", CommandArgs::car_toggle, "race.sim.delay_pit_if_infront"},
        {"pit_on_sc", "race.cmd.pit_on_sc", CommandArgs::car_toggle, "race.sim.pit_on_sc"},
        {"retire", "race.cmd.retire", CommandArgs::car_toggle, "race.sim.retire", 1},
        {"pit_release", "race.cmd.pit_release", CommandArgs::car_toggle, nullptr},
        {"pit_request", "race.cmd.pit_request", CommandArgs::pit_stop, nullptr},
        {"tyre_select", "race.cmd.tyre_select", CommandArgs::car_value, nullptr},
        {"fuel_load", "race.cmd.fuel_load", CommandArgs::fuel_load, nullptr},
        {"setup_update", "race.cmd.args", CommandArgs::setup, nullptr},
        {"setup_submit", "race.cmd.setup_submit", CommandArgs::car_only, nullptr},
        {"quali_replace_part", "race.cmd.quali_replace_part", CommandArgs::part_toggle, nullptr},
        {"radio", "race.cmd.comms_response", CommandArgs::radio, nullptr},
        {"playback_rate", "race.cmd.set_playback_rate", CommandArgs::session_rate, nullptr},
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
    auto v = swofty::json::parse(args.empty() ? std::string_view("null") : args, &err);
    const swofty::json::Value *value = v.is_object() ? &v["value"] : &v;
    if (!err.ok() || !value->is_number() || !(value->as_double() > 0) || value->as_double() > MAX_PLAYBACK_RATE) {
        *why = "playback_rate takes {\"value\": r}, 0 < r <= " + std::to_string(static_cast<int>(MAX_PLAYBACK_RATE));
        return std::nullopt;
    }
    return static_cast<float>(value->as_double());
}

std::optional<uint8_t> command_value(const Command &c, std::string_view args, std::string *why)
{
    if (c.args == CommandArgs::car_only)
        return 0;
    swofty::json::Error err;
    auto v = swofty::json::parse(args.empty() ? std::string_view("null") : args, &err);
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
    if (c.args != CommandArgs::pit_stop && c.args != CommandArgs::fuel_load && c.args != CommandArgs::part_toggle &&
        c.args != CommandArgs::radio && c.args != CommandArgs::setup) {
        auto v = command_value(c, args, why);
        if (!v)
            return std::nullopt;
        out.rest[0] = *v;
        return out;
    }
    swofty::json::Error err;
    auto v = swofty::json::parse(args.empty() ? std::string_view("{}") : args, &err);
    if (!err.ok() || !v.is_object()) {
        *why = std::string(c.name) + " takes an object of args";
        return std::nullopt;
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
            if (!value.is_number() || !std::isfinite(value.as_double()) || value.as_double() < setup::KEYS[i].min ||
                value.as_double() > setup::KEYS[i].max) {
                *why = std::string("setup_update: \"") + key + "\" is a number in " + std::to_string(setup::KEYS[i].min) + ".." +
                       std::to_string(setup::KEYS[i].max);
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
    return weekend + BLOCK + static_cast<uintptr_t>(car >> 1) * TEAM_STRIDE + static_cast<uintptr_t>(car & 1) * CAR_STRIDE;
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
    c["position"] = i64(at<int32_t>(d, RACE_POS));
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
                       const std::string &fields_missing)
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
    for (unsigned i = 0; i < n; i++) {
        uintptr_t car = car_block(sim, i);
        uint8_t index = 0, team = 0, controller = 0;
        swofty::json::Object c;
        if (!p.get(car + sim::CAR_INDEX, &index) || !p.get(car + sim::CAR_TEAM, &team) ||
            !p.get(car + sim::CAR_CONTROLLER, &controller))
            break;
        c["index"] = static_cast<int64_t>(index);
        c["team"] = static_cast<int64_t>(team);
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
        cars.emplace_back(std::move(c));
    }
    o["cars"] = std::move(cars);
    swofty::json::Object missing;
    if (!fields_missing.empty())
        missing["fields"] = fields_missing;
    o["unavailable"] = std::move(missing);
    return swofty::json::dump(Value(std::move(o)));
}

} // namespace f1m

namespace f1m {

namespace {

// One field the apply writes: where in FCarData, how wide, and the bytes the host sent (read back to check it held).
struct Put {
    uintptr_t offset;
    std::array<uint8_t, 8> bytes{};
    size_t size = 0;
};

template <class T> Put put_of(uintptr_t offset, T v)
{
    Put out{offset, {}, sizeof v};
    std::memcpy(out.bytes.data(), &v, sizeof v);
    return out;
}

std::optional<double> number(const swofty::json::Value *v)
{
    if (!v || !v->is_number())
        return std::nullopt;
    return v->as_double();
}

// The value must be a whole number in [lo, hi] (a byte field's range, or an int32's) and fit the field.
template <class T> bool integer_in(const swofty::json::Value *v, double lo, double hi, T *out)
{
    auto n = number(v);
    if (!n || *n < lo || *n > hi)
        return false;
    *out = static_cast<T>(static_cast<int64_t>(*n));
    return true;
}

bool real(const swofty::json::Value *v, float *out)
{
    auto n = number(v);
    if (!n || !std::isfinite(*n))
        return false;
    *out = static_cast<float>(*n);
    return true;
}

// The puppet fields of one car's frame entry, in the order race.read reports them.
bool car_puts(const swofty::json::Value &c, const swofty::json::Value *pose, std::vector<Put> &out, std::string *why)
{
    using namespace cardata;
    auto bad = [&](const char *what) {
        *why = std::string("car ") + std::to_string(c["index"].as_int()) + ": " + what + " is missing or out of range";
        return false;
    };
    int32_t i32 = 0;
    uint8_t u8 = 0;
    float f = 0;
    if (!integer_in(c.find("position"), 1, 32, &i32))
        return bad("position");
    out.push_back(put_of<int32_t>(RACE_POS, i32));
    if (!integer_in(c.find("lap"), 0, 1000, &i32))
        return bad("lap");
    out.push_back(put_of<int32_t>(LAP_COUNT, i32));
    if (!real(c.find("lap_progress"), &f))
        return bad("lap_progress");
    out.push_back(put_of<float>(LAP_PROGRESS, f));
    if (!integer_in(c.find("complete"), 0, 255, &u8))
        return bad("complete");
    out.push_back(put_of<uint8_t>(COMPLETE, u8));
    const swofty::json::Value *dq = c.find("disqualified");
    if (!dq || !dq->is_bool())
        return bad("disqualified");
    out.push_back(put_of<uint8_t>(DISQUALIFIED, dq->as_bool() ? 1 : 0));
    if (!integer_in(c.find("pit_state"), 0, 255, &u8))
        return bad("pit_state");
    out.push_back(put_of<uint8_t>(PIT_STATE, u8));
    if (!real(c.find("gap_to_leader"), &f))
        return bad("gap_to_leader");
    out.push_back(put_of<float>(GAP_TO_LEADER, f));
    if (!integer_in(c.find("laps_lapped"), 0, 1000, &i32))
        return bad("laps_lapped");
    out.push_back(put_of<int32_t>(LAPS_LAPPED, i32));
    if (!real(c.find("fuel"), &f) || f < 0)
        return bad("fuel");
    out.push_back(put_of<float>(FUEL, f));
    if (!integer_in(c.find("damage"), 0, 255, &u8))
        return bad("damage");
    out.push_back(put_of<uint8_t>(DAMAGE, u8));
    const swofty::json::Value *tyre = c.find("tyre");
    if (!tyre || !tyre->is_object())
        return bad("tyre");
    if (!integer_in(tyre->find("type"), 0, 255, &u8))
        return bad("tyre.type");
    out.push_back(put_of<uint8_t>(TYRE_TYPE, u8));
    if (!integer_in(tyre->find("compound"), 0, 255, &u8))
        return bad("tyre.compound");
    out.push_back(put_of<uint8_t>(TYRE_COMPOUND, u8));
    if (!integer_in(tyre->find("set"), 0, 255, &u8))
        return bad("tyre.set");
    out.push_back(put_of<uint8_t>(TYRE_SET, u8));
    if (!integer_in(tyre->find("wear"), 0, 100, &u8))
        return bad("tyre.wear");
    out.push_back(put_of<uint8_t>(TYRE_WEAR, u8));
    if (!integer_in(tyre->find("lowest_wear"), 0, 100, &u8))
        return bad("tyre.lowest_wear");
    out.push_back(put_of<uint8_t>(TYRE_LOWEST_WEAR, u8));
    if (!integer_in(tyre->find("temperature"), 0, 255, &u8))
        return bad("tyre.temperature");
    out.push_back(put_of<uint8_t>(TYRE_TEMPERATURE, u8));
    const swofty::json::Value *ers = c.find("ers");
    if (!ers || !ers->is_object())
        return bad("ers");
    if (!integer_in(ers->find("percent"), 0, 100, &i32))
        return bad("ers.percent");
    out.push_back(put_of<int32_t>(ERS_PERCENT, i32));
    if (!real(ers->find("charge"), &f))
        return bad("ers.charge");
    out.push_back(put_of<float>(ERS_CHARGE, f));
    if (!real(ers->find("deploy"), &f))
        return bad("ers.deploy");
    out.push_back(put_of<float>(ERS_DEPLOY, f));
    if (!integer_in(ers->find("state"), 0, 255, &u8))
        return bad("ers.state");
    out.push_back(put_of<uint8_t>(ERS_STATE, u8));
    const swofty::json::Value *wear = c.find("wear");
    if (!wear || !wear->is_object())
        return bad("wear");
    if (!integer_in(wear->find("engine"), 0, 100, &u8))
        return bad("wear.engine");
    out.push_back(put_of<uint8_t>(ENGINE_WEAR, u8));
    if (!integer_in(wear->find("gearbox"), 0, 100, &u8))
        return bad("wear.gearbox");
    out.push_back(put_of<uint8_t>(GEARBOX_WEAR, u8));
    if (!integer_in(wear->find("ers"), 0, 100, &u8))
        return bad("wear.ers");
    out.push_back(put_of<uint8_t>(ERS_WEAR, u8));
    const swofty::json::Value *times = c.find("times");
    if (!times || !times->is_object())
        return bad("times");
    if (!real(times->find("best_lap"), &f))
        return bad("times.best_lap");
    out.push_back(put_of<float>(BEST_LAP, f));
    if (!real(times->find("last_lap"), &f))
        return bad("times.last_lap");
    out.push_back(put_of<float>(LAST_LAP, f));
    if (!real(times->find("current_lap"), &f))
        return bad("times.current_lap");
    out.push_back(put_of<float>(CURRENT_LAP, f));
    const swofty::json::Value *sectors = times->find("sectors");
    if (!sectors || !sectors->if_array() || sectors->if_array()->size() != 3)
        return bad("times.sectors");
    for (size_t s = 0; s < 3; s++) {
        const swofty::json::Value &sector = (*sectors->if_array())[s];
        uintptr_t at = SECTOR_TIMES + s * SECTOR_STRIDE;
        if (!real(sector.find("time"), &f))
            return bad("sector time");
        out.push_back(put_of<float>(at, f));
        if (!integer_in(sector.find("state"), 0, 255, &u8))
            return bad("sector state");
        out.push_back(put_of<uint8_t>(at + SECTOR_STATE, u8));
    }
    const swofty::json::Value *penalty = c.find("penalty");
    if (!penalty || !penalty->is_object())
        return bad("penalty");
    if (!real(penalty->find("seconds"), &f))
        return bad("penalty.seconds");
    out.push_back(put_of<float>(PENALTY_SECONDS, f));
    if (!integer_in(penalty->find("grid"), -1000, 1000, &i32))
        return bad("penalty.grid");
    out.push_back(put_of<int32_t>(GRID_PENALTY, i32));
    const swofty::json::Value *body = c.find("pose");
    if (!body || !body->is_object())
        return bad("pose");
    if (!integer_in(body->find("speed_kph"), 0, 1000, &i32))
        return bad("pose.speed_kph");
    out.push_back(put_of<int32_t>(SPEED_KPH, i32));
    const swofty::json::Value *vel = body->find("velocity_kph");
    if (!vel || !vel->if_array() || vel->if_array()->size() != 3)
        return bad("pose.velocity_kph");
    for (size_t k = 0; k < 3; k++) {
        auto n = number(&(*vel->if_array())[k]);
        if (!n)
            return bad("pose.velocity_kph");
        out.push_back(put_of<double>(VELOCITY_KPH + k * 8, *n));
    }
    // The pose: the race.pose entry for this car when there is one, else the frame's own.
    const swofty::json::Value *src = pose ? pose : body;
    for (const char *key : {"position", "orientation"}) {
        const swofty::json::Value *arr = src->find(key);
        size_t n = std::strcmp(key, "position") == 0 ? 3 : 4;
        uintptr_t base = std::strcmp(key, "position") == 0 ? POSITION : ORIENTATION;
        if (!arr || !arr->if_array() || arr->if_array()->size() != n)
            return bad(key);
        for (size_t k = 0; k < n; k++) {
            auto v = number(&(*arr->if_array())[k]);
            if (!v || !std::isfinite(*v))
                return bad(key);
            out.push_back(put_of<double>(base + k * 8, *v));
        }
    }
    return true;
}

} // namespace

std::optional<ApplyResult> apply_frame(Platform &p, uintptr_t sim, std::string_view frame_json, std::string_view poses_json,
                                       std::string *why)
{
    using namespace cardata;
    swofty::json::Error err;
    const swofty::json::Value frame = swofty::json::parse(frame_json, &err);
    if (!err.ok() || !frame.is_object()) {
        *why = "the frame is not a race.read frame";
        return std::nullopt;
    }
    const swofty::json::Value *cars = frame.find("cars");
    if (!cars || !cars->if_array()) {
        *why = "the frame has no cars";
        return std::nullopt;
    }
    unsigned count = car_count(p, sim);
    if (!count) {
        *why = "no race session on this game";
        return std::nullopt;
    }
    if (static_cast<size_t>(frame["car_count"].as_int()) != count || cars->if_array()->size() != count) {
        *why = "the frame has " + std::to_string(cars->if_array()->size()) + " cars, this session has " + std::to_string(count);
        return std::nullopt;
    }
    swofty::json::Error perr;
    const swofty::json::Value poses = swofty::json::parse(poses_json, &perr);
    const swofty::json::Value *list = !perr.ok()          ? nullptr
                                      : poses.is_object() ? poses.find("poses")
                                      : poses.if_array()  ? &poses
                                                          : nullptr;
    // Every car's writes are checked before the first one goes in, so a bad frame writes nothing.
    std::vector<std::pair<uintptr_t, std::vector<Put>>> plan;
    for (const auto &c : *cars->if_array()) {
        uintptr_t actor = 0;
        uint8_t id = 0;
        if (!c.find("index") || !c["index"].is_int()) {
            *why = "a car has no index";
            return std::nullopt;
        }
        int64_t index = c["index"].as_int();
        if (index < 0 || index >= static_cast<int64_t>(count)) {
            *why = "a car index is out of range";
            return std::nullopt;
        }
        if (!p.get(sim + CAR_ACTORS + static_cast<uintptr_t>(index) * 8, &actor) || !actor || !p.get(actor + ACTOR_SIM_ID, &id) ||
            id != index) {
            *why = "car " + std::to_string(index) + " has no actor on this game";
            return std::nullopt;
        }
        const swofty::json::Value *pose = nullptr;
        if (list && list->if_array())
            for (const auto &e : *list->if_array())
                if (e["car"].is_number() && e["car"].as_int() == index)
                    pose = &e;
        std::vector<Put> puts;
        if (!car_puts(c, pose, puts, why))
            return std::nullopt;
        plan.emplace_back(actor + CAR_DATA, std::move(puts));
    }
    ApplyResult out;
    if (const swofty::json::Value *f = frame.find("finished"); f && f->is_bool())
        out.finished = f->as_bool();
    for (const auto &[base, puts] : plan) {
        for (const Put &put : puts) {
            uint8_t want[8] = {}, got[8] = {};
            std::memcpy(want, put.bytes.data(), put.size);
            if (!p.write(base + put.offset, want, put.size))
                continue;
            out.fields++;
            if (p.read(base + put.offset, got, put.size) && std::memcmp(got, want, put.size) == 0)
                out.held++;
            else
                out.reverted++;
        }
        out.cars++;
    }
    float second = 0;
    if (const swofty::json::Value *s = frame.find("sim_second"); s && s->is_number()) {
        second = static_cast<float>(s->as_double());
        p.write(sim + sim::SECOND, &second, sizeof second);
    }
    return out;
}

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
