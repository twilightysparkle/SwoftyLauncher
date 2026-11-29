#pragma once
#include <cstdint>
#include <map>
#include <memory>
#include <mutex>
#include <string>
#include <vector>

namespace badge_keys {
using Map = std::map<std::string, std::string>;

struct Snapshot {
    std::map<std::string, Map> families;
    uint64_t revision = 0;

    const std::string *mapped(const std::string &family, const std::string &key) const
    {
        auto f = families.find(family);
        if (f == families.end())
            return nullptr;
        auto k = f->second.find(key);
        return k == f->second.end() ? nullptr : &k->second;
    }
};

class Store {
public:
    void publish(const std::string &owner, const std::string &family, Map map)
    {
        std::lock_guard guard(lock_);
        std::erase_if(entries_, [&](const Entry &e) { return e.owner == owner && e.family == family; });
        if (!map.empty())
            entries_.push_back({owner, family, std::move(map)});
        auto next = std::make_shared<Snapshot>();
        for (const auto &e : entries_)
            for (const auto &[from, to] : e.map)
                next->families[e.family][from] = to;
        next->revision = ++revision_;
        current_ = std::move(next);
    }

    std::shared_ptr<const Snapshot> snapshot() const
    {
        std::lock_guard guard(lock_);
        return current_ ? current_ : std::make_shared<const Snapshot>();
    }

private:
    struct Entry {
        std::string owner, family;
        Map map;
    };
    mutable std::mutex lock_;
    std::vector<Entry> entries_;
    std::shared_ptr<const Snapshot> current_;
    uint64_t revision_ = 0;
};

inline Store &store()
{
    static Store s;
    return s;
}
}
