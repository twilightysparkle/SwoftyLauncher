#pragma once
#include <atomic>
#include <cstddef>
#include <cstdint>
#include <cstdio>
#include <cstring>
#include <initializer_list>

#include "crash.hpp"

// What the exit record says led to the exit: the last exceptions each thread raised and the last line it printed with
// OutputDebugString, kept in fixed slots and written only when that thread ends the process. The portable half; the
// handler that fills it is in exit_record_win.cpp. Noting takes no lock and allocates nothing.
namespace f1m::exit_record {

inline constexpr size_t THREADS = 64;
inline constexpr size_t KEPT = 2;
inline constexpr size_t RAISED_TEXT = 200;
inline constexpr uint64_t RECENT_MS = 5000;
inline constexpr uint64_t OTHER_MS = 30000;

struct Raised {
    uint32_t code = 0;
    // 0 read, 1 write, 8 execute; -1 when the exception carries no access.
    int access = -1;
    uint64_t address = 0;
    uint64_t target = 0;
    uint64_t at_ms = 0;
    // A C++ exception's type as the thrower names it, and what() of one from std::exception.
    char type[64] = {};
    char text[RAISED_TEXT] = {};
};

struct Slot {
    std::atomic<uint32_t> thread{0};
    Raised raised[KEPT];
    uint64_t said_ms = 0;
    char said[RAISED_TEXT] = {};
    uint64_t used_ms = 0;
};

// Exceptions that are only a way to talk to a debugger.
inline bool noise(uint32_t code) { return code == 0x406D1388 || code == 0x40080201 || code == 0x40080202 || code == 0x04242420; }

class Ring {
public:
    // The thread's slot, taking a free one or else the one unused the longest.
    Slot &slot(uint32_t thread, uint64_t now_ms)
    {
        Slot *oldest = &slots_[0];
        for (size_t i = 0; i < THREADS; i++) {
            Slot &s = slots_[(thread + i) % THREADS];
            uint32_t held = 0;
            if (s.thread.compare_exchange_strong(held, thread) || held == thread) {
                s.used_ms = now_ms;
                return s;
            }
            if (s.used_ms < oldest->used_ms)
                oldest = &s;
        }
        for (auto &r : oldest->raised)
            r = Raised{};
        oldest->said_ms = 0;
        oldest->said[0] = 0;
        oldest->used_ms = now_ms;
        oldest->thread.store(thread);
        return *oldest;
    }

    const Slot *find(uint32_t thread) const
    {
        for (const auto &s : slots_)
            if (s.thread.load() == thread)
                return &s;
        return nullptr;
    }

    // The thread other than `thread` whose newest exception, or with `said` whose last printed line, is the latest within
    // OTHER_MS of `now_ms`; null when there is none.
    const Slot *other(uint32_t thread, uint64_t now_ms, bool said) const
    {
        const Slot *latest = nullptr;
        uint64_t latest_ms = 0;
        for (const auto &s : slots_) {
            const uint32_t held = s.thread.load();
            const uint64_t at = said ? s.said_ms : s.raised[0].at_ms;
            if (held && held != thread && at > latest_ms && at <= now_ms && now_ms - at <= OTHER_MS) {
                latest = &s;
                latest_ms = at;
            }
        }
        return latest;
    }

