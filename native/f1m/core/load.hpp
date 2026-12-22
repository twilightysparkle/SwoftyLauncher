#pragma once
#include <atomic>
#include <chrono>
#include <cstdint>
#include <cstdio>
#include <optional>
#include <string>

namespace f1m {

// What the core costs, one line a minute: the frames, the CPU time of the whole game and of the bridge's thread, and the
// time the core's own code took inside the game's hooks, with the game's functions it calls there.
class Load {
public:
    static constexpr int64_t EVERY_MS = 60000;
    struct Cpu {
        // Microseconds since the start of the process and of the bridge's thread; -1 where the system does not say.
        int64_t game = -1, bridge = -1;
    };

    void add(int64_t ns) { ours_ns_ += ns; }
    // A frame, on the engine tick. True when `line` is due: at the first one and then once a minute.
    bool frame(int64_t now)
    {
        frames_++;
        return !known_ || now - since_ms_ >= EVERY_MS;
    }
    // The minute that ends now, or nothing for the first frame, which only starts the count.
    std::optional<std::string> line(int64_t now, Cpu cpu)
    {
        const double seconds = static_cast<double>(now - since_ms_) / 1000;
        const int64_t ours = ours_ns_.exchange(0);
        std::optional<std::string> out;
        if (known_ && seconds > 0) {
            char text[192];
            std::snprintf(text, sizeof text,
                          "load: %.0f s, %.0f frames a second; CPU: the game %s, Swofty %.2f s in its hooks, bridge %s", seconds,
                          static_cast<double>(frames_) / seconds, spent(before_.game, cpu.game).c_str(),
                          static_cast<double>(ours) / 1e9, spent(before_.bridge, cpu.bridge).c_str());
            out = text;
        }
        known_ = true;
        before_ = cpu;
        since_ms_ = now;
        frames_ = 0;
        return out;
    }

private:
    static std::string spent(int64_t before, int64_t now)
    {
        if (before < 0 || now < before)
            return "not known";
        char text[32];
        std::snprintf(text, sizeof text, "%.2f s", static_cast<double>(now - before) / 1e6);
        return text;
    }

    std::atomic<int64_t> ours_ns_{0};
    int64_t frames_ = 0, since_ms_ = 0;
    bool known_ = false;
    Cpu before_;
};

// The calling thread's CPU time in microseconds, -1 where it is not known (load.cpp).
int64_t thread_cpu_us();
int64_t process_cpu_us();
// What the bridge's thread (bridge.cpp) last read of its own.
inline std::atomic<int64_t> bridge_cpu_us{-1};

class LoadTimer {
public:
    explicit LoadTimer(Load &load) : load_(load) { depth_++; }
    ~LoadTimer()
    {
        // One hook inside another's time is counted already.
        if (--depth_)
            return;
        load_.add(std::chrono::duration_cast<std::chrono::nanoseconds>(std::chrono::steady_clock::now() - from_).count());
    }
    LoadTimer(const LoadTimer &) = delete;
    LoadTimer &operator=(const LoadTimer &) = delete;

private:
    static inline thread_local int depth_ = 0;
    Load &load_;
    std::chrono::steady_clock::time_point from_ = std::chrono::steady_clock::now();
};

} // namespace f1m
