#pragma once

#include "core/apply/content/erp_file.hpp"
#include "core/apply/content/logo_cache.hpp"

#include <chrono>
#include <filesystem>
#include <fstream>
#include <functional>
#include <map>
#include <string>
#include <system_error>

// Whether a cached archive (team logos, garage art, box UI) is still the file that was written, and what to do when it is
// not. A damaged one mounted in place of a stock archive can stop the game at every start, so it is looked at before each
// reuse and after each write: its header, its index and where the index says the fragments lie, never the data. The logo
// cache also keeps a records file with the size and resource count each archive was written with. A record counts only
// for the file with the write time it was taken from, so one that could not be saved over leaves the header and index
// check, which is all an archive with no record gets.

namespace swofty_core::apply::content::cached_archives {

inline constexpr const char *RECORDS = "written.idx";
inline constexpr const char *RECORDS_FORMAT = "#format\t2";

struct Written {
    uint64_t size = 0, count = 0, time = 0;
};

using Records = std::map<std::string, Written>;

inline std::string records_text(const Records &records)
{
    std::string out = std::string(RECORDS_FORMAT) + "\n";
    for (auto &[file, w] : records)
        out += file + "\t" + std::to_string(w.size) + "\t" + std::to_string(w.count) + "\t" + std::to_string(w.time) + "\n";
    return out;
}

inline Records records_parse(const std::string &text)
{
    Records out;
    size_t at = text.find('\n');
    if (at == std::string::npos || text.compare(0, at, RECORDS_FORMAT))
        return out;
    for (at++; at < text.size();) {
        size_t end = text.find('\n', at);
        if (end == std::string::npos)
            break;
        std::string line = text.substr(at, end - at);
        at = end + 1;
        size_t a = line.find('\t'), b = a == std::string::npos ? a : line.find('\t', a + 1),
               c = b == std::string::npos ? b : line.find('\t', b + 1);
        Written w;
        if (a && c != std::string::npos && logo_cache::number(line.substr(a + 1, b - a - 1), w.size) &&
            logo_cache::number(line.substr(b + 1, c - b - 1), w.count) && logo_cache::number(line.substr(c + 1), w.time))
            out[line.substr(0, a)] = w;
    }
    return out;
}

// Why the archive at `path` must not be mounted, or nothing when it may be; `found` then holds its size, count and time.
inline std::string fault(const std::filesystem::path &path, const Written *was, Written *found = nullptr)
{
    std::error_code ec, time_ec;
    uint64_t size = std::filesystem::file_size(path, ec);
    uint64_t time = uint64_t(std::filesystem::last_write_time(path, time_ec).time_since_epoch().count());
    std::ifstream in(path, std::ios::binary);
    if (ec || time_ec || !in)
        return "it could not be read";
    if (was && was->time != time)
        was = nullptr;
    if (was && size != was->size)
        return "it is " + std::to_string(size) + " bytes and " + std::to_string(was->size) + " were written";
    erpfile::Source src;
    src.size = size;
    src.read = [&in](uint64_t off, size_t n, char *out) {
        in.seekg(std::streamoff(off));
        in.read(out, std::streamsize(n));
        return bool(in);
    };
    erpfile::Archive arc;
    std::string why;
    if (!erpfile::open(src, arc, why))
        return why + " (" + std::to_string(size) + " bytes)";
    uint64_t count = arc.entries.size();
    if (!count || (was && count != was->count))
        return "it holds " + std::to_string(count) + " resources" +
               (was ? " and " + std::to_string(was->count) + " were written" : std::string());
    if (found)
        *found = {size, count, time};
    return {};
}

// Whether the cached `file` in `dir` may be mounted. A bad one is deleted, so it is made again, and `line` says why; a
// missing one is left without a line. A name that is not a plain file name is never touched.
inline bool reusable(const std::filesystem::path &dir, const std::string &file, const Records &records, std::string &line,
                     Written *found = nullptr)
{
    if (!logo_cache::plain_name(file))
        return false;
    std::filesystem::path path = dir / file;
    std::error_code ec;
    if (!std::filesystem::exists(path, ec))
        return false;
    auto was = records.find(file);
    std::string why = fault(path, was == records.end() ? nullptr : &was->second, found);
    if (why.empty())
        return true;
    std::filesystem::remove(path, ec);
    line = "the cached " + file + " is damaged and is not used: " + why;
    return false;
}

enum class Use { reused, composed, stock };

struct Obtained {
    Use use = Use::stock;
    Written written;
    std::string damaged, why;
    double check_ms = 0;
};

// Writes the archive to `to`. `resources` is how many it was given to write, left at 0 when that is not known.
using Compose = std::function<bool(const std::filesystem::path &to, uint64_t &resources, std::string &why)>;

// The one decision for a cached archive: reuse the file there, compose it again, or leave the game its stock archive.
// `may_reuse` is false for an archive that is written at every build.
inline Obtained obtain(const std::filesystem::path &dir, const std::string &file, const Records &records, bool may_reuse,
                       const Compose &compose)
{
    Obtained out;
    if (!logo_cache::plain_name(file)) {
        out.why = file + " is not a plain file name";
        return out;
    }
    auto check = [&out](auto &&fn) {
        auto start = std::chrono::steady_clock::now();
        auto found = fn();
        out.check_ms += std::chrono::duration<double, std::milli>(std::chrono::steady_clock::now() - start).count();
        return found;
    };
    if (may_reuse && check([&] { return reusable(dir, file, records, out.damaged, &out.written); })) {
        out.use = Use::reused;
        return out;
    }
    std::filesystem::path path = dir / file;
    uint64_t resources = 0;
    if (!compose(path, resources, out.why))
        return out;
    std::string bad = check([&] { return fault(path, nullptr, &out.written); });
    if (bad.empty() && resources && out.written.count != resources)
        bad = "it holds " + std::to_string(out.written.count) + " resources and " + std::to_string(resources) + " were written";
    if (bad.empty()) {
        out.use = Use::composed;
        return out;
    }
    std::error_code ec;
    std::filesystem::remove(path, ec);
    out.why = "what was written is damaged: " + bad;
    return out;
}

}
