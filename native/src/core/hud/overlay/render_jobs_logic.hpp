#pragma once
#include <cmath>
#include <cstddef>
#include <cstdint>
#include <cstdlib>
#include <map>
#include <string>
#include <string_view>
#include <tuple>
#include <utility>
#include <vector>

#include <swofty_api.h>

#include "core/frontend/view_state.hpp"
#include "core/hud/overlay/seq_view.hpp"
#include "core/runtime/json.hpp"
#include "core/runtime/sha256.hpp"

// Videos the launcher renders for addons (render_jobs.cpp; the contract is docs/reference/std/render.md). The core
// writes a job file per request under <data>/render/jobs/<addon>/, reads the launcher's state file beside it, and while
// a job of this game waits writes the 64-byte gate record the launcher reads to know when the player is not driving.
// No game calls, so the unit test runs on the host.

namespace hud::render_jobs {

constexpr size_t JOB_FILE_MAX = size_t(64) << 10;
constexpr size_t STATE_FILE_MAX = size_t(8) << 10;
constexpr size_t PAGE_MAX = 240;
constexpr size_t ADDON_MAX = 128;
constexpr size_t INPUT_DEPTH_MAX = 64;
constexpr size_t STATE_DEPTH_MAX = 4;
constexpr size_t JOB_CHARS = 32;

// A folder or file name of letters, digits, '.', '_' and '-'.
inline bool name_char(char c)
{
    return (c >= 'a' && c <= 'z') || (c >= 'A' && c <= 'Z') || (c >= '0' && c <= '9') || c == '.' || c == '_' || c == '-';
}

// The manifest's rule for an addon id (addon-api valid_id): at least two '.'-separated parts, each of lowercase letters,
// digits, '-' and '_'. At most ADDON_MAX bytes, the launcher's limit.
inline bool addon_ok(std::string_view id)
{
    if (id.size() > ADDON_MAX)
        return false;
    size_t parts = 0, part = 0;
    for (char c : id) {
        if (c == '.') {
            if (!part)
                return false;
            parts++;
            part = 0;
        } else if ((c >= 'a' && c <= 'z') || (c >= '0' && c <= '9') || c == '-' || c == '_') {
            part++;
        } else {
            return false;
        }
    }
    return part && parts >= 1;
}

inline bool page_ok(std::string_view page, std::string &why)
{
    if (page.empty())
        return why = "the page is empty", false;
    if (page.size() > PAGE_MAX)
        return why = "the page path is longer than " + std::to_string(PAGE_MAX) + " bytes", false;
    if (page.front() == '/')
        return why = "the page is an absolute path; give it relative to the addon's folder", false;
    for (char c : page)
        if (c != '/' && !name_char(c))
            return why = "the page path holds '" + std::string(1, c) +
                         "'; use letters, digits, '.', '_', '-' and '/' between folders",
                   false;
    size_t at = 0;
    for (;;) {
        size_t end = page.find('/', at);
        std::string_view part = page.substr(at, end == std::string_view::npos ? std::string_view::npos : end - at);
        if (part.empty() || part == "." || part == "..")
            return why = "the page path has an empty, '.' or '..' folder", false;
        if (end == std::string_view::npos)
            return true;
        at = end + 1;
    }
}

inline bool job_ok(std::string_view job)
{
    if (job.size() != JOB_CHARS)
        return false;
    for (char c : job)
        if (!((c >= 'a' && c <= 'z') || (c >= '0' && c <= '9')))
            return false;
    return true;
}

// The first 32 hex digits of sha256(addon "\n" page "\n" input), the input as the addon gave it.
inline std::string job_id(std::string_view addon, std::string_view page, std::string_view input)
{
    ::runtime::Sha256 h;
    h.update(addon.data(), addon.size());
    h.update("\n", 1);
    h.update(page.data(), page.size());
    h.update("\n", 1);
    h.update(input.data(), input.size());
    return h.finish().substr(0, JOB_CHARS);
}

namespace detail {

inline void ws(std::string_view t, size_t &i)
{
    while (i < t.size() && (t[i] == ' ' || t[i] == '\t' || t[i] == '\n' || t[i] == '\r'))
        i++;
}

inline bool digit(std::string_view t, size_t i) { return i < t.size() && t[i] >= '0' && t[i] <= '9'; }

inline int hex(char c)
{
    return c >= '0' && c <= '9' ? c - '0' : c >= 'a' && c <= 'f' ? c - 'a' + 10 : c >= 'A' && c <= 'F' ? c - 'A' + 10 : -1;
}

// The UTF-16 code unit the four hex digits at i spell; -1 when they are not four hex digits.
inline int32_t unit(std::string_view t, size_t i)
{
    int32_t u = 0;
    for (int k = 0; k < 4; k++, i++) {
        int d = i < t.size() ? hex(t[i]) : -1;
        if (d < 0)
            return -1;
        u = u << 4 | d;
    }
    return u;
}

inline bool string(std::string_view t, size_t &i)
{
    if (i >= t.size() || t[i] != '"')
        return false;
    i++;
    while (i < t.size()) {
        unsigned char c = static_cast<unsigned char>(t[i++]);
        if (c == '"')
            return true;
        if (c < 0x20)
            return false;
        if (c != '\\')
            continue;
        if (i >= t.size())
            return false;
        char e = t[i++];
        if (e == 'u') {
            // A surrogate must come as a high one then a low one, as serde_json takes them.
            int32_t u = unit(t, i);
            if (u < 0 || (u >= 0xdc00 && u < 0xe000))
                return false;
            i += 4;
            if (u >= 0xd800 && u < 0xdc00) {
                int32_t low = i + 1 < t.size() && t[i] == '\\' && t[i + 1] == 'u' ? unit(t, i + 2) : -1;
                if (low < 0xdc00 || low >= 0xe000)
                    return false;
                i += 6;
            }
        } else if (e != '"' && e != '\\' && e != '/' && e != 'b' && e != 'f' && e != 'n' && e != 'r' && e != 't') {
            return false;
        }
    }
    return false;
}

// A number literal whose value fits a double: serde_json refuses one that does not (1e400), and takes one too small
// for it as 0.
inline bool number(std::string_view t, size_t &i)
{
    size_t from = i;
    if (i < t.size() && t[i] == '-')
        i++;
    if (!digit(t, i))
        return false;
    if (t[i] == '0')
        i++;
    else
        while (digit(t, i))
            i++;
    if (i < t.size() && t[i] == '.') {
        i++;
        if (!digit(t, i))
            return false;
        while (digit(t, i))
            i++;
    }
    if (i < t.size() && (t[i] == 'e' || t[i] == 'E')) {
        i++;
        if (i < t.size() && (t[i] == '+' || t[i] == '-'))
            i++;
        if (!digit(t, i))
            return false;
        while (digit(t, i))
            i++;
    }
    std::string literal(t.substr(from, i - from));
    return std::isfinite(std::strtod(literal.c_str(), nullptr));
}

inline bool key(std::string_view t, size_t &i)
{
    ws(t, i);
    if (!string(t, i))
        return false;
    ws(t, i);
    if (i >= t.size() || t[i] != ':')
        return false;
    i++;
    return true;
}

inline bool utf8(std::string_view t)
{
    for (size_t i = 0; i < t.size();) {
        unsigned char c = static_cast<unsigned char>(t[i]);
        size_t n = c < 0x80 ? 0 : (c & 0xe0) == 0xc0 ? 1 : (c & 0xf0) == 0xe0 ? 2 : (c & 0xf8) == 0xf0 ? 3 : 4;
        if (n == 4 || i + n >= t.size())
            return false;
        uint32_t cp = n == 0 ? c : n == 1 ? (c & 0x1f) : n == 2 ? (c & 0x0f) : (c & 0x07);
        for (size_t k = 1; k <= n; k++) {
            unsigned char d = static_cast<unsigned char>(t[i + k]);
            if ((d & 0xc0) != 0x80)
                return false;
            cp = cp << 6 | (d & 0x3f);
        }
        if ((n == 1 && cp < 0x80) || (n == 2 && cp < 0x800) || (n == 3 && cp < 0x10000) || cp > 0x10ffff ||
            (cp >= 0xd800 && cp < 0xe000))
            return false;
        i += n + 1;
    }
    return true;
}

}

// Strict JSON (RFC 8259) in UTF-8, nested at most max_depth deep, read without recursion: what the launcher's parser
// takes, and safe to hand the core's recursive parser after.
inline bool json_ok(std::string_view t, size_t max_depth)
{
    if (!detail::utf8(t))
        return false;
    std::string open;
    size_t i = 0;
    for (;;) {
        detail::ws(t, i);
        if (i >= t.size())
            return false;
        char c = t[i];
        bool done = true;
        if (c == '{' || c == '[') {
            if (open.size() >= max_depth)
                return false;
            open += c;
            i++;
            detail::ws(t, i);
            if (i < t.size() && t[i] == (c == '{' ? '}' : ']')) {
                open.pop_back();
                i++;
            } else {
                if (c == '{' && !detail::key(t, i))
                    return false;
                done = false;
            }
        } else if (c == '"') {
            if (!detail::string(t, i))
                return false;
        } else if (t.substr(i, 4) == "true" || t.substr(i, 4) == "null") {
            i += 4;
        } else if (t.substr(i, 5) == "false") {
            i += 5;
        } else if (!detail::number(t, i)) {
            return false;
        }
        if (!done)
            continue;
        for (;;) {
            detail::ws(t, i);
            if (open.empty())
                return i == t.size();
            if (i >= t.size())
                return false;
            if (t[i] == ',') {
                i++;
                if (open.back() == '{' && !detail::key(t, i))
                    return false;
                break;
            }
            if (t[i] != (open.back() == '{' ? '}' : ']'))
                return false;
            open.pop_back();
            i++;
        }
    }
}

inline constexpr std::string_view JOB_FILE_PARTS[] = {"{\"version\": 1, \"addon\": \"", "\", \"job\": \"", "\", \"page\": \"",
                                                      "\", \"input\": ", "}\n"};

// The job file's size before it is built, so an input too big is refused before anything is done with it.
inline size_t job_file_size(std::string_view addon, std::string_view page, std::string_view input)
{
    size_t n = addon.size() + JOB_CHARS + page.size() + input.size();
    for (std::string_view p : JOB_FILE_PARTS)
        n += p.size();
    return n;
}

// The job file: {"version": 1, "addon": ..., "job": ..., "page": ..., "input": <input as given>}. addon and page pass
// addon_ok and page_ok, so they need no escapes.
inline std::string job_file(std::string_view addon, std::string_view job, std::string_view page, std::string_view input)
{
    std::string out;
    out.reserve(job_file_size(addon, page, input));
    out += JOB_FILE_PARTS[0];
    out += addon;
    out += JOB_FILE_PARTS[1];
    out += job;
    out += JOB_FILE_PARTS[2];
    out += page;
    out += JOB_FILE_PARTS[3];
    out += input;
    out += JOB_FILE_PARTS[4];
    return out;
}

inline const char *state_name(uint32_t s)
{
    return s == SWOFTY_RENDER_QUEUED        ? "queued"
           : s == SWOFTY_RENDER_RENDERING   ? "rendering"
           : s == SWOFTY_RENDER_DONE        ? "done"
           : s == SWOFTY_RENDER_FAILED      ? "failed"
           : s == SWOFTY_RENDER_UNAVAILABLE ? "unavailable"
                                            : "?";
}

// done, failed and unavailable: the launcher does nothing more for the job.
inline bool settled(uint32_t s) { return s == SWOFTY_RENDER_DONE || s == SWOFTY_RENDER_FAILED || s == SWOFTY_RENDER_UNAVAILABLE; }

struct JobState {
    uint32_t state = SWOFTY_RENDER_QUEUED;
    uint32_t frame = 0, frames = 0;
    std::string error;
    // The launcher's own path for the pack, only logged: under Proton it may be a Linux path the game can not open.
    std::string launcher_pack;
};

namespace detail {

inline bool count(const json::Value &v, uint32_t &out)
{
    if (v.type == json::Value::Null)
        return out = 0, true;
    if (v.type != json::Value::Num || !(v.n >= 0) || v.n > 4294967295.0 || std::floor(v.n) != v.n)
        return false;
    out = uint32_t(v.n);
    return true;
}

}

// The launcher's state file. False for a file that is not a whole, valid state (the caller then reports queued). The
// file's "pack" goes to launcher_pack for the log only: the core builds the pack's path from its own data folder.
inline bool parse_state(std::string_view text, JobState &out)
{
    if (text.empty() || text.size() > STATE_FILE_MAX || !json_ok(text, STATE_DEPTH_MAX))
        return false;
    json::Value doc;
    if (!json::parse(std::string(text), doc) || doc.type != json::Value::Obj)
        return false;
    const json::Value &s = doc["state"];
    if (s.type != json::Value::Str)
        return false;
    JobState j;
    j.state = 0;
    for (uint32_t k = SWOFTY_RENDER_QUEUED; k <= SWOFTY_RENDER_UNAVAILABLE; k++)
        if (s.s == state_name(k))
            j.state = k;
    if (!j.state || !detail::count(doc["frame"], j.frame) || !detail::count(doc["frames"], j.frames))
        return false;
    const json::Value &e = doc["error"];
    if (e.type != json::Value::Null && e.type != json::Value::Str)
        return false;
    j.error = e.str();
    const json::Value &p = doc["pack"];
    if (p.type != json::Value::Null && p.type != json::Value::Str)
        return false;
    j.launcher_pack = p.str();
    out = std::move(j);
    return true;
}

// What one read of a job's files found. Times are the files' last writes, all in one clock.
struct Found {
    bool job = false;
    uint64_t job_time = 0;
    // A whole, valid state file.
    bool state = false;
    uint64_t state_time = 0;
    JobState s;
    // A done job's pack is in the cache, and its path fits SwoftyRenderState::pack.
    bool pack = false, pack_fits = true;
};

// The state an addon sees. No state file is queued, unless the pack is there: a job cancelled once done and asked for
// again before the launcher saw it gone gets no new state file. A failed or unavailable state older than the job file
// answered an earlier request, so the job is queued until the launcher answers this one. A done job needs its pack.
inline JobState seen(const Found &f, size_t pack_max)
{
    JobState s = f.state ? f.s : JobState{};
    if (!f.state && f.pack)
        s.state = SWOFTY_RENDER_DONE;
    if ((s.state == SWOFTY_RENDER_FAILED || s.state == SWOFTY_RENDER_UNAVAILABLE) && f.state_time < f.job_time)
        s = JobState{};
    if (s.state == SWOFTY_RENDER_DONE && !f.pack) {
        s.state = SWOFTY_RENDER_FAILED;
        s.error = "the finished pack is missing from the launcher's cache";
    } else if (s.state == SWOFTY_RENDER_DONE && !f.pack_fits) {
        s.state = SWOFTY_RENDER_FAILED;
        s.error = "the pack's path is longer than " + std::to_string(pack_max) + " bytes";
    }
    return s;
}

// A request writes its job file at most this often, so the launcher's cache sees the job asked for again.
constexpr uint64_t REWRITE_MS = 10 * 60 * 1000;
// The worker checks a done job's pack at most this often.
constexpr uint64_t PACK_CHECK_MS = 5000;
// With no state file this long after a request, no launcher is answering: the gate slows to GATE_SLOW_MS.
constexpr uint64_t UNANSWERED_MS = 30 * 1000;
// Jobs one addon may have waiting at once.
constexpr size_t WAITING_MAX = 8;

// One job the game asked for or about this launch, as the core last read it.
struct Tracked {
    std::string addon, job;
    JobState s;
    // The pack's path in the game's own form, when done.
    std::string pack;
    // When this launch last wrote the job file; 0 when it has not.
    uint64_t written_ms = 0;
    // When the job came into the book or its job file was last written, for UNANSWERED_MS.
    uint64_t since_ms = 0;
    // When a done job's pack was last seen.
    uint64_t pack_ms = 0;
    // A read found a state file since the job file was last written. One read that fails does not undo it.
    bool answered = false;
};

// The jobs of this launch. The worker reads the files of those that have not settled; state() answers from here, so
// the addon's thread does no file I/O for a job already here. A settled job changes only when a request writes its job
// file again or it is cancelled.
class Book {
public:
    Tracked *find(const std::string &addon, const std::string &job)
    {
        auto it = jobs_.find(key(addon, job));
        return it == jobs_.end() ? nullptr : &it->second;
    }

