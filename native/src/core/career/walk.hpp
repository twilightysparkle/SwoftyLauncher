#pragma once

#include <cmath>
#include <cstddef>
#include <cstdint>
#include <cstdio>
#include <cstring>
#include <string>

// Reading the game's career objects through a read callback, so a walk runs on fake memory in a host test, and the
// JSON writer the career tables answer with. Shared by the My Team economy (my_team/economy_logic.hpp) and R&D
// (rnd/rnd_logic.hpp).
namespace career::walk {

constexpr size_t CONTROL_USES = 0x8;

using Read = bool (*)(uint64_t at, void *out, size_t n, void *user);

struct Mem {
    Read fn = nullptr;
    void *user = nullptr;
    bool bytes(uint64_t at, void *out, size_t n) const { return at && fn && fn(at, out, n, user); }
    template <class T> bool get(uint64_t at, T &out) const { return bytes(at, &out, sizeof out); }
    template <class T> T val(uint64_t at, T def = T{}) const
    {
        T v{};
        return get(at, v) ? v : def;
    }
};

// A {begin, end} vector of `size`-byte items at `field`, at most `max` of them; an empty vector reads as n == 0.
inline bool array(const Mem &m, uint64_t field, size_t size, size_t max, uint64_t &begin, size_t &n)
{
    uint64_t b = 0, e = 0;
    n = 0;
    begin = 0;
    if (!m.get(field, b) || !m.get(field + 8, e))
        return false;
    if (!b && !e)
        return true;
    if (!b || e < b || (e - b) % size || (e - b) / size > max)
        return false;
    begin = b;
    n = size_t((e - b) / size);
    return true;
}

// A shared_ptr control block that still has owners.
inline bool live_ctrl(const Mem &m, uint64_t ctrl)
{
    int32_t uses = 0;
    return ctrl && m.get(ctrl + CONTROL_USES, uses) && uses > 0;
}

inline std::string c_string(const Mem &m, uint64_t s, size_t max = 64)
{
    std::string out;
    for (size_t i = 0; s && i < max; ++i) {
        char c = 0;
        if (!m.get(s + i, c) || !c)
            break;
        out.push_back(c);
    }
    return out;
}

// A small JSON writer for the API's outputs.
class Json {
public:
    Json &begin_object() { return sep(), s_ += '{', first_ = true, *this; }
    Json &end_object() { return s_ += '}', first_ = false, *this; }
    Json &begin_array() { return sep(), s_ += '[', first_ = true, *this; }
    Json &end_array() { return s_ += ']', first_ = false, *this; }
    Json &key(const char *k)
    {
        sep();
        quote(k);
        s_ += ':';
        first_ = true;
        return *this;
    }
    Json &str(const std::string &v) { return sep(), quote(v), *this; }
    Json &integer(int64_t v) { return sep(), s_ += std::to_string(v), *this; }
    Json &boolean(bool v) { return sep(), s_ += v ? "true" : "false", *this; }
    Json &null() { return sep(), s_ += "null", *this; }
    Json &num(double v)
    {
        sep();
        if (!std::isfinite(v)) {
            s_ += "null";
            return *this;
        }
        char b[32];
        snprintf(b, sizeof b, "%.3f", v);
        std::string t = b;
        while (!t.empty() && t.back() == '0')
            t.pop_back();
        if (!t.empty() && t.back() == '.')
            t.pop_back();
        s_ += t;
        return *this;
    }
    Json &raw(const std::string &v) { return sep(), s_ += v, *this; }
    const std::string &text() const { return s_; }

private:
    void sep()
    {
        if (!first_)
            s_ += ',';
        first_ = false;
    }
    void quote(const std::string &v)
    {
        s_ += '"';
        for (unsigned char c : v) {
            if (c == '"' || c == '\\') {
                s_ += '\\';
                s_ += char(c);
            } else if (c < 0x20) {
                char b[8];
                snprintf(b, sizeof b, "\\u%04x", c);
                s_ += b;
            } else {
                s_ += char(c);
            }
        }
        s_ += '"';
    }
    std::string s_;
    bool first_ = true;
};

// Copies a text answer out: *len is its size without the NUL; false when it does not fit.
inline bool fits(const std::string &s, char *out, size_t cap, size_t *len)
{
    if (len)
        *len = s.size();
    if (!out || cap < s.size() + 1)
        return false;
    std::memcpy(out, s.c_str(), s.size() + 1);
    return true;
}

}
