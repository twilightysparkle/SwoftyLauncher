#include "knowledge.hpp"

#include <cmath>

#include <swofty/json.hpp>

#include "orders.hpp"
#include "recording.hpp"

namespace f1m::knowledge {

namespace {

// The car's block in the weekend that runs `sim`; 0 when there is none.
uintptr_t block_of(Platform &p, uintptr_t sim, uintptr_t handlers, unsigned car)
{
    uintptr_t weekend = 0, runs = 0;
    if (!sim || !handlers || car >= car_count(p, sim) || !p.get(handlers + setup::WEEKEND, &weekend) || !weekend ||
        !p.get(weekend + recording::WEEKEND_SIM, &runs) || runs != sim)
        return 0;
    return setup::block(weekend, car) - setup::IN_BLOCK;
}

std::optional<int64_t> whole(Platform &p, uintptr_t at)
{
    float v = 0;
    if (!p.get(at, &v) || !(v >= 0 && v <= 1))
        return std::nullopt;
    return std::llround(double(v) * double(WHOLE));
}

std::optional<Values> values_at(Platform &p, uintptr_t block)
{
    Values v;
    uint32_t driver = 0;
    const auto track = whole(p, block + TRACK), confidence = whole(p, block + CONFIDENCE);
    if (!track || !confidence || !p.get(block + DRIVER, &driver) || driver > MAX_DRIVER)
        return std::nullopt;
    v.driver = driver;
    v.track = *track;
    v.confidence = *confidence;
    for (size_t i = 0; i < PART_COUNT; i++) {
        auto part = whole(p, block + PARTS + i * PART_STRIDE);
        if (!part)
            return std::nullopt;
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

bool write(Platform &p, uintptr_t block, uintptr_t kept, const Values &now, const Values &v)
{
    uintptr_t data = 0;
    float track_weight = 0, parts_weight = 0;
    auto weight = [&](uintptr_t off, float *out) { return p.get(data + off, out) && *out >= 0 && *out <= MAX_WEIGHT; };
    if (!p.get(block + DATA, &data) || !data || !weight(TRACK_WEIGHT, &track_weight) || !weight(PARTS_WEIGHT, &parts_weight))
        return false;
    float sum = 0;
    bool wrote = p.put(block + TRACK, share(v.track));
    for (size_t i = 0; i < PART_COUNT; i++) {
        sum += share(v.parts[i]);
        wrote = wrote && p.put(block + PARTS + i * PART_STRIDE, share(v.parts[i]));
    }
    wrote = wrote && p.put(kept, share(v.track)) && p.put(block + CONFIDENCE, share(v.confidence));
    return wrote && p.put(block + TRACK_SHARE, share(v.track) * track_weight) &&
           p.put(block + PARTS_SHARE, sum / float(PART_COUNT) * parts_weight) &&
           (!looks_different(now, v) || p.put(block + CHANGED, uint8_t(1)));
}

} // namespace

std::optional<Values> read(Platform &p, uintptr_t sim, uintptr_t handlers, unsigned car)
{
    const uintptr_t block = block_of(p, sim, handlers, car);
    return block ? values_at(p, block) : std::nullopt;
}

std::string Sender::due(Platform &p, uintptr_t sim, uintptr_t handlers, const std::map<uint8_t, Controller> &driving,
                        int64_t now_ms)
{
    float second = 0;
    if (!p.get(sim + sim::SECOND, &second))
        return {};
    // The session's last second goes out whenever it comes, as no other follows it.
    const bool over = orders::before_session(p, sim);
    if (sent_ms_ && second >= second_ && !over && now_ms - *sent_ms_ < INTERVAL_MS)
        return {};
    second_ = second;
    sent_ms_ = now_ms;
    swofty::json::Array cars;
    for (const auto &[car, who] : driving) {
        if (who == Controller::ai || orders::own_car(p, sim, car))
            continue;
        const auto v = read(p, sim, handlers, car);
        if (!v)
            continue;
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

unsigned show(Platform &p, uintptr_t sim, uintptr_t handlers, std::string_view frame_json, std::string *why)
{
    if (frame_json.find("\"knowledge\"") == std::string_view::npos)
        return 0;
    swofty::json::Error err;
    const auto frame = swofty::json::parse(frame_json, &err);
    const auto *cars = err.ok() ? frame["knowledge"].if_array() : nullptr;
    uint8_t state = 0;
    if (!cars || !sim || !p.get(sim + sim::SESSION_TYPE, &state) || state == NOT_STARTED)
        return 0;
    unsigned changed = 0;
    for (const auto &c : *cars) {
        const auto &index = c["car"];
        if (!index.is_int() || index.as_int() < 0 || index.as_int() >= static_cast<int64_t>(car_count(p, sim)))
            continue;
        const auto car = static_cast<unsigned>(index.as_int());
        if (!orders::own_car(p, sim, car))
            continue;
        const auto host = parse(c);
        const uintptr_t block = block_of(p, sim, handlers, car);
        const auto now = block ? values_at(p, block) : std::nullopt;
        const uintptr_t kept = now ? driver_track(p, block - setup::block(0, car) + setup::IN_BLOCK, car, block) : 0;
        const auto known = kept ? whole(p, kept) : std::nullopt;
        if (!host)
            *why = "a value of the host's is out of range";
        else if (!block)
            *why = "this game's weekend is not there";
        else if (!now)
            *why = "this game's own values are not from 0 to 1";
        else if (now->driver != host->driver)
            *why = "another driver is in the car here than in the host's game";
        else if (!known)
            *why = "the driver's own value of the track is not where it is expected";
        else if (*now == *host && *known == host->track)
            continue;
        else if (!write(p, block, kept, *now, *host))
            *why = "this game's values do not take a write";
        else
            changed++;
    }
    return changed;
}

} // namespace f1m::knowledge
