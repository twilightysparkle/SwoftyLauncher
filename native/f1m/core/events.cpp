#include "events.hpp"

#include <algorithm>
#include <array>
#include <chrono>
#include <cstring>
#include <iterator>
#include <tuple>

#include <swofty/json.hpp>

#include "orders.hpp"
#include "race.hpp"
#include "recording.hpp"

namespace f1m::events {
namespace {

constexpr uint8_t SESSION_START = 0x4d, SAFETY_CAR = 0x26, SAFETY_CAR_IN = 0x27, SAFETY_CAR_GONE = 0x29, VIRTUAL = 0x2a,
                  VIRTUAL_OVER = 0x2b, VIRTUAL_ENDS = 0x51, RED_FLAG = 0x36, RED_FLAG_OVER = 0x37, CHEQUERED_FLAG = 0x38,
                  CAR_OUT = 0x47, TEAM_OUT = 0x48, PUNCTURE = 0x6e, STOP_BEGINS = 0x0f, STOP_ENDS = 0x11;

// `replay`: only the game's list of replays takes it.
enum class Of : uint8_t { race, crash, car, own, replay };

struct Known {
    uint8_t type;
    Of of;
};

// ERaceSimEvent, the ones a guest is told of. What a car's own player alone is asked or told (fuel, wear, the best lap to
// stop) is not here until it is known that the host's game has it for another player's car.
constexpr Known KNOWN[] = {
    {0x26, Of::race},          // SafetyCarRequestedStart
    {0x27, Of::race},          // SafetyCarRequestedEnd
    {0x29, Of::race},          // SafetyCarOnTrackEnd
    {0x2a, Of::race},          // VirtualSafetyCarStart
    {0x2b, Of::race},          // VirtualSafetyCarEnd
    {0x51, Of::race},          // VirtualSafetyCarEndingSoon
    {0x6c, Of::race},          // SafetyCarBeginUnlapping
    {0x6d, Of::race},          // SafetyCarNoUnlapping
    {0x36, Of::race},          // RedFlagStart
    {0x37, Of::race},          // RedFlagEnd
    {0x38, Of::race},          // ChequeredFlagStart
    {SESSION_START, Of::race}, // SessionStart
    {0x1c, Of::crash},         // CollisionWithBarrier
    {0x1d, Of::crash},         // CollisionWithCar
    {0x47, Of::crash},         // CarDNF
    {0x48, Of::crash},         // TeamDNF
    {0x6e, Of::crash},         // Puncture
    {0x0e, Of::car},           // EnterPitLane
    {0x0f, Of::car},           // StartPitStop
    {0x10, Of::car},           // PitStopMistake
    {0x11, Of::car},           // EndPitStop
    {0x12, Of::car},           // ExitPitLane
    {0x19, Of::car},           // Lockup
    {0x1a, Of::car},           // Spin
    {0x1b, Of::car},           // RunWide
    {0x1f, Of::car},           // DamagedCarPart
    {0x20, Of::car},           // DamagedCarBody
    {0x21, Of::car},           // DamagedCarFloor
    {0x30, Of::car},           // WavedYellowFlagStart
    {0x4b, Of::car},           // WaterOnTrackChange
    {0x4c, Of::car},           // WeatherStateChangeWarning
    {0x53, Of::car},           // DriverPenalty
    {0x63, Of::car},           // StartedRaining
    {0x64, Of::car},           // StoppedRaining
    {0x71, Of::car},           // PenaltyInvestigation
    {0x72, Of::car},           // PenaltyNoFurtherAction
    {0x74, Of::car},           // MechanicalFaultDeveloped
    {0x75, Of::car},           // MechanicalFaultResolved
    {0x76, Of::car},           // MechanicalFaultEscalated
    {0x1e, Of::own},           // DamageToTyre
    {0x49, Of::own},           // PartWearWarning
    {0x4a, Of::own},           // TyreWearWarning
    {0x15, Of::replay},        // the race won
    {0x24, Of::replay},        // a place lost
    {0x25, Of::replay},        // a place gained
    {0x67, Of::replay},        // an overtake that failed
};

const Known *known(uint8_t type)
{
    const auto *it = std::find_if(std::begin(KNOWN), std::end(KNOWN), [&](const Known &k) { return k.type == type; });
    return it == std::end(KNOWN) ? nullptr : it;
}

// A run's number is new in every game that was started, so a guest never takes one for a run it knows.
int64_t new_run(int64_t before)
{
    using namespace std::chrono;
    return std::max<int64_t>(before + 1, duration_cast<milliseconds>(system_clock::now().time_since_epoch()).count());
}

bool whole(const swofty::json::Value &v, int64_t min, int64_t max, int64_t *out)
{
    if (!v.is_int() || v.as_int() < min || v.as_int() > max)
        return false;
    *out = v.as_int();
    return true;
}

std::optional<Event> parse(const swofty::json::Value &v, unsigned cars)
{
    constexpr int64_t WORD = 0xffffffff;
    const auto *a = v.if_array();
    int64_t type = 0, car = 0, other = 0, low = 0, high = 0;
    Event e;
    if (!a || (a->size() != 7 && a->size() != 8) || !whole((*a)[0], 1, INT64_MAX, &e.number) ||
        !whole((*a)[1], 0, recording::MAX_SECOND, &e.second) || !whole((*a)[2], 0, 0xff, &type) ||
        !whole((*a)[3], 0, NO_CAR, &car) || !whole((*a)[4], 0, NO_CAR, &other) || !whole((*a)[5], 0, WORD, &low) ||
        !whole((*a)[6], 0, WORD, &high) || (car != NO_CAR && car >= cars) || (other != NO_CAR && other >= cars))
        return std::nullopt;
    e.type = static_cast<uint8_t>(type);
    if ((a->size() == 8) != (e.type == BODY_DAMAGE))
        return std::nullopt;
    if (e.type == BODY_DAMAGE) {
        int64_t level = 0;
        if (!whole((*a)[7], 0, MAX_LEVEL, &level) || car == NO_CAR)
            return std::nullopt;
        e.level = static_cast<uint8_t>(level);
    }
    e.car = static_cast<uint8_t>(car);
    e.other = static_cast<uint8_t>(other);
    e.data = static_cast<uint64_t>(high) << 32 | static_cast<uint64_t>(low);
    return e;
}

} // namespace

uintptr_t level_at(uintptr_t sim, const Event &e)
{
    const auto part = static_cast<uint8_t>(e.data);
    return car_block(sim, e.car) + CAR_LEVELS + (part == 4 || part == 5 ? 3 : 0);
}

bool allowed(uint8_t type) { return known(type); }

bool private_to_car(uint8_t type)
{
    const auto *k = known(type);
    return k && k->of == Of::own;
}

unsigned rank(uint8_t type, bool players_car)
{
    const auto *k = known(type);
    if (k && k->of == Of::race)
        return 0;
    if (k && k->of == Of::replay)
        return 4;
    return !players_car ? 3 : k && k->of == Of::crash ? 1 : 2;
}

bool has_message(uint8_t type)
{
    const auto *k = known(type);
    return k && k->of != Of::replay && type != SESSION_START;
}

std::array<uint8_t, EVENT_SIZE> raw_of(const Event &e)
{
    std::array<uint8_t, EVENT_SIZE> raw{};
    std::memcpy(raw.data() + DATA, &e.data, sizeof e.data);
    raw[TYPE] = e.type;
    raw[CAR] = e.car;
    raw[OTHER] = e.other;
    return raw;
}

std::string show(Platform &p, uintptr_t row, uintptr_t manager, uintptr_t sim, const Event &e)
{
    uintptr_t of = 0, ret = 0;
    if (!row || !manager || !sim || !p.get(manager + MANAGER_SIM, &of) || of != sim)
        return "this game's messages are not those of the session on screen";
    alignas(16) auto raw = raw_of(e);
    const auto call = [&] { return p.call(row, manager, reinterpret_cast<uintptr_t>(raw.data()), 0, &ret); };
    constexpr char FAULT[] = "the game's message function faulted";
    if (e.type != BODY_DAMAGE)
        return call() ? "" : FAULT;
    // The game asks the car for the level: it has the host's for the length of this one call.
    uint8_t own = 0;
    const uintptr_t at = e.level ? level_at(sim, e) : 0;
    if (!at || !p.get(at, &own) || !p.put(at, *e.level))
        return "the car's damage does not read";
    const bool ran = call();
    return !p.put(at, own) ? "the car's damage did not go back" : ran ? "" : FAULT;
}

std::optional<int64_t> Sender::now(Platform &p, uintptr_t sim)
{
    float second = 0;
    if (!sim || !p.get(sim + sim::SECOND, &second) || !(second >= 0) || second > float(recording::MAX_SECOND))
        return std::nullopt;
    const auto whole = static_cast<int64_t>(second);
    // A session starts at second 0 again.
    if (!run_ || whole < second_) {
        run_ = new_run(run_);
        last_ = 0;
        kept_.clear();
    }
    second_ = whole;
    return whole;
}

void Sender::saw(Platform &p, uintptr_t sim, uintptr_t at, const std::function<bool(uint8_t)> &player)
{
    Event e;
    if (!p.get(at + TYPE, &e.type) || !allowed(e.type) || !p.get(at + DATA, &e.data) || !p.get(at + CAR, &e.car) ||
        !p.get(at + OTHER, &e.other))
        return;
    const auto second = now(p, sim);
    if (!second)
        return;
    const unsigned cars = car_count(p, sim);
    for (uint8_t *car : {&e.car, &e.other})
        if (*car >= cars)
            *car = NO_CAR;
    if (e.type == BODY_DAMAGE) {
        uint8_t level = 0;
        if (e.car == NO_CAR || !p.get(level_at(sim, e), &level) || level > MAX_LEVEL)
            return;
        e.level = level;
    }
    auto players = [&](uint8_t car) { return car != NO_CAR && player(car); };
    // Every car in the race wears, and no guest is told of any but its own.
    if (private_to_car(e.type) && !players(e.car))
        return;
    e.second = *second;
    e.number = ++last_;
    kept_.push_back({e, rank(e.type, players(e.car) || players(e.other))});
    if (kept_.size() <= MAX_EVENTS)
        return;
    // What is left out once never comes later: a guest takes no number below one it has.
    kept_.erase(std::max_element(kept_.begin(), kept_.end(), [](const Kept &a, const Kept &b) { return a.rank < b.rank; }));
}

std::string Sender::due(Platform &p, uintptr_t sim)
{
    const auto second = now(p, sim);
    if (!second || kept_.empty())
        return {};
    swofty::json::Array list;
    for (const auto &[e, rank] : kept_) {
        swofty::json::Array a;
        for (int64_t v : {e.number, e.second, int64_t(e.type), int64_t(e.car), int64_t(e.other), int64_t(e.data & 0xffffffff),
                          int64_t(e.data >> 32)})
            a.emplace_back(v);
        if (e.level)
            a.emplace_back(int64_t(*e.level));
        list.emplace_back(std::move(a));
    }
    // Each goes out at least once, however far the race has moved on since.
    std::erase_if(kept_, [&](const Kept &k) { return k.event.second + KEPT_SECONDS <= *second; });
    swofty::json::Object o;
    o["run"] = run_;
    o["list"] = std::move(list);
    return swofty::json::dump(swofty::json::Value(std::move(o)));
}

void Receiver::take(Platform &p, uintptr_t sim, std::string_view frame_json, int64_t shown, std::string *why)
{
    if (frame_json.find("\"events\"") == std::string_view::npos)
        return;
    swofty::json::Error err;
    const auto frame = swofty::json::parse(frame_json, &err);
    if (!err.ok() || !frame.is_object() || !frame.find("events"))
        return;
    const auto &events = frame["events"];
    const auto *list = events.is_object() ? events["list"].if_array() : nullptr;
    int64_t run = 0;
    if (!list || list->size() > MAX_EVENTS || !whole(events["run"], 1, INT64_MAX, &run)) {
        *why = "the host's events are not laid out as expected";
        return;
    }
    const unsigned cars = car_count(p, sim);
    std::vector<Event> all;
    for (const auto &v : *list) {
        const auto e = parse(v, cars);
        if (!e || (!all.empty() && (e->number <= all.back().number || e->second < all.back().second))) {
            *why = "one of the host's events is not laid out as expected";
            return;
        }
        all.push_back(*e);
    }
    if (std::find(old_runs_.begin(), old_runs_.end(), run) != old_runs_.end())
        return;
    if (run != run_) {
        if (run_)
            old_runs_.push_back(run_);
        if (old_runs_.size() > MAX_RUNS)
            old_runs_.pop_front();
        run_ = run;
        last_ = 0;
        waiting_.clear();
    }
    for (const Event &e : all) {
        if (e.number <= last_)
            continue;
        last_ = e.number;
        const bool own = e.car != NO_CAR && orders::own_car(p, sim, e.car);
        if (!allowed(e.type) || e.second + KEPT_SECONDS < shown || (private_to_car(e.type) && !own))
            continue;
        waiting_.push_back({e, own});
    }
    // The oldest of those that matter least: a red flag waits through any number of spins.
    while (waiting_.size() > MAX_WAITING)
        waiting_.erase(std::max_element(waiting_.begin(), waiting_.end(), [](const Waiting &a, const Waiting &b) {
            return rank(a.event.type, a.own) < rank(b.event.type, b.own);
        }));
}

// Whether what `all[i]` tells is still so after those behind it.
bool Receiver::holds(const std::vector<Waiting> &all, size_t i)
{
    const Event &e = all[i].event;
    const auto then = [&](std::initializer_list<uint8_t> types, bool same_car = false) {
        return std::any_of(all.begin() + static_cast<std::ptrdiff_t>(i) + 1, all.end(), [&](const Waiting &w) {
            return std::find(types.begin(), types.end(), w.event.type) != types.end() && (!same_car || w.event.car == e.car);
        });
    };
    // The end of one that was out before these: the first of its kind among them is no start.
    const auto ends_a_known = [&](std::initializer_list<uint8_t> types) {
        const auto first = std::ranges::find_if(
            all, [&](const Waiting &w) { return std::find(types.begin(), types.end(), w.event.type) != types.end(); });
        return first->event.type != *types.begin() && !then(types);
    };
    switch (e.type) {
    case RED_FLAG:
        return !then({RED_FLAG, RED_FLAG_OVER});
    case RED_FLAG_OVER:
        return ends_a_known({RED_FLAG, RED_FLAG_OVER});
    case SAFETY_CAR_GONE:
        return ends_a_known({SAFETY_CAR, SAFETY_CAR_IN, SAFETY_CAR_GONE});
    case VIRTUAL_OVER:
        return ends_a_known({VIRTUAL, VIRTUAL_ENDS, VIRTUAL_OVER});
    case SAFETY_CAR:
    case SAFETY_CAR_IN:
    case VIRTUAL:
    case VIRTUAL_ENDS:
        // One takes the other's place, and a red flag ends both.
        return !then({SAFETY_CAR, SAFETY_CAR_IN, SAFETY_CAR_GONE, VIRTUAL, VIRTUAL_ENDS, VIRTUAL_OVER, RED_FLAG});
    case CHEQUERED_FLAG:
        return true;
    case CAR_OUT:
    case TEAM_OUT:
        return all[i].own;
    case PUNCTURE:
        return all[i].own && !then({STOP_BEGINS, STOP_ENDS, CAR_OUT}, true);
    default:
        return false;
    }
}

std::vector<Reached> Receiver::reached(int64_t shown, std::optional<Jump> jump, unsigned room)
{
    std::vector<Waiting> all;
    for (; !waiting_.empty() && waiting_.front().event.second <= shown; waiting_.pop_front())
        all.push_back(waiting_.front());
    // What goes first: the lowest.
    using Order = std::tuple<bool, unsigned, int64_t>;
    std::vector<std::pair<Order, size_t>> messages;
    std::vector<Reached> out;
    for (size_t i = 0; i < all.size(); i++) {
        const Event &e = all[i].event;
        const bool still = jump && holds(all, i);
        if (e.second + KEPT_SECONDS < shown && !still)
            continue;
        if (has_message(e.type))
            messages.push_back({{!still, rank(e.type, all[i].own), -e.number}, out.size()});
        out.push_back({e, false, !jump || e.second <= jump->from || e.second >= jump->to});
    }
    std::sort(messages.begin(), messages.end());
    for (size_t i = 0; i < messages.size() && i < room; i++)
        out[messages[i].second].told = true;
    return out;
}

} // namespace f1m::events
