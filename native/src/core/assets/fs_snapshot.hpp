#pragma once

#include <atomic>
#include <cstdint>
#include <functional>
#include <string>
#include <unordered_map>
#include <vector>

// A listing of the loose archives under one game folder, taken once on a worker thread before the manifest parse, so
// the parse (a game job) asks it for file sizes and for the archives under a folder instead of calling the file
// system. Pure logic with the directory listing and the live size call passed in; unit-tested on its own
// (native/test/fs_snapshot_test.cpp).

namespace runtime::fs_snapshot {

struct DirEntry {
    std::string name;
    bool dir = false;
    uint64_t size = 0;
};

using Lister = std::function<bool(const std::string &rel_dir, std::vector<DirEntry> &out)>;
using Stat = std::function<bool(const std::string &rel, uint64_t *size)>;

inline std::string lower(std::string s)
{
    for (auto &c : s)
        if (c == '\\')
            c = '/';
        else if (c >= 'A' && c <= 'Z')
            c = char(c + 32);
    return s;
}

class Snapshot {
public:
    // root is a folder relative to the game folder, with a trailing slash. Every file under it is recorded in the
    // order the lister returns it, a folder's files at the point where the folder is met.
    void scan(const std::string &root, const Lister &list, unsigned max_depth = 16)
    {
        root_ = lower(root);
        walk(root_, list, 0, max_depth);
        ready_.store(true, std::memory_order_release);
    }

    bool ready() const { return ready_.load(std::memory_order_acquire); }
    bool covers(const std::string &rel) const { return lower(rel).compare(0, root_.size(), root_) == 0; }
    size_t files() const { return order_.size(); }
    size_t lists() const { return lists_; }

    // True when the file is in the listing; false when it is not.
    bool find(const std::string &rel, uint64_t *size) const
    {
        auto it = index_.find(lower(rel));
        if (it == index_.end())
            return false;
        *size = it->second;
        return true;
    }

    // The files under prefix that end in ext, at most max_depth folders below it, in listing order.
    std::vector<std::string> under(const std::string &prefix, const std::string &ext, unsigned max_depth) const
    {
        std::string p = lower(prefix);
        std::vector<std::string> out;
        for (auto &f : order_) {
            if (f.compare(0, p.size(), p) != 0 || f.size() < ext.size() || f.compare(f.size() - ext.size(), ext.size(), ext) != 0)
                continue;
            unsigned depth = 0;
            for (size_t i = p.size(); i < f.size(); i++)
                depth += f[i] == '/';
            if (depth <= max_depth)
                out.push_back(f);
        }
        return out;
    }

private:
    void walk(const std::string &dir, const Lister &list, unsigned depth, unsigned max_depth)
    {
        if (depth > max_depth)
            return;
        std::vector<DirEntry> entries;
        lists_++;
        if (!list(dir, entries))
            return;
        for (auto &e : entries) {
            std::string rel = dir + lower(e.name);
            if (e.dir)
                walk(rel + "/", list, depth + 1, max_depth);
            else {
                index_[rel] = e.size;
                order_.push_back(rel);
            }
        }
    }

    std::string root_;
    std::unordered_map<std::string, uint64_t> index_;
    std::vector<std::string> order_;
    size_t lists_ = 0;
    std::atomic<bool> ready_{false};
};

// Answers file sizes from the snapshot when it is ready and covers the path, and from the live call otherwise. A
// zero size or an absent file is asked live when live_on_miss is set: a hard link can list a stale size, and a file
// can appear after the listing.
class Sizes {
public:
    Sizes(const Snapshot &snap, Stat live) : snap_(snap), live_(std::move(live)) {}

    bool size(const std::string &rel, uint64_t *out, bool live_on_miss = true)
    {
        if (snap_.ready() && snap_.covers(rel)) {
            if (snap_.find(rel, out) && *out)
                return from_snapshot_++, true;
            if (!live_on_miss)
                return from_snapshot_++, false;
        }
        live_calls_++;
        return live_(rel, out);
    }

    size_t from_snapshot() const { return from_snapshot_; }
    size_t live_calls() const { return live_calls_; }

private:
    const Snapshot &snap_;
    Stat live_;
    std::atomic<size_t> from_snapshot_{0}, live_calls_{0};
};

}
