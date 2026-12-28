#pragma once

#include "core/apply/content/par.hpp"
#include "core/runtime/hashing.hpp"

#include <algorithm>
#include <cstdint>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <functional>
#include <iterator>
#include <map>
#include <optional>
#include <set>
#include <string>
#include <vector>

// The key the team logo archives are cached under. The logos are built from the bytes of a few archives: databases.erp
// and the archives that carry a wanted texture array (the inputs). Each input counts by a hash of its bytes. The stamps
// file next to the cached archives names the inputs of the last build and keeps each hash under the stamp of the file it
// was taken from, by the launcher's digest rule: size, write time, change time and file id. A copy put back with its old
// size and write time is a new file with a new change time, so it is read again; a file the launcher links into the game
// folder again keeps its id, size and write time, and linking it moves only its change time, so for a file with more
// than one link the change time is not compared. A hash is kept only when the file's last write or change is two seconds
// old and the stamp read after hashing equals the one before. Every other archive counts by its path and size and is
// never read: the build only looks in it for a wanted array, and an archive that gains one grows. databases.erp counts
// by what the build reads from it (logo_build::databases_hash): an install writes the addon option values into it
// before every session, and the build reads only its overrides.uidb. The manifest names the hash of all of databases.erp
// its copy was made from (SOURCE_LINE); a cached build whose databases.erp has changed since gets that copy made again
// from the new one.

namespace swofty_core::apply::content::logo_cache {

inline constexpr const char *STAMPS = "inputs.stamps";
inline constexpr const char *OLD_STAMPS = "archives.stamps";
inline constexpr const char *STAMPS_FORMAT = "#format\t3";
inline constexpr uint64_t SETTLE = 20000000;

class Bytes {
public:
    void add(const char *p, size_t n)
    {
        total_ += n;
        while (have_ && n) {
            pending_[have_++] = *p++;
            n--;
            if (have_ == sizeof pending_) {
                block(pending_);
                have_ = 0;
            }
        }
        if (have_)
            return;
        for (; n >= sizeof pending_; p += sizeof pending_, n -= sizeof pending_)
            block(p);
        std::memcpy(pending_, p, n);
        have_ = n;
    }

    uint64_t done() const
    {
        uint64_t l[4] = {lane_[0], lane_[1], lane_[2], lane_[3]};
        for (size_t i = 0; i < have_; i++)
            l[i % 4] = mix(l[i % 4], uint8_t(pending_[i]) + 1);
        uint64_t h = total_ * 0x9e3779b97f4a7c15ull;
        for (auto v : l)
            h = mix(h, v);
        return h ^ (h >> 31);
    }

private:
    static uint64_t mix(uint64_t h, uint64_t v)
    {
        h = (h ^ v) * 0xff51afd7ed558ccdull;
        return h ^ (h >> 29);
    }

    void block(const char *p)
    {
        for (int i = 0; i < 4; i++) {
            uint64_t v;
            std::memcpy(&v, p + 8 * i, 8);
            lane_[i] = mix(lane_[i], v);
        }
    }

