#include "core/apply/ids.hpp"

#include <swofty/json.hpp>

#include <algorithm>

namespace swofty_core::apply::ids {

using swofty::json::Value;

namespace {
bool career_holds(const std::string &registry) { return registry != "vehicle.package"; }
bool never_shares(const std::string &registry) { return registry == "vehicle.package"; }
}

namespace {
const std::pair<const char *, const char *> ROW_TABLES[] = {
    {"entrants.vehicles.vehicle", "vehicle"},
    {"entrants.vehicles.vehicle_packages.vehicle_package", "vehicle.package"},
    {"entrants.entrant_lists.entrant_list", "content.package"},
    {"game_setup.scenarios.scenario", "content.package.scenario"},
    {"entrants.teams.team", "team.identity"},
    {"entrants.drivers.driver", "driver.identity"},
    {"entrants.animation.driver_heads.driver_head", "driver.head"},
};

std::string registry_of_table(const std::string &table)
{
    for (auto &[name, registry] : ROW_TABLES)
        if (table == name)
            return registry;
    if (table.rfind("unlockable_content.unlockable_items.unlockable_item_list_", 0) == 0 && table.size() > 16 &&
        table.compare(table.size() - 16, 16, ".unlockable_item") == 0)
        return "livery.unlock";
    return {};
}

void reserve_rows(const Value &rows, std::map<std::string, std::set<int64_t>> &out)
{
    auto o = rows.if_object();
    if (!o)
        return;
    for (auto &[key, entry] : *o) {
        size_t a = key.find('/');
        if (a == std::string::npos)
            continue;
        size_t b = key.find('/', a + 1);
        std::string registry = registry_of_table(key.substr(a + 1, b == std::string::npos ? b : b - a - 1));
        int64_t id = entry["id"].as_int(-1);
        if (!registry.empty() && id >= 0)
            out[registry].insert(id);
    }
}
}

bool Store::reserve_json(const std::string &text, std::string *why)
{
    swofty::json::Error e;
    Value doc = swofty::json::parse(text, &e);
    if (!e.ok() || !doc.is_object()) {
        if (why)
            *why = e.ok() ? "not a JSON object" : e.message;
        return false;
    }
    std::map<std::string, std::set<int64_t>> out;
    reserve_rows(doc["rows"], out);
    if (auto profiles = doc["profiles"].if_object())
        for (auto &[name, profile] : *profiles)
            reserve_rows(profile["rows"], out);
    reserve(std::move(out));
    return true;
}

void Store::reserve(std::map<std::string, std::set<int64_t>> ids)
{
    std::lock_guard g(mu_);
    generation_++;
    reserved_ = std::move(ids);
}

void Store::spare(std::map<std::string, std::vector<int64_t>> ids)
{
    std::lock_guard g(mu_);
    generation_++;
    spare_ = std::move(ids);
}

bool Store::spare_json(const std::string &text, std::string *why)
{
    swofty::json::Error e;
    Value doc = swofty::json::parse(text, &e);
    if (!e.ok() || !doc.is_object()) {
        if (why)
            *why = e.ok() ? "not a JSON object" : e.message;
        return false;
    }
    std::map<std::string, std::vector<int64_t>> out;
    for (auto &[registry, list] : *doc.if_object())
        if (auto a = list.if_array())
            for (auto &v : *a)
                if (v.as_int(-1) >= 0)
                    out[std::string(registry)].push_back(v.as_int(-1));
    spare(std::move(out));
    return true;
}

// A listed id no row and no live or lent record holds. A record of an add-on that is off gives it up, as in
// reclaim_locked: ids.json is every profile's, so a borrowed id would else be lost to all the other sets.
int64_t Store::spare_locked(const std::string &registry, const std::string &record)
{
    auto pool = pools_.find(registry);
    auto spare = spare_.find(registry);
    if (pool == pools_.end() || spare == spare_.end())
        return -1;
    auto &recs = ids_[registry];
    for (int64_t id : spare->second) {
        if (db_locked(registry, id, {}, nullptr) || career_uses_locked(registry, id))
            continue;
        bool live = false;
        for (auto &[rec, en] : recs)
            live |= en.id == id && rec != record && (en.lent || live_locked(registry, rec));
        if (live)
            continue;
        for (auto &[lo, hi] : pool->second.ranges)
            if (id >= lo && id <= hi) {
                dirty_ = std::erase_if(recs, [&](const auto &r) { return r.second.id == id && r.first != record; }) || dirty_;
                return id;
            }
    }
    return -1;
}

int64_t Store::last_resort_locked(const std::string &registry, const std::string &record, bool *spared)
{
    if (!never_shares(registry))
        return -1;
    int64_t id = reclaim_locked(registry, record);
    if (id >= 0)
        return id;
    id = spare_locked(registry, record);
    if (spared)
        *spared = id >= 0;
    return id;
}

bool Store::reserved(const std::string &registry, int64_t id) const
{
    std::lock_guard g(mu_);
    return reserved_locked(registry, id);
}

bool Store::reserved_locked(const std::string &registry, int64_t id) const
{
    auto it = reserved_.find(registry);
    return it != reserved_.end() && it->second.count(id);
}

bool Store::load(const std::string &text, std::string *why)
{
    std::lock_guard g(mu_);
    generation_++;
    ids_.clear();
    careers_.clear();
    refused_.clear();
    deduped_ = 0;
    dirty_ = false;
    swofty::json::Error e;
    Value doc = swofty::json::parse(text, &e);
    if (!e.ok() || !doc.is_object()) {
        if (why)
            *why = e.ok() ? "not a JSON object" : e.message;
        return false;
    }
    if (auto regs = doc["ids"].if_object())
        for (auto &[reg, recs] : *regs)
            if (auto o = recs.if_object())
                for (auto &[rec, ent] : *o) {
                    Entry en;
                    if (ent.is_int())
                        en.id = ent.as_int();
                    else {
                        en.id = ent["id"].as_int(-1);
                        en.since = std::string(ent["since"].as_string());
                        en.pin = ent["pin"].as_int(-1);
                    }
                    if (en.id >= 0)
                        ids_[reg][rec] = en;
                }
    if (auto cs = doc["careers"].if_object())
        for (auto &[career, regs] : *cs)
            if (auto o = regs.if_object())
                for (auto &[reg, recs] : *o)
                    if (auto r = recs.if_object(); r && career_holds(reg))
                        for (auto &[rec, id] : *r)
                            if (id.is_int())
                                careers_[career][reg][rec] = id.as_int();
    for (auto &[reg, recs] : ids_) {
        std::map<int64_t, std::string> owner;
        std::vector<std::string> lose;
        for (auto &[rec, en] : recs) {
            auto [at, fresh] = owner.emplace(en.id, rec);
            if (fresh)
                continue;
            bool mine = false, theirs = false;
            for (auto &[career, map] : careers_)
                if (auto c = map.find(reg); c != map.end()) {
                    auto a = c->second.find(rec), b = c->second.find(at->second);
                    mine = mine || (a != c->second.end() && a->second == en.id);
                    theirs = theirs || (b != c->second.end() && b->second == en.id);
                }
            if (mine && !theirs) {
                lose.push_back(at->second);
                at->second = rec;
            } else
                lose.push_back(rec);
        }
        for (auto &rec : lose)
            recs.erase(rec);
        deduped_ += lose.size();
        dirty_ = dirty_ || !lose.empty();
    }
    return true;
}

std::string Store::dump() const
{
    std::lock_guard g(mu_);
    Value doc = Value::object();
    doc["version"] = Value(1);
    Value regs = Value::object();
    for (auto &[reg, recs] : ids_) {
        Value o = Value::object();
        for (auto &[rec, en] : recs) {
            Value e = Value::object({{"id", Value(en.id)}});
            if (!en.since.empty())
                e["since"] = Value(en.since);
            if (en.pin >= 0)
                e["pin"] = Value(en.pin);
            o[rec] = e;
        }
        regs[reg] = o;
    }
    doc["ids"] = regs;
    Value cs = Value::object();
    for (auto &[career, map] : careers_) {
        Value c = Value::object();
        for (auto &[reg, recs] : map) {
            Value o = Value::object();
            for (auto &[rec, id] : recs)
                o[rec] = Value(id);
            c[reg] = o;
        }
        cs[career] = c;
    }
    doc["careers"] = cs;
    return swofty::json::dump(doc, 1);
}

void Store::clear()
{
    std::lock_guard g(mu_);
    generation_++;
    ids_.clear();
    careers_.clear();
    pools_.clear();
    live_.clear();
    db_.clear();
    reserved_.clear();
    spare_.clear();
    refused_.clear();
    dirty_ = false;
    lent_ = false;
}

bool Store::lend_json(const std::string &text, std::vector<std::string> *lines, std::string *why)
{
    swofty::json::Error e;
    Value doc = swofty::json::parse(text, &e);
    if (!e.ok() || !doc.is_object()) {
        if (why)
            *why = e.ok() ? "not a JSON object" : e.message;
        return false;
    }
    Lent lent;
    if (auto regs = doc["ids"].if_object())
        for (auto &[reg, recs] : *regs)
            if (auto o = recs.if_object())
                for (auto &[rec, id] : *o)
                    if (id.is_int() && id.as_int() >= 0)
                        lent[reg][rec] = id.as_int();
    std::vector<std::string> got = lend(lent);
    if (lines)
        *lines = std::move(got);
    return true;
}

std::vector<std::string> Store::lend(const Lent &lent)
{
    std::lock_guard g(mu_);
    generation_++;
    std::vector<std::string> out;
    std::size_t applied = 0;
    for (auto &[reg, recs] : lent) {
        auto &mine = ids_[reg];
        std::map<int64_t, std::string> claimed;
        std::vector<std::string> displaced;
        for (auto &[rec, id] : recs) {
            auto [at, fresh] = claimed.emplace(id, rec);
            if (!fresh) {
                out.push_back("[registry] stat ids: " + reg + " " + rec + " not lent: the host gives " + at->second +
                              " the same stat id " + std::to_string(id));
                continue;
            }
            std::string who;
            for (auto &[career, map] : careers_) {
                auto it = map.find(reg);
                if (it == map.end())
                    continue;
                for (auto &[r, v] : it->second)
                    if (v == id && r != rec)
                        who = career + " uses " + std::to_string(id) + " for " + r;
            }
            if (!who.empty())
                out.push_back("[registry] stat ids: " + reg + " " + rec + " takes the host's " + std::to_string(id) +
                              " for this shared session (" + who +
                              " on disk; ids.json is not written while lent, so "
                              "that career keeps its own id)");
            for (auto &[other, en] : mine)
                if (other != rec && en.id == id && !en.lent)
                    displaced.push_back(other);
            auto e = mine.find(rec);
            int64_t was = e == mine.end() ? -1 : e->second.id;
            mine[rec] = Entry{id, e == mine.end() ? std::string() : e->second.since, -1, true};
            applied++;
            out.push_back("[registry] stat ids: " + reg + " " + rec + " -> " + std::to_string(id) +
                          " (lent by the host for this session" +
                          (was >= 0 && was != id ? "; this install keeps " + std::to_string(was) : std::string()) + ")");
        }
        for (auto &rec : displaced) {
            auto it = mine.find(rec);
            if (it == mine.end() || it->second.lent)
                continue;
            int64_t was = it->second.id;
            mine.erase(it);
            int64_t to = next_free_locked(reg, rec);
            if (to >= 0)
                mine[rec] = Entry{to, std::string(), -1, false};
            out.push_back("[registry] stat ids: " + reg + " " + rec + " moved off " + std::to_string(was) +
                          ", which the host's record needs, " +
                          (to >= 0 ? "to " + std::to_string(to) : std::string("and gets an id when it registers")));
        }
    }
    lent_ = lent_ || applied > 0;
    return out;
}

bool Store::lent() const
{
    std::lock_guard g(mu_);
    return lent_;
}

void Store::define_pool(const std::string &registry, Pool pool)
{
    std::lock_guard g(mu_);
    generation_++;
    std::vector<std::pair<int64_t, int64_t>> within;
    for (auto &[lo, hi] : pool.ranges)
        if (lo <= std::min(hi, pool.cap))
            within.push_back({lo, std::min(hi, pool.cap)});
    pool.ranges = std::move(within);
    pools_[registry] = std::move(pool);
}

bool Store::has_pool(const std::string &registry) const
{
    std::lock_guard g(mu_);
    return pools_.count(registry) != 0;
}

void Store::set_live(const std::string &registry, const std::vector<std::string> &records)
{
    std::lock_guard g(mu_);
    generation_++;
    live_[registry] = std::set<std::string>(records.begin(), records.end());
}

void Store::hold(const std::string &registry, std::map<int64_t, std::string> rows)
{
    std::lock_guard g(mu_);
    generation_++;
    db_[registry] = std::move(rows);
    std::erase_if(refused_, [&](const auto &r) { return r.first == registry; });
}

bool Store::db_locked(const std::string &registry, int64_t id, const std::string &label, std::string *row) const
{
    auto it = db_.find(registry);
    if (it == db_.end())
        return false;
    auto r = it->second.find(id);
    if (r == it->second.end() || (!label.empty() && r->second == label))
        return false;
    if (row)
        *row = r->second;
    return true;
}

bool Store::database_holds(const std::string &registry, int64_t id, const std::string &label, std::string *row) const
{
    std::lock_guard g(mu_);
    return db_locked(registry, id, label, row);
}

bool Store::taken_locked(const std::string &registry, int64_t id, const std::string &record) const
{
    if (id < 0 || db_locked(registry, id, {}, nullptr))
        return true;
    std::string holder;
    if (held_locked(registry, id, &holder) && holder != record)
        return true;
    for (auto &[career, map] : careers_) {
        auto it = map.find(registry);
        if (it == map.end())
            continue;
        for (auto &[rec, v] : it->second)
            if (v == id && rec != record)
                return true;
    }
    return false;
}

int64_t Store::next_free_locked(const std::string &registry, const std::string &record) const
{
    auto it = pools_.find(registry);
    if (it == pools_.end())
        return -1;
    for (auto &[lo, hi] : it->second.ranges)
        for (int64_t id = lo; id <= hi; id++)
            if (!taken_locked(registry, id, record) && !reserved_locked(registry, id))
                return id;
    return -1;
}

// An id held only by records of addons that are off, taken from them as allocate does.
int64_t Store::reclaim_locked(const std::string &registry, const std::string &record)
{
    auto pool = pools_.find(registry);
    if (pool == pools_.end())
        return -1;
    auto &recs = ids_[registry];
    for (auto &[lo, hi] : pool->second.ranges)
        for (int64_t id = lo; id <= hi; id++) {
            if (db_locked(registry, id, {}, nullptr) || reserved_locked(registry, id) || career_uses_locked(registry, id))
                continue;
            bool live = false;
            for (auto &[rec, en] : recs)
                live |= en.id == id && rec != record && (en.lent || live_locked(registry, rec));
            if (live)
                continue;
            dirty_ = std::erase_if(recs, [&](const auto &r) { return r.second.id == id && r.first != record; }) || dirty_;
            return id;
        }
    return -1;
}

std::string Store::moved_line(const std::string &registry, const std::string &record, const char *how, int64_t id,
                              const std::string &row, int64_t to) const
{
    return "[registry] ids: " + record + " " + how + " " + registry + " stat id " + std::to_string(id) + " is held by " + row +
           " from the database; " +
           (to >= 0 ? "uses " + std::to_string(to)
                    : "the " + pool_text_locked(registry) + " has no free id, so it " +
                          (never_shares(registry) ? "gives up " : "keeps ") + std::to_string(id));
}

bool Store::live_locked(const std::string &registry, const std::string &record) const
{
    auto it = live_.find(registry);
    return it == live_.end() || it->second.count(record);
}

bool Store::held_locked(const std::string &registry, int64_t id, std::string *holder) const
{
    auto it = ids_.find(registry);
    if (it == ids_.end())
        return false;
    for (auto &[rec, en] : it->second)
        if (en.id == id) {
            if (holder)
                *holder = rec;
            return true;
        }
    return false;
}

bool Store::career_uses_locked(const std::string &registry, int64_t id, const std::string &except) const
{
    for (auto &[career, map] : careers_) {
        if (career == except)
            continue;
        auto it = map.find(registry);
        if (it == map.end())
            continue;
        for (auto &[rec, v] : it->second)
            if (v == id)
                return true;
    }
    return false;
}

std::string Store::pool_text_locked(const std::string &registry) const
{
    auto it = pools_.find(registry);
    if (it == pools_.end())
        return "no pool";
    if (it->second.ranges.empty())
        return "pool (no free id the game database leaves)";
    std::string s = "pool ";
    bool first = true;
    for (auto &[lo, hi] : it->second.ranges) {
        s += first ? "" : ", ";
        first = false;
        s += lo == hi ? std::to_string(lo) : std::to_string(lo) + "-" + std::to_string(hi);
    }
    return s;
}

Store::Taken Store::taken_index_locked(const std::string &registry) const
{
    Taken t;
    if (auto it = ids_.find(registry); it != ids_.end())
        for (auto &[rec, en] : it->second)
            t.holder.emplace(en.id, rec);
    for (auto &[career, map] : careers_)
        if (auto it = map.find(registry); !career.empty() && it != map.end())
            for (auto &[rec, v] : it->second)
                t.careers.insert(v);
    return t;
}

std::size_t Store::free_count_locked(const std::string &registry, const Taken &taken, int64_t now_held) const
{
    auto it = pools_.find(registry);
    if (it == pools_.end())
        return 0;
    std::size_t n = 0;
    for (auto &[lo, hi] : it->second.ranges)
        for (int64_t id = lo; id <= hi; id++)
            if (id != now_held && !taken.holder.count(id) && !taken.careers.count(id) && !reserved_locked(registry, id))
                n++;
    return n;
}

Result Store::get(const std::string &registry, const std::string &record) const
{
    std::lock_guard g(mu_);
    Result r;
    auto it = ids_.find(registry);
    if (it == ids_.end())
        return r;
    auto e = it->second.find(record);
    if (e == it->second.end())
        return r;
    auto pit = pools_.find(registry);
    if (pit != pools_.end() && e->second.id > pit->second.cap && !e->second.lent)
        return r;
    r.id = e->second.id;
    r.how = "kept";
    if (e->second.lent) {
        r.line = "[registry] stat ids: " + registry + " " + record + " -> " + std::to_string(r.id) +
                 " (lent by the host for this session)";
        return r;
    }
    r.line = "[registry] stat ids: " + registry + " " + record + " -> " + std::to_string(r.id) + " (kept from ids.json" +
             (e->second.since.empty() ? std::string(")") : ", since " + e->second.since + ")");
    return r;
}

Result Store::allocate(const std::string &registry, const std::string &record, const std::string &today)
{
    Result kept = get(registry, record);
    if (kept.id >= 0)
        return kept;
    std::lock_guard g(mu_);
    generation_++;
    Result r;
    auto pit = pools_.find(registry);
    if (pit == pools_.end()) {
        r.how = "none";
        r.line = "[registry] stat ids: " + registry + " " + record + ": no stat-id pool for " + registry + " on this core";
        return r;
    }
    const Taken taken = taken_index_locked(registry);
    for (auto &[lo, hi] : pit->second.ranges)
        for (int64_t id = lo; id <= hi && r.id < 0; id++)
            if (!taken.holder.count(id) && !taken.careers.count(id) && !db_locked(registry, id, {}, nullptr) &&
                !reserved_locked(registry, id))
                r.id = id, r.how = "allocated";
    std::string reclaimed;
    if (r.id < 0)
        for (auto &[lo, hi] : pit->second.ranges)
            for (int64_t id = lo; id <= hi && r.id < 0; id++) {
                auto h = taken.holder.find(id);
                if (h != taken.holder.end() && !live_locked(registry, h->second) && !taken.careers.count(id) &&
                    !db_locked(registry, id, {}, nullptr) && !reserved_locked(registry, id)) {
                    ids_[registry].erase(h->second);
                    reclaimed = h->second;
                    r.id = id, r.how = "reclaimed";
                }
            }
    bool spared = false;
    if (r.id < 0 && never_shares(registry) && (r.id = spare_locked(registry, record)) >= 0)
        r.how = "allocated", spared = true;
    if (r.id < 0) {
        r.how = "full";
        r.line = "[registry] stat ids: " + registry + " " + record + " refused: the " + pool_text_locked(registry) +
                 (pit->second.ranges.empty() ? " leaves no id to give"
                                             : " is full (every id is held by a record or used by a career)");
        return r;
    }
    ids_[registry][record] = Entry{r.id, today};
    dirty_ = true;
    r.line = "[registry] stat ids: " + registry + " " + record + " -> " + std::to_string(r.id) + " (" +
             pool_text_locked(registry) + ", " + std::to_string(free_count_locked(registry, taken, r.id)) + " free after this" +
             (reclaimed.empty() ? std::string() : "; reused from " + reclaimed + ", which no record or career uses") +
             (spared ? "; kept for a row of an add-on that is not in this build" : "") + ")";
    return r;
}

Result Store::pin(const std::string &registry, const std::string &record, int64_t id, const std::string &today,
                  const std::string &label)
{
    std::lock_guard g(mu_);
    generation_++;
    Result r;
    r.id = id;
    r.how = "explicit";
    if (refused_.count({registry, record})) {
        r.id = -1;
        r.how = "full";
        return r;
    }
    auto &recs = ids_[registry];
    auto e = recs.find(record);
    if (e != recs.end() && e->second.lent) {
        r.id = e->second.id;
        r.how = "kept";
        return r;
    }
    bool was_moved = e != recs.end() && e->second.pin == id && e->second.id != id;
    std::string row;
    if (label.empty() && was_moved) {
        r.id = e->second.id;
        r.how = "moved";
        return r;
    }
    if (!label.empty() && db_locked(registry, id, label, &row)) {
        int64_t to =
            was_moved && !taken_locked(registry, e->second.id, record) ? e->second.id : next_free_locked(registry, record);
        if (to < 0)
            to = last_resort_locked(registry, record);
        r.line = moved_line(registry, record, "pinned", id, row, to);
        if (to >= 0) {
            if (!was_moved || e->second.id != to) {
                recs[record] = Entry{to, today, id};
                dirty_ = true;
            }
            r.id = to;
            r.how = "moved";
            return r;
        }
        if (never_shares(registry)) {
            dirty_ = recs.erase(record) || dirty_;
            refused_.insert({registry, record});
            r.id = -1;
            r.how = "full";
            return r;
        }
    }
    std::string holder;
    bool clash = false;
    for (auto &[rec, en] : recs)
        if (en.id == id && rec != record)
            holder = rec, clash = true;
    if (e == recs.end() || e->second.id != id || e->second.pin >= 0) {
        recs[record] = Entry{id, today};
        dirty_ = true;
    }
    if (r.line.empty())
        r.line = "[registry] stat ids: " + registry + " " + record + " -> " + std::to_string(id) + " (explicit" +
                 (clash ? "; " + holder + " also holds it" : std::string()) + ")";
    return r;
}

Result Store::recheck(const std::string &registry, const std::string &record, const std::string &label, const std::string &today)
{
    std::lock_guard g(mu_);
    generation_++;
    Result r;
    auto it = ids_.find(registry);
    if (it == ids_.end())
        return r;
    auto e = it->second.find(record);
    if (e == it->second.end() || e->second.pin >= 0)
        return r;
    r.id = e->second.id;
    r.how = "kept";
    if (e->second.lent)
        return r;
    std::string row;
    if (!db_locked(registry, r.id, label, &row))
        return r;
    int64_t to = next_free_locked(registry, record);
    if (to < 0)
        to = last_resort_locked(registry, record);
    r.line = moved_line(registry, record, "kept", r.id, row, to);
    if (to < 0) {
        if (never_shares(registry)) {
            it->second.erase(e);
            dirty_ = true;
            r.id = -1;
            r.how = "full";
        }
        return r;
    }
    e->second = Entry{to, today};
    dirty_ = true;
    r.id = to;
    r.how = "moved";
    return r;
}

std::vector<std::string> Store::recheck_kept(const std::string &registry, const std::string &prefix, const std::string &today)
{
    std::lock_guard g(mu_);
    std::vector<std::string> lines;
    auto it = ids_.find(registry);
    if (it == ids_.end())
        return lines;
    std::vector<std::string> records;
    for (auto &[record, en] : it->second)
        if (en.pin < 0 && !en.lent && record.compare(0, prefix.size(), prefix) == 0)
            records.push_back(record);
    for (auto &record : records) {
        generation_++;
        if (!it->second.count(record))
            continue;
        Entry &e = it->second[record];
        std::string row;
        if (!db_locked(registry, e.id, {}, &row))
            continue;
        int64_t was = e.id;
        int64_t to = next_free_locked(registry, record);
        if (to < 0)
            to = last_resort_locked(registry, record);
        lines.push_back(moved_line(registry, record, "kept", was, row, to));
        if (to < 0)
            continue;
        e = Entry{to, today};
        dirty_ = true;
    }
    return lines;
}

CareerMap Store::map_for_career(const std::string &career)
{
    std::lock_guard g(mu_);
    generation_++;
    CareerMap m;
    for (auto &[reg, recs] : ids_)
        for (auto &[rec, en] : recs)
            if (career_holds(reg) && live_locked(reg, rec))
                m[reg][rec] = en.id;
    if (!career.empty() && careers_[career] != m) {
        careers_[career] = m;
        dirty_ = true;
    }
    return m;
}

std::vector<Clash> Store::adopt(const std::string &career, const CareerMap &map, const std::string &today)
{
    std::lock_guard g(mu_);
    generation_++;
    std::vector<Clash> out;
    for (auto &[reg, recs] : map)
        for (auto &[rec, id] : recs) {
            if (!career_holds(reg))
                continue;
            auto &mine = ids_[reg];
            auto e = mine.find(rec);
            if (e != mine.end() && e->second.id == id)
                continue;
            std::string holder, row;
            bool held = held_locked(reg, id, &holder) && holder != rec;
            bool in_db = !held && db_locked(reg, id, {}, &row);
            std::string who = held ? holder : in_db ? row + " from the database" : std::string();
            if (e != mine.end()) {
                Clash c{reg, rec, held ? holder : row, id, e->second.id, {}};
                c.line = career + " needs " + reg + " " + rec + " at stat id " + std::to_string(id) + "; this install gives it " +
                         std::to_string(e->second.id) +
                         (who.empty() ? std::string() : " and " + who + " holds " + std::to_string(id));
                out.push_back(c);
                continue;
            }
            if (held || in_db) {
                Clash c{reg, rec, held ? holder : row, id, -1, {}};
                c.line = career + " needs " + reg + " " + rec + " at stat id " + std::to_string(id) + "; " + who +
                         " holds it on this install";
                out.push_back(c);
                continue;
            }
            mine[rec] = Entry{id, today};
            dirty_ = true;
        }
    if (!career.empty() && out.empty()) {
        CareerMap held = map;
        held.erase("vehicle.package");
        careers_[career] = held;
        dirty_ = true;
    }
    return out;
}

void Store::forget_career(const std::string &career)
{
    std::lock_guard g(mu_);
    generation_++;
    dirty_ = careers_.erase(career) || dirty_;
}

bool Store::dirty() const
{
    std::lock_guard g(mu_);
    return dirty_ && !lent_;
}

void Store::saved()
{
    std::lock_guard g(mu_);
    generation_++;
    dirty_ = false;
}

std::size_t Store::deduped() const
{
    std::lock_guard g(mu_);
    return deduped_;
}

std::size_t Store::size() const
{
    std::lock_guard g(mu_);
    std::size_t n = 0;
    for (auto &[reg, recs] : ids_)
        n += recs.size();
    return n;
}

std::vector<int64_t> Store::ids_of(const std::string &registry) const
{
    std::lock_guard<std::mutex> g(mu_);
    std::vector<int64_t> out;
    auto it = ids_.find(registry);
    if (it != ids_.end())
        for (auto &[record, entry] : it->second)
            if (entry.id >= 0)
                out.push_back(entry.id);
    return out;
}

Store::Store(const Store &other)
{
    std::lock_guard g(other.mu_);
    ids_ = other.ids_;
    careers_ = other.careers_;
    pools_ = other.pools_;
    live_ = other.live_;
    db_ = other.db_;
    reserved_ = other.reserved_;
    spare_ = other.spare_;
    refused_ = other.refused_;
    deduped_ = other.deduped_;
    dirty_ = other.dirty_;
    lent_ = other.lent_;
    generation_ = other.generation_;
}

uint64_t Store::generation() const
{
    std::lock_guard g(mu_);
    return generation_;
}

bool Store::commit(Store &&ahead, uint64_t since)
{
    std::scoped_lock g(mu_, ahead.mu_);
    if (generation_ != since)
        return false;
    ids_ = std::move(ahead.ids_);
    careers_ = std::move(ahead.careers_);
    pools_ = std::move(ahead.pools_);
    live_ = std::move(ahead.live_);
    db_ = std::move(ahead.db_);
    reserved_ = std::move(ahead.reserved_);
    spare_ = std::move(ahead.spare_);
    refused_ = std::move(ahead.refused_);
    deduped_ = ahead.deduped_;
    dirty_ = ahead.dirty_;
    lent_ = ahead.lent_;
    generation_++;
    return true;
}

Store &store()
{
    static Store s;
    return s;
}

}
