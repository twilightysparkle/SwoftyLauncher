#pragma once
#include <cstdio>
#include <filesystem>
#include <functional>
#include <mutex>
#include <string>
#include <string_view>

// The core's log: native.log in the launcher's session folder when the session grant names it, else beside the game's
// own logs (Saved/Swofty/). A run starts it over, keeping the run before as native.1.log. Any thread.
namespace f1m {

class Log {
public:
    bool open(const std::filesystem::path &file);
    void close();
    void line(const char *fmt, ...) __attribute__((format(printf, 2, 3)));
    void put(std::string_view text);
    std::filesystem::path path() const;
    // Every line also goes to `sink` (tests read the log through it).
    void set_sink(std::function<void(const std::string &)> sink);

private:
    mutable std::mutex m_;
    std::FILE *f_ = nullptr;
    std::filesystem::path path_;
    std::function<void(const std::string &)> sink_;
};

Log &log();

} // namespace f1m
