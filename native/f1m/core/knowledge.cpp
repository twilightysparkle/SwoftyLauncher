#include "knowledge.hpp"

#include <cmath>
#include <set>
#include <vector>

#include <swofty/json.hpp>

#include "car_setup.hpp"
#include "orders.hpp"
#include "recording.hpp"

namespace f1m::knowledge {

uintptr_t block_of(Platform &p, uintptr_t sim, uintptr_t handlers, unsigned car)
{
    uintptr_t weekend = 0, runs = 0;
    if (!sim || !handlers || car >= car_count(p, sim) || !p.get(handlers + setup::WEEKEND, &weekend) || !weekend ||
        !p.get(weekend + recording::WEEKEND_SIM, &runs) || runs != sim)
        return 0;
    return setup::block(weekend, car) - setup::IN_BLOCK;
}

std::optional<float> share_at(Platform &p, uintptr_t at)
{
    float v = 0;
    return p.get(at, &v) && v >= 0 && v <= 1 ? std::optional(v) : std::nullopt;
}

namespace {

std::optional<int64_t> whole(Platform &p, uintptr_t at)
{
    const auto v = share_at(p, at);
    return v ? std::optional<int64_t>(std::llround(double(*v) * double(WHOLE))) : std::nullopt;
}

// None when one is not a number from 0 to 1; `bad` names it.
std::optional<Values> values_at(Platform &p, uintptr_t block, std::string *bad)
{
    Values v;
    uint32_t driver = 0;
    const auto track = whole(p, block + TRACK), confidence = whole(p, block + CONFIDENCE);
    if (!track || !confidence || !p.get(block + DRIVER, &driver) || driver > MAX_DRIVER) {
        *bad = !track ? "track" : !confidence ? "confidence" : "driver";
        return std::nullopt;
    }
    v.driver = driver;
    v.track = *track;
    v.confidence = *confidence;
    for (size_t i = 0; i < PART_COUNT; i++) {
        auto part = whole(p, block + PARTS + i * PART_STRIDE);
        if (!part) {
            *bad = "part " + std::to_string(i);
            return std::nullopt;
        }
        v.parts[i] = *part;
    }
    return v;
}

std::optional<Values> parse(const swofty::json::Value &o)
{
    auto take = [](const swofty::json::Value &n, int64_t *out, int64_t most = WHOLE) {
        if (!n.is_int() || n.as_int() < 0 || n.as_int() > most)
            return false;
        *out = n.as_int();
        return true;
    };
    Values v;
    const auto *parts = o["parts"].if_array();
    if (!take(o["driver"], &v.driver, MAX_DRIVER) || !take(o["track"], &v.track) || !take(o["confidence"], &v.confidence) ||
        !parts || parts->size() != PART_COUNT)
        return std::nullopt;
    for (size_t i = 0; i < PART_COUNT; i++)
        if (!take((*parts)[i], &v.parts[i]))
            return std::nullopt;
    return v;
}

// sim::SESSION_TYPE before a session. Once it is over the values stand as long as the weekend does, and what the host counted
// last may only come then.
constexpr uint8_t NOT_STARTED = 0;

float share(int64_t v) { return static_cast<float>(double(v) / double(WHOLE)); }

// Where the car's team keeps the track's value of the driver in the car; 0 when the block does not read as expected.
uintptr_t driver_track(Platform &p, uintptr_t weekend, unsigned car, uintptr_t block)
{
    uintptr_t team = 0;
    uint32_t driver = 0;
    uint8_t reserve = 0;
    if (!p.get(block + TEAM, &team) || team != weekend + setup::BLOCK - 8 + (car >> 1) * setup::TEAM_STRIDE ||
        !p.get(block + DRIVER, &driver) || driver > MAX_DRIVER || !p.get(block + RESERVE, &reserve) ||
        reserve != uint8_t(driver >= RESERVES_FROM))
        return 0;
    const uint32_t place = reserve ? 2 + (driver - RESERVES_FROM) % RESERVES_PER_TEAM : driver & 1;
    return team + DRIVER_TRACK + place * sizeof(float);
}

// Whether the set-up screen shows another whole percent, which is when the game fills it again (rva 0x225b5b3).
bool looks_different(const Values &a, const Values &b)
{
    auto percent = [](int64_t v, int64_t whole) { return (v * 100 + whole / 2) / whole; };
    auto parts = [&](const Values &v) {
        int64_t sum = 0;
        for (int64_t part : v.parts)
            sum += part;
        return percent(sum, WHOLE * int64_t(PART_COUNT));
    };
    return percent(a.track, WHOLE) != percent(b.track, WHOLE) || parts(a) != parts(b) ||
           percent(a.confidence, WHOLE) != percent(b.confidence, WHOLE);
}

// One car's values, all checked, and where they go.
struct Write {
    uintptr_t block = 0, kept = 0;
    float track_weight = 0, parts_weight = 0;
    Values now, host;
};

bool weights(Platform &p, Write *w)
{
    uintptr_t data = 0;
    auto weight = [&](uintptr_t off, float *out) { return p.get(data + off, out) && *out >= 0 && *out <= MAX_WEIGHT; };
    return p.get(w->block + DATA, &data) && data && weight(TRACK_WEIGHT, &w->track_weight) &&
           weight(PARTS_WEIGHT, &w->parts_weight);
}

bool write(Platform &p, const Write &w)
{
    const Values &v = w.host;
    float sum = 0;
    bool wrote = p.put(w.block + TRACK, share(v.track));
    for (size_t i = 0; i < PART_COUNT; i++) {
        sum += share(v.parts[i]);
        wrote = wrote && p.put(w.block + PARTS + i * PART_STRIDE, share(v.parts[i]));
    }
    wrote = wrote && p.put(w.kept, share(v.track)) && p.put(w.block + CONFIDENCE, share(v.confidence));
    return wrote && p.put(w.block + TRACK_SHARE, share(v.track) * w.track_weight) &&
           p.put(w.block + PARTS_SHARE, sum / float(PART_COUNT) * w.parts_weight) &&
           (!looks_different(w.now, v) || p.put(w.block + CHANGED, uint8_t(1)));
}

} // namespace

bool Pace::due(Platform &p, uintptr_t sim, int64_t now_ms)
{
    float second = 0;
    if (!p.get(sim + sim::SECOND, &second))
        return false;
    if (sim != sim_ || second < seen_)
        stopped_ = false;
    sim_ = sim;
    seen_ = second;
    if (stopped_)
        return false;
    // The session's last second goes out whenever it comes, as no other follows it.
    const bool over = orders::before_session(p, sim);
    if (sent_ms_ && second >= second_ && !over && now_ms - *sent_ms_ < INTERVAL_MS)
        return false;
    second_ = second;
    sent_ms_ = now_ms;
    return true;
}

std::string Sender::due(Platform &p, uintptr_t sim, uintptr_t handlers, const std::map<uint8_t, Controller> &driving,
                        int64_t now_ms)
{
    if (!pace_.due(p, sim, now_ms))
        return {};
    swofty::json::Array cars;
    for (const auto &[car, who] : driving) {
        if (who == Controller::ai || orders::own_car(p, sim, car))
            continue;
        const uintptr_t block = block_of(p, sim, handlers, car);
        if (!block)
            continue;
        std::string bad;
        const auto v = values_at(p, block, &bad);
        if (!v) {
            pace_.stop("car " + std::to_string(car) + ", " + bad);
            return {};
        }
        swofty::json::Object o;
        o["car"] = static_cast<int64_t>(car);
        o["driver"] = v->driver;
        o["track"] = v->track;
        o["confidence"] = v->confidence;
        swofty::json::Array parts;
        for (int64_t part : v->parts)
            parts.emplace_back(part);
        o["parts"] = std::move(parts);
        cars.emplace_back(std::move(o));
    }
    return cars.empty() ? std::string() : swofty::json::dump(swofty::json::Value(std::move(cars)));
}

Shown own_cars(Platform &p, uintptr_t sim, uintptr_t handlers, std::string_view frame_json, const char *key, const See &see)
{
    Shown shown;
    if (frame_json.find('"' + std::string(key) + '"') == std::string_view::npos)
        return shown;
    swofty::json::Error err;
    const auto frame = swofty::json::parse(frame_json, &err);
    uint8_t state = 0;
    if (!err.ok() || !sim || !p.get(sim + sim::SESSION_TYPE, &state) || state == NOT_STARTED)
        return shown;
    const auto bad = [&](std::string what) {
        shown.bad = std::move(what);
        return shown;
    };
    const auto *cars = frame[key].if_array();
    if (!cars)
        return bad("the host's are not a list");
    std::set<unsigned> seen;
    for (const auto &c : *cars) {
        const auto &index = c["car"];
        if (!index.is_int() || index.as_int() < 0 || index.as_int() >= static_cast<int64_t>(car_count(p, sim)))
            return bad("a car of the host's is not in this session");
        const auto car = static_cast<unsigned>(index.as_int());
        const std::string named = "car " + std::to_string(car) + ", ";
        if (!seen.insert(car).second)
            return bad(named + "twice in the host's");
        const bool own = orders::own_car(p, sim, car);
        const uintptr_t block = own ? block_of(p, sim, handlers, car) : 0;
        if (own && !block)
            shown.why = "this game's weekend is not there";
        if (const std::string what = see(c, block, car, &shown); !what.empty())
            return bad(named + what);
    }
    return shown;
}

Shown show(Platform &p, uintptr_t sim, uintptr_t handlers, std::string_view frame_json, bool host_sets_up)
{
    std::vector<Write> writes;
    const See see = [&](const swofty::json::Value &c, uintptr_t block, unsigned car, Shown *out) -> std::string {
        auto host = parse(c);
        if (!host)
            return "a value of the host's";
        if (!block)
            return {};
        std::string field;
        const auto now = values_at(p, block, &field);
        if (!now)
            return "this game's own " + field;
        if (now->driver != host->driver) {
            out->why = "another driver is in the car here than in the host's game";
            return {};
        }
        const uintptr_t kept = driver_track(p, block - setup::block(0, car) + setup::IN_BLOCK, car, block);
        const auto known = kept ? whole(p, kept) : std::nullopt;
        if (!known)
            return "the driver's own value of the track is not where it is expected";
        uint8_t waits = 0;
        if (host_sets_up && p.get(orders::block(sim, car) + car_setup::SUBMITTED, &waits) && waits)
            host->confidence = now->confidence;
        Write w{.block = block, .kept = kept, .now = *now, .host = *host};
        if (!weights(p, &w))
            return "the weights of the set-up confidence";
        if (*now != *host || *known != host->track)
            writes.push_back(w);
        return {};
    };
    Shown shown = own_cars(p, sim, handlers, frame_json, "knowledge", see);
    if (!shown.bad.empty())
        return shown;
    for (const auto &w : writes) {
        if (!write(p, w)) {
            shown.bad = "this game's values do not take a write";
            return shown;
        }
        shown.changed++;
    }
    return shown;
}

} // namespace f1m::knowledge