    uint64_t lane_[4] = {0x243f6a8885a308d3ull, 0x13198a2e03707344ull, 0xa4093822299f31d0ull, 0x082efa98ec4e6c89ull};
    char pending_[32];
    size_t have_ = 0;
    uint64_t total_ = 0;
};

struct Seen {
    uint64_t size = 0, time = 0, changed = 0, id = 0;
    uint32_t links = 0;
    uint64_t hash = 0;
    bool hashed = false;
};

using Stamps = std::map<std::string, Seen>;

inline bool same_file(const Seen &was, const Seen &now)
{
    return was.changed && was.size == now.size && was.time == now.time && was.id == now.id &&
           (was.changed == now.changed || was.links > 1 || now.links > 1);
}

inline bool unmoved(const Seen &a, const Seen &b)
{
    return a.size == b.size && a.time == b.time && a.changed == b.changed && a.id == b.id && a.links == b.links;
}

inline bool settled(const Seen &s, uint64_t now)
{
    uint64_t last = std::max(s.time, s.changed);
    return now >= last && now - last >= SETTLE;
}

inline bool number(const std::string &f, uint64_t &out, int base = 10)
{
    if (f.empty() || f.size() > (base == 16 ? 16u : 20u))
        return false;
    uint64_t v = 0;
    for (char c : f) {
        int d = c >= '0' && c <= '9'                 ? c - '0'
                : base == 16 && c >= 'a' && c <= 'f' ? c - 'a' + 10
                : base == 16 && c >= 'A' && c <= 'F' ? c - 'A' + 10
                                                     : -1;
        if (d < 0 || v > (UINT64_MAX - uint64_t(d)) / uint64_t(base))
            return false;
        v = v * uint64_t(base) + uint64_t(d);
    }
    out = v;
    return true;
}

inline Stamps parse(const std::string &text)
{
    Stamps out;
    size_t at = 0;
    while (at < text.size()) {
        size_t end = text.find('\n', at);
        if (end == std::string::npos)
            end = text.size();
        std::string line = text.substr(at, end - at);
        at = end + 1;
        std::vector<std::string> f;
        for (size_t from = 0;;) {
            size_t tab = line.find('\t', from);
            f.push_back(line.substr(from, tab == std::string::npos ? std::string::npos : tab - from));
            if (tab == std::string::npos)
                break;
            from = tab + 1;
        }
        if ((f.size() != 4 && f.size() != 7) || f[0].empty())
            continue;
        Seen s;
        uint64_t links = 0;
        if (!number(f[1], s.size) || !number(f[2], s.time))
            continue;
        if (f.size() == 7 && (!number(f[3], s.changed) || !number(f[4], s.id) || !number(f[5], links) || links > UINT32_MAX))
            continue;
        s.links = uint32_t(links);
        const std::string &hash = f.back();
        if (hash != "-") {
            if (!number(hash, s.hash, 16))
                continue;
            s.hashed = true;
        }
        out[f[0]] = s;
    }
    return out;
}

inline std::string text(const Stamps &stamps)
{
    std::string out = std::string(STAMPS_FORMAT) + "\n";
    char hex[17];
    for (auto &[rel, s] : stamps) {
        std::snprintf(hex, sizeof hex, "%016llx", static_cast<unsigned long long>(s.hash));
        out += rel + "\t" + std::to_string(s.size) + "\t" + std::to_string(s.time) + "\t" + std::to_string(s.changed) + "\t" +
               std::to_string(s.id) + "\t" + std::to_string(s.links) + "\t" + (s.hashed ? hex : "-") + "\n";
    }
    return out;
}

inline constexpr const char *CACHE_FORMAT = "|logo-cache-4";
inline constexpr const char *BUILT_LINE = "#built";
inline constexpr const char *SOURCE_LINE = "#source";

using Routes = std::vector<std::pair<std::string, std::string>>;
using Sources = std::map<std::string, uint64_t>;

inline std::string manifest_text(int built, const Routes &routes, const Sources &sources = {})
{
    std::string out = std::string(BUILT_LINE) + "\t" + std::to_string(built) + "\n";
    char hex[17];
    for (auto &[rel, hash] : sources) {
        std::snprintf(hex, sizeof hex, "%016llx", static_cast<unsigned long long>(hash));
        out += std::string(SOURCE_LINE) + "\t" + rel + "\t" + hex + "\n";
    }
    for (auto &[rel, file] : routes)
        out += rel + "\t" + file + "\n";
    return out;
}

// A name that stays inside the folder it is looked up in: no path part, no drive letter, and no ending Windows drops.
inline bool plain_name(const std::string &name)
{
    return !name.empty() && name.back() != '.' && name.back() != ' ' && name.find_first_of("/\\:") == std::string::npos &&
           std::none_of(name.begin(), name.end(), [](char c) { return static_cast<unsigned char>(c) < 0x20; });
}

inline bool manifest_parse(const std::string &text, const std::function<bool(const std::string &file)> &exists, int &built,
                           Routes &routes, Sources *sources = nullptr)
{
    built = -1;
    routes.clear();
    if (sources)
        sources->clear();
    size_t at = 0;
    while (at < text.size()) {
        size_t end = text.find('\n', at);
        if (end == std::string::npos)
            end = text.size();
        std::string line = text.substr(at, end - at);
        at = end + 1;
        size_t tab = line.find('\t');
        if (tab == std::string::npos)
            continue;
        if (line.compare(0, tab, BUILT_LINE) == 0)
            built = std::atoi(line.c_str() + tab + 1);
        else if (line.compare(0, tab, SOURCE_LINE) == 0) {
            size_t at_hash = line.rfind('\t');
            char *stop = nullptr;
            uint64_t hash = std::strtoull(line.c_str() + at_hash + 1, &stop, 16);
            if (sources && at_hash > tab && !*stop && at_hash + 1 < line.size())
                (*sources)[line.substr(tab + 1, at_hash - tab - 1)] = hash;
        } else
            routes.emplace_back(line.substr(0, tab), line.substr(tab + 1));
    }
    bool whole = built >= 0 && !routes.empty();
    for (auto &r : routes)
        whole = whole && plain_name(r.second) && exists(r.second);
    if (!whole) {
        routes.clear();
        if (sources)
            sources->clear();
    }
    return whole;
}

inline bool cacheable(size_t routes, size_t changes, int refused) { return routes && routes == changes && refused == 0; }

struct Env {
    std::function<bool(const std::string &rel, uint64_t &size)> size;
    std::function<bool(const std::string &rel, Seen &now)> stat;
    std::function<bool(const std::string &rel, uint64_t &hash)> hash;
    std::function<uint64_t()> clock;
};

using Parts = std::map<std::string, std::string>;

struct Keyed {
    uint64_t key = 0;
    Stamps stamps;
    Parts parts;
    size_t hashed = 0;
    uint64_t hashed_bytes = 0;
};

inline constexpr const char *PARTS = "keyparts.idx";
inline constexpr const char *PARTS_FORMAT = "#format\t1";
inline constexpr const char *LOGOS_PART = "#logos";

inline std::string parts_text(const Parts &parts)
{
    std::string out = std::string(PARTS_FORMAT) + "\n";
    for (auto &[name, value] : parts)
        out += name + "\t" + value + "\n";
    return out;
}

inline bool parts_parse(const std::string &text, Parts &parts)
{
    parts.clear();
    size_t at = text.find('\n');
    if (at == std::string::npos || text.compare(0, at, PARTS_FORMAT))
        return false;
    for (++at; at < text.size();) {
        size_t end = text.find('\n', at);
        if (end == std::string::npos)
            end = text.size();
        size_t tab = text.find('\t', at);
        if (tab != std::string::npos && tab < end)
            parts[text.substr(at, tab - at)] = text.substr(tab + 1, end - tab - 1);
        at = end + 1;
    }
    return !parts.empty();
}

inline std::string part_change(const std::string &name, const std::string &was, const std::string &now)
{
    if (name == LOGOS_PART)
        return "the logo set or a logo image changed";
    if (!was.empty() && !now.empty() && was[0] == 's' && now[0] == 's')
        return name + " size " + was.substr(1) + " -> " + now.substr(1);
    return name + " content changed";
}

inline std::string miss_reason(const Parts &before, const Parts &now, size_t show = 3)
{
    std::vector<std::string> out;
    for (auto &[name, value] : now) {
        auto it = before.find(name);
        if (it == before.end())
            out.push_back(name + " is new");
        else if (it->second != value)
            out.push_back(part_change(name, it->second, value));
    }
    for (auto &[name, value] : before)
        if (!now.count(name))
            out.push_back(name + " is gone");
    std::string text;
    for (size_t i = 0; i < out.size() && i < show; i++)
        text += (text.empty() ? "" : "; ") + out[i];
    if (out.size() > show)
        text += "; and " + std::to_string(out.size() - show) + " more";
    return text;
}

template <class Changes> inline uint64_t changes_hash(const Changes &changes)
{
    uint64_t h = runtime::FNV64_BASIS;
    for (auto &[array, slices] : changes) {
        h = runtime::fnv64_field(h, array);
        for (auto &slice : slices)
            h = slice ? runtime::fnv64_field(runtime::fnv64_field(h, "1"), *slice) : runtime::fnv64_field(h, "0");
    }
    return h;
}

inline uint64_t archive_key(const std::string &rel, const std::string &state, uint64_t changes)
{
    uint64_t key = runtime::fnv64_field(runtime::FNV64_BASIS, std::string(CACHE_FORMAT) + "|archive");
    key = runtime::fnv64_field(key, rel + "|" + state);
    char hex[17];
    std::snprintf(hex, sizeof hex, "%016llx", static_cast<unsigned long long>(changes));
    return runtime::fnv64_field(key, hex);
}

inline std::set<std::string> inputs_of(const Stamps &stamps)
{
    std::set<std::string> out;
    for (auto &[rel, s] : stamps)
        out.insert(rel);
    return out;
}

inline Keyed key_archives(uint64_t key, const std::vector<std::string> &files, const std::set<std::string> &inputs,
                          const Env &env, const Stamps &before)
{
    Keyed out;
    std::vector<std::string> ordered = files;
    std::sort(ordered.begin(), ordered.end());
    ordered.erase(std::unique(ordered.begin(), ordered.end()), ordered.end());
    struct Item {
        const std::string *rel;
        Seen now, kept;
        bool input = false, present = false, rehash = false, hashed = false;
        uint64_t size = 0;
    };
    std::vector<Item> items(ordered.size());
    for (size_t i = 0; i < ordered.size(); i++) {
        Item &it = items[i];
        it.rel = &ordered[i];
        it.input = inputs.count(ordered[i]) != 0;
    }
    par::each(items.size(), [&](size_t i) {
        Item &it = items[i];
        if (!it.input) {
            it.present = env.size(*it.rel, it.size);
            return;
        }
        it.present = env.stat(*it.rel, it.now);
    });
    std::vector<size_t> todo;
    for (auto &it : items) {
        if (!it.input || !it.present)
            continue;
        it.kept = it.now;
        auto was = before.find(*it.rel);
        if (was != before.end() && was->second.hashed && same_file(was->second, it.now)) {
            it.now.hash = was->second.hash;
            it.now.hashed = true;
            it.kept = it.now;
        } else
            todo.push_back(size_t(&it - items.data()));
    }
    par::each(todo.size(), [&](size_t k) {
        Item &it = items[todo[k]];
        if (!env.hash(*it.rel, it.now.hash))
            return;
        it.now.hashed = true;
        it.hashed = true;
        Seen after;
        if (env.stat(*it.rel, after) && unmoved(it.now, after) && settled(it.now, env.clock()))
            it.kept = it.now;
    });
    for (auto &it : items) {
        const std::string &rel = *it.rel;
        if (!it.present)
            continue;
        if (!it.input) {
            key = runtime::fnv64_field(key, rel + "|" + std::to_string(it.size) + "|s");
            out.parts[rel] = "s" + std::to_string(it.size);
            continue;
        }
        if (it.hashed) {
            out.hashed++;
            out.hashed_bytes += it.now.size;
        }
        char hex[17];
        std::snprintf(hex, sizeof hex, "%016llx", static_cast<unsigned long long>(it.now.hash));
        std::string part =
            it.now.hashed ? std::string("h") + hex : std::to_string(it.now.size) + "|t" + std::to_string(it.now.time);
        key = runtime::fnv64_field(key, rel + "|" + part);
        out.parts[rel] = it.now.hashed ? part : "t" + part;
        out.stamps[rel] = it.kept;
    }
    out.key = key;
    return out;
}

inline constexpr const char *CARRIERS = "carriers.idx";
inline constexpr const char *CARRIERS_FORMAT = "#format\tcarriers-1";

struct Listed {
    uint64_t size = 0, time = 0;
};

using Listing = std::map<std::string, Listed>;

class Empties {
public:
    bool known(const std::string &rel, const Listed &now) const
    {
        auto it = by_.find(rel);
        return it != by_.end() && it->second.size == now.size && it->second.time == now.time;
    }

