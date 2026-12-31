// Host test for hud::seq::Player (src/core/hud/overlay/seq_player.cpp): packs of flat grey 1920x1080 baseline JPEGs
// whose grey level names the frame, played by the real decoder thread against a test clock. run_seq_player_test.sh.
//
// The clock is the caller's (Player::pick takes the time), and the runs under sanitizers share a CI runner, so no check
// depends on how fast the machine is: the clock stands still until the decoder has done what the check is about, and a
// slow decoder is one whose reads the test lets through one at a time. A pick that waited for the decoder would never
// return from such a test. play_file() alone, run by hand on a real pack, measures real time.
#include "core/hud/overlay/seq_player.hpp"

#include <algorithm>
#include <atomic>
#include <chrono>
#include <condition_variable>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <mutex>
#include <string>
#include <thread>
#include <vector>

using namespace hud::seq;
using Bytes = std::vector<uint8_t>;
using Clock = std::chrono::steady_clock;

namespace {

int failures = 0, checks = 0;

void expect(bool ok, const std::string &what)
{
    checks++;
    if (!ok) {
        failures++;
        std::printf("FAIL %s\n", what.c_str());
    }
}

// ----- a baseline JPEG of one flat grey: every 8x8 block has only its DC coefficient ----------------------------

struct Bits {
    Bytes out;
    uint32_t acc = 0;
    int n = 0;
    void put(uint32_t code, int len)
    {
        for (int i = len - 1; i >= 0; i--) {
            acc = (acc << 1) | ((code >> i) & 1);
            if (++n == 8) {
                out.push_back(uint8_t(acc));
                if (acc == 0xFF)
                    out.push_back(0);
                acc = 0;
                n = 0;
            }
        }
    }
    void flush()
    {
        while (n)
            put(1, 1);
    }
};

// The standard luminance DC table (ITU T.81 K.3): code lengths 2,3,3,3,3,3,4,5,6,7,8,9 for categories 0..11.
const uint8_t DC_BITS[16] = {0, 1, 5, 1, 1, 1, 1, 1, 1, 0, 0, 0, 0, 0, 0, 0};
const uint8_t DC_VALS[12] = {0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11};
// An AC table with the end of block (0x00) as its only code, one bit long.
const uint8_t AC_BITS[16] = {1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0};

void dc_code(int category, uint32_t &code, int &len)
{
    uint32_t c = 0;
    int k = 0;
    for (int l = 1; l <= 16; l++) {
        for (int i = 0; i < DC_BITS[l - 1]; i++, k++) {
            if (DC_VALS[k] == category) {
                code = c;
                len = l;
                return;
            }
            c++;
        }
        c <<= 1;
    }
}

void put_diff(Bits &b, int diff)
{
    int mag = diff < 0 ? -diff : diff, cat = 0;
    while (mag >> cat)
        cat++;
    uint32_t code = 0;
    int len = 0;
    dc_code(cat, code, len);
    b.put(code, len);
    if (cat)
        b.put(uint32_t(diff < 0 ? diff + (1 << cat) - 1 : diff), cat);
}

void seg(Bytes &o, uint8_t marker, const Bytes &body)
{
    o.push_back(0xFF);
    o.push_back(marker);
    o.push_back(uint8_t((body.size() + 2) >> 8));
    o.push_back(uint8_t(body.size() + 2));
    o.insert(o.end(), body.begin(), body.end());
}

Bytes flat_jpeg(uint8_t grey, uint32_t w = 1920, uint32_t h = 1080)
{
    Bytes o{0xFF, 0xD8};
    Bytes dqt{0};
    dqt.insert(dqt.end(), 64, 1);
    seg(o, 0xDB, dqt);
    Bytes sof{8, uint8_t(h >> 8), uint8_t(h), uint8_t(w >> 8), uint8_t(w), 3, 1, 0x11, 0, 2, 0x11, 0, 3, 0x11, 0};
    seg(o, 0xC0, sof);
    Bytes dht{0x00};
    dht.insert(dht.end(), DC_BITS, DC_BITS + 16);
    dht.insert(dht.end(), DC_VALS, DC_VALS + 12);
    dht.push_back(0x10);
    dht.insert(dht.end(), AC_BITS, AC_BITS + 16);
    dht.push_back(0x00);
    seg(o, 0xC4, dht);
    seg(o, 0xDA, {3, 1, 0x00, 2, 0x00, 3, 0x00, 0, 63, 0});
    // A flat block's DC coefficient is 8 x (level - 128) with a quantiser of 1.
    int dc[3] = {8 * (int(grey) - 128), 0, 0}, pred[3] = {0, 0, 0};
    Bits b;
    uint32_t blocks = ((w + 7) / 8) * ((h + 7) / 8);
    for (uint32_t i = 0; i < blocks; i++)
        for (int c = 0; c < 3; c++) {
            put_diff(b, dc[c] - pred[c]);
            pred[c] = dc[c];
            b.put(0, 1);
        }
    b.flush();
    o.insert(o.end(), b.out.begin(), b.out.end());
    o.push_back(0xFF);
    o.push_back(0xD9);
    return o;
}

uint8_t level_of(int32_t frame, int base) { return uint8_t(base + (frame % 90) * 2); }

// ----- packs -----------------------------------------------------------------------------------------------------

void put32(Bytes &b, size_t at, uint32_t v)
{
    for (int i = 0; i < 4; i++)
        b[at + i] = uint8_t(v >> (8 * i));
}

void put64(Bytes &b, size_t at, uint64_t v)
{
    for (int i = 0; i < 8; i++)
        b[at + i] = uint8_t(v >> (8 * i));
}

Bytes make_pack(const std::vector<Bytes> &frames)
{
    uint32_t count = uint32_t(frames.size());
    uint64_t data = HEADER_SIZE + INDEX_ENTRY * count, total = data;
    for (const Bytes &f : frames)
        total += f.size();
    Bytes out(data, 0);
    memcpy(out.data(), MAGIC.data(), MAGIC.size());
    put32(out, 8, 64);
    put32(out, 12, 1920);
    put32(out, 16, 1080);
    put32(out, 20, 50);
    put32(out, 24, 1);
    put32(out, 28, count);
    put64(out, 40, 64);
    put64(out, 48, data);
    put64(out, 56, total);
    uint64_t at = data;
    for (uint32_t i = 0; i < count; i++) {
        put64(out, 64 + 16 * i, at);
        put32(out, 64 + 16 * i + 8, uint32_t(frames[i].size()));
        put32(out, 64 + 16 * i + 12, crc32(frames[i].data(), frames[i].size()));
        at += frames[i].size();
    }
    for (const Bytes &f : frames)
        out.insert(out.end(), f.begin(), f.end());
    return out;
}

Bytes video(int frames, int base, int corrupt = -1)
{
    std::vector<Bytes> fs;
    for (int i = 0; i < frames; i++)
        fs.push_back(flat_jpeg(level_of(i, base)));
    Bytes pack = make_pack(fs);
    if (corrupt >= 0) {
        uint64_t at = 0;
        memcpy(&at, &pack[64 + 16 * size_t(corrupt)], 8);
        pack[at + 100] ^= 0x55;
    }
    return pack;
}

// Reads from memory; can hold every read until the test lets it through, or start failing (the file deleted) or end
// early (the file cut short).
struct MemSource : Source {
    const Bytes *data;
    std::atomic<bool> gone{false};
    std::atomic<uint64_t> cut{UINT64_MAX};
    std::atomic<int> arrived{0};
    std::mutex m;
    std::condition_variable cv;
    bool gated = false;
    int permits = 0;
    explicit MemSource(const Bytes *d) : data(d) {}
    void hold_reads()
    {
        std::lock_guard<std::mutex> g(m);
        gated = true;
    }
    void let_one_through()
    {
        std::lock_guard<std::mutex> g(m);
        permits++;
        cv.notify_all();
    }
    void let_all_through()
    {
        std::lock_guard<std::mutex> g(m);
        gated = false;
        cv.notify_all();
    }
    uint64_t size() override { return data->size(); }
    bool read_at(uint64_t offset, void *dst, size_t n) override
    {
        {
            std::unique_lock<std::mutex> lk(m);
            if (gated) {
                arrived++;
                cv.wait(lk, [this] { return !gated || permits > 0; });
                if (gated)
                    permits--;
            }
        }
        if (gone.load() || offset > data->size() || n > data->size() - offset || offset + n > cut.load())
            return false;
        memcpy(dst, data->data() + offset, n);
        return true;
    }
};

struct Out {
    std::vector<Bytes> mem;
    std::atomic<uint64_t> completed{UINT64_MAX};
    Out() : mem(BUFS, Bytes(size_t(1920) * 1080 * 4)) {}
    Buffers buffers()
    {
        Buffers b;
        for (int i = 0; i < BUFS; i++)
            b.mem[i] = mem[i].data();
        b.pitch = 1920 * 4;
        b.gpu_done = [this](uint64_t v) { return completed.load() >= v; };
        return b;
    }
    // The grey level at a pixel in the middle of a buffer.
    int level(int buf) const { return mem[size_t(buf)][(size_t(540) * 1920 + 960) * 4]; }
};

// Real time, for play_file().
uint64_t now_us(Clock::time_point t0)
{
    return uint64_t(std::chrono::duration_cast<std::chrono::microseconds>(Clock::now() - t0).count());
}

// Waits for something the decoder thread does. The limit only ends a run whose decoder is stuck.
template <class F> bool until(F done)
{
    auto end = Clock::now() + std::chrono::seconds(60);
    while (!done()) {
        if (Clock::now() > end)
            return false;
        std::this_thread::sleep_for(std::chrono::milliseconds(1));
    }
    return true;
}

bool reaches(Player &p, State s)
{
    return until([&] { return p.status().state == s; });
}

// The test clock: the packs run at 50 frames a second, the renderer presents at about 144 Hz.
constexpr uint64_t FRAME_US = 20000, PRESENT_US = 6944;

uint64_t at(int frame) { return uint64_t(frame) * FRAME_US; }

// Picks at the same time until the decoder has delivered that frame.
bool picks_frame(Player &p, uint64_t t, int32_t frame, Pick &k)
{
    return until([&] {
        k = p.pick(t);
        return k.frame == frame;
    });
}

struct Run {
    bool arrived = true, monotonic = true, content_ok = true;
    int32_t last = -1;
    uint64_t ended_at_us = 0;
};

// Presents from play until end_us on a clock that stands still until the frame it wants is there, so the decoder is
// never late, and checks each pick's buffer holds that frame's grey.
Run present(Player &p, Out &o, int base, uint64_t end_us, uint64_t fence_from = 0)
{
    Run r;
    int32_t last_frame = int32_t(p.header().count) - 1;
    p.play();
    uint64_t fence = fence_from;
    for (uint64_t t = 0; t <= end_us; t += PRESENT_US) {
        Pick k;
        if (!picks_frame(p, t, std::min(last_frame, int32_t(t / FRAME_US)), k)) {
            r.arrived = false;
            break;
        }
        if (k.frame < r.last)
            r.monotonic = false;
        if (std::abs(o.level(k.buf) - int(level_of(k.frame, base))) > 2)
            r.content_ok = false;
        r.last = k.frame;
        if (fence_from)
            p.used(k.buf, ++fence);
        if (!r.ended_at_us && p.status().state == State::ended)
            r.ended_at_us = t;
    }
    return r;
}

// The first present at or after the video's length.
uint64_t first_present_after(int frames) { return (at(frames) + PRESENT_US - 1) / PRESENT_US * PRESENT_US; }

std::unique_ptr<Player> opened(const Bytes &pack, MemSource **src = nullptr)
{
    auto s = std::make_unique<MemSource>(&pack);
    if (src)
        *src = s.get();
    auto p = std::make_unique<Player>();
    std::string why;
    expect(p->open(std::move(s), why), "open: " + why);
    return p;
}

void test_open_refuses()
{
    Bytes junk(4096, 0x42);
    Player p;
    std::string why;
    expect(!p.open(std::make_unique<MemSource>(&junk), why) && !why.empty(), "junk refused");
    Bytes pack = video(3, 20);
    Bytes cut(pack.begin(), pack.begin() + 70);
    Player q;
    expect(!q.open(std::make_unique<MemSource>(&cut), why), "pack cut inside its index refused");
    Player r;
    expect(!r.open(nullptr, why), "no source refused");
}

void test_preroll_and_on_time()
{
    Bytes pack = video(100, 20);
    Out o;
    auto p = opened(pack);
    p->start(o.buffers());
    expect(reaches(*p, State::ready), "first frame ready before play");
    Pick first = p->pick(0);
    expect(first.buf >= 0 && first.frame == 0 && o.level(first.buf) == level_of(0, 20), "first frame shown before play");
    Run r = present(*p, o, 20, at(115));
    Status s = p->status();
    expect(r.arrived, "every frame the clock wants is delivered");
    expect(r.monotonic, "frames never go back");
    expect(r.content_ok, "each pick's buffer holds that frame");
    expect(r.last == 99, "last frame reached (" + std::to_string(r.last) + ")");
    expect(r.ended_at_us == first_present_after(100), "ended on time (" + std::to_string(r.ended_at_us) + " us)");
    expect(s.dropped == 0 && s.bad == 0, "no frame dropped at full speed (" + std::to_string(s.dropped) + ")");
}

// A decoder that takes three frames' time for each one: the clock moves three frames while a read is held, then the
// read is let through.
void test_slow_decoder_ends_on_time()
{
    Bytes pack = video(50, 40);
    Out o;
    MemSource *src;
    auto p = opened(pack, &src);
    src->hold_reads();
    p->start(o.buffers());
    int reads = 1;
    expect(until([&] { return src->arrived >= reads; }), "slow: the first read starts");
    // Ends once the decoder is inside its next read, so what it decoded before is delivered.
    auto decode_one = [&] {
        reads++;
        src->let_one_through();
        return until([&] { return src->arrived >= reads; });
    };
    expect(decode_one() && p->status().state == State::ready, "slow: first frame ready");
    p->play();
    Pick k = p->pick(0);
    bool in_step = k.frame == 0, right = k.buf >= 0 && o.level(k.buf) == level_of(0, 40);
    int32_t shown = 0;
    auto take = [&](uint64_t t, int32_t frame) {
        Pick got = p->pick(t);
        in_step &= got.frame == frame;
        right &= got.buf >= 0 && o.level(got.buf) == level_of(got.frame, 40);
    };
    for (int f = 3; f <= 48; f += 3) {
        for (int i = f - 2; i <= f; i++)
            take(at(i), shown);
        in_step &= decode_one();
        shown = f == 3 ? 1 : f - 3;
        take(at(f), shown);
    }
    expect(p->status().state == State::playing, "slow: still playing before its length");
    take(at(50), 45);
    expect(p->status().state == State::ended, "slow: ended on time, the decoder behind");
    in_step &= decode_one();
    take(at(50), 48);
    src->let_all_through();
    expect(picks_frame(*p, at(50), 49, k), "slow: the last frame still comes");
    Status s = p->status();
    expect(in_step, "slow: a pick shows the newest decoded frame without waiting for the decoder");
    expect(right, "slow: each pick's buffer holds that frame");
    expect(s.dropped == 31, "slow: late frames dropped and counted (" + std::to_string(s.dropped) + " of 50)");
}

void test_gpu_fence_holds_buffers()
{
    Bytes pack = video(60, 30);
    Out o;
    o.completed = 0;
    auto p = opened(pack);
    p->start(o.buffers());
    expect(reaches(*p, State::ready), "fence: ready");
    // Every buffer picked is in use by a list that has not completed: none of them may be written again.
    p->play();
    std::vector<std::pair<int, int>> held;
    uint64_t fence = 0;
    Pick k;
    for (int f = 0; f < BUFS; f++) {
        if (!picks_frame(*p, at(f), f, k))
            break;
        p->used(k.buf, ++fence);
        held.push_back({k.buf, o.level(k.buf)});
    }
    expect(held.size() == size_t(BUFS), "fence: a frame in every buffer");
    p->pick(at(10));
    // Time for a decoder that would write anyway to do it.
    std::this_thread::sleep_for(std::chrono::milliseconds(200));
    expect(p->pick(at(10)).frame == BUFS - 1, "fence: no further frame while the GPU reads every buffer");
    bool untouched = true;
    for (auto &h : held)
        untouched &= o.level(h.first) == h.second;
    expect(untouched, "fence: no buffer the GPU still reads was written");
    o.completed = UINT64_MAX;
    bool went_on = picks_frame(*p, at(10), 10, k);
    expect(went_on && o.level(k.buf) == level_of(10, 30), "fence: playback goes on once the GPU is done");
}

void test_file_gone_and_cut()
{
    for (int mode = 0; mode < 2; mode++) {
        const char *what = mode ? "cut short" : "deleted";
        Bytes pack = video(100, 20);
        Out o;
        MemSource *src;
        auto p = opened(pack, &src);
        p->start(o.buffers());
        expect(reaches(*p, State::ready), std::string(what) + ": ready");
        p->play();
        uint64_t t = 0;
        bool failed = until([&] {
            if (p->status().state == State::failed)
                return true;
            p->pick(t);
            if (t < at(75))
                t += FRAME_US;
            if (t >= at(15)) {
                if (mode)
                    src->cut = pack.size() / 2;
                else
                    src->gone = true;
            }
            return false;
        });
        expect(failed, std::string(what) + ": the sequence fails");
        expect(p->pick(t).buf < 0, std::string(what) + ": nothing drawn once failed");
        expect(p->status().bad == Player::MAX_BAD, std::string(what) + ": after MAX_BAD bad frames");
        expect(until([&] { return p->stopped(); }), std::string(what) + ": the decoder ends by itself");
        p->stop();
        p->join();
    }
}

void test_one_bad_frame_is_skipped()
{
    Bytes pack = video(50, 20, 10);
    Out o;
    auto p = opened(pack);
    p->start(o.buffers());
    expect(reaches(*p, State::ready), "bad frame: ready");
    p->play();
    bool delivered = true, right = true;
    for (int f = 0; f < 50; f++) {
        Pick k;
        if (f == 10) {
            p->pick(at(f));
            delivered &= until([&] { return p->status().bad == 1; });
            continue;
        }
        if (!picks_frame(*p, at(f), f, k)) {
            delivered = false;
            break;
        }
        right &= std::abs(o.level(k.buf) - int(level_of(f, 20))) <= 2;
    }
    p->pick(at(50));
    Status s = p->status();
    expect(delivered && right, "bad frame: found and skipped, every other frame shown");
    expect(s.state == State::ended && s.bad == 1 && s.frame == 49, "bad frame: video ends on its last frame");
    expect(s.dropped == 1, "bad frame: counted as dropped (" + std::to_string(s.dropped) + ")");
}

void test_stop_while_decoding()
{
    Bytes pack = video(10, 20);
    Out o;
    MemSource *src;
    auto p = opened(pack, &src);
    src->hold_reads();
    p->start(o.buffers());
    expect(until([&] { return src->arrived >= 1; }), "the decoder is inside a read");
    // A stop that waited for the decoder would never return: the read is held until after it.
    p->stop();
    expect(!p->stopped(), "stop does not wait: the decoder is still in its read");
    src->let_all_through();
    expect(until([&] { return p->stopped(); }), "decoder ends after its frame");
    expect(p->pick(0).buf < 0, "nothing drawn after stop");
    p->join();
    Out other;
    auto failed = opened(pack, &src);
    src->hold_reads();
    failed->start(other.buffers());
    expect(until([&] { return src->arrived >= 1; }), "the decoder is inside a read again");
    failed->stop(true);
    expect(reap(false, true, true, failed->stopped()) == Reap::nothing, "failed: buffers stay while the decoder runs");
    expect(reap(true, true, true, failed->stopped()) == Reap::nothing, "closed: it stays while the decoder runs");
    src->let_all_through();
    expect(until([&] { return failed->stopped(); }), "the failed decoder ends");
    expect(reap(false, true, true, failed->stopped()) == Reap::buffers, "failed: the buffers go once it has ended");
    expect(reap(false, true, false, failed->stopped()) == Reap::nothing, "failed: and only once");
    expect(reap(true, true, false, failed->stopped()) == Reap::sequence, "a failed sequence still closes");
    expect(reap(false, false, true, true) == Reap::nothing, "a playing sequence keeps everything");
    failed->join();
    Player q;
    q.stop(true);
    expect(q.status().state == State::failed && q.stopped(), "lost before start: failed, nothing running");
}

void test_two_at_once()
{
    Bytes a = video(75, 20), b = video(75, 120);
    Out oa, ob;
    auto pa = opened(a), pb = opened(b);
    pa->start(oa.buffers());
    pb->start(ob.buffers());
    expect(reaches(*pa, State::ready) && reaches(*pb, State::ready), "two: both ready");
    Run ra, rb;
    std::thread other([&] { rb = present(*pb, ob, 120, at(85)); });
    ra = present(*pa, oa, 20, at(85));
    other.join();
    expect(ra.arrived && rb.arrived, "two: every frame the clock wants is delivered");
    expect(ra.content_ok && rb.content_ok && ra.monotonic && rb.monotonic, "two: each shows its own frames");
    expect(ra.last == 74 && rb.last == 74, "two: both reach their last frame");
    expect(ra.ended_at_us == first_present_after(75) && rb.ended_at_us == first_present_after(75), "two: both end on time");
    expect(pa->status().dropped == 0 && pb->status().dropped == 0, "two: no frame dropped");
}

// Returns only if destroying a running player ends its decoder.
void test_destroy_running()
{
    Bytes pack = video(40, 20);
    Out o;
    auto p = opened(pack);
    p->start(o.buffers());
    p->play();
    p->pick(0);
    p.reset();
}

// A pack on disk, read the way the core reads it: positioned reads from one open file.
struct FileSource : Source {
    FILE *f;
    explicit FileSource(const char *path) : f(std::fopen(path, "rb")) {}
    ~FileSource() override
    {
        if (f)
            std::fclose(f);
    }
    uint64_t size() override
    {
        if (!f || std::fseek(f, 0, SEEK_END))
            return 0;
        long n = std::ftell(f);
        return n < 0 ? 0 : uint64_t(n);
    }
    bool read_at(uint64_t offset, void *dst, size_t n) override
    {
        return f && !std::fseek(f, long(offset), SEEK_SET) && std::fread(dst, 1, n, f) == n;
    }
};

// Plays a real pack in real time at about 144 Hz with the GPU two presents behind, as the overlay would: every frame
// decodes, the video ends on time, and few frames drop on one decoder thread.
int play_file(const char *path)
{
    Player p;
    std::string why;
    if (!p.open(std::make_unique<FileSource>(path), why)) {
        std::printf("%s: %s\n", path, why.c_str());
        return 1;
    }
    Out o;
    p.start(o.buffers());
    auto ready_at = Clock::now();
    bool ready = reaches(p, State::ready);
    double preroll_ms = std::chrono::duration<double, std::milli>(Clock::now() - ready_at).count();
    const Header &h = p.header();
    double length_s = double(h.count) * h.fps_den / h.fps_num;
    auto t0 = Clock::now();
    p.play();
    uint64_t fence = 0, prev = 0;
    double max_pick_us = 0, max_gap_s = 0, ended_at_s = -1;
    std::vector<uint64_t> in_flight;
    while (now_us(t0) < uint64_t((length_s + 0.5) * 1e6)) {
        auto a = Clock::now();
        uint64_t t = now_us(t0);
        max_gap_s = std::max(max_gap_s, double(t - prev) / 1e6);
        prev = t;
        Pick k = p.pick(t);
        max_pick_us = std::max(max_pick_us, std::chrono::duration<double, std::micro>(Clock::now() - a).count());
        if (k.buf >= 0)
            p.used(k.buf, ++fence);
        o.completed.store(fence >= 2 ? fence - 2 : 0);
        if (ended_at_s < 0 && p.status().state == State::ended)
            ended_at_s = double(now_us(t0)) / 1e6;
        std::this_thread::sleep_for(std::chrono::microseconds(6900));
    }
    Status st = p.status();
    p.stop();
    p.join();
    std::printf("%s: %u frames (%.2f s), ready %s after %.0f ms, ended at %.3f s, dropped %u, bad %u, longest pick %.0f us, "
                "longest gap %.3f s\n",
                path, h.count, length_s, ready ? "yes" : "NO", preroll_ms, ended_at_s, st.dropped, st.bad, max_pick_us,
                max_gap_s);
    bool ok = ready && st.bad == 0 && ended_at_s >= length_s - 0.001 && ended_at_s <= length_s + max_gap_s + 0.03 &&
              st.dropped * 20 <= h.count;
    std::printf("%s\n", ok ? "ok" : "FAILED: not ready, a bad frame, late, or more than 5% dropped");
    return ok ? 0 : 1;
}

}

int main(int argc, char **argv)
{
    if (argc > 1)
        return play_file(argv[1]);
    Bytes one = flat_jpeg(77);
    expect(check_frame(one.data(), one.size(), crc32(one.data(), one.size()), 1920, 1080) == FrameError::ok,
           "the test's JPEG passes the frame checks");
    test_open_refuses();
    test_preroll_and_on_time();
    test_slow_decoder_ends_on_time();
    test_gpu_fence_holds_buffers();
    test_file_gone_and_cut();
    test_one_bad_frame_is_skipped();
    test_stop_while_decoding();
    test_two_at_once();
    test_destroy_running();
    std::printf("seq_player_test: %d checks, %d failures\n", checks, failures);
    return failures ? 1 : 0;
}
