#pragma once
#include <cstdint>
#include <filesystem>
#include <functional>
#include <string>
#include <string_view>

// The self-healing switch of career.looks. A look apply leaves a marker (looks-guard.json beside the crash context) and
// arms a fault flag (looks-fault.flag): the crash context's exception handler writes to it when the game takes a hard
// fault. A session that stays up TRUST_MS after the apply, or puts the stock look back, clears both. A start that finds
// the marker still set and the flag written knows the last session died close to an apply: it counts a strike and
// pauses the look path for that start and the next ones (COOL_STARTS per strike), then tries it again. A marker without
// a fault (the player quit) counts nothing. A flag holding only UNSEEN was written by the launcher for a bad exit code
// the core saw no fault for, as the game also ends that way while it closes: only a second one in a row is a strike. A pause only means the cars keep the stock look; nothing in the game is
// touched.
namespace f1m {

namespace looks_guard {
inline constexpr int64_t TRUST_MS = 90000;
inline constexpr int COOL_STARTS = 1;
inline constexpr int MAX_STRIKES = 4;
inline constexpr char UNSEEN = 'u';

struct Record {
    std::string state = "ok";
    int strikes = 0;
    int cool = 0;
    int64_t at_ms = 0;
    int unseen = 0;
};

Record parse(std::string_view text);
std::string format(const Record &r);

struct Verdict {
    bool paused = false;
    std::string reason;
    Record next;
};

Verdict at_start(const Record &previous, bool faulted, int64_t now_ms, bool unseen = false);
int cool_for(int strikes);
} // namespace looks_guard

// Set by the Windows layer: opens the fault flag (empty, kept open) and closes and removes it.
struct FaultFlag {
    std::function<void(const std::filesystem::path &)> arm;
    std::function<void()> disarm;
};
inline FaultFlag &fault_flag()
{
    static FaultFlag f;
    return f;
}

class LooksGuard {
public:
    using Wall = std::function<int64_t()>;

    LooksGuard(std::filesystem::path dir, Wall wall_ms) : dir_(std::move(dir)), wall_(std::move(wall_ms)) {}

    // Reads the marker, decides, writes the new one. The reason when the look path is paused for this run, else "".
    // looks.off beside the marker or SWOFTY_F1M_LOOKS=off in the environment (env_value) pause it for good.
    std::string start(const std::filesystem::path &native_dir, std::string_view env_value);
    void applied();
    void trusted();
    bool paused() const { return !reason_.empty(); }
    const std::string &reason() const { return reason_; }
    int strikes() const { return record_.strikes; }
    bool pending() const { return record_.state == "applied"; }

private:
    void save();

    std::filesystem::path dir_;
    Wall wall_;
    looks_guard::Record record_;
    std::string reason_;
};

} // namespace f1m
