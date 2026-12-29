#include <windows.h>

#include "core/hud/overlay/render_jobs.hpp"
#include "core/hud/overlay/render_jobs_logic.hpp"

#include "core/apply/moments.hpp"
#include "core/frontend/view_state.hpp"
#include "core/hud/overlay/overlay.hpp"
#include "core/hud/overlay/settings.hpp"
#include "core/live/live_hud.hpp"
#include "core/runtime/files.hpp"
#include "core/runtime/off_thread.hpp"
#include "core/runtime/runtime.hpp"
#include "core/runtime/settings.hpp"

#include <d3d12.h>
#include <dxgi1_6.h>

#include <swofty/mixin.hpp>

#include <algorithm>
#include <atomic>
#include <cstddef>
#include <cstring>
#include <map>
#include <mutex>
#include <set>
#include <string>
#include <tuple>
#include <utility>
#include <vector>

// The core's side of addon videos the launcher renders (render_jobs_logic.hpp has the contract's pure parts). An addon's
// request writes a job file; the worker reads the launcher's state files and state() answers from what it read; the
// gate record goes out from the worker, and only while a job of this launch has not settled, so a game without render
// jobs writes nothing.

namespace hud::render_jobs {

namespace {

constexpr uint64_t TICK_MS = 50, KEEP_MS = 1000, STATES_EVERY_MS = 500, ADAPTER_RETRY_MS = 2000;
constexpr size_t TOLD_MAX = 256;

struct Caller {
    std::string id, dll;
};

Caller caller(const void *from)
{
    Caller c;
    c.id = settings_addon(from, c.dll);
    return c;
}

struct Jobs {
    std::mutex lock;
    Book book;
    std::set<std::string> told;
};

// Never destroyed: the worker may still read it while the process exits.
Jobs &jobs()
{
    static Jobs *j = new Jobs;
    return *j;
}

// The game's GPU, handed from the render thread to the worker.
struct Gpu {
    std::mutex lock;
    IDXGIAdapter3 *adapter = nullptr;
    uint32_t vendor = 0, device = 0;
    const char *failed = nullptr;
};

Gpu &gpu()
{
    static Gpu *g = new Gpu;
    return *g;
}

constinit std::atomic<bool> gpu_asked{false};

void tick();

::runtime::OffThread &worker()
{
    static ::runtime::OffThread *w = new ::runtime::OffThread(tick, TICK_MS, KEEP_MS);
    return *w;
}

std::wstring jobs_dir(const std::wstring &root, const std::string &addon)
{
    return root + L"render\\jobs\\" + ::runtime::wide(addon) + L"\\";
}

void make_dirs(const std::wstring &dir)
{
    for (size_t i = dir.find_first_of(L"\\/", 3); i != std::wstring::npos; i = dir.find_first_of(L"\\/", i + 1))
        CreateDirectoryW(dir.substr(0, i).c_str(), nullptr);
}

uint64_t ticks(const FILETIME &ft) { return uint64_t(ft.dwHighDateTime) << 32 | ft.dwLowDateTime; }

// A file, not a folder, and its last write.
bool file_time(const std::wstring &path, uint64_t &time)
{
    WIN32_FILE_ATTRIBUTE_DATA a{};
    if (!GetFileAttributesExW(path.c_str(), GetFileExInfoStandard, &a) || (a.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY))
        return false;
    time = ticks(a.ftLastWriteTime);
    return true;
}

// Shares delete, so the launcher's rename of a new state file over this one goes ahead while it is read.
std::string read_shared(const std::wstring &path, size_t limit, uint64_t &time)
{
    HANDLE f = CreateFileW(path.c_str(), GENERIC_READ, FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE, nullptr,
                           OPEN_EXISTING, FILE_ATTRIBUTE_NORMAL, nullptr);
    if (f == INVALID_HANDLE_VALUE)
        return {};
    std::string out;
    LARGE_INTEGER size{};
    FILETIME written{};
    if (GetFileTime(f, nullptr, nullptr, &written) && GetFileSizeEx(f, &size) && size.QuadPart > 0 &&
        uint64_t(size.QuadPart) <= limit) {
        time = ticks(written);
        out.resize(size_t(size.QuadPart));
        DWORD got = 0;
        if (!ReadFile(f, out.data(), DWORD(out.size()), &got, nullptr) || got != out.size())
            out.clear();
    }
    CloseHandle(f);
    return out;
}

// <file>.part, then renamed over <file>.
bool write_atomic(const std::wstring &file, const void *data, size_t size, DWORD &err)
{
    std::wstring part = file + L".part";
    HANDLE f = CreateFileW(part.c_str(), GENERIC_WRITE, 0, nullptr, CREATE_ALWAYS, FILE_ATTRIBUTE_NORMAL, nullptr);
    if (f == INVALID_HANDLE_VALUE)
        return err = GetLastError(), false;
    DWORD put = 0;
    bool ok = WriteFile(f, data, DWORD(size), &put, nullptr) && put == size;
    if (!ok)
        err = GetLastError();
    CloseHandle(f);
    if (ok && !MoveFileExW(part.c_str(), file.c_str(), MOVEFILE_REPLACE_EXISTING)) {
        ok = false;
        err = GetLastError();
    }
    if (!ok)
        DeleteFileW(part.c_str());
    return ok;
}

void copy_text(char *dst, size_t cap, const std::string &src)
{
    size_t n = std::min(src.size(), cap - 1);
    if (n < src.size())
        while (n > 0 && (static_cast<unsigned char>(src[n]) & 0xc0) == 0x80)
            n--;
    memcpy(dst, src.data(), n);
    dst[n] = 0;
}

struct Read {
    bool known = false, answered = false;
    JobState s;
    std::string pack;
};

std::wstring pack_path(const std::wstring &root, const std::string &addon, const std::string &job)
{
    return root + L"cache\\render\\" + ::runtime::wide(addon) + L"\\" + ::runtime::wide(job) + L".swseq";
}

bool pack_there(const std::wstring &pack)
{
    uint64_t size = 0;
    return ::runtime::file_size(pack, &size) && size;
}

// The job as the launcher left it (seen() has the rules). Unknown without a job file. A done job's pack is where the
// data folder puts it, in the game's own path for it.
Read read_job(const std::wstring &root, const std::string &addon, const std::string &job)
{
    Read r;
    Found f;
    std::wstring dir = jobs_dir(root, addon), name = ::runtime::wide(job);
    f.job = file_time(dir + name + L".json", f.job_time);
    if (!f.job)
        return r;
    r.known = true;
    f.state = parse_state(read_shared(dir + name + L".state", STATE_FILE_MAX, f.state_time), f.s);
    r.answered = f.state;
    if (!f.state || f.s.state == SWOFTY_RENDER_DONE) {
        std::wstring pack = pack_path(root, addon, job);
        f.pack = pack_there(pack);
        r.pack = ::runtime::narrow(pack);
        f.pack_fits = r.pack.size() < sizeof(SwoftyRenderState::pack);
    }
    r.s = seen(f, sizeof(SwoftyRenderState::pack) - 1);
    if (r.s.state != SWOFTY_RENDER_DONE)
        r.pack.clear();
    return r;
}

// Under the jobs lock: takes a read and logs the job's state when it changes.
void note(Tracked &t, const Read &r, uint64_t now)
{
    if (!Book::update(t, r.s, r.pack, r.answered, now))
        return;
    if (r.s.state == SWOFTY_RENDER_DONE)
        swofty::log("[render] %s job %s: done (%u frames), pack %s (the launcher wrote %s)", t.addon.c_str(), t.job.c_str(),
                    r.s.frames, r.pack.c_str(), r.s.launcher_pack.empty() ? "no path" : r.s.launcher_pack.c_str());
    else if (r.s.state == SWOFTY_RENDER_FAILED || r.s.state == SWOFTY_RENDER_UNAVAILABLE)
        swofty::log("[render] %s job %s: %s: %s", t.addon.c_str(), t.job.c_str(), state_name(r.s.state),
                    r.s.error.empty() ? "no reason given" : r.s.error.c_str());
    else
        swofty::log("[render] %s job %s: %s", t.addon.c_str(), t.job.c_str(), state_name(r.s.state));
}

int refuse(const std::string &who, const char *call, int code, const std::string &why)
{
    Jobs &j = jobs();
    std::lock_guard<std::mutex> g(j.lock);
    if (j.told.size() < TOLD_MAX && j.told.insert(who + "\n" + call + "\n" + why).second)
        swofty::log("[render] api: %s %s -> %s: %s", who.c_str(), call,
                    code == SWOFTY_ASSET_UNAVAILABLE ? "unavailable" : "invalid", why.c_str());
    return code;
}

bool may_request(std::string &why)
{
    const auto &s = hud::overlay::settings();
    if (!s.gate)
        return why = "the overlay feature is off", false;
    if (!s.sequences)
        return why = "sequences are switched off (SWOFTY_OVERLAY_KILL)", false;
    if (::runtime::state_root().empty())
        return why = "the game has no launcher data folder", false;
    return true;
}

int rq_available()
{
    std::string why;
    return may_request(why) ? 1 : 0;
}

int request(const Caller &c, SwoftyText page, SwoftyText input, char *out, size_t cap)
{
    std::string_view pv(page.data ? page.data : "", page.data ? page.size : 0);
    std::string_view iv(input.data ? input.data : "", input.data ? input.size : 0);
    std::string who = c.id.empty() ? c.dll : c.id, why;
    if (out && cap)
        out[0] = 0;
    if (iv.size() > JOB_FILE_MAX)
        return refuse(who, "request", SWOFTY_ASSET_INVALID,
                      "the input is " + std::to_string(iv.size()) + " bytes; the job file holds at most " +
                          std::to_string(JOB_FILE_MAX));
    if (c.id.empty() || !addon_ok(c.id))
        return refuse(who, "request", SWOFTY_ASSET_INVALID, "no addon in settings.json lists " + c.dll + " under a usable id");
    if (!may_request(why))
        return refuse(who, "request", SWOFTY_ASSET_UNAVAILABLE, why);
    if (!out || cap < JOB_CHARS + 1)
        return refuse(who, "request", SWOFTY_ASSET_INVALID, "the job id buffer holds fewer than 33 bytes");
    if (!page_ok(pv, why))
        return refuse(who, "request", SWOFTY_ASSET_INVALID, why);
    size_t size = job_file_size(c.id, pv, iv);
    if (size > JOB_FILE_MAX)
        return refuse(who, "request", SWOFTY_ASSET_INVALID,
                      "the job file for " + std::string(pv) + " would be " + std::to_string(size) + " bytes; the most is " +
                          std::to_string(JOB_FILE_MAX));
    if (!json_ok(iv, INPUT_DEPTH_MAX))
        return refuse(who, "request", SWOFTY_ASSET_INVALID,
                      "the input for " + std::string(pv) + " is not JSON (UTF-8, nested at most " +
                          std::to_string(INPUT_DEPTH_MAX) + " deep, numbers that fit a double)");
    std::string id = job_id(c.id, pv, iv);
    Jobs &j = jobs();
    uint64_t now = ::runtime::OffThread::now_ms();
    bool waits = false, cached = false, full = false;
    {
        std::lock_guard<std::mutex> g(j.lock);
        Tracked *t = j.book.find(c.id, id);
        if (!Book::rewrite_due(t, now)) {
            cached = true;
            waits = !settled(t->s.state);
        } else {
            full = j.book.over_cap(c.id, t);
        }
    }
    if (full)
        return refuse(who, "request", SWOFTY_ASSET_UNAVAILABLE,
                      std::to_string(WAITING_MAX) + " jobs of this addon already wait; ask for more once one is done");
    if (!cached) {
        const std::wstring &root = ::runtime::state_root();
        std::wstring dir = jobs_dir(root, c.id), file = dir + ::runtime::wide(id) + L".json";
        std::string text = job_file(c.id, id, pv, iv);
        make_dirs(dir);
        DWORD err = 0;
        if (!write_atomic(file, text.data(), text.size(), err))
            return refuse(who, "request", SWOFTY_ASSET_UNAVAILABLE,
                          "could not write " + ::runtime::narrow(file) + " (error " + std::to_string(err) + ")");
        Read r = read_job(root, c.id, id);
        std::lock_guard<std::mutex> g(j.lock);
        auto [t, fresh] = j.book.track(c.id, id, now);
        Book::written(*t, now);
        if (fresh) {
            Book::update(*t, r.s, r.pack, r.answered, now);
            swofty::log("[render] api: %s request %s (%.*s, %zu byte(s) of input) -> %s", c.id.c_str(), id.c_str(),
                        int(pv.size()), pv.data(), iv.size(), state_name(r.s.state));
        } else {
            note(*t, r, now);
        }
        waits = !settled(t->s.state);
    }
    if (waits)
        worker().want();
    memcpy(out, id.c_str(), JOB_CHARS + 1);
    return SWOFTY_ASSET_OK;
}

int rq_request(SwoftyText page, SwoftyText input, char *out, size_t cap)
{
    return request(caller(__builtin_return_address(0)), page, input, out, cap);
}

void fill(const Tracked &t, SwoftyRenderState &full)
{
    memset(&full, 0, sizeof full);
    full.size = sizeof full;
    full.state = t.s.state;
    full.frame = t.s.frame;
    full.frames = t.s.frames;
    copy_text(full.pack, sizeof full.pack, t.pack);
    if (t.s.state == SWOFTY_RENDER_FAILED || t.s.state == SWOFTY_RENDER_UNAVAILABLE)
        copy_text(full.error, sizeof full.error, t.s.error);
}

// From what the worker last read. A job not yet in the book is read here once, and from then on the worker reads it.
int state(const Caller &c, const char *job, SwoftyRenderState *out)
{
    if (!out || out->size < offsetof(SwoftyRenderState, pack))
        return SWOFTY_ASSET_INVALID;
    if (c.id.empty() || !addon_ok(c.id) || !job || !job_ok(job))
        return SWOFTY_ASSET_INVALID;
    const std::wstring &root = ::runtime::state_root();
    if (root.empty())
        return SWOFTY_ASSET_UNAVAILABLE;
    Jobs &j = jobs();
    SwoftyRenderState full;
    uint64_t now = ::runtime::OffThread::now_ms();
    bool have = false, check = false;
    {
        std::lock_guard<std::mutex> g(j.lock);
        if (const Tracked *t = j.book.find(c.id, job)) {
            fill(*t, full);
            check = Book::pack_due(*t, now);
            have = true;
        }
    }
    if (!have) {
        Read r = read_job(root, c.id, job);
        if (!r.known)
            return SWOFTY_ASSET_INVALID;
        std::lock_guard<std::mutex> g(j.lock);
        auto [t, fresh] = j.book.track(c.id, job, now);
        if (fresh) {
            Book::update(*t, r.s, r.pack, r.answered, now);
            swofty::log("[render] api: %s state %s -> %s (not requested this launch)", c.id.c_str(), job, state_name(r.s.state));
        }
        fill(*t, full);
    }
    if (!settled(full.state) || check)
        worker().want();
    uint32_t size = out->size;
    memcpy(out, &full, std::min<size_t>(size, sizeof full));
    out->size = size;
    return SWOFTY_ASSET_OK;
}

int rq_state(const char *job, SwoftyRenderState *out) { return state(caller(__builtin_return_address(0)), job, out); }

// Deletes the job file and the launcher's state for it, so a later request starts the job afresh.
int cancel(const Caller &c, const char *job)
{
    if (c.id.empty() || !addon_ok(c.id) || !job || !job_ok(job))
        return SWOFTY_ASSET_INVALID;
    const std::wstring &root = ::runtime::state_root();
    if (root.empty())
        return SWOFTY_ASSET_UNAVAILABLE;
    std::wstring base = jobs_dir(root, c.id) + ::runtime::wide(job);
    bool deleted = DeleteFileW((base + L".json").c_str()) != 0, was;
    DeleteFileW((base + L".state").c_str());
    {
        Jobs &j = jobs();
        std::lock_guard<std::mutex> g(j.lock);
        was = j.book.erase(c.id, job);
    }
    if (deleted || was)
        swofty::log("[render] api: %s cancel %s -> ok%s", c.id.c_str(), job, deleted ? "" : " (its job file was gone)");
    return SWOFTY_ASSET_OK;
}

int rq_cancel(const char *job) { return cancel(caller(__builtin_return_address(0)), job); }

// The worker's state; only tick touches it.
struct Gate {
    bool writing = false, room_read = false, room = false, gpu_told = false, dir_made = false;
    // slow: no launcher answers (Book::unanswered); slow_told and fast_told: each said once a launch.
    bool slow = false, slow_told = false, fast_told = false;
    size_t waiting = 0;
    uint32_t seq = 0, vendor = 0, device = 0;
    uint64_t states_ms = 0, asked_ms = 0;
    DWORD write_error = 0;
    Hold hold;
    GateTimer timer;
    IDXGIAdapter3 *adapter = nullptr;
};

Gate &gate()
{
    static Gate *g = new Gate;
    return *g;
}

// Reads the state files of the jobs that have not settled, and checks the packs of done jobs every PACK_CHECK_MS;
// returns how many jobs still wait, and sets unanswered when no launcher reads them.
size_t refresh(const std::wstring &root, uint64_t now, bool &unanswered)
{
    Jobs &j = jobs();
    std::vector<std::tuple<std::string, std::string, uint64_t>> open;
    std::vector<std::tuple<std::string, std::string, std::string>> packs;
    {
        std::lock_guard<std::mutex> g(j.lock);
        open = j.book.open();
        packs = j.book.packs_due(now);
    }
    for (auto &[addon, job, written] : open) {
        Read r = read_job(root, addon, job);
        std::lock_guard<std::mutex> g(j.lock);
        Tracked *t = j.book.find(addon, job);
        if (!t || t->written_ms != written)
            continue;
        if (!r.known) {
            swofty::log("[render] %s job %s: its job file is gone; the game no longer waits for it", addon.c_str(), job.c_str());
            j.book.erase(addon, job);
            continue;
        }
        note(*t, r, now);
    }
    for (auto &[addon, job, pack] : packs) {
        bool there = pack_there(pack_path(root, addon, job));
        std::lock_guard<std::mutex> g(j.lock);
        Tracked *t = j.book.find(addon, job);
        if (!t || t->pack != pack)
            continue;
        if (!Book::pack_seen(*t, there, now))
            swofty::log("[render] %s job %s: failed: the finished pack is gone (%s); cancel and request it to make it again",
                        addon.c_str(), job.c_str(), pack.c_str());
    }
    std::lock_guard<std::mutex> g(j.lock);
    unanswered = j.book.unanswered(now);
    return j.book.waiting();
}

// Takes the adapter present() found, or asks it again every ADAPTER_RETRY_MS.
void take_gpu(Gate &g, uint64_t now)
{
    if (g.adapter)
        return;
    const char *failed = nullptr;
    {
        Gpu &p = gpu();
        std::lock_guard<std::mutex> l(p.lock);
        std::swap(g.adapter, p.adapter);
        g.vendor = p.vendor;
        g.device = p.device;
        failed = std::exchange(p.failed, nullptr);
    }
    if (g.adapter) {
        swofty::log("[render] gate: the game's GPU is %04x:%04x", unsigned(g.vendor), unsigned(g.device));
        return;
    }
    if (failed && !g.gpu_told) {
        g.gpu_told = true;
        swofty::log("[render] gate: the game's GPU is not known (%s); the record says 0 for its memory", failed);
    }
    if (!g.asked_ms || now - g.asked_ms >= ADAPTER_RETRY_MS) {
        g.asked_ms = now;
        gpu_asked.store(true, std::memory_order_relaxed);
    }
}

uint64_t unix_ms()
{
    FILETIME ft{};
    GetSystemTimeAsFileTime(&ft);
    uint64_t t = ticks(ft);
    constexpr uint64_t EPOCH = 116444736000000000ull;
    return t >= EPOCH ? (t - EPOCH) / 10000 : 0;
}

void stop(Gate &g)
{
    g.writing = false;
    g.slow = false;
    g.timer = GateTimer{};
    g.hold = Hold{};
    gpu_asked.store(false, std::memory_order_relaxed);
    IDXGIAdapter3 *late = nullptr;
    {
        Gpu &p = gpu();
        std::lock_guard<std::mutex> l(p.lock);
        late = std::exchange(p.adapter, nullptr);
        p.failed = nullptr;
    }
    if (late)
        late->Release();
    if (g.adapter)
        g.adapter->Release();
    g.adapter = nullptr;
    g.vendor = g.device = 0;
    g.asked_ms = 0;
    g.gpu_told = false;
    swofty::log("[render] gate: stopped; no job of this game waits");
}

void tick()
{
    Gate &g = gate();
    const std::wstring &root = ::runtime::state_root();
    if (root.empty())
        return;
    uint64_t now = ::runtime::OffThread::now_ms();
    if (!g.writing || now - g.states_ms >= STATES_EVERY_MS) {
        bool unanswered = false;
        g.waiting = refresh(root, now, unanswered);
        g.states_ms = now;
        if (unanswered && !g.slow && !std::exchange(g.slow_told, true))
            swofty::log("[render] gate: no launcher has answered for %llu s; the record goes out every %llu s until one does",
                        static_cast<unsigned long long>(UNANSWERED_MS / 1000),
                        static_cast<unsigned long long>(GATE_SLOW_MS / 1000));
        if (!unanswered && g.slow && !std::exchange(g.fast_told, true))
            swofty::log("[render] gate: the launcher answered; the record goes out every %llu ms again",
                        static_cast<unsigned long long>(GATE_EVERY_MS));
        g.slow = unanswered;
    }
    if (!g.waiting) {
        if (g.writing)
            stop(g);
        return;
    }
    worker().want();
    std::wstring dir = root + L"render\\";
    if (!g.writing) {
        g.writing = true;
        swofty::log("[render] gate: writing %sgate while %zu job(s) of this game wait", ::runtime::narrow(dir).c_str(),
                    g.waiting);
    }
    take_gpu(g, now);
    namespace lh = swofty_core::live::hud;
    bool seen = frontend::view::flow_seen();
    uint32_t view = frontend::view::current().flags;
    lh::Shown h = lh::from_view(seen, view, frontend::view::pause_reasons());
    if (!g.room_read) {
        g.room = swofty_core::apply::moments::room_boot();
        g.room_read = true;
    }
    uint32_t flags = gate_flags(h.known, h.hidden_by, view, g.room || ::runtime::online_career_in_room());
    uint32_t held = g.hold.step(flags, now);
    if (!g.timer.due(flags, now, g.slow ? GATE_SLOW_MS : GATE_EVERY_MS))
        return;
    GateRecord rec{};
    rec.pid = GetCurrentProcessId();
    rec.seq = g.seq + 1;
    rec.unix_ms = unix_ms();
    rec.flags = flags;
    rec.held_ms = held;
    DXGI_QUERY_VIDEO_MEMORY_INFO m{};
    if (g.adapter && !hud::overlay::overlay.lost_once.load() &&
        SUCCEEDED(g.adapter->QueryVideoMemoryInfo(0, DXGI_MEMORY_SEGMENT_GROUP_LOCAL, &m))) {
        rec.gpu_budget = m.Budget;
        rec.gpu_usage = m.CurrentUsage;
    }
    rec.vendor = g.vendor;
    rec.device = g.device;
    uint8_t bytes[GATE_BYTES];
    encode_gate(rec, bytes);
    if (!g.dir_made) {
        make_dirs(dir);
        g.dir_made = true;
    }
    DWORD err = 0;
    bool ok = write_atomic(dir + L"gate", bytes, sizeof bytes, err);
    g.timer.wrote(ok, flags, now);
    if (ok) {
        g.seq = rec.seq;
        g.write_error = 0;
        return;
    }
    g.dir_made = false;
    if (err != g.write_error) {
        g.write_error = err;
        swofty::log("[render] gate: could not write %sgate (error %lu); the launcher renders nothing until it can",
                    ::runtime::narrow(dir).c_str(), static_cast<unsigned long>(err));
    }
}

const SwoftyRender render_table = {sizeof(SwoftyRender), SWOFTY_RENDER_VERSION, rq_available, rq_request, rq_state, rq_cancel};

}

void present(IDXGISwapChain3 *sc)
{
    if (!sc || !gpu_asked.load(std::memory_order_relaxed) || !gpu_asked.exchange(false, std::memory_order_relaxed))
        return;
    const char *failed = nullptr;
    IDXGIFactory4 *factory = nullptr;
    ID3D12CommandQueue *queue = nullptr;
    ID3D12Device *dev = nullptr;
    IDXGIAdapter3 *a = nullptr;
    DXGI_ADAPTER_DESC1 d{};
    if (FAILED(sc->GetParent(IID_PPV_ARGS(&factory))) || !factory)
        failed = "the game's swap chain gave no IDXGIFactory4";
    else if (FAILED(sc->GetDevice(IID_PPV_ARGS(&queue))) || !queue || FAILED(queue->GetDevice(IID_PPV_ARGS(&dev))) || !dev)
        failed = "the game's swap chain gave no D3D12 device";
    else if (FAILED(factory->EnumAdapterByLuid(dev->GetAdapterLuid(), IID_PPV_ARGS(&a))) || !a)
        failed = "DXGI has no IDXGIAdapter3 for the device's adapter";
    else if (FAILED(a->GetDesc1(&d)))
        d = DXGI_ADAPTER_DESC1{};
    if (dev)
        dev->Release();
    if (queue)
        queue->Release();
    if (factory)
        factory->Release();
    Gpu &p = gpu();
    IDXGIAdapter3 *old = nullptr;
    {
        std::lock_guard<std::mutex> l(p.lock);
        old = std::exchange(p.adapter, a);
        p.vendor = d.VendorId;
        p.device = d.DeviceId;
        p.failed = failed;
    }
    if (old)
        old->Release();
}

}

extern "C" __declspec(dllexport) const SwoftyRender *SwoftyCoreRender(void) { return &hud::render_jobs::render_table; }
