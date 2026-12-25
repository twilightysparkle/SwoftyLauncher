#include "feedback.hpp"

#include <algorithm>
#include <cmath>
#include <cstdlib>
#include <utility>
#include <vector>

#include <swofty/json.hpp>

#include "orders.hpp"

namespace f1m::feedback {

namespace {

using Five = std::array<int64_t, EFFECTS>;

constexpr int64_t PERCENT = 100;

std::optional<int64_t> scaled(Platform &p, uintptr_t at, int64_t whole)
{
    const auto v = knowledge::share_at(p, at);
    return v ? std::optional<int64_t>(std::llround(double(*v) * double(whole))) : std::nullopt;
}

bool five(Platform &p, uintptr_t at, int64_t whole, Five *out)
{
    for (size_t i = 0; i < EFFECTS; i++) {
        const auto v = scaled(p, at + i * sizeof(float), whole);
        if (!v)
            return false;
        (*out)[i] = *v;
    }
    return true;
}

bool put_five(Platform &p, uintptr_t at, int64_t whole, const Five &v)
{
    bool wrote = true;
    for (size_t i = 0; i < EFFECTS; i++)
        wrote = wrote && p.put(at + i * sizeof(float), float(double(v[i]) / double(whole)));
    return wrote;
}

// Where the car's records are and how many; nothing when they do not read as such a list.
struct Records {
    uintptr_t at = 0;
    int32_t count = 0, current = -1, best = -1;
    uintptr_t record(int32_t i) const { return at + uintptr_t(i) * RECORD_SIZE; }
};

std::optional<Records> records_of(Platform &p, uintptr_t block)
{
    Records r;
    uintptr_t heap = 0;
    if (!p.get(block + COUNT, &r.count))
        return std::nullopt;
    if (r.count == 0)
        return r;
    if (!p.get(block + HEAP, &heap) || !p.get(block + CURRENT, &r.current) || !p.get(block + BEST, &r.best) || r.count < 0 ||
        r.count > (heap ? MAX_RECORDS : INLINE) || r.current < -1 || r.current >= r.count || r.best < -1 || r.best >= r.count)
        return std::nullopt;
    r.at = heap ? heap : block + RECORDS;
    return r;
}

bool permutation(const Five &order)
{
    std::array<bool, EFFECTS> seen{};
    for (int64_t effect : order)
        if (effect < 0 || effect >= int64_t(EFFECTS) || std::exchange(seen[size_t(effect)], true))
            return false;
    return true;
}

std::optional<Record> record_at(Platform &p, uintptr_t at)
{
    Record r;
    const auto total = scaled(p, at + TOTAL, PERCENT);
    if (!total || !five(p, at, knowledge::WHOLE, &r.setup) || !five(p, at + SCORES, PERCENT, &r.scores))
        return std::nullopt;
    r.total = *total;
    return r;
}

// `bad` names what is not as expected.
std::optional<Values> values_at(Platform &p, uintptr_t block, const Records &records, std::string *bad)
{
    Values v;
    uint32_t driver = 0;
    uint8_t left = 0;
    int32_t count = 0;
    std::array<uint8_t, EFFECTS> order{};
    auto no = [&](const char *what) {
        *bad = what;
        return std::nullopt;
    };
    if (!p.get(block + knowledge::DRIVER, &driver) || driver > knowledge::MAX_DRIVER)
        return no("driver");
    if (!p.get(block + LEFT, &left) || left > EFFECTS)
        return no("feedback left");
    if (!p.get(block + ORDER_COUNT, &count) || count != int32_t(EFFECTS) || !p.read(block + ORDER, order.data(), order.size()))
        return no("feedback order");
    std::copy(order.begin(), order.end(), v.order.begin());
    if (!permutation(v.order))
        return no("feedback order");
    if (!five(p, block + LEAST, knowledge::WHOLE, &v.least) || !five(p, block + MOST, knowledge::WHOLE, &v.most))
        return no("feedback zones");
    const auto current = record_at(p, records.record(records.current));
    if (!current)
        return no("newest set-up");
    if (records.best >= 0 && !(v.best = record_at(p, records.record(records.best))))
        return no("best set-up");
    v.driver = driver;
    v.left = left;
    v.current = *current;
    return v;
}

// What he has not spoken of yet is nobody's to know.
void only_spoken(Values *v)
{
    for (size_t place = EFFECTS - size_t(v->left); place < EFFECTS; place++)
        v->current.scores[size_t(v->order[place])] = 0;
    if (v->left)
        v->current.total = 0;
}

swofty::json::Value list(const Five &v)
{
    swofty::json::Array out;
    for (int64_t n : v)
        out.emplace_back(n);
    return out;
}

void put_record(swofty::json::Object *o, const Record &r)
{
    (*o)["setup"] = list(r.setup);
    (*o)["scores"] = list(r.scores);
    (*o)["total"] = r.total;
}

bool take(const swofty::json::Value &n, int64_t most, int64_t *out)
{
    if (!n.is_int() || n.as_int() < 0 || n.as_int() > most)
        return false;
    *out = n.as_int();
    return true;
}

bool take(const swofty::json::Value &l, int64_t most, Five *out)
{
    const auto *a = l.if_array();
    if (!a || a->size() != EFFECTS)
        return false;
    for (size_t i = 0; i < EFFECTS; i++)
        if (!take((*a)[i], most, &(*out)[i]))
            return false;
    return true;
}

bool take(const swofty::json::Value &o, Record *out)
{
    return take(o["setup"], knowledge::WHOLE, &out->setup) && take(o["scores"], PERCENT, &out->scores) &&
           take(o["total"], PERCENT, &out->total);
}

std::optional<Values> parse(const swofty::json::Value &o)
{
    Values v;
    if (!take(o["driver"], knowledge::MAX_DRIVER, &v.driver) || !take(o["left"], EFFECTS, &v.left) ||
        !take(o["order"], EFFECTS - 1, &v.order) || !permutation(v.order) || !take(o["least"], knowledge::WHOLE, &v.least) ||
        !take(o["most"], knowledge::WHOLE, &v.most) || !take(o, &v.current))
        return std::nullopt;
    if (const auto &best = o["best"]; !best.is_null() && !take(best, &v.best.emplace()))
        return std::nullopt;
    return v;
}

// Both games round the same set-up, which the host's got as text, so one step apart is still the same.
bool same_setup(const Five &a, const Five &b)
{
    return std::equal(a.begin(), a.end(), b.begin(), [](int64_t x, int64_t y) { return std::abs(x - y) <= 1; });
}

// One car's values, all checked, and where they go.
struct Write {
    uintptr_t block = 0;
    Records records;
    Values host;
    float weight = 0;
};

bool put_scores(Platform &p, uintptr_t at, const Record &r, float mean)
{
    return put_five(p, at + SCORES, PERCENT, r.scores) && p.put(at + MEAN, mean) &&
           p.put(at + TOTAL, float(r.total) / float(PERCENT));
}

float mean_of(const Record &r, bool complete)
{
    int64_t sum = 0;
    for (int64_t score : r.scores)
        sum += score;
    return (complete ? float(r.total) : float(sum) / float(EFFECTS)) / float(PERCENT);
}

bool write(Platform &p, const Write &w)
{
    const Values &v = w.host;
    const float mean = mean_of(v.current, v.left == 0);
    std::array<uint8_t, EFFECTS> order{};
    std::copy(v.order.begin(), v.order.end(), order.begin());
    const auto next = uint8_t(std::min<int64_t>(int64_t(EFFECTS) - v.left, int64_t(EFFECTS) - 1));
    bool wrote = true;
    if (v.best)
        wrote = put_scores(p, w.records.record(w.records.best), *v.best, mean_of(*v.best, true));
    return wrote && put_scores(p, w.records.record(w.records.current), v.current, mean) &&
           p.put(w.block + BEST, w.records.best) && p.put(w.block + ORDER, order) && p.put(w.block + NEXT, next) &&
           p.put(w.block + LEFT, uint8_t(v.left)) && put_five(p, w.block + LEAST, knowledge::WHOLE, v.least) &&
           put_five(p, w.block + MOST, knowledge::WHOLE, v.most) && p.put(w.block + SHARE, mean * w.weight) &&
           p.put(w.block + knowledge::CHANGED, uint8_t(1));
}

// The host's best set-up among the ones this game has a record of; -1 when it is not there, as after a guest came back.
int32_t find(Platform &p, const Records &records, const Record &best)
{
    for (int32_t i = records.count - 1; i >= 0; i--) {
        Five setup{};
        if (five(p, records.record(i), knowledge::WHOLE, &setup) && same_setup(setup, best.setup))
            return i;
    }
    return -1;
}

} // namespace

std::string Sender::due(Platform &p, uintptr_t sim, uintptr_t handlers, const std::map<uint8_t, Controller> &driving,
                        int64_t now_ms)
{
    if (!pace_.due(p, sim, now_ms))
        return {};
    swofty::json::Array cars;
    for (const auto &[car, who] : driving) {
        if (who == Controller::ai || orders::own_car(p, sim, car))
            continue;
        const uintptr_t block = knowledge::block_of(p, sim, handlers, car);
        if (!block)
            continue;
        std::string bad = "set-up records";
        const auto records = records_of(p, block);
        if (records && records->current < 0)
            continue;
        auto v = records ? values_at(p, block, *records, &bad) : std::nullopt;
        if (!v) {
            pace_.stop("car " + std::to_string(car) + ", " + bad);
            return {};
        }
        only_spoken(&*v);
        swofty::json::Object o;
        o["car"] = static_cast<int64_t>(car);
        o["driver"] = v->driver;
        o["left"] = v->left;
        o["order"] = list(v->order);
        o["least"] = list(v->least);
        o["most"] = list(v->most);
        put_record(&o, v->current);
        o["best"] = swofty::json::Value();
        if (v->best) {
            swofty::json::Object best;
            put_record(&best, *v->best);
            o["best"] = std::move(best);
        }
        cars.emplace_back(std::move(o));
    }
    return cars.empty() ? std::string() : swofty::json::dump(swofty::json::Value(std::move(cars)));
}

knowledge::Shown show(Platform &p, uintptr_t sim, uintptr_t handlers, std::string_view frame_json)
{
    std::vector<Write> writes;
    const knowledge::See see = [&](const swofty::json::Value &c, uintptr_t block, unsigned car,
                                   knowledge::Shown *out) -> std::string {
        const auto host = parse(c);
        if (!host)
            return "a value of the host's";
        if (!block)
            return {};
        const auto records = records_of(p, block);
        if (!records)
            return "this game's own set-up records";
        if (records->current < 0) {
            out->why = "car " + std::to_string(car) + " has no set-up in this game yet";
            return {};
        }
        std::string field;
        const auto now = values_at(p, block, *records, &field);
        if (!now)
            return "this game's own " + field;
        if (now->driver != host->driver) {
            out->why = "another driver is in the car here than in the host's game";
            return {};
        }
        if (!same_setup(now->current.setup, host->current.setup)) {
            out->why = "car " + std::to_string(car) + " has another set-up here than in the host's game";
            return {};
        }
        Write w{.block = block, .records = *records, .host = *host};
        uintptr_t data = 0;
        if (!p.get(block + knowledge::DATA, &data) || !data || !p.get(data + WEIGHT, &w.weight) || !(w.weight >= 0) ||
            w.weight > knowledge::MAX_WEIGHT)
            return "the weight of the driver's feedback";
        // What is compared below is what would be written, so the host's rounding of the same set-up is no change.
        w.host.current.setup = now->current.setup;
        const int32_t best = host->best ? find(p, *records, *host->best) : -1;
        // A set-up he still has something to say of has no score to be the best with.
        if (best >= 0 && !(best == records->current && host->left)) {
            w.records.best = best;
            const auto mine = record_at(p, records->record(best));
            if (!mine)
                return "this game's own best set-up";
            w.host.best->setup = mine->setup;
        } else {
            w.host.best = now->best;
        }
        if (w.host != *now || w.records.best != records->best)
            writes.push_back(w);
        return {};
    };
    knowledge::Shown shown = knowledge::own_cars(p, sim, handlers, frame_json, "feedback", see);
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

} // namespace f1m::feedback
