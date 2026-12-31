#pragma once

#include <cstdint>
#include <limits>
#include <map>
#include <mutex>
#include <set>
#include <string>
#include <unordered_map>
#include <unordered_set>
#include <utility>
#include <vector>

namespace swofty_core::apply::ids {

struct Pool {
    std::vector<std::pair<int64_t, int64_t>> ranges;
    int64_t cap = INT64_MAX;
};

using CareerMap = std::map<std::string, std::map<std::string, int64_t>>;

struct Result {
    int64_t id = -1;
    std::string how, line;
};

struct Clash {
    std::string registry, record, holder;
    int64_t id = -1, local = -1;
    std::string line;
};

class Store {
public:
    Store() = default;
    // A copy for work done ahead on another thread: everything but the lock. generation() moves on every call
    // that can change the store, and commit() puts a copy's contents in place only while it has not moved since.
    Store(const Store &other);
    Store &operator=(const Store &) = delete;
    uint64_t generation() const;
    bool commit(Store &&ahead, uint64_t since);

    bool load(const std::string &text, std::string *why = nullptr);
    std::string dump() const;
    void clear();

    using Lent = std::map<std::string, std::map<std::string, int64_t>>;
    bool lend_json(const std::string &text, std::vector<std::string> *lines, std::string *why = nullptr);
    std::vector<std::string> lend(const Lent &lent);
    bool lent() const;

    void define_pool(const std::string &registry, Pool pool);
    bool has_pool(const std::string &registry) const;
    void set_live(const std::string &registry, const std::vector<std::string> &records);

    // The ids the install's row-ids.json keeps for added rows (by pool registry): no allocation takes one.
    void reserve(std::map<std::string, std::set<int64_t>> ids);
    bool reserve_json(const std::string &text, std::string *why = nullptr);
    bool reserved(const std::string &registry, int64_t id) const;

    // Reserved row ids whose add-ons this build leaves out and no career of the profile needs, in the order to give
    // them away: a vehicle package takes one only when the pool has no other id for it.
    void spare(std::map<std::string, std::vector<int64_t>> ids);
    bool spare_json(const std::string &text, std::string *why = nullptr);

    void hold(const std::string &registry, std::map<int64_t, std::string> rows);
    bool database_holds(const std::string &registry, int64_t id, const std::string &label, std::string *row = nullptr) const;

    Result get(const std::string &registry, const std::string &record) const;
    std::vector<int64_t> ids_of(const std::string &registry) const;
    Result allocate(const std::string &registry, const std::string &record, const std::string &today);
    Result pin(const std::string &registry, const std::string &record, int64_t id, const std::string &today,
               const std::string &label = {});
    // A vehicle package whose id a database row holds, with no other id free, gets none: two packages on one id give a
    // car the wrong one, which crashes the load. pin and recheck then answer -1 and the package is left out.
    Result recheck(const std::string &registry, const std::string &record, const std::string &label, const std::string &today);

    // Every kept id of `registry` (only the records whose name starts with `prefix`, when given) that a database row
    // holds moves to a free id of the pool; one line per move or per id with no free one to move to.
    std::vector<std::string> recheck_kept(const std::string &registry, const std::string &prefix, const std::string &today);

    CareerMap map_for_career(const std::string &career);
    std::vector<Clash> adopt(const std::string &career, const CareerMap &map, const std::string &today);
    void forget_career(const std::string &career);

    bool dirty() const;
    void saved();
    std::size_t size() const;
    std::size_t deduped() const;

private:
    struct Entry {
        int64_t id = -1;
        std::string since;
        int64_t pin = -1;
        bool lent = false;
    };

    // The ids of one registry that records hold (each with its first holder in record order) and that careers use,
    // read once so an allocation asks each id in constant time instead of walking every record per id.
    struct Taken {
        std::unordered_map<int64_t, std::string> holder;
        std::unordered_set<int64_t> careers;
    };

    Taken taken_index_locked(const std::string &registry) const;
    bool held_locked(const std::string &registry, int64_t id, std::string *holder) const;
    bool db_locked(const std::string &registry, int64_t id, const std::string &label, std::string *row) const;
    bool taken_locked(const std::string &registry, int64_t id, const std::string &record) const;
    int64_t next_free_locked(const std::string &registry, const std::string &record) const;
    int64_t reclaim_locked(const std::string &registry, const std::string &record);
    int64_t spare_locked(const std::string &registry, const std::string &record);
    int64_t last_resort_locked(const std::string &registry, const std::string &record, bool *spared = nullptr);
    std::string moved_line(const std::string &registry, const std::string &record, const char *how, int64_t id,
                           const std::string &row, int64_t to) const;
    bool reserved_locked(const std::string &registry, int64_t id) const;
    bool career_uses_locked(const std::string &registry, int64_t id, const std::string &except = {}) const;
    bool live_locked(const std::string &registry, const std::string &record) const;
    std::string pool_text_locked(const std::string &registry) const;
    std::size_t free_count_locked(const std::string &registry, const Taken &taken, int64_t now_held) const;

    mutable std::mutex mu_;
    std::map<std::string, std::map<std::string, Entry>> ids_;
    std::map<std::string, CareerMap> careers_;
    std::map<std::string, Pool> pools_;
    std::map<std::string, std::set<std::string>> live_;
    std::map<std::string, std::map<int64_t, std::string>> db_;
    std::map<std::string, std::set<int64_t>> reserved_;
    std::map<std::string, std::vector<int64_t>> spare_;
    std::set<std::pair<std::string, std::string>> refused_;
    std::size_t deduped_ = 0;
    bool dirty_ = false;
    bool lent_ = false;
    uint64_t generation_ = 0;
};

Store &store();

}
