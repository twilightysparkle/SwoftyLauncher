#pragma once
#include <algorithm>
#include <chrono>
#include <mutex>
#include <string>
#include <string_view>

// The lines the game's UI sends for native.log. They carry text from addons: each is marked "ui" and nothing parses them.
namespace f1m {

class PageLog {
public:
    static constexpr size_t MAX_SOURCE = 64;
    static constexpr size_t MAX_TEXT = 400;
    static constexpr int BURST = 100;
    static constexpr int PER_SECOND = 5;
    // A session's ui lines in native.log, stamps counted: Send Logs keeps the last 1 MiB of the file, the core's own lines
    // among them.
    static constexpr size_t SESSION_BYTES = 256 * 1024;
    // What of the burst and of the session only the page's core, warnings and errors may use.
    static constexpr int KEPT_BURST = 20;
    static constexpr size_t KEPT_BYTES = 64 * 1024;

    // One line of at most `max` bytes: control characters and line breaks become spaces, a UTF-8 character stays whole.
    static std::string clean(std::string_view s, size_t max)
    {
        std::string out;
        for (size_t i = 0; i < s.size();) {
            const auto c = static_cast<unsigned char>(s[i]);
            size_t n = c < 0xc0 ? 1 : c < 0xe0 ? 2 : c < 0xf0 ? 3 : 4;
            n = std::min(n, s.size() - i);
            const auto at = [&](size_t k) { return k < n ? static_cast<unsigned char>(s[i + k]) : 0; };
            const bool control = c < 0x20 || c == 0x7f || (c == 0xc2 && at(1) < 0xa0) ||
                                 (c == 0xe2 && at(1) == 0x80 && (at(2) == 0xa8 || at(2) == 0xa9));
            if (out.size() + (control ? 1 : n) > max)
                break;
            if (control)
                out += ' ';
            else
                out.append(s.substr(i, n));
            i += n;
        }
        return out;
    }

    // Hands `write` what goes into the log for this line: nothing while lines come too fast or after the session's cap.
    template <class Write>
    void take(std::string_view level, std::string_view source, std::string_view text, std::chrono::steady_clock::time_point now,
              Write write)
    {
        std::lock_guard<std::mutex> lock(m_);
        const bool kept = level != "info" || source == "core" || source == "swofty.core";
        if (started_)
            tokens_ = std::min<double>(BURST, tokens_ + std::chrono::duration<double>(now - last_).count() * PER_SECOND);
        started_ = true;
        last_ = now;
        if (tokens_ < (kept ? 1 : 1 + KEPT_BURST)) {
            ++dropped_;
            return;
        }
        const std::string line = "ui " + std::string(level) + " " + clean(source, MAX_SOURCE) + ": " + clean(text, MAX_TEXT);
        if (bytes_ + cost(line) > SESSION_BYTES - (kept ? 0 : KEPT_BYTES)) {
            bool &said = kept ? full_ : shared_full_;
            if (!said)
                write(std::string(kept ? "ui: suppressed: the session's ui lines are used up"
                                       : "ui: suppressed: add-on info lines have used their share of the session"));
            said = true;
            return;
        }
        if (dropped_) {
            const std::string note = "ui: suppressed " + std::to_string(dropped_) + " lines that came too fast";
            bytes_ += cost(note);
            write(note);
            dropped_ = 0;
        }
        tokens_ -= 1;
        bytes_ += cost(line);
        write(line);
    }

private:
    // The line's bytes in the file, with its stamp and line break.
    static size_t cost(const std::string &line) { return line.size() + 14; }

    std::mutex m_;
    std::chrono::steady_clock::time_point last_{};
    double tokens_ = BURST;
    size_t bytes_ = 0;
    int dropped_ = 0;
    bool started_ = false;
    bool shared_full_ = false;
    bool full_ = false;
};

} // namespace f1m