    // The job, added as queued when new; second is true when it was.
    std::pair<Tracked *, bool> track(const std::string &addon, const std::string &job, uint64_t now_ms)
    {
        auto [it, fresh] = jobs_.try_emplace(key(addon, job));
        if (fresh) {
            it->second.addon = addon;
            it->second.job = job;
            it->second.since_ms = now_ms;
        }
        return {&it->second, fresh};
    }

    bool erase(const std::string &addon, const std::string &job) { return jobs_.erase(key(addon, job)) != 0; }

    // A request is due to write the job file: this launch has not, or did REWRITE_MS ago. A failed or unavailable job
    // is not written again in the launch, so it is not tried again behind the addon's back: cancel and request it.
    static bool rewrite_due(const Tracked *t, uint64_t now_ms)
    {
        if (!t || !t->written_ms)
            return true;
        if (t->s.state == SWOFTY_RENDER_FAILED || t->s.state == SWOFTY_RENDER_UNAVAILABLE)
            return false;
        return now_ms - t->written_ms >= REWRITE_MS;
    }

    // A request that writes the job file for t (nullptr: a new job) would make one more of addon's jobs wait while
    // WAITING_MAX already do.
    bool over_cap(const std::string &addon, const Tracked *t) const
    {
        bool adds = !t || t->s.state == SWOFTY_RENDER_FAILED || t->s.state == SWOFTY_RENDER_UNAVAILABLE;
        return adds && waiting(addon) >= WAITING_MAX;
    }

