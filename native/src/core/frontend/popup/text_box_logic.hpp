#pragma once
#include <cstddef>
#include <cstdint>
#include <string>
#include <string_view>

// swofty::ask_text (text_box.cpp): what of a string reaches the game or an add-on, and what an open request does next.
namespace frontend::popup::text_box {

constexpr unsigned MAX_CHARS = 64, MAX_PROMPT_CHARS = 512;
// How long the box must be gone with no answer before the request counts as cancelled. The answer can arrive just
// after the game took the message off its list.
constexpr uint64_t GONE_MS = 1000;

inline unsigned limit(unsigned requested) { return requested == 0 || requested > MAX_CHARS ? MAX_CHARS : requested; }

// Valid UTF-8 of at most max_chars code points, without control characters or line and paragraph separators. Bytes
// that are not UTF-8 are left out. lines keeps '\n'.
inline std::string clean(std::string_view in, unsigned max_chars, bool lines = false)
{
    std::string out;
    unsigned chars = 0;
    for (size_t i = 0; i < in.size() && chars < max_chars;) {
        auto lead = static_cast<unsigned char>(in[i]);
        size_t len = lead < 0x80 ? 1 : (lead & 0xe0) == 0xc0 ? 2 : (lead & 0xf0) == 0xe0 ? 3 : (lead & 0xf8) == 0xf0 ? 4 : 0;
        if (!len || len > in.size() - i) {
            i++;
            continue;
        }
        uint32_t cp = len == 1 ? lead : lead & (0x7f >> len);
        bool ok = true;
        for (size_t j = 1; j < len; j++) {
            auto c = static_cast<unsigned char>(in[i + j]);
            ok = ok && (c & 0xc0) == 0x80;
            cp = cp << 6 | (c & 0x3f);
        }
        constexpr uint32_t LOWEST[] = {0, 0, 0x80, 0x800, 0x10000};
        if (!ok || cp < LOWEST[len] || cp > 0x10ffff || (cp >= 0xd800 && cp <= 0xdfff)) {
            i++;
            continue;
        }
        bool control = (cp < 0x20 && !(lines && cp == '\n')) || (cp >= 0x7f && cp <= 0x9f) || cp == 0x2028 || cp == 0x2029;
        if (!control) {
            out.append(in.substr(i, len));
            chars++;
        }
        i += len;
    }
    return out;
}

enum class Phase { idle, queued, open };
enum class Next { wait, open, submit, cancel };

struct Seen {
    bool in_session = false, focused = false, answered = false, accepted = false, listed = false;
    uint64_t now = 0;
};

// gone_since is the request's own: when the box was first missing from the game's message, 0 while it is there.
inline Next next(Phase phase, const Seen &s, uint64_t &gone_since)
{
    if (phase == Phase::queued)
        return s.in_session ? Next::cancel : s.focused ? Next::open : Next::wait;
    if (phase != Phase::open)
        return Next::wait;
    if (s.answered)
        return s.accepted ? Next::submit : Next::cancel;
    if (s.in_session)
        return Next::cancel;
    if (s.listed) {
        gone_since = 0;
        return Next::wait;
    }
    if (!gone_since)
        gone_since = s.now;
    return s.now - gone_since >= GONE_MS ? Next::cancel : Next::wait;
}

}
