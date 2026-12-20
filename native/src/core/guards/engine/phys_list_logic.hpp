#pragma once

#include <cstddef>
#include <cstdint>
#include <cstdio>
#include <string>
#include <vector>

namespace runtime::phys_list {

constexpr uintptr_t CONTACT_BODY_A = 0x8, CONTACT_BODY_B = 0x10;
constexpr uintptr_t ISLAND_HEAD = 0x10, ISLAND_NEXT = 0x308, BODY_STAMP = 0x444;
constexpr uintptr_t WORLD_NEXT = 0x310, WORLD_NODE = 0x458, NODE_BODY = 0x18;

constexpr size_t ISLAND_CAP = 4096;
constexpr size_t WORLD_CAP = 65536;
constexpr uint64_t LOG_GAP_MS = 120000;

enum class Case : uint8_t { same_body, island_cycle, world_cycle, count };

constexpr size_t CASES = size_t(Case::count);

inline const char *case_name(Case c)
{
    switch (c) {
    case Case::same_body:
        return "contact with one body on both ends";
    case Case::island_cycle:
        return "island body list that never ends";
    case Case::world_cycle:
        return "world body list that never ends";
    default:
        return "?";
    }
}

struct Walk {
    size_t length = 0;
    bool ended = false;
};

template <class Step> Walk walk(uintptr_t head, Step step, size_t cap)
{
    Walk w;
    uintptr_t n = head;
    while (n) {
        if (w.length >= cap)
            return w;
        w.length++;
        n = step(n);
    }
    w.ended = true;
    return w;
}

struct Cycle {
    bool found = false;
    uintptr_t start = 0;
    uintptr_t closing = 0;
    size_t tail = 0;
    size_t loop = 0;
};

template <class Step> Cycle find_cycle(uintptr_t head, Step step, size_t limit)
{
    Cycle c;
    if (!head)
        return c;
    uintptr_t slow = head, fast = head;
    size_t spent = 0;
    for (;;) {
        if (spent++ >= limit)
            return c;
        slow = step(slow);
        fast = step(fast);
        if (!fast)
            return c;
        fast = step(fast);
        if (!fast)
            return c;
        if (slow == fast)
            break;
    }
    uintptr_t a = head, b = slow;
    size_t mu = 0;
    while (a != b) {
        a = step(a);
        b = step(b);
        mu++;
    }
    size_t lam = 1;
    uintptr_t last = a;
    for (uintptr_t n = step(a); n != a; n = step(n)) {
        last = n;
        lam++;
    }
    c.found = true;
    c.start = a;
    c.closing = last;
    c.tail = mu;
    c.loop = lam;
    return c;
}

template <class Step, class Cut> Cycle repair(uintptr_t head, Step step, Cut cut, size_t cap)
{
    Walk w = walk(head, step, cap);
    if (w.ended)
        return Cycle{};
    Cycle c = find_cycle(head, step, cap * 16);
    if (c.found)
        cut(c.closing);
    return c;
}

inline bool same_body(uintptr_t a, uintptr_t b) { return a && a == b; }

class Limiter {
public:
    struct Verdict {
        bool log = false;
        uint64_t suppressed = 0;
        uint64_t total = 0;
    };

    Verdict hit(Case c, uint64_t now_ms)
    {
        State &s = state[size_t(c)];
        s.total++;
        Verdict v;
        v.total = s.total;
        if (!s.logged || now_ms - s.last_ms >= LOG_GAP_MS) {
            v.log = true;
            v.suppressed = s.pending;
            s.pending = 0;
            s.logged = true;
            s.last_ms = now_ms;
        } else {
            s.pending++;
        }
        return v;
    }

private:
    struct State {
        uint64_t last_ms = 0, pending = 0, total = 0;
        bool logged = false;
    };
    State state[CASES];
};

struct Context {
    uintptr_t a = 0, b = 0, entry = 0, island = 0, head = 0;
    uint32_t stamp = 0;
    Cycle cycle;
    size_t length = 0;
    uint64_t total = 0, suppressed = 0;
};

inline std::string describe(Case c, const Context &x, const std::string &addons)
{
    char out[512];
    switch (c) {
    case Case::same_body:
        snprintf(out, sizeof out,
                 "physics list guard: %s (contact 0x%llx, body 0x%llx, island stamp %u); merged as a one-body contact "
                 "(%llu since load, %llu not logged); add-ons loaded: %s",
                 case_name(c), (unsigned long long)x.entry, (unsigned long long)x.a, x.stamp, (unsigned long long)x.total,
                 (unsigned long long)x.suppressed, addons.c_str());
        break;
    default:
        snprintf(out, sizeof out,
                 "physics list guard: %s (head 0x%llx, cycle starts at 0x%llx after %zu node(s), %zu node(s) round, closed "
                 "by 0x%llx, cut; %llu since load, %llu not logged); add-ons loaded: %s",
                 case_name(c), (unsigned long long)x.head, (unsigned long long)x.cycle.start, x.cycle.tail, x.cycle.loop,
                 (unsigned long long)x.cycle.closing, (unsigned long long)x.total, (unsigned long long)x.suppressed,
                 addons.c_str());
        break;
    }
    return out;
}

inline std::string addon_names(const std::vector<std::string> &paths, size_t max_chars = 360)
{
    std::string out;
    for (const std::string &raw : paths) {
        std::string p = raw, lower;
        for (char &ch : p)
            if (ch == '\\')
                ch = '/';
        for (char ch : p)
            lower += char(ch >= 'A' && ch <= 'Z' ? ch + 32 : ch);
        if (lower.find("/addons/") == std::string::npos && lower.find("/swofty/") == std::string::npos)
            continue;
        size_t slash = p.rfind('/');
        std::string name = slash == std::string::npos ? p : p.substr(slash + 1);
        if (!out.empty())
            out += ", ";
        if (out.size() + name.size() > max_chars) {
            out += "...";
            break;
        }
        out += name;
    }
    return out.empty() ? std::string("none") : out;
}

}