    // A request wrote the job file: the launcher has this request still to answer.
    static void written(Tracked &t, uint64_t now_ms)
    {
        t.written_ms = now_ms;
        t.since_ms = now_ms;
        t.answered = false;
    }

    // Takes a read: the state seen, the pack's path and whether a state file was there. True when the state changed,
    // which the caller logs.
    static bool update(Tracked &t, const JobState &s, const std::string &pack, bool answered, uint64_t now_ms)
    {
        bool changed = t.s.state != s.state;
        t.s = s;
        t.answered = t.answered || answered;
        t.pack = s.state == SWOFTY_RENDER_DONE ? pack : std::string();
        if (s.state == SWOFTY_RENDER_DONE)
            t.pack_ms = now_ms;
        return changed;
    }

    // A done job is due to have its pack checked.
    static bool pack_due(const Tracked &t, uint64_t now_ms)
    {
        return t.s.state == SWOFTY_RENDER_DONE && now_ms - t.pack_ms >= PACK_CHECK_MS;
    }

    // The worker's check of a done job's pack: false when it is gone, and the job is then failed.
    static bool pack_seen(Tracked &t, bool there, uint64_t now_ms)
    {
        t.pack_ms = now_ms;
        if (there || t.s.state != SWOFTY_RENDER_DONE)
            return true;
        t.s.state = SWOFTY_RENDER_FAILED;
        t.s.error = "the finished pack is gone";
        t.pack.clear();
        return false;
    }

