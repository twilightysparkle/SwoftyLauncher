#pragma once
#include "core/hud/overlay/seq_pack.hpp"

#include <condition_variable>
#include <cstdint>
#include <functional>
#include <memory>
#include <mutex>
#include <string>
#include <thread>
#include <vector>

// Plays a .swseq pack by the clock: one decoder thread reads, checks and decodes frames ahead of the one on screen
// into three buffers (the renderer's upload buffers), and the render thread picks, once per drawn frame, the newest
// frame the clock has reached. The render thread only ever takes a short lock: a frame that is not decoded in time
// is dropped (the one on screen stays up) and the decoder moves on to the frame the clock wants, so the video ends
// on time on a slow PC.
namespace hud::seq {

// Where a pack's bytes come from. read_at fills all n bytes or returns false (the file went away or shrank).
class Source {
public:
    virtual ~Source() = default;
    virtual uint64_t size() = 0;
    virtual bool read_at(uint64_t offset, void *dst, size_t n) = 0;
};

enum class State : uint32_t { loading = 1, ready = 2, playing = 3, ended = 4, failed = 5 };

struct Status {
    State state = State::loading;
    uint32_t frame = 0, frames = 0, dropped = 0, bad = 0;
};

constexpr int BUFS = 3;

// The decoder's output: BUFS buffers of height rows of pitch bytes, and whether the GPU has finished with a fence
// value (it reads a buffer until the fence value used() gave for it completes).
struct Buffers {
    uint8_t *mem[BUFS] = {};
    uint32_t pitch = 0;
    std::function<bool(uint64_t)> gpu_done;
};

struct Pick {
    int buf = -1;
    int32_t frame = -1;
};

// What the renderer may free of a sequence. The decoder writes into the upload buffers until it has ended, so nothing
// goes before then. A closed sequence goes whole; one whose GPU resources failed stays, for its state, without them.
enum class Reap { nothing, buffers, sequence };

inline Reap reap(bool closing, bool gpu_failed, bool holds_buffers, bool stopped)
{
    if (!stopped)
        return Reap::nothing;
    if (closing)
        return Reap::sequence;
    return gpu_failed && holds_buffers ? Reap::buffers : Reap::nothing;
}

class Player {
public:
    // Frames decoded ahead of the clock, besides the one on screen.
    static constexpr int AHEAD = BUFS - 1;
    // Frames that fail their checks or their decode before the sequence fails.
    static constexpr uint32_t MAX_BAD = 3;

    Player() = default;
    Player(const Player &) = delete;
    Player &operator=(const Player &) = delete;
    ~Player();

    // Reads and checks the header and the index. why says what was wrong.
    bool open(std::unique_ptr<Source> src, std::string &why);
    const Header &header() const { return head_; }
    // Starts the decoder, which decodes the first frame at once.
    void start(Buffers out);
    // The clock starts at the next pick.
    void play();
    // Render thread: the buffer holding the frame to show at now_us, or buf -1 when there is none.
    Pick pick(uint64_t now_us);
    // Render thread: a copy from buf was recorded in a command list that completes at fence.
    void used(int buf, uint64_t fence);
    // Asks the decoder to end, without waiting for it. With lost the sequence fails (the device was removed).
    void stop(bool lost = false);
    // The decoder thread has ended, or never started.
    bool stopped() const;
    void join();
    Status status() const;

private:
    struct Buf {
        int32_t frame = -1;
        bool ready = false, writing = false;
        uint64_t fence = 0;
    };

    void run();
    int32_t next_frame() const;
    int free_buf(int32_t from) const;
    bool decode(int32_t frame, int buf, std::vector<uint8_t> &bytes);

    std::unique_ptr<Source> src_;
    Header head_{};
    std::vector<Frame> index_;
    std::vector<bool> bad_frame_;
    Buffers out_;

    mutable std::mutex m_;
    std::condition_variable cv_;
    std::thread thread_;
    Buf bufs_[BUFS];
    int32_t shown_ = -1, want_ = 0;
    int shown_buf_ = -1;
    State state_ = State::loading;
    bool play_asked_ = false, quit_ = false, started_ = false, done_ = false;
    uint64_t start_us_ = 0;
    uint32_t dropped_ = 0, bad_ = 0;
};

}
