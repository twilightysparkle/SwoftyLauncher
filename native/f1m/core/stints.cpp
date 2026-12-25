#include "stints.hpp"

#include <algorithm>
#include <utility>

#include <swofty/json.hpp>

#include "car_setup.hpp"
#include "laps.hpp"
#include "orders.hpp"
#include "race.hpp"
#include "recording.hpp"

namespace f1m::stints {

namespace {

std::optional<uint8_t> stage_of(Platform &p, uintptr_t sim)
{
    uintptr_t session = 0;
    uint8_t stage = 0, state = 0;
    if (!sim || !p.get(sim + sim::SESSION_TYPE, &state) || !state || !p.get(sim + sim::SESSION, &session) || !session ||
        !p.get(session + car_setup::STAGE, &stage) || !stage || stage > MAX_STAGE)
        return std::nullopt;
    return stage;
}

bool races(uint8_t stage) { return stage == car_setup::RACE || stage == car_setup::SPRINT; }

bool number(const swofty::json::Value &n, int64_t least, int64_t most, unsigned *out)
{
    if (!n.is_int() || n.as_int() < least || n.as_int() > most)
        return false;
    *out = static_cast<unsigned>(n.as_int());
    return true;
}

std::optional<Car> car_from(const swofty::json::Array &row, unsigned second)
{
    unsigned open = 0;
    if (row.size() < 2 || row.size() > 2 + MAX_STINTS || !number(row[1], 0, 1, &open) || (open && row.size() == 2))
        return std::nullopt;
    Car car;
    car.open = open;
    for (size_t i = 2; i < row.size(); i++) {
        const auto *v = row[i].if_array();
        unsigned type = 0;
        Stint s;
        if (!v || v->size() != 5 || !number((*v)[0], 0, TYRE_TYPES - 1, &type) || !number((*v)[1], 1, MAX_LAP, &s.lap) ||
            !number((*v)[2], car.stints.empty() ? 0 : car.stints.back().end, second, &s.second) ||
            !number((*v)[3], s.lap, MAX_LAP, &s.end_lap) || !number((*v)[4], s.second, second, &s.end))
            return std::nullopt;
        s.type = static_cast<uint8_t>(type);
        car.stints.push_back(s);
    }
    return car;
}

// The values the game's function reads of a car, put back as they were.
class Borrowed {
public:
    Borrowed(Platform &p, uintptr_t sim, uintptr_t block) : p_(p), clock_at_(sim + recording::CLOCK), block_(block)
    {
        ok_ = p.get(clock_at_, &clock_) && p.get(block + recording::CAR_LAP, &lap_) &&
              p.get(block + recording::CAR_TYRE_TYPE, &type_);
    }
    ~Borrowed()
    {
        if (ok_)
            set(clock_, lap_, type_);
    }
    Borrowed(const Borrowed &) = delete;
    Borrowed &operator=(const Borrowed &) = delete;
    bool ok() const { return ok_; }
    // The game's page is at the clock, which stands a second before the newest one there is, and counts the lap from the ones
    // finished.
    bool stand(unsigned second, unsigned lap, uint8_t type)
    {
        return set(float(std::max(second, 1u) - 1), int32_t(lap) - 1, type);
    }

private:
    bool set(float clock, int32_t lap, uint8_t type)
    {
        const bool clock_in = p_.put(clock_at_, clock), lap_in = p_.put(block_ + recording::CAR_LAP, lap);
        return p_.put(block_ + recording::CAR_TYRE_TYPE, type) && clock_in && lap_in;
    }
    Platform &p_;
    uintptr_t clock_at_, block_;
    float clock_ = 0;
    int32_t lap_ = 0;
    uint8_t type_ = 0;
    bool ok_ = false;
};

} // namespace

void Sender::see(Platform &p, uintptr_t sim)
{
    const auto stage = stage_of(p, sim);
    const unsigned second = recording::published(p, sim), count = car_count(p, sim);
    if (!stage || !count || count > sim::MAX_CARS) {
        cars_.clear();
        whole_ = false;
        sim_ = 0;
        return;
    }
    if (sim != sim_ || *stage != stage_ || second < second_ || count != cars_.size()) {
        *this = {};
        sim_ = sim;
        stage_ = *stage;
        whole_ = second <= FROM_THE_START;
        cars_.resize(count);
    } else if (second == second_)
        return;
    second_ = second;
    if (!second || !whole_)
        return;
    const bool race = races(stage_);
    for (unsigned i = 0; i < count; i++) {
        const uintptr_t block = car_block(sim, i);
        uint8_t run = 0, type = 0, set = 0;
        int32_t done = 0;
        if (!p.get(block + recording::CAR_RUN, &run) || !p.get(block + recording::CAR_TYRE_TYPE, &type) ||
            !p.get(block + laps::TYRE_SET, &set) || !p.get(block + recording::CAR_LAP, &done) || type >= TYRE_TYPES) {
            whole_ = false;
            return;
        }
        Seen &seen = cars_[i];
        Car &car = seen.car;
        const unsigned lap = static_cast<unsigned>(std::clamp(done, int32_t(0), int32_t(MAX_LAP) - 1)) + 1;
        if (race) {
            if (car.stints.empty()) {
                car = {true, {{type, 1, 0, 1, 0}}};
                seen.set = set;
            }
            if (Stint &on = car.stints.back(); lap > on.end_lap) {
                on.end_lap = lap;
                on.end = second;
                if (set != seen.set)
                    car.stints.push_back({type, lap, second, lap, second});
                seen.set = set;
            }
        } else if (const bool out = run < orders::IN_PITS; out != car.open) {
            if (out)
                car.stints.push_back({type, lap, second, lap, second});
            else {
                Stint &on = car.stints.back();
                on.type = type;
                on.end_lap = std::max(lap, on.lap);
                on.end = second;
            }
            car.open = out;
        }
        if (car.stints.size() > MAX_STINTS) {
            whole_ = false;
            return;
        }
    }
}

std::string Sender::due() const
{
    if (!whole_ || cars_.empty() || !second_)
        return {};
    swofty::json::Array cars;
    for (unsigned i = 0; i < cars_.size(); i++) {
        const Car &car = cars_[i].car;
        swofty::json::Array row;
        row.emplace_back(int64_t(i));
        row.emplace_back(int64_t(car.open));
        for (const Stint &s : car.stints) {
            swofty::json::Array one;
            for (const unsigned v : {unsigned(s.type), s.lap, s.second, s.end_lap, s.end})
                one.emplace_back(int64_t(v));
            row.emplace_back(std::move(one));
        }
        cars.emplace_back(std::move(row));
    }
    swofty::json::Object o;
    o["stage"] = int64_t(stage_);
    o["second"] = int64_t(second_);
    o["cars"] = std::move(cars);
    return swofty::json::dump(swofty::json::Value(std::move(o)));
}

void Page::forget()
{
    lines_.clear();
    sim_ = 0;
    host_second_ = 0;
    stage_ = 0;
    barred_ = false;
}

void Page::bar(std::string why)
{
    barred_ = true;
    problem_ = std::move(why);
}

std::string Page::problem()
{
    std::string why = std::exchange(problem_, {});
    if (why.empty() || why == told_)
        return {};
    return told_ = why;
}

void Page::take(std::string_view frame_json)
{
    if (frame_json.find("\"stints\":{") == std::string_view::npos)
        return;
    swofty::json::Error err;
    const auto frame = swofty::json::parse(frame_json, &err);
    const auto &stints = frame["stints"];
    const auto *cars = err.ok() ? stints["cars"].if_array() : nullptr;
    unsigned stage = 0, second = 0;
    if (!cars || !number(stints["stage"], 1, MAX_STAGE, &stage) || !number(stints["second"], 1, recording::MAX_SECOND, &second)) {
        problem_ = "the host's stints do not read as expected";
        return;
    }
    if (stage != stage_ || second + recording::FRAME_SECONDS < host_second_) {
        forget();
        stage_ = static_cast<uint8_t>(stage);
    } else if (second < host_second_)
        return;
    host_second_ = second;
    for (const auto &c : *cars) {
        const auto *row = c.if_array();
        unsigned index = 0;
        auto car =
            row && !row->empty() && number((*row)[0], 0, sim::MAX_CARS - 1, &index) ? car_from(*row, second) : std::nullopt;
        if (!car) {
            problem_ = "a car's stints of the host's are not ones the game has";
            continue;
        }
        // The same again keeps the second it was first told with, so a guest far behind gets to it.
        if (const auto at = lines_.find(index); at == lines_.end())
            lines_[index] = {std::move(*car), std::nullopt, second};
        else if (at->second.want != *car) {
            at->second.want = std::move(*car);
            at->second.second = second;
        }
    }
}

bool Page::put(Platform &p, uintptr_t sim, uintptr_t view, uintptr_t entry, unsigned index, Line &line, uintptr_t draw)
{
    const auto &want = line.want.stints;
    const size_t closed = want.size() - line.want.open;
    size_t from = 0;
    uint8_t at = 0;
    if (!p.get(entry + STINT, &at))
        return false;
    // What it drew itself since goes by its own second; the host's takes its place.
    if (line.has && at == line.has->stints.size() - line.has->open)
        while (from < std::min(want.size(), line.has->stints.size()) && want[from] == line.has->stints[from] &&
               (from < closed) == (from < line.has->stints.size() - line.has->open))
            from++;
    Borrowed values(p, sim, car_block(sim, index));
    if (!values.ok())
        return false;
    uintptr_t ret = 0;
    for (size_t i = from; i < want.size(); i++) {
        const Stint &s = want[i];
        std::array<uint8_t, STINT_SIZE> begun{};
        if (!p.put(entry + STINT, static_cast<uint8_t>(i)) || !values.stand(s.second, s.lap, s.type) ||
            !p.call(draw, view, index, 0, &ret))
            return false;
        // One that goes on is drawn to the lap the car is on, and is the page's current one again.
        if (i < closed || s.end_lap > s.lap) {
            if (!p.get(entry + STINT, &begun) || !values.stand(s.end, s.end_lap, s.type) || !p.call(draw, view, index, 1, &ret) ||
                (i >= closed && !p.put(entry + STINT, begun)))
                return false;
        }
        drawn_++;
    }
    // The page's own look compares with these: the car is where the host's list has it.
    return p.put(entry + STINT, static_cast<uint8_t>(closed)) && p.put(entry + IS_OUT, uint8_t(line.want.open)) &&
           p.put(entry + WAS_OUT, uint8_t(line.want.open));
}

void Page::follow(Platform &p, uintptr_t sim, uintptr_t draw)
{
    if (lines_.empty() || barred_ || !draw)
        return;
    const auto stage = stage_of(p, sim);
    if (!stage || *stage != stage_)
        return;
    if (sim != sim_) {
        sim_ = sim;
        for (auto &[index, line] : lines_)
            line.has.reset();
    }
    uintptr_t view = 0, whose = 0, heap = 0;
    if (!p.get(sim + VIEW, &view) || !view || !p.get(view + VIEW_SIM, &whose) || whose != sim ||
        !p.get(view + ENTRIES_HEAP, &heap))
        return;
    const uintptr_t entries = heap ? heap : view + ENTRIES;
    const unsigned shown = recording::published(p, sim), count = car_count(p, sim);
    for (auto &[index, line] : lines_) {
        if (index >= count || shown < line.second)
            continue;
        const uintptr_t entry = entries + index * ENTRY_SIZE;
        const size_t closed = line.want.stints.size() - line.want.open;
        uint8_t run = 0, at = 0;
        if (!p.get(car_block(sim, index) + recording::CAR_RUN, &run) || !p.get(entry + STINT, &at))
            return;
        // A car that went out or in since has another list on the way.
        if (!races(*stage) && (run < orders::IN_PITS) != line.want.open)
            continue;
        if (line.has == line.want && at == closed)
            continue;
        if (!line.want.stints.empty() && !put(p, sim, view, entry, index, line, draw))
            return bar("the game's own function for a stint failed");
        line.has = line.want;
    }
}

} // namespace f1m::stints