    void learn(const std::string &rel, const Listed &now) { by_[rel] = now; }

    void keep_only(const Listing &listing)
    {
        for (auto it = by_.begin(); it != by_.end();)
            it = listing.count(it->first) ? std::next(it) : by_.erase(it);
    }

    size_t size() const { return by_.size(); }

    bool operator==(const Empties &o) const
    {
        return by_.size() == o.by_.size() && std::equal(by_.begin(), by_.end(), o.by_.begin(), [](const auto &a, const auto &b) {
                   return a.first == b.first && a.second.size == b.second.size && a.second.time == b.second.time;
               });
    }

    std::string text() const
    {
        std::string out = std::string(CARRIERS_FORMAT) + "\n";
        for (auto &[rel, l] : by_)
            out += rel + "\t" + std::to_string(l.size) + "\t" + std::to_string(l.time) + "\n";
        return out;
    }

    static Empties parse(const std::string &text)
    {
        Empties out;
        size_t at = text.find('\n');
        if (at == std::string::npos || text.compare(0, at, CARRIERS_FORMAT))
            return out;
        for (at++; at < text.size();) {
            size_t end = text.find('\n', at);
            if (end == std::string::npos)
                end = text.size();
            std::string line = text.substr(at, end - at);
            at = end + 1;
            size_t a = line.find('\t'), b = a == std::string::npos ? a : line.find('\t', a + 1);
            Listed l;
            if (!a || b == std::string::npos || line.find('\t', b + 1) != std::string::npos ||
                !number(line.substr(a + 1, b - a - 1), l.size) || !number(line.substr(b + 1), l.time))
                continue;
            out.by_[line.substr(0, a)] = l;
        }
        return out;
    }

private:
    std::map<std::string, Listed> by_;
};

}
