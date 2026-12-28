#include "laps.hpp"

#include <algorithm>
#include <cmath>
#include <cstring>
#include <initializer_list>
#include <utility>

#include <swofty/json.hpp>

#include "car_setup.hpp"
#include "orders.hpp"
#include "recording.hpp"

namespace f1m::laps {

namespace {

struct Rows {
    uintptr_t data = 0;
    int32_t num = 0, max = 0;
};
// As the game's function for a point takes it.
struct Point {
    uint8_t car = 0;
    float engine = 0, gearbox = 0, ers = 0, fuel = 0, tyre = 0, burn = 0;
};
static_assert(sizeof(Point) == 0x1c);

// The stage of the race `sim` runs; none in any other session or outside one.
std::optional<uint8_t> race_stage(Platform &p, uintptr_t sim)
{
    uintptr_t session = 0;
    uint8_t stage = 0, state = 0;
    if (!sim || !p.get(sim + sim::SESSION_TYPE, &state) || !state || !p.get(sim + sim::SESSION, &session) || !session ||
        !p.get(session + car_setup::STAGE, &stage) || (stage != car_setup::RACE && stage != car_setup::SPRINT))
        return std::nullopt;
    return stage;
}

uintptr_t view_of(Platform &p, uintptr_t sim)
{
    uintptr_t view = 0, belongs = 0;
    return p.get(sim + VIEW, &view) && view && p.get(view + VIEW_SIM, &belongs) && belongs == sim ? view : 0;
}

// The lap the car is on, from 1, as the game's pages count it.
std::optional<unsigned> lap_shown(Platform &p, uintptr_t sim, unsigned car)
{
    uintptr_t actor = 0;
    int32_t lap = 0;
    if (car >= cardata::MAX_ACTORS || !p.get(sim + cardata::CAR_ACTORS + car * sizeof actor, &actor) || !actor ||
        !p.get(actor + cardata::CAR_DATA + cardata::LAP_COUNT, &lap) || lap < 0 || lap > int32_t(MAX_LAPS))
        return std::nullopt;
    return static_cast<unsigned>(lap);
}

// How much of the usual fuel for a lap the car takes, and what a full tank adds to it.
struct Burn {
    double own = 0, heavy = 0;
};
std::optional<Burn> fuel_burn(Platform &p, uintptr_t sim, unsigned car)
{
    const uintptr_t tables = sim + FUEL_TABLES, block = car_block(sim, car);
    uintptr_t asset = 0, fuel = 0;
    int32_t base = 0;
    int8_t parts = 0, more = 0;
    float weight = 0, own = 0, heavy = NAN;
    if (!p.get(tables + FUEL_BASE + (car * FUEL_BASE_STRIDE + FUEL_FIELD) * sizeof base, &base) ||
        !p.get(tables + FUEL_PARTS + car * FUEL_PARTS_STRIDE + FUEL_FIELD, &parts) ||
        !p.get(tables + FUEL_MORE + car * FUEL_PARTS_STRIDE + FUEL_FIELD, &more) || !p.get(block + CAR_DATA_ASSET, &asset) ||
        !asset || !p.get(asset + ASSET_FUEL, &fuel) || !fuel || !p.get(fuel + FUEL_WEIGHT, &weight) ||
        !p.get(block + CAR_FUEL, &own))
        return std::nullopt;
    p.get(fuel + FUEL_HEAVY, &heavy);
    const double setting = std::clamp((double(base) + parts + more) / 100, 0.0, 1.0);
    return Burn{((double(weight) - 1) * setting + 1) * own, heavy};
}

// The same in thousandths.
std::optional<int64_t> burn_of(Platform &p, uintptr_t sim, unsigned car)
{
    const auto b = fuel_burn(p, sim, car);
    if (!b || !(b->own * 1000 >= 0 && b->own * 1000 <= double(MAX_BURN)))
        return std::nullopt;
    return std::llround(b->own * 1000);
}

// How many stops the car's plan has been taken through; none when the plan does not read as expected.
std::optional<unsigned> stints_done(Platform &p, uintptr_t view, unsigned car, uintptr_t *plans)
{
    uint8_t whose = 0, stint = 0;
    int32_t stints = 0;
    uintptr_t done = 0;
    if (!p.get(view + PLANS, plans) || !*plans)
        return std::nullopt;
    const uintptr_t slot = *plans + (car & 1) * SLOT_SIZE;
    if (!p.get(slot, &whose) || whose != car || !p.get(slot + SLOT_DONE, &done) || done != slot + SLOT_PLANS ||
        !p.get(done + PLAN_STINT, &stint) || !p.get(done + PLAN_STINTS, &stints) || stints != stint + 1 || stints > MAX_STINTS)
        return std::nullopt;
    return stint;
}

bool take_number(const swofty::json::Value &n, int64_t most, int64_t *out)
{
    if (!n.is_int() || n.as_int() < 0 || n.as_int() > most)
        return false;
    *out = n.as_int();
    return true;
}

template <size_t N> bool take_list(const swofty::json::Value &v, const std::array<std::pair<int64_t, int64_t *>, N> &into)
{
    const auto *list = v.if_array();
    if (!list || list->size() != N)
        return false;
    for (size_t i = 0; i < N; i++)
        if (!take_number((*list)[i], into[i].first, into[i].second))
            return false;
    return true;
}

swofty::json::Value list_of(std::initializer_list<int64_t> values)
{
    swofty::json::Array a;
    for (int64_t v : values)
        a.emplace_back(v);
    return swofty::json::Value(std::move(a));
}

} // namespace

std::optional<Need> need(Platform &p, uintptr_t sim, unsigned car)
{
    uintptr_t session = 0;
    uint8_t laps = 0, screen = 0, stage = 0;
    if (!sim || !p.get(sim + sim::SESSION, &session) || !session || !p.get(session + RACE_LAPS, &laps) || !laps ||
        laps > MAX_LAPS)
        return std::nullopt;
    const auto b = fuel_burn(p, sim, car);
    if (!b || !std::isfinite(b->own) || !std::isfinite(b->heavy))
        return std::nullopt;
    constexpr double TANK = 1.0 / 110;
    const double light = b->own * laps, more = light * (b->heavy - 1);
    const double kg = light * (1 + more / 2 * (TANK + more * TANK * TANK * (b->heavy + 1) / 4));
    if (!p.get(session + car_setup::STAGE, &stage) || stage != car_setup::RACE || !p.get(session + SCREEN_LAPS, &screen))
        screen = laps;
    return kg > 0 ? std::optional(Need{laps, screen, kg, kg / laps}) : std::nullopt;
}

std::optional<std::vector<Lap>> finished(Platform &p, uintptr_t sim, unsigned car, bool *bad)
{
    const uintptr_t view = view_of(p, sim);
    Rows rows;
    if (!view || car >= sim::MAX_CARS || !p.get(view + ROWS + car * sizeof rows, &rows) || rows.num < 0 || rows.num > rows.max ||
        rows.num > int32_t(MAX_LAPS) || (rows.num && !rows.data))
        return std::nullopt;
    std::vector<Lap> laps;
    for (int32_t i = 0; i < rows.num; i++) {
        std::array<uint8_t, ROW_SIZE> row{};
        if (!p.get(rows.data + i * ROW_SIZE, &row) || row[ROW_CAR] != car || row[ROW_LAP] != i)
            return std::nullopt;
        float fuel = 0;
        std::memcpy(&fuel, &row[ROW_FUEL], sizeof fuel);
        // A car that ran dry may be a little under zero, as the game's own points take it.
        const bool some = fuel >= -float(MAX_FUEL) / 100 && fuel <= float(MAX_FUEL) / 100;
        const Lap lap{row[ROW_ENGINE], row[ROW_GEARBOX], row[ROW_ERS], row[ROW_TYRE],
                      some ? std::llround(std::max(double(fuel), 0.0) * 100) : 0};
        if (!some || std::max({lap.engine, lap.gearbox, lap.ers, lap.tyre}) > 100) {
            *bad = true;
            return std::nullopt;
        }
        laps.push_back(lap);
    }
    return laps;
}

std::string Sender::due(Platform &p, uintptr_t sim, const std::map<uint8_t, Controller> &driving)
{
    const auto stage = race_stage(p, sim);
    const unsigned second = recording::published(p, sim);
    if (sim != sim_ || second < second_)
        stopped_ = false;
    if (sim != sim_ || second < second_ || !stage)
        cars_.clear();
    sim_ = sim;
    second_ = second;
    if (!stage || stopped_)
        return {};
    swofty::json::Array out, counts;
    const unsigned cars = car_count(p, sim);
    for (unsigned i = 0; i < cars; i++) {
        uint8_t stops = 0;
        if (!p.get(car_block(sim, i) + STOPS, &stops))
            break;
        counts.emplace_back(static_cast<int64_t>(stops));
    }
    for (const auto &[index, who] : driving) {
        if (who == Controller::ai || orders::own_car(p, sim, index))
            continue;
        const uintptr_t block = car_block(sim, index);
        Car &car = cars_[index];
        uint8_t stops = 0, set = 0;
        const auto lap = lap_shown(p, sim, index);
        if (!p.get(block + STOPS, &stops) || !p.get(block + TYRE_SET, &set) || !lap)
            continue;
        if (!car.stops || stops < *car.stops)
            car.pits.clear();
        else if (stops == *car.stops + 1 && car.pits.size() == *car.stops)
            car.pits.push_back({second, *lap, set});
        car.stops = stops;
        bool bad = false;
        const auto laps = finished(p, sim, index, &bad);
        const auto burn = burn_of(p, sim, index);
        if (laps ? !laps->empty() && !burn : view_of(p, sim) != 0) {
            if (bad || ++car.unread >= UNREAD_SECONDS) {
                stopped_ = true;
                problem_ = "car " + std::to_string(index) + (laps ? ", its fuel use" : ", its laps");
                return {};
            }
            continue;
        }
        car.unread = 0;
        swofty::json::Object o;
        o["car"] = static_cast<int64_t>(index);
        o["stops"] = static_cast<int64_t>(stops);
        swofty::json::Array pits, rows;
        for (const Stop &s : car.pits)
            pits.push_back(list_of({s.second, s.lap, s.set}));
        o["pits"] = std::move(pits);
        if (laps && burn && !laps->empty()) {
            auto row = [&](size_t i) {
                const Lap &l = (*laps)[i];
                rows.push_back(list_of({static_cast<int64_t>(i), l.engine, l.gearbox, l.ers, l.tyre, l.fuel}));
            };
            const auto older = static_cast<unsigned>(laps->size() - 1);
            for (unsigned i = 0; i < std::min(OLDER, older); i++)
                row(car.turn++ % older);
            row(older);
            o["burn"] = *burn;
        }
        o["rows"] = std::move(rows);
        out.emplace_back(std::move(o));
    }
    if (counts.size() != cars)
        counts.clear();
    if (out.empty() && counts.empty())
        return {};
    swofty::json::Object o;
    o["stage"] = static_cast<int64_t>(*stage);
    o["second"] = static_cast<int64_t>(second);
    o["stops"] = std::move(counts);
    o["cars"] = std::move(out);
    return swofty::json::dump(swofty::json::Value(std::move(o)));
}

void Pages::start_over(uintptr_t sim)
{
    cars_.clear();
    counts_.clear();
    sim_ = sim;
    view_ = 0;
    shown_ = host_second_ = 0;
    barred_ = false;
    told_.clear();
}

void Pages::bar(std::string why)
{
    if (!std::exchange(barred_, true))
        problem_ = std::move(why) + "; no more in this session";
}

std::string Pages::problem()
{
    std::string why = std::exchange(problem_, {});
    if (why.empty() || why == told_)
        return {};
    return told_ = why;
}

void Pages::take(Platform &p, uintptr_t sim, std::string_view frame_json)
{
    if (frame_json.find("\"laps\":{") == std::string_view::npos)
        return;
    swofty::json::Error err;
    const auto frame = swofty::json::parse(frame_json, &err);
    const auto stage = race_stage(p, sim);
    if (!err.ok() || !stage)
        return;
    if (const unsigned shown = recording::published(p, sim); sim != sim_ || shown < shown_)
        start_over(sim);
    int64_t host_stage = 0, second = 0;
    const auto &laps = frame["laps"];
    // Most frames have none: a host with an older core or one that stopped sending, or a session without laps.
    if (!laps.if_object())
        return;
    const auto *cars = laps["cars"].if_array(), *stops = laps["stops"].if_array();
    if (!take_number(laps["stage"], 0xff, &host_stage) || !take_number(laps["second"], recording::MAX_SECOND, &second))
        return bar("the host's stage or second is not one");
    if (host_stage != *stage)
        return;
    // A frame of the seconds before may come late; a race that began again starts from the first.
    if (second < host_second_) {
        if (second + recording::FRAME_SECONDS >= host_second_)
            return;
        start_over(sim);
    }
    host_second_ = static_cast<unsigned>(second);
    const unsigned count = car_count(p, sim);
    if (barred_ || !count)
        return;
    if (!cars || !stops || (!stops->empty() && stops->size() != count))
        return bar("the host's cars or stops are not a list of this race's");
    // The whole frame is looked at before any of it is kept.
    std::vector<int64_t> counts(stops->size());
    for (size_t i = 0; i < counts.size(); i++)
        if (!take_number((*stops)[i], MAX_LAPS, &counts[i]))
            return bar("the host's stops of car " + std::to_string(i));
    std::map<unsigned, Car> got;
    for (const auto &c : *cars) {
        int64_t index = 0, stopped = 0, burn = 1000;
        if (!take_number(c["car"], int64_t(count) - 1, &index))
            return bar("a car of the host's is not in this race");
        if (!orders::own_car(p, sim, unsigned(index)))
            continue;
        const auto *pits = c["pits"].if_array(), *rows = c["rows"].if_array();
        const std::string named = "car " + std::to_string(index) + ", ";
        if (got.contains(unsigned(index)) || !take_number(c["stops"], MAX_STINTS, &stopped) || !pits || !rows ||
            int64_t(pits->size()) > stopped || rows->size() > OLDER + 1 ||
            (!rows->empty() && !take_number(c["burn"], MAX_BURN, &burn)))
            return bar(named + "the host's stops, fuel use or lists");
        Car &car = got[unsigned(index)];
        for (const auto &s : *pits) {
            int64_t at = 0, lap = 0, set = 0;
            if (!take_list<3>(s, {{{second, &at}, {MAX_LAPS, &lap}, {0xff, &set}}}) ||
                (!car.pits.empty() && at <= car.pits.back().second))
                return bar(named + "a stop of the host's");
            car.pits.push_back({unsigned(at), unsigned(lap), uint8_t(set)});
        }
        for (const auto &r : *rows) {
            int64_t i = 0;
            Lap l;
            if (!take_list<6>(r, {{{MAX_LAPS - 1, &i},
                                   {100, &l.engine},
                                   {100, &l.gearbox},
                                   {100, &l.ers},
                                   {100, &l.tyre},
                                   {MAX_FUEL, &l.fuel}}}))
                return bar(named + "a lap of the host's");
            car.laps[unsigned(i)] = l;
        }
        car.stops = unsigned(stopped);
        car.burn = float(burn) / 1000;
    }
    if (!counts.empty())
        counts_.resize(count);
    for (size_t i = 0; i < counts.size(); i++)
        if (counts_[i].stops != unsigned(counts[i]))
            counts_[i] = {unsigned(counts[i]), host_second_};
    for (auto &[index, fresh] : got) {
        Car &car = cars_[index];
        for (const auto &[i, l] : fresh.laps) {
            auto [at, added] = car.laps.try_emplace(i, l);
            if (!added && at->second != l) {
                at->second = l;
                car.drawn = std::min(car.drawn, i);
            }
        }
        car.pits = std::move(fresh.pits);
        car.stops = fresh.stops;
        car.burn = fresh.burn;
    }
}

void Pages::follow(Platform &p, uintptr_t sim, uintptr_t handlers, const Functions &fn, bool saved)
{
    if ((cars_.empty() && counts_.empty()) || !fn.all())
        return;
    const unsigned shown = recording::published(p, sim);
    if (sim != sim_ || shown < shown_) {
        start_over(sim);
        return;
    }
    shown_ = shown;
    if (!race_stage(p, sim))
        return;
    if (barred_)
        return;
    if (saved)
        count(p, sim);
    const uintptr_t view = view_of(p, sim);
    if (!view)
        return;
    if (view != view_)
        for (auto &[index, car] : cars_)
            car.drawn = 0;
    view_ = view;
    for (auto &[index, car] : cars_) {
        if (!barred_)
            draw(p, sim, view, index, car, fn);
        if (saved && !barred_)
            stop(p, sim, view, handlers, index, car, fn);
    }
}

void Pages::count(Platform &p, uintptr_t sim)
{
    for (unsigned i = 0; i < counts_.size(); i++) {
        const uintptr_t at = car_block(sim, i) + STOPS;
        uint8_t now = 0;
        if (counts_[i].second <= shown_ && p.get(at, &now) && now < counts_[i].stops)
            p.put(at, uint8_t(counts_[i].stops));
    }
}

void Pages::draw(Platform &p, uintptr_t sim, uintptr_t view, unsigned index, Car &car, const Functions &fn)
{
    const auto lap = lap_shown(p, sim, index);
    if (!lap)
        return;
    // Row n is the car at the start of lap n + 2. The page looks a lap's point up as the lap begins, so the next one's is
    // there before it.
    for (unsigned n = 0; n < DRAWN_AT_ONCE && car.drawn < *lap; n++) {
        const auto at = car.laps.find(car.drawn);
        if (at == car.laps.end())
            return;
        const Lap &l = at->second;
        const Point point{uint8_t(index),      float(l.engine), float(l.gearbox), float(l.ers),
                          float(l.fuel) / 100, float(l.tyre),   car.burn};
        uintptr_t ret = 0;
        if (!p.call(fn.point, view, reinterpret_cast<uintptr_t>(&point), car.drawn + 1, &ret))
            return bar("the game's own function for a lap's point failed");
        car.drawn++;
        points_++;
    }
}

void Pages::stop(Platform &p, uintptr_t sim, uintptr_t view, uintptr_t handlers, unsigned index, Car &car, const Functions &fn)
{
    // Without every one of them the stints would not be the ones the car drove.
    if (car.pits.size() != car.stops)
        return;
    const auto passed = static_cast<unsigned>(std::ranges::count_if(car.pits, [&](const Stop &s) { return s.second <= shown_; }));
    uintptr_t plans = 0;
    for (auto done = stints_done(p, view, index, &plans); done && *done < passed && *done + 1 < unsigned(MAX_STINTS);) {
        const Stop &s = car.pits[*done];
        const auto kind = car_setup::tyre_type(p, handlers, index, s.set);
        uint8_t pace = 0;
        uintptr_t ret = 0;
        if (!kind || !p.get(sim + sim::DRIVER_COMMANDS + index * sim::COMMAND_STRIDE + 3, &pace)) {
            problem_ = "the tyre set of a stop is not one the car has here";
            return;
        }
        // As the game does it when a car leaves its box (rva 0x22fce35).
        if (!p.call4(fn.follow_plan, plans, index, s.lap, *kind, &ret) ||
            !p.call6(fn.next_stint, {plans, index, s.lap, s.set, pace, 0}, &ret))
            return bar("the game's own functions for the next stint failed");
        const auto now = stints_done(p, view, index, &plans);
        if (!now || *now != *done + 1)
            return bar("the plan did not go to the next stint");
        stints_++;
        done = now;
    }
}

} // namespace f1m::laps
