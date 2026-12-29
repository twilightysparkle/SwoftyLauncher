#pragma once

#include "core/diagnostics/crash/stall_order_logic.hpp"

#include <cstddef>
#include <cstdint>
#include <cstring>

// A game log line formatted for the load-stall report without any string the player could have typed: numbers and
// pointers are printed, a string argument only where `shown` answers for its pointer, and every other one as (text).

namespace gamelog::redact {

enum class Arg { int32, int64, pointer, real };

constexpr int kMaxWidth = 40;

// next(Arg) gives the next argument's bits; shown(pointer) gives the string to print, or null to leave it out.
template <class Next, class Shown> void line(char *out, size_t cap, const char *format, Next next, Shown shown)
{
    runtime::stall_order::Out o(out, cap);
    const char *p = format;
    while (*p) {
        if (*p != '%') {
            const char c = *p++;
            o.put("%c", c == '\r' || c == '\n' || c == '\t' ? ' ' : c);
            continue;
        }
        p++;
        if (*p == '%') {
            o.put("%%");
            p++;
            continue;
        }
        char spec[96] = "%";
        size_t n = 1;
        auto add = [&](char c) {
            if (n + 8 < sizeof spec)
                spec[n++] = c;
        };
        auto number = [&](int v) {
            if (v > kMaxWidth)
                v = kMaxWidth;
            if (v >= 10)
                add(char('0' + v / 10));
            add(char('0' + v % 10));
        };
        auto count = [&](int &v) {
            if (*p == '*') {
                p++;
                v = int(int32_t(uint32_t(next(Arg::int32))));
                return true;
            }
            bool any = false;
            for (v = 0; *p >= '0' && *p <= '9'; p++, any = true)
                v = v > kMaxWidth ? v : v * 10 + (*p - '0');
            return any;
        };
        while (*p && std::strchr("-+ #0'", *p))
            add(*p++);
        int width = 0, precision = -1;
        if (count(width)) {
            if (width < 0) {
                add('-');
                width = width < -kMaxWidth ? kMaxWidth : -width;
            }
            number(width);
        }
        if (*p == '.') {
            p++;
            if (!count(precision))
                precision = 0;
        }
        bool wide = false, whole = false;
        if (!std::strncmp(p, "I64", 3)) {
            whole = true;
            p += 3;
        } else if (!std::strncmp(p, "I32", 3))
            p += 3;
        else
            for (; *p && std::strchr("hljztLIw", *p); p++) {
                if (*p == 'j' || *p == 'z' || *p == 't' || *p == 'I' || (*p == 'l' && p[1] == 'l'))
                    whole = true;
                if (*p == 'l' || *p == 'w')
                    wide = true;
            }
        const char conv = *p;
        if (conv)
            p++;
        auto with_precision = [&] {
            if (precision >= 0) {
                add('.');
                number(precision);
            }
        };
        if (conv && std::strchr("diuxXo", conv)) {
            const bool is_signed = conv == 'd' || conv == 'i';
            const uint64_t bits = next(whole ? Arg::int64 : Arg::int32);
            const uint64_t value = whole ? bits : is_signed ? uint64_t(int64_t(int32_t(uint32_t(bits)))) : uint32_t(bits);
            with_precision();
            add('l');
            add('l');
            add(conv);
            spec[n] = 0;
            o.put(spec, (unsigned long long)value);
        } else if (conv && std::strchr("fFeEgGaA", conv)) {
            const uint64_t bits = next(Arg::real);
            double value = 0;
            std::memcpy(&value, &bits, sizeof value);
            with_precision();
            add(conv);
            spec[n] = 0;
            o.put(spec, value);
        } else if (conv == 'c' || conv == 'C') {
            const uint64_t c = next(Arg::int32) & 0xffff;
            o.put("%c", c >= 0x20 && c < 0x7f ? char(c) : '?');
        } else if (conv == 'p') {
            o.put("0x%llx", (unsigned long long)next(Arg::pointer));
        } else if (conv == 's' || conv == 'S') {
            const uint64_t at = next(Arg::pointer);
            const char *text = at && !wide && conv == 's' ? shown(at) : nullptr;
            if (!at)
                o.put("(null)");
            else if (!text)
                o.put("(text)");
            else {
                with_precision();
                add('s');
                spec[n] = 0;
                o.put(spec, text);
            }
        } else {
            o.put("...");
            return;
        }
    }
}

}