    void raised(uint32_t thread, const Raised &what)
    {
        Slot &s = slot(thread, what.at_ms);
        for (size_t i = KEPT - 1; i > 0; i--)
            s.raised[i] = s.raised[i - 1];
        s.raised[0] = what;
    }

private:
    Slot slots_[THREADS];
};

namespace detail {

inline char lower(char c) { return c >= 'A' && c <= 'Z' ? static_cast<char>(c + 32) : c; }
inline bool digit(char c) { return c >= '0' && c <= '9'; }
inline bool letter(char c) { return lower(c) >= 'a' && lower(c) <= 'z'; }
inline bool word(char c) { return letter(c) || digit(c) || c == '+' || c == '=' || c == '_' || c == '-'; }

inline bool starts(const char *at, const char *with)
{
    while (*with)
        if (lower(*at++) != lower(*with++))
            return false;
    return true;
}

struct Out {
    char *to;
    size_t cap;
    size_t len = 0;
    void ch(char c)
    {
        if (len + 1 < cap)
            to[len++] = c;
    }
    void str(const char *s)
    {
        while (*s)
            ch(*s++);
    }
};

} // namespace detail

namespace detail {

// Stands for a user or computer name between the first pass of mask and the second, so the key word search does not see
// the "user" of its replacement.
inline constexpr char NAME = 1;

// Words after which everything is left out.
inline constexpr const char *KEYS[] = {"token",   "ticket",  "passw",   "auth",    "secret", "session", "persona",
                                       "user",    "account", "login",   "nick",    "email",  "cookie",  "credential",
                                       "steamid", "apikey",  "api_key", "api-key", "bearer"};

inline constexpr const char *FOLDERS[] = {"documents and settings", "users", "home"};

inline bool separator(char c) { return c == '\\' || c == '/'; }

// The length of a folder that holds user folders when one starts at `at` and a separator follows it, else 0.
inline size_t folder(const char *at)
{
    for (const char *f : FOLDERS)
        if (starts(at, f) && separator(at[std::strlen(f)]))
            return std::strlen(f);
    return 0;
}

// The length of a word-like run at `at` that reads as a token or Base64, else 0. Base64 takes '/', so a run with one
// counts only with both cases in it, which keeps a source path in an assert readable; failing that, the piece up to the
// next '/' is judged on its own, so an id in a path or URL is still one.
inline size_t secret_run(const char *at)
{
    size_t n = 0, digits = 0, upper = 0, lower_case = 0, piece = 0, piece_digits = 0, piece_letters = 0;
    bool slash = false, plus = false;
    for (; word(at[n]) || at[n] == '/'; n++) {
        digits += digit(at[n]);
        upper += at[n] >= 'A' && at[n] <= 'Z';
        lower_case += at[n] >= 'a' && at[n] <= 'z';
        slash = slash || at[n] == '/';
        plus = plus || at[n] == '+';
        if (!slash) {
            piece++;
            piece_digits += digit(at[n]);
            piece_letters += letter(at[n]);
        }
    }
    const bool mixed = upper && lower_case && (digits || plus);
    if (n >= 20 && (mixed || (!slash && digits >= 2 && upper + lower_case)))
        return n;
    return piece >= 20 && piece_digits >= 2 && piece_letters ? piece : 0;
}

} // namespace detail

// `in` fit to send with a log, leaving out too much before too little: one printable line without the given names (the
// Windows user and computer), the user folder of a path, long numbers (Steam ids), token-like words, mail addresses, or
// anything after a word such as token, password or user. Returns the length written.
inline size_t mask(const char *in, char *out, size_t cap, const char *const *names, size_t count)
{
    using namespace detail;
    char text[RAISED_TEXT] = {};
    for (size_t i = 0, t = 0; i < RAISED_TEXT - 1 && in[i]; t++) {
        size_t name = 0;
        for (size_t k = 0; k < count && !name; k++)
            if (names[k] && std::strlen(names[k]) >= 3 && starts(in + i, names[k]))
                name = std::strlen(names[k]);
        text[t] = name ? NAME : in[i] >= 0x20 && in[i] < 0x7f && in[i] != '"' ? in[i] : ' ';
        i += name ? name : 1;
    }
    bool cut = false;
    for (size_t i = 0; text[i] && !cut; i++) {
        if (folder(text + i))
            continue;
        for (const char *key : KEYS) {
            const size_t n = std::strlen(key);
            if (!starts(text + i, key))
                continue;
            for (size_t rest = i + n; text[rest] && !cut; rest++)
                cut = text[rest] != ' ';
            if (cut) {
                text[i + n] = 0;
                break;
            }
        }
    }
    Out o{out, cap};
    for (size_t i = 0; text[i];) {
        const char *at = text + i;
        if (*at == NAME) {
            o.str("<user>");
            i++;
            continue;
        }
        if (size_t n = folder(at)) {
            for (size_t k = 0; k < n; k++)
                o.ch(at[k]);
            for (; separator(at[n]); n++)
                o.ch(at[n]);
            size_t name = 0;
            while (at[n + name] && !separator(at[n + name]))
                name++;
            if (name)
                o.str("<user>");
            i += n + name;
            continue;
        }
        if (size_t n = secret_run(at)) {
            o.str("<token>");
            i += n;
            continue;
        }
        if (!word(*at)) {
            o.ch(*at);
            i++;
            continue;
        }
        size_t n = 0;
        while (word(at[n]))
            n++;
        size_t mail = n;
        while (word(at[mail]) || at[mail] == '.' || at[mail] == '@')
            mail++;
        if (std::memchr(at, '@', mail) && std::memchr(at, '.', mail)) {
            o.str("<mail>");
            i += mail;
            continue;
        }
        for (size_t k = 0; k < n;) {
            size_t run = 0;
            while (k + run < n && digit(at[k + run]))
                run++;
            if (run >= 5) {
                o.str("<n>");
                k += run;
            } else {
                for (size_t j = 0; j < (run ? run : 1); j++)
                    o.ch(at[k + j]);
                k += run ? run : 1;
            }
        }
        i += n;
    }
    if (cut)
        o.str(" <cut>");
    if (cap)
        out[o.len] = 0;
    return o.len;
}

namespace detail {

struct Tail {
    char *to;
    size_t cap;
    uint64_t now_ms;
    void (*place)(uint64_t, crash::Place *);
    const char *const *names;
    size_t count;
    size_t len = 0;

