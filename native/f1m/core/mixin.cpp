// The `mixin` table: addon handlers around the game's native functions. A target gets one inline hook, which stays in for
// the rest of the process, and a chain of handlers behind it. Every link of a chain is a jump through a slot, so a chain
// changes by writing slots: no code is made or freed while the game runs.
#include "mixin.hpp"

#include <algorithm>
#include <cstdint>
#include <cstring>
#include <deque>
#include <map>
#include <mutex>
#include <optional>
#include <string>
#include <string_view>
#include <vector>

#include "core.hpp"
#include "live.hpp"
#include "log.hpp"
#include "plugins.hpp"
#include "sites.hpp"

#include "pattern_scan.h"

// One jump a slot, eight bytes apart: stub n is `jmp *slot[n]`. It moves no register and no stack, so it takes any
// signature.
#define F1M_MIXIN_STUBS 1024
#define F1M_TEXT_(x) #x
#define F1M_TEXT(x) F1M_TEXT_(x)

extern "C" {
__attribute__((used)) void *f1m_mixin_slots[F1M_MIXIN_STUBS] = {};
extern const unsigned char f1m_mixin_stubs[];
}

__asm__(".text\n"
        ".p2align 4\n"
        ".globl f1m_mixin_stubs\n"
        "f1m_mixin_stubs:\n"
        ".set f1m_mixin_n, 0\n"
        ".rept " F1M_TEXT(F1M_MIXIN_STUBS) "\n"
                                           "jmpq *f1m_mixin_slots+8*f1m_mixin_n(%rip)\n"
                                           ".byte 0xcc, 0xcc\n"
                                           ".set f1m_mixin_n, f1m_mixin_n+1\n"
                                           ".endr\n");

