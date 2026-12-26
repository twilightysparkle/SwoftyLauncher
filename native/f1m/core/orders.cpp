#include "orders.hpp"

#include <algorithm>

#include <swofty/json.hpp>

#include "race.hpp"

namespace f1m::orders {

namespace {

struct Order {
    std::string_view name;
    // The value's offset in the block; its changed flag is the byte before.
    uintptr_t value;
};
constexpr std::array<Order, 15> ORDERS = {{{"lift_coast", 0x1},
                                           {"pace", 0x3},
                                           {"ers", 0x5},
                                           {"attack", 0x7},
                                           {"defend", 0x9},
                                           {"clear_air", 0xb},
                                           {"kerbs", 0xd},
                                           {"ers_overtake", 0xf},
                                           {"retire", RETIRE},
                                           {"pit_on_sc", 0x13},
                                           {"delay_pit", 0x15},
                                           {"delay_pit_if_infront", 0x17},
                                           {"team_orders", 0x19},
                                           {"pit_release", RELEASED},
                                           {"delegation", DELEGATED}}};

constexpr uint8_t PRE_SESSION = 0, ENDED = 5;

} // namespace

uintptr_t block(uintptr_t sim, unsigned car) { return sim + sim::DRIVER_COMMANDS + car * sim::COMMAND_STRIDE; }

bool own_car(Platform &p, uintptr_t sim, unsigned car)
{
    uint8_t team = 0, player = 0;
    return p.get(sim + sim::CARS + car * sim::CAR_STRIDE + sim::CAR_TEAM, &team) && p.get(sim + sim::PLAYER_TEAM, &player) &&
           team == player;
}

bool others_car(Platform &p, uintptr_t sim, unsigned car)
{
    uint8_t team = 0, player = 0;
    return car < sim::MAX_CARS && p.get(sim + sim::CARS + car * sim::CAR_STRIDE + sim::CAR_TEAM, &team) &&
           p.get(sim + sim::PLAYER_TEAM, &player) && team != player;
}

bool before_session(Platform &p, uintptr_t sim)
{
    uint8_t state = 0;
    return p.get(sim + sim::SESSION_TYPE, &state) && (state == PRE_SESSION || state == ENDED);
}

std::optional<std::string> pit_refusal(Platform &p, uintptr_t sim, unsigned car)
{
    uint8_t retiring = 0;
    if (!p.get(block(sim, car) + RETIRE, &retiring))
        return "the car's orders do not read";
    if (retiring)
        return "the car is retiring";
    return std::nullopt;
}

std::optional<std::string> pit_call_refusal(Platform &p, uintptr_t sim, unsigned car)
{
    if (auto why = pit_refusal(p, sim, car))
        return why;
    const uintptr_t at = sim + sim::CARS + car * sim::CAR_STRIDE;
    uint8_t run = 0, reason = 0;
    if (!p.get(at + CAR_PIT_RUN, &run) || !p.get(at + CAR_PIT_REASON, &reason))
        return "the car's pit state does not read";
    if (reason == HELD_IN)
        return std::nullopt;
    if (run == IN_GARAGE || run == SET_UP)
        return "the car is already in its garage";
    if (run >= IN_PITS && run <= IN_BOX)
        return "the car is already in the pits";
    return std::nullopt;
}

std::optional<std::string> pit_cancel(Platform &p, uintptr_t sim, unsigned car)
{
    if (auto why = pit_refusal(p, sim, car))
        return why;
    uintptr_t at = block(sim, car);
    uint8_t run = 0, changed = 0, on = 0;
    if (!p.get(sim + sim::CARS + car * sim::CAR_STRIDE + CAR_PIT_RUN, &run) || !p.get(at + PIT, &changed) ||
        !p.get(at + PIT_ON, &on))
        return "the car's pit state does not read";
    if (run >= IN_PITS)
        return "the car is already in the pits";
    if (!run && !(changed && on))
        return "the car has no pit call to cancel";
    for (uintptr_t o : {PIT_ON, PIT_PARTS, PIT_TYRES, PIT_PENALTY})
        if (!p.put(at + o, uint8_t(0)))
            return "the car's orders do not take a write";
    if (!p.put(at + PIT, uint8_t(1)))
        return "the car's orders do not take a write";
    return std::nullopt;
}

std::optional<std::string> pit_release(Platform &p, uintptr_t sim, unsigned car)
{
    if (!p.put(block(sim, car) + RELEASED, uint8_t(1)) || !p.put(block(sim, car) + RELEASE, uint8_t(1)))
        return "the car's orders do not take a write";
    return std::nullopt;
}

std::optional<std::string> run_plan_stop(Platform &p, uintptr_t sim, unsigned car)
{
    if (!p.put(block(sim, car) + RUN_PLAN_STOP, uint8_t(1)))
        return "the car's orders do not take a write";
    return std::nullopt;
}

// Later than any session's clock, so the time since then is never enough for a reply.
constexpr float NEVER = 1e9f;

NoReply::NoReply(Platform &p, uintptr_t handlers) : p_(p)
{
    if (handlers && p_.get(handlers + LAST_REPLY, &last_) && p_.put(handlers + LAST_REPLY, NEVER))
        at_ = handlers + LAST_REPLY;
}

NoReply::~NoReply()
{
    if (at_)
        p_.put(at_, last_);
}

std::optional<std::string> not_taken(Platform &p, uintptr_t sim, unsigned car, std::string_view command, uint8_t value)
{
    uintptr_t at = 0;
    if (command == "pit_call_in" || command == "pit_request") {
        at = PIT_ON;
        value = 1;
    } else if (command == "tyre_select" && !before_session(p, sim)) {
        at = TYRE + 1;
    } else {
        auto it = std::find_if(ORDERS.begin(), ORDERS.end(), [&](const Order &o) { return o.name == command; });
        if (it == ORDERS.end())
            return std::nullopt;
        at = it->value;
    }
    uint8_t changed = 0, now = 0;
    if (!p.get(block(sim, car) + at - 1, &changed) || !p.get(block(sim, car) + at, &now))
        return "the car's orders do not read back";
    if (!changed || now != value)
        return "the game did not take the order for this car";
    return std::nullopt;
}

namespace {

uintptr_t strategist(Platform &p, uintptr_t sim, unsigned car)
{
    uintptr_t strategy = 0, list = 0, ai = 0, owner = 0;
    if (!p.get(sim + STRATEGY, &strategy) || !strategy || !p.get(strategy + STRATEGISTS, &list) || !list ||
        !p.get(list + car * sizeof(uintptr_t), &ai) || !ai || !p.get(ai + AI_CAR, &owner) ||
        owner != sim + sim::CARS + car * sim::CAR_STRIDE)
        return 0;
    return ai;
}

} // namespace

unsigned Drivers::keep(Platform &p, uintptr_t sim, const std::map<int64_t, Controller> &who)
{
    if (who.empty() && cars_.empty())
        return 0;
    unsigned changed = 0;
    const auto teams = car_teams(p, sim);
    for (unsigned car = 0; car < teams.size(); car++) {
        auto it = who.find(teams[car]);
        // A team the map no longer names is the game's again.
        if ((it == who.end() && !cars_.count(car)) || (it != who.end() && it->second == Controller::player) ||
            own_car(p, sim, car))
            continue;
        uintptr_t ai = strategist(p, sim, car);
        uint8_t now = 0;
        if (!ai || !p.get(ai + AI_DECIDES, &now))
            continue;
        cars_.insert(car);
        uint8_t want = it != who.end() && it->second == Controller::remote ? PLAYER_DECIDES : GAME_DECIDES;
        if (now != want && p.put(ai + AI_DECIDES, want))
            changed++;
    }
    return changed;
}

bool Drivers::take(Platform &p, uintptr_t sim, const std::map<int64_t, Controller> &who, unsigned car)
{
    const auto teams = car_teams(p, sim);
    const auto it = car < teams.size() ? who.find(teams[car]) : who.end();
    if (it == who.end() || it->second != Controller::remote || own_car(p, sim, car))
        return false;
    const uintptr_t ai = strategist(p, sim, car);
    if (!ai || !p.put(ai + AI_DECIDES, PLAYER_DECIDES))
        return false;
    cars_.insert(car);
    return true;
}

bool Echo::end_release(Platform &p, uintptr_t sim, unsigned car, bool refused)
{
    const uintptr_t at = block(sim, car);
    const auto key = std::make_pair(car, RELEASED);
    uint8_t run = 0, released = 0;
    if (!p.get(sim + sim::CARS + car * sim::CAR_STRIDE + CAR_PIT_RUN, &run) || !p.get(at + RELEASED, &released))
        return false;
    if (!released) {
        asked_.erase(key);
        return false;
    }
    // As the game's own step ends it (rva 0x229824b), which a guest's game does not run.
    if (run >= IN_PITS && (run != IN_GARAGE || (!refused && ++asked_[key] < RELEASE_PATIENCE)))
        return false;
    asked_.erase(key);
    return p.put(at + RELEASE, uint8_t(0)) && p.put(at + RELEASED, uint8_t(0));
}

unsigned Echo::show(Platform &p, uintptr_t sim, std::string_view frame_json)
{
    swofty::json::Error err;
    const swofty::json::Value v = swofty::json::parse(frame_json, &err);
    const auto *cars = err.ok() ? v["cars"].if_array() : nullptr;
    if (!cars || !sim)
        return 0;
    unsigned wrote = 0;
    for (const auto &c : *cars) {
        if (!c["index"].is_int() || c["index"].as_int() < 0 || c["index"].as_int() >= static_cast<int64_t>(sim::MAX_CARS))
            continue;
        auto car = static_cast<unsigned>(c["index"].as_int());
        const auto &commands = c["driver_commands"];
        if (car >= car_count(p, sim) || !own_car(p, sim, car) || !commands.is_object())
            continue;
        const auto &refused = c["release_refused"];
        wrote += end_release(p, sim, car, refused.is_bool() && refused.as_bool());
        for (const auto &b : sim::DRIVER_BYTES) {
            const auto &host = commands[b.name];
            uint8_t changed = 0, mine = 0;
            uintptr_t at = block(sim, car) + b.offset;
            if (!host.is_int() || host.as_int() < 0 || host.as_int() > 255 || !p.get(at, &mine) || !p.get(at - 1, &changed))
                continue;
            auto want = static_cast<uint8_t>(host.as_int());
            auto key = std::make_pair(car, b.offset);
            if (changed && mine != want && ++asked_[key] < PATIENCE)
                continue;
            asked_.erase(key);
            if (mine != want && p.put(at, want))
                wrote++;
            if (changed)
                p.put(at - 1, uint8_t(0));
        }
    }
    return wrote;
}

} // namespace f1m::orders