    template <class... A> void add(const char *fmt, A... args)
    {
        const int n = std::snprintf(to + len, cap - len, fmt, args...);
        if (n > 0)
            len = len + static_cast<size_t>(n) < cap ? len + static_cast<size_t>(n) : cap - 1;
    }

    bool within(uint64_t at_ms, uint64_t window) const { return at_ms && at_ms <= now_ms && now_ms - at_ms <= window; }

    void raised(const char *lead, const Raised &r)
    {
        crash::Place p;
        place(r.address, &p);
        add("%s 0x%08x at ", lead, r.code);
        if (p.base)
            add("%s+0x%llx", p.module, static_cast<unsigned long long>(p.address - p.base));
        else
            add("unmapped 0x%llx", static_cast<unsigned long long>(r.address));
        if (r.access >= 0)
            add(" %s 0x%llx",
                r.access == 0   ? "reading"
                : r.access == 1 ? "writing"
                                : "executing",
                static_cast<unsigned long long>(r.target));
        char safe[RAISED_TEXT];
        // A type name is from the program itself and is full of '@', so it is made printable and not masked; anything
        // that is not one by its start is left out.
        if (!std::strncmp(r.type, ".?A", 3)) {
            size_t k = 0;
            for (; k + 1 < sizeof r.type && r.type[k]; k++)
                safe[k] = r.type[k] > 0x20 && r.type[k] < 0x7f && r.type[k] != '"' ? r.type[k] : '?';
            safe[k] = 0;
            add(" (C++ %s)", safe);
        }
        if (r.text[0]) {
            mask(r.text, safe, sizeof safe, names, count);
            add(" \"%s\"", safe);
        }
        add(" %llu ms before", static_cast<unsigned long long>(now_ms - r.at_ms));
    }

    void said(const char *lead, const Slot &slot)
    {
        char safe[RAISED_TEXT];
        mask(slot.said, safe, sizeof safe, names, count);
        add("%s \"%s\" %llu ms before", lead, safe, static_cast<unsigned long long>(now_ms - slot.said_ms));
    }
};

} // namespace detail

// What `thread`, the one ending the process, raised and printed within RECENT_MS of `now_ms`, as the end of the exit
// line. A thread with nothing that recent gets the latest of another one within OTHER_MS, named as another thread's.
// `place` names the module of an address. Returns the length written.
inline size_t describe(const Ring &ring, uint32_t thread, uint64_t now_ms, void (*place)(uint64_t, crash::Place *),
                       const char *const *names, size_t count, char *out, size_t cap)
{
    if (!cap)
        return 0;
    out[0] = 0;
    detail::Tail tail{out, cap, now_ms, place, names, count};
    if (const Slot *own = ring.find(thread)) {
        for (size_t i = 0; i < KEPT; i++)
            if (tail.within(own->raised[i].at_ms, RECENT_MS))
                tail.raised(i ? "; before it" : "; this thread raised", own->raised[i]);
        if (tail.within(own->said_ms, RECENT_MS))
            tail.said("; it printed", *own);
    }
    if (tail.len)
        return tail.len;
    char lead[48];
    if (const Slot *other = ring.other(thread, now_ms, false)) {
        std::snprintf(lead, sizeof lead, "; another thread %u raised", other->thread.load());
        tail.raised(lead, other->raised[0]);
    }
    if (const Slot *other = ring.other(thread, now_ms, true)) {
        std::snprintf(lead, sizeof lead, "; another thread %u printed", other->thread.load());
        tail.said(lead, *other);
    }
    return tail.len;
}

} // namespace f1m::exit_record
