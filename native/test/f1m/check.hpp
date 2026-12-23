#pragma once
#include <atomic>
#include <chrono>
#include <cstdint>
#include <cstdio>
#include <cstdlib>
#include <filesystem>
#include <fstream>
#include <string>
#include <string_view>
#include <thread>

#if !defined(_WIN32)
#include <unistd.h>
#endif

namespace check {

inline int fails = 0;
inline int passes = 0;

inline void expect(bool ok, const std::string &what)
{
    std::printf("%s: %s\n", ok ? "ok  " : "FAIL", what.c_str());
    if (ok)
        passes++;
    else
        fails++;
}

inline bool has(std::string_view text, std::string_view part) { return text.find(part) != std::string_view::npos; }

inline int done(const char *name)
{
    std::printf("%s: %d passed, %d failed\n", name, passes, fails);
    return fails ? 1 : 0;
}

inline void write(const std::filesystem::path &p, std::string_view text)
{
    std::filesystem::create_directories(p.parent_path());
    std::ofstream(p, std::ios::binary).write(text.data(), static_cast<std::streamsize>(text.size()));
}

inline std::string read(const std::filesystem::path &p)
{
    std::ifstream f(p, std::ios::binary);
    return std::string(std::istreambuf_iterator<char>(f), std::istreambuf_iterator<char>());
}

// A fresh folder under the system temp folder, removed when it goes out of scope.
struct TempDir {
    std::filesystem::path path;
    explicit TempDir(const char *tag)
    {
        static int n = 0;
        path = std::filesystem::temp_directory_path() /
               ("swofty-f1m-" + std::string(tag) + "-" + std::to_string(::getpid()) + "-" + std::to_string(n++));
        std::filesystem::remove_all(path);
        std::filesystem::create_directories(path);
    }
    ~TempDir()
    {
        std::error_code ec;
        std::filesystem::remove_all(path, ec);
    }
};

// The core's time, which stands still until the test lets some pass.
inline std::atomic<int64_t> time_ms{1'000'000'000};
inline int64_t test_time() { return time_ms; }
inline void pass_time(int64_t ms) { time_ms += ms; }

template <class F> bool wait_for(F &&ready, int ms = 3000)
{
    auto until = std::chrono::steady_clock::now() + std::chrono::milliseconds(ms);
    while (std::chrono::steady_clock::now() < until) {
        if (ready())
            return true;
        std::this_thread::sleep_for(std::chrono::milliseconds(5));
    }
    return ready();
}

} // namespace check
