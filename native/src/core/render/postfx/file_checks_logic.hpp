#pragma once
#include <atomic>
#include <cstddef>
#include <cstdint>
#include <string>
#include <utility>

namespace render::postfx {

// The files under swofty/ that ask the running post-processing for something. All but the capture's hold a count.
enum Request { REQ_ORDER, REQ_TRACE, REQ_CLIP, REQ_BURST, REQ_LIVE_TRACE, REQ_CAPTURE, REQUESTS };

// The files the passes follow while the game runs: the postfx.off switch, the request files and the shader config.
// look() reads the disk and runs on a thread of its own (file_checks.hpp); a drive that hangs holds up that thread
// only. The rest are the render side: they read atomics and never wait. A box is filled by look() while it is empty
// and emptied by the one thread that takes from it, so its value needs no lock.
template <class Files, class Config> class FileChecks {
public:
    static constexpr unsigned SLOW = 4; // the switch and the requests are looked at every fourth look
    static constexpr size_t REQUEST_BYTES = 64, CONFIG_BYTES = size_t(8) << 20;

    explicit FileChecks(Files files = {}) : files_(std::move(files)) {}

    // The paths are set before the first look; an empty one is never looked at.
    std::wstring off_file, config_file, request_file[REQUESTS];

    void look()
    {
        if (looks_++ % SLOW == 0) {
            off_.store(!off_file.empty() && files_.exists(off_file), std::memory_order_release);
            for (int r = 0; r < REQUESTS; r++)
                look_request(request_file[r], requests_[r]);
        }
        look_config();
    }

    bool off() const { return off_.load(std::memory_order_acquire); }

    // The text of a request that came since the last take; its file is gone by then.
    bool take(Request r, std::string &text) { return take_from(requests_[r], text); }

    // The shader config when its file changed since the last take and could be read.
    bool take_config(Config &next) { return take_from(config_, next); }

private:
    template <class T> struct Box {
        std::atomic<bool> full{false};
        T value{};
    };

    template <class T> static bool take_from(Box<T> &box, T &out)
    {
        if (!box.full.load(std::memory_order_acquire))
            return false;
        out = std::move(box.value);
        box.full.store(false, std::memory_order_release);
        return true;
    }

    template <class T> static void put(Box<T> &box, T value)
    {
        box.value = std::move(value);
        box.full.store(true, std::memory_order_release);
    }

    void look_request(const std::wstring &file, Box<std::string> &box)
    {
        if (file.empty() || box.full.load(std::memory_order_acquire) || !files_.exists(file))
            return;
        std::string text = files_.read(file, REQUEST_BYTES);
        files_.remove(file);
        put(box, std::move(text));
    }

    void look_config()
    {
        uint64_t at = 0;
        if (config_file.empty() || config_.full.load(std::memory_order_acquire) || !files_.mtime(config_file, &at) ||
            (config_read_ && at == config_at_))
            return;
        Config next;
        if (!files_.parse(files_.read(config_file, CONFIG_BYTES), next))
            return;
        config_at_ = at;
        config_read_ = true;
        put(config_, std::move(next));
    }

    Files files_;
    std::atomic<bool> off_{false};
    Box<std::string> requests_[REQUESTS];
    Box<Config> config_;
    uint64_t config_at_ = 0;
    bool config_read_ = false;
    unsigned looks_ = 0;
};

}