namespace f1m {

namespace {

// The plugin an entry was called from. Only an entry itself may ask: its return address is in the plugin's image.
#define CALLER f1m::plugins().at(reinterpret_cast<uintptr_t>(__builtin_return_address(0)))

// The most a hook moves at its target: a jmp through an address, and the rest of the instruction it ends in.
constexpr size_t PATCH = 32, THUNK_PATCH = 5;
constexpr int MAX_PATTERN = 512, MIN_FIXED = 6;

struct Handler {
    uint32_t token = 0;
    const Plugin *plugin = nullptr;
    void *fn = nullptr;
    int32_t priority = 0;
    // Its *orig.
    size_t stub = 0;
    bool in = false;
};

struct Target {
    std::string name;
    uintptr_t at = 0;
    size_t span = PATCH;
    // The code the hook wrote over, so a pattern of another addon still finds the function.
    uint8_t was[PATCH] = {};
    size_t head = 0;
    // What runs the game's own.
    void *original = nullptr;
    // In the order they run. One that is out keeps its place: a thread may still be in it, and goes on from there.
    std::vector<Handler> chain;
};

struct Found {
    uintptr_t at = 0;
    bool thunk = false;
    std::string name;
};

std::mutex g_m;
std::deque<Target> g_targets;
std::map<std::string, uintptr_t> g_patterns;
size_t g_stubs = 0;
uint32_t g_next_token = 1;

void *stub(size_t n) { return const_cast<unsigned char *>(f1m_mixin_stubs) + n * 8; }
void point(size_t n, void *to) { __atomic_store_n(&f1m_mixin_slots[n], to, __ATOMIC_SEQ_CST); }

// Points every link at the next handler that is in, from the game's own function back to the head.
void relink(const Target &t)
{
    void *next = t.original;
    for (size_t i = t.chain.size(); i-- > 0;) {
        const Handler &h = t.chain[i];
        point(h.stub, next);
        if (h.in)
            next = h.fn;
    }
    point(t.head, next);
}

Status enter(const Plugin *from, const char *method = "state")
{
    if (!from)
        return Status::refused("the call does not come from a plugin the core loaded");
    if (Status s = core().admit(SWOFTY_F1M_CAP_GAME, method, from->addon, 0, true); !s.ok())
        return s;
    return live().platform() ? Status::good() : Status::unavailable("no game");
}

// Where a pattern matches the game's code, once in all of it. Under g_m.
Status find_pattern(Platform &p, const std::string &text, uintptr_t *out)
{
    if (auto it = g_patterns.find(text); it != g_patterns.end()) {
        *out = it->second;
        return Status::good();
    }
    int pat[MAX_PATTERN], a1 = 0, a2 = 0;
    const int n = parse_pattern(text.c_str(), pat, MAX_PATTERN);
    if (n <= 0 || !pick_anchors(pat, n, &a1, &a2))
        return Status::refused("the pattern does not parse");
    if (std::count_if(pat, pat + n, [](int b) { return b >= 0; }) < MIN_FIXED)
        return Status::refused("the pattern has fewer than " + std::to_string(MIN_FIXED) + " fixed bytes");
    const auto code = p.code();
    if (code.empty())
        return Status::unavailable("the game's code does not read");
    int hits = 0;
    uintptr_t first = 0;
    const bool read = p.run_guarded([&] {
        for (const auto &[at, size] : code) {
            uintptr_t f = 0;
            const auto *lo = reinterpret_cast<const uint8_t *>(at);
            const int here = scan_range(lo, lo + size, pat, n, a1, a2, &f);
            if (here && !hits)
                first = f;
            hits += here;
        }
    });
    if (!read)
        return Status::failed("the game's code does not read");
    // The functions hooked here no longer start with their own bytes.
    for (const auto &t : g_targets) {
        std::vector<uint8_t> bytes(std::max(static_cast<size_t>(n), sizeof t.was));
        if (!p.read(t.at, bytes.data(), bytes.size()) || pattern_hit(bytes.data(), pat, n))
            continue;
        std::memcpy(bytes.data(), t.was, sizeof t.was);
        if (pattern_hit(bytes.data(), pat, n) && hits++ == 0)
            first = t.at;
    }
    if (hits != 1)
        return Status::unavailable(hits ? "the pattern matches " + std::to_string(hits) + " places in the game's code"
                                        : std::string("the pattern matches nothing in the game's code"));
    g_patterns.emplace(text, first);
    *out = first;
    return Status::good();
}

// `hook`: the target has to be a function's start.
Status find(const char *target, bool hook, Found *out)
{
    const std::string_view name = target ? target : "";
    if (name.starts_with("sig:")) {
        out->name = name;
        return find_pattern(*live().platform(), std::string(name.substr(4)), &out->at);
    }
    const auto *rows = SWOFTY_F1M_SITE_ROWS;
    const auto *end = rows + site_row_count();
    const auto *def = std::find_if(rows, end, [&](const auto &r) { return name == r.id; });
    if (def == end)
        return Status::refused("\"" + std::string(name) + "\" is no row of the core's, and no sig: pattern");
    if (hook && std::strcmp(def->kind, "func_start") != 0)
        return Status::refused(std::string(name) + " is not the start of a function");
    const auto row = live().found(name);
    if (!row || !row->why.empty() || !row->address)
        return Status::unavailable(std::string(name));
    *out = {row->address, row->thunk, std::string(name)};
    return Status::good();
}

bool overlap(uintptr_t a, size_t a_size, uintptr_t b, size_t b_size) { return a < b + b_size && b < a + a_size; }

// Why the function can't be hooked here; "" when it can.
std::string taken(const Found &f)
{
    const auto event = live().found("ue.process_event");
    if (event && event->address && event->address == f.at)
        return f.name + " is what ue.hook goes through: use that";
    for (const auto &[at, row] : live().own_sites())
        if (overlap(f.at, f.thunk ? THUNK_PATCH : PATCH, at, THUNK_PATCH))
            return "the core itself hooks " + (row == f.name ? row : f.name + " (" + row + ")");
    for (const auto &t : g_targets)
        if (t.at != f.at && overlap(f.at, f.thunk ? THUNK_PATCH : PATCH, t.at, t.span))
            return f.name + " is too close to " + t.name + ", which is hooked";
    return {};
}

SwoftyF1mStatus mixin_resolve(const char *target, uintptr_t *out)
{
    const Plugin *from = CALLER;
    if (out)
        *out = 0;
    if (Status s = enter(from); !s.ok())
        return to_c(s);
    if (!out)
        return to_c(Status::refused("resolve needs a place for the address"));
    Found f;
    std::lock_guard<std::mutex> lock(g_m);
    Status s = find(target, false, &f);
    if (s.ok())
        *out = f.at;
    return to_c(s);
}

Status wrap(const Plugin &from, const char *target, void *handler, int32_t priority, void **orig, uint32_t *token)
{
    if (plugins().at(reinterpret_cast<uintptr_t>(handler)) != &from)
        return Status::refused("the handler is not a function of the plugin's own");
    Found f;
    std::lock_guard<std::mutex> lock(g_m);
    if (Status s = find(target, true, &f); !s.ok())
        return s;
    if (std::string why = taken(f); !why.empty())
        return Status::refused(why);
    auto t = std::find_if(g_targets.begin(), g_targets.end(), [&](const Target &x) { return x.at == f.at; });
    const bool first = t == g_targets.end();

    Handler h{0, &from, handler, priority, 0, true};
    if (!first) {
        // One of the plugin's own that is out goes back in with the link it had.
        const auto old = std::find_if(t->chain.begin(), t->chain.end(),
                                      [&](const Handler &x) { return x.plugin == &from && x.fn == handler; });
        if (old != t->chain.end() && old->in)
            return Status::refused("the handler is on " + f.name + " already");
        if (old != t->chain.end()) {
            h.stub = old->stub;
            t->chain.erase(old);
        }
    }
    const size_t needs = first ? 2 : h.stub ? 0 : 1;
    if (g_stubs + needs > F1M_MIXIN_STUBS)
        return Status::refused("no room for another hook");
    if (first) {
        Target fresh;
        fresh.name = f.name;
        fresh.at = f.at;
        fresh.span = f.thunk ? THUNK_PATCH : PATCH;
        Platform &p = *live().platform();
        if (!p.read(f.at, fresh.was, sizeof fresh.was))
            return Status::failed(f.name + " does not read");
        fresh.head = g_stubs;
        h.stub = g_stubs + 1;
        // The whole chain is there before the game can reach it: attach fills in its last link, the game's own.
        point(fresh.head, handler);
        *orig = stub(h.stub);
        if (std::string why = p.attach(f.at, stub(fresh.head), &f1m_mixin_slots[h.stub], f.thunk); !why.empty()) {
            *orig = nullptr;
            return Status::unavailable("hook " + f.name + ": " + why);
        }
        g_stubs += 2;
        fresh.original = __atomic_load_n(&f1m_mixin_slots[h.stub], __ATOMIC_SEQ_CST);
        h.token = g_next_token++;
        fresh.chain.push_back(h);
        g_targets.push_back(std::move(fresh));
    } else {
        // Stub 0 is the first target's head, so 0 is no handler's.
        if (!h.stub)
            h.stub = g_stubs++;
        h.token = g_next_token++;
        *orig = stub(h.stub);
        // Plugins load in the order of their files.
        const auto after = std::find_if(t->chain.begin(), t->chain.end(), [&](const Handler &o) {
            return o.priority != priority ? o.priority < priority : o.plugin->file > from.file;
        });
        t->chain.insert(after, h);
        relink(*t);
    }
    *token = h.token;
    log().line("plugin %s: wraps %s", from.file.c_str(), f.name.c_str());
    return Status::good();
}

SwoftyF1mStatus mixin_wrap(const char *target, void *handler, int32_t priority, void **orig, uint32_t *token)
{
    const Plugin *from = CALLER;
    if (token)
        *token = 0;
    if (Status s = enter(from, "mixin.wrap"); !s.ok())
        return to_c(s);
    if (!handler || !orig || !token)
        return to_c(Status::refused("wrap needs a handler and places for the original and the token"));
    return to_c(wrap(*from, target, handler, priority, orig, token));
}

SwoftyF1mStatus mixin_unwrap(uint32_t token)
{
    const Plugin *from = CALLER;
    if (!from)
        return to_c(Status::refused("the call does not come from a plugin the core loaded"));
    std::lock_guard<std::mutex> lock(g_m);
    for (auto &t : g_targets)
        for (auto &h : t.chain)
            if (h.in && h.token == token && h.plugin->addon == from->addon) {
                h.in = false;
                relink(t);
                return to_c(Status::good());
            }
    return to_c(Status::refused("the addon has no hook with that token"));
}

const SwoftyF1mMixin MIXIN = {sizeof(SwoftyF1mMixin), SWOFTY_F1M_MIXIN_VERSION, mixin_resolve, mixin_wrap, mixin_unwrap};

} // namespace

const SwoftyF1mMixin *mixin_table() { return &MIXIN; }

bool mixin_drop(const Plugin *plugin)
{
    std::lock_guard<std::mutex> lock(g_m);
    bool had = false;
    size_t out = 0;
    for (auto &t : g_targets) {
        for (auto &h : t.chain)
            if (h.plugin == plugin) {
                had = true;
                out += h.in;
                h.in = false;
            }
        relink(t);
    }
    if (out)
        log().line("plugin %s: took out its %zu hooks on native functions", plugin->file.c_str(), out);
    return had;
}

} // namespace f1m
