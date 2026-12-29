#include "core/hud/overlay/seq_player.hpp"

#include "core/hud/hud_image.hpp"

#include <algorithm>
#include <chrono>
#include <cstring>

#ifdef _WIN32
#include <windows.h>
#endif

namespace hud::seq {

Player::~Player()
{
    stop();
    join();
}

bool Player::open(std::unique_ptr<Source> src, std::string &why)
{
    if (!src)
        return why = "no file", false;
    uint64_t size = src->size();
    uint8_t head[HEADER_SIZE];
    if (size < HEADER_SIZE || !src->read_at(0, head, HEADER_SIZE))
        return why = "the file is shorter than a pack header", false;
    if (PackError e = read_header(head, HEADER_SIZE, size, head_); e != PackError::ok)
        return why = describe(e), false;
    std::vector<uint8_t> index(size_t(head_.count) * INDEX_ENTRY);
    if (!src->read_at(HEADER_SIZE, index.data(), index.size()))
        return why = "the index could not be read", false;
    if (PackError e = read_index(index.data(), index.size(), head_, index_); e != PackError::ok)
        return why = describe(e), false;
    bad_frame_.assign(head_.count, false);
    src_ = std::move(src);
    return true;
}

void Player::start(Buffers out)
{
    std::lock_guard<std::mutex> g(m_);
    if (started_ || !src_)
        return;
    out_ = std::move(out);
    started_ = true;
    thread_ = std::thread(&Player::run, this);
}

void Player::play()
{
    std::lock_guard<std::mutex> g(m_);
    if (state_ == State::loading || state_ == State::ready)
        play_asked_ = true;
}

Pick Player::pick(uint64_t now_us)
{
    std::lock_guard<std::mutex> g(m_);
    if (state_ == State::failed || quit_)
        return {};
    if (play_asked_) {
        play_asked_ = false;
        start_us_ = now_us;
        state_ = State::playing;
    }
    int32_t want = 0;
    if (state_ == State::playing || state_ == State::ended) {
        uint64_t elapsed = now_us > start_us_ ? now_us - start_us_ : 0;
        uint64_t f = elapsed * head_.fps_num / (uint64_t(head_.fps_den) * 1000000);
        if (f >= head_.count) {
            f = head_.count - 1;
            state_ = State::ended;
        }
        want = int32_t(f);
    }
    bool moved = want != want_;
    want_ = want;
    int best = -1;
    for (int i = 0; i < BUFS; i++)
        if (bufs_[i].ready && bufs_[i].frame <= want && (best < 0 || bufs_[i].frame > bufs_[best].frame))
            best = i;
    if (best >= 0 && bufs_[best].frame > shown_) {
        if (shown_ >= 0)
            dropped_ += uint32_t(bufs_[best].frame - shown_ - 1);
        shown_ = bufs_[best].frame;
        shown_buf_ = best;
        moved = true;
    }
    if (moved)
        cv_.notify_one();
    if (shown_buf_ < 0)
        return {};
    return {shown_buf_, shown_};
}

void Player::used(int buf, uint64_t fence)
{
    std::lock_guard<std::mutex> g(m_);
    if (buf >= 0 && buf < BUFS)
        bufs_[buf].fence = std::max(bufs_[buf].fence, fence);
}

void Player::stop(bool lost)
{
    std::lock_guard<std::mutex> g(m_);
    quit_ = true;
    if (lost)
        state_ = State::failed;
    cv_.notify_all();
}

bool Player::stopped() const
{
    std::lock_guard<std::mutex> g(m_);
    return !started_ || done_;
}

void Player::join()
{
    if (thread_.joinable())
        thread_.join();
}

Status Player::status() const
{
    std::lock_guard<std::mutex> g(m_);
    return {state_, uint32_t(std::max(shown_, 0)), head_.count, dropped_, bad_};
}

// The first frame at or after both the one on screen and the one the clock wants that no buffer holds or is
// decoding; frames that failed are skipped. -1 when the decoder is AHEAD frames ahead already.
int32_t Player::next_frame() const
{
    int32_t last_frame = int32_t(head_.count) - 1;
    int32_t from = std::max(shown_ + 1, want_);
    int32_t to = std::min(last_frame, from + AHEAD - 1);
    for (int32_t f = from; f <= to; f++) {
        if (bad_frame_[size_t(f)]) {
            to = std::min(last_frame, to + 1);
            continue;
        }
        bool held = false;
        for (const Buf &b : bufs_)
            held |= b.frame == f && (b.ready || b.writing);
        if (!held)
            return f;
    }
    return -1;
}

// A buffer the decoder may write: not the one on screen, not holding a frame still to come, and no longer read by
// the GPU. The oldest such buffer; -1 when none is free yet.
int Player::free_buf(int32_t from) const
{
    int found = -1;
    for (int i = 0; i < BUFS; i++) {
        const Buf &b = bufs_[i];
        if (i == shown_buf_ || b.writing || (b.ready && b.frame >= from))
            continue;
        if (b.fence && out_.gpu_done && !out_.gpu_done(b.fence))
            continue;
        if (found < 0 || b.frame < bufs_[found].frame)
            found = i;
    }
    return found;
}

void Player::run()
{
#ifdef _WIN32
    // The game's own threads come first: on a PC with no core to spare, a video frame is dropped, not a game frame.
    SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL);
#endif
    std::vector<uint8_t> bytes;
    std::unique_lock<std::mutex> lk(m_);
    while (!quit_) {
        int32_t f = next_frame();
        if (f < 0) {
            cv_.wait(lk);
            continue;
        }
        int b = free_buf(std::max(shown_ + 1, want_));
        if (b < 0) {
            // The GPU still reads every free buffer; its fence has no event here, so look again shortly.
            cv_.wait_for(lk, std::chrono::milliseconds(2));
            continue;
        }
        bufs_[b].frame = f;
        bufs_[b].ready = false;
        bufs_[b].writing = true;
        lk.unlock();
        bool ok = decode(f, b, bytes);
        lk.lock();
        bufs_[b].writing = false;
        if (ok) {
            bufs_[b].ready = true;
            if (state_ == State::loading)
                state_ = State::ready;
            continue;
        }
        bufs_[b].frame = -1;
        bad_frame_[size_t(f)] = true;
        if (++bad_ >= MAX_BAD) {
            state_ = State::failed;
            break;
        }
    }
    done_ = true;
}

bool Player::decode(int32_t frame, int buf, std::vector<uint8_t> &bytes)
{
    const Frame &fr = index_[size_t(frame)];
    bytes.resize(fr.size);
    if (!src_->read_at(fr.offset, bytes.data(), fr.size))
        return false;
    if (check_frame(bytes.data(), bytes.size(), fr.crc, head_.width, head_.height) != FrameError::ok)
        return false;
    int w = 0, h = 0, channels = 0;
    uint8_t *px = stbi_load_from_memory(bytes.data(), int(bytes.size()), &w, &h, &channels, 4);
    if (!px)
        return false;
    bool ok = uint32_t(w) == head_.width && uint32_t(h) == head_.height && out_.mem[buf] && out_.pitch >= head_.width * 4;
    if (ok)
        for (uint32_t y = 0; y < head_.height; y++)
            memcpy(out_.mem[buf] + size_t(y) * out_.pitch, px + size_t(y) * head_.width * 4, size_t(head_.width) * 4);
    stbi_image_free(px);
    return ok;
}

}
