#include "race.hpp"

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
        if (!l.is_int() || l.as_int() < 0 || l.as_int() > 255) {
            *why = "a layer is a whole number 0..255";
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
        {"pit_request", "race.cmd.args", CommandArgs::unmapped, nullptr},
        {"tyre_select", "race.cmd.args", CommandArgs::unmapped, nullptr},
        {"fuel_load", "race.cmd.args", CommandArgs::unmapped, nullptr},
        {"setup_update", "race.cmd.args", CommandArgs::unmapped, nullptr},
        {"setup_submit", "race.cmd.args", CommandArgs::unmapped, nullptr},
        {"quali_replace_part", "race.cmd.args", CommandArgs::unmapped, nullptr},
        {"radio", "race.cmd.radio_args", CommandArgs::unmapped, nullptr},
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

std::optional<uint8_t> command_value(const Command &c, std::string_view args, std::string *why)
{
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

std::string frame_json(Platform &p, uintptr_t sim, const std::map<uint8_t, Controller> &applied)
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
        cars.emplace_back(std::move(c));
    }
    o["cars"] = std::move(cars);
    swofty::json::Object missing;
    missing["fields"] = std::string("race.read.fields");
    o["unavailable"] = std::move(missing);
    return swofty::json::dump(Value(std::move(o)));
}

} // namespace f1m