    // The done jobs due a pack check, as (addon, job, pack).
    std::vector<std::tuple<std::string, std::string, std::string>> packs_due(uint64_t now_ms) const
    {
        std::vector<std::tuple<std::string, std::string, std::string>> out;
        for (const auto &[k, t] : jobs_)
            if (pack_due(t, now_ms))
                out.emplace_back(t.addon, t.job, t.pack);
        return out;
    }

    // The jobs the worker reads: addon, job and written_ms as they were, so a read that a request's new job file
    // overtook is dropped.
    std::vector<std::tuple<std::string, std::string, uint64_t>> open() const
    {
        std::vector<std::tuple<std::string, std::string, uint64_t>> out;
        for (const auto &[k, t] : jobs_)
            if (!settled(t.s.state))
                out.emplace_back(t.addon, t.job, t.written_ms);
        return out;
    }

    // Jobs not settled: the gate record goes out while this is above 0.
    size_t waiting() const
    {
        size_t n = 0;
        for (const auto &[k, t] : jobs_)
            n += !settled(t.s.state);
        return n;
    }

    size_t waiting(const std::string &addon) const
    {
        size_t n = 0;
        for (const auto &[k, t] : jobs_)
            n += t.addon == addon && !settled(t.s.state);
        return n;
    }

    // Every waiting job has had no state file for UNANSWERED_MS since it was asked for: no launcher reads them.
    bool unanswered(uint64_t now_ms) const
    {
        bool any = false;
        for (const auto &[k, t] : jobs_) {
            if (settled(t.s.state))
                continue;
            if (t.answered || now_ms < t.since_ms || now_ms - t.since_ms < UNANSWERED_MS)
                return false;
            any = true;
        }
        return any;
    }

private:
    static std::string key(const std::string &addon, const std::string &job) { return addon + "/" + job; }
    std::map<std::string, Tracked> jobs_;
};

// The gate record, <data>/render/gate: 64 bytes, little-endian.
constexpr uint8_t GATE_MAGIC[8] = {0x53, 0x57, 0x47, 0x41, 0x54, 0x45, 0x00, 0x01};
constexpr size_t GATE_BYTES = 64;
enum GateFlag : uint32_t {
    GATE_VIEW_KNOWN = 1,
    GATE_COVERABLE = 2,
    GATE_PAUSED = 4,
    GATE_ONLINE = 8,
};

struct GateRecord {
    uint8_t magic[8];
    uint32_t pid, seq;
    uint64_t unix_ms;
    uint32_t flags, held_ms;
    uint64_t gpu_budget, gpu_usage;
    uint32_t vendor, device;
    uint64_t reserved;
};
static_assert(sizeof(GateRecord) == GATE_BYTES && alignof(GateRecord) == 8);
static_assert(offsetof(GateRecord, pid) == 8 && offsetof(GateRecord, seq) == 12 && offsetof(GateRecord, unix_ms) == 16);
static_assert(offsetof(GateRecord, flags) == 24 && offsetof(GateRecord, held_ms) == 28);
static_assert(offsetof(GateRecord, gpu_budget) == 32 && offsetof(GateRecord, gpu_usage) == 40);
static_assert(offsetof(GateRecord, vendor) == 48 && offsetof(GateRecord, device) == 52 && offsetof(GateRecord, reserved) == 56);

inline void encode_gate(const GateRecord &r, uint8_t out[GATE_BYTES])
{
    auto put = [&](size_t at, uint64_t v, size_t n) {
        for (size_t k = 0; k < n; k++)
            out[at + k] = uint8_t(v >> (8 * k));
    };
    for (size_t k = 0; k < 8; k++)
        out[k] = GATE_MAGIC[k];
    put(offsetof(GateRecord, pid), r.pid, 4);
    put(offsetof(GateRecord, seq), r.seq, 4);
    put(offsetof(GateRecord, unix_ms), r.unix_ms, 8);
    put(offsetof(GateRecord, flags), r.flags, 4);
    put(offsetof(GateRecord, held_ms), r.held_ms, 4);
    put(offsetof(GateRecord, gpu_budget), r.gpu_budget, 8);
    put(offsetof(GateRecord, gpu_usage), r.gpu_usage, 8);
    put(offsetof(GateRecord, vendor), r.vendor, 4);
    put(offsetof(GateRecord, device), r.device, 4);
    put(offsetof(GateRecord, reserved), 0, 8);
}

// The gate's flags from the view the overlay reads (live_hud.hpp from_view): known is flow_seen, hidden_by the live HUD's
// SWOFTY_LIVE_HUD_* bits, view_flags frontend::view::current().flags.
inline uint32_t gate_flags(bool known, uint8_t hidden_by, uint32_t view_flags, bool online)
{
    uint32_t f = 0;
    if (known)
        f |= GATE_VIEW_KNOWN;
    if (hud::seq::coverable(known, hidden_by))
        f |= GATE_COVERABLE;
    if (known && (view_flags & frontend::view::PAUSED))
        f |= GATE_PAUSED;
    if (online)
        f |= GATE_ONLINE;
    return f;
}

// Samples further apart than this are a break in the hold: the view between them was not seen.
constexpr uint64_t HOLD_GAP_MS = 500;

// How long the view has been coverable without a break, in ms, saturating. A session's pause menu does not count: online
// the car keeps going under it.
class Hold {
public:
    uint32_t step(uint32_t flags, uint64_t now_ms)
    {
        bool gap = sampled_ && (now_ms < last_ || now_ms - last_ > HOLD_GAP_MS);
        sampled_ = true;
        last_ = now_ms;
        if (!(flags & GATE_COVERABLE)) {
            on_ = false;
            return 0;
        }
        if (!on_ || gap) {
            on_ = true;
            since_ = now_ms;
        }
        uint64_t held = now_ms - since_;
        return held > 0xffffffffull ? 0xffffffffu : uint32_t(held);
    }

private:
    bool on_ = false, sampled_ = false;
    uint64_t since_ = 0, last_ = 0;
};

// Write the record at least this often while a job waits, and at once when the flags change.
constexpr uint64_t GATE_EVERY_MS = 250;
// How often while no launcher answers (Book::unanswered).
constexpr uint64_t GATE_SLOW_MS = 5000;

// When the gate record is due: at once at the start and when the flags change, otherwise every_ms after the last try.
// After a write that failed, the next try waits every_ms whatever the flags do, so a write that keeps failing is tried
// four times a second at most (every GATE_SLOW_MS while slow).
class GateTimer {
public:
    bool due(uint32_t flags, uint64_t now_ms, uint64_t every_ms) const
    {
        if (!tried_)
            return true;
        bool waited = now_ms < at_ || now_ms - at_ >= every_ms;
        return ok_ ? waited || flags != flags_ : waited;
    }

    void wrote(bool ok, uint32_t flags, uint64_t now_ms)
    {
        tried_ = true;
        ok_ = ok;
        at_ = now_ms;
        if (ok)
            flags_ = flags;
    }

private:
    bool tried_ = false, ok_ = false;
    uint32_t flags_ = 0;
    uint64_t at_ = 0;
};

}
