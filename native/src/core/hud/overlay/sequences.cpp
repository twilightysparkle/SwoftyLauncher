#include "core/hud/overlay/sequences.hpp"

#include "core/frontend/view_state.hpp"
#include "core/hud/overlay/overlay.hpp"
#include "core/hud/overlay/renderer.hpp"
#include "core/hud/overlay/seq_view.hpp"
#include "core/hud/overlay/settings.hpp"
#include "core/live/live_hud.hpp"
#include "core/render/d3d12/filled_texture.hpp"

#include <swofty/mixin.hpp>

#include <algorithm>
#include <chrono>
#include <cstring>

namespace hud::overlay {

namespace {

constexpr DXGI_FORMAT FORMAT = DXGI_FORMAT_R8G8B8A8_UNORM;

// Reads a pack through a handle that lets the launcher delete the file meanwhile (reads go on from the open handle).
// A file another process cuts short reads as missing frames.
class FileSource : public hud::seq::Source {
public:
    explicit FileSource(const std::wstring &path)
        : h_(CreateFileW(path.c_str(), GENERIC_READ, FILE_SHARE_READ | FILE_SHARE_DELETE, nullptr, OPEN_EXISTING,
                         FILE_ATTRIBUTE_NORMAL, nullptr))
    {
    }
    ~FileSource() override
    {
        if (ok())
            CloseHandle(h_);
    }
    FileSource(const FileSource &) = delete;
    FileSource &operator=(const FileSource &) = delete;

    bool ok() const { return h_ != INVALID_HANDLE_VALUE; }

    uint64_t size() override
    {
        LARGE_INTEGER s{};
        return ok() && GetFileSizeEx(h_, &s) ? uint64_t(s.QuadPart) : 0;
    }

    bool read_at(uint64_t offset, void *dst, size_t n) override
    {
        if (!ok() || n > MAXDWORD)
            return false;
        OVERLAPPED o{};
        o.Offset = DWORD(offset);
        o.OffsetHigh = DWORD(offset >> 32);
        DWORD got = 0;
        return ReadFile(h_, dst, DWORD(n), &got, &o) && got == n;
    }

private:
    HANDLE h_;
};

uint64_t now_us()
{
    using namespace std::chrono;
    return uint64_t(duration_cast<microseconds>(steady_clock::now().time_since_epoch()).count());
}

D3D12_RESOURCE_DESC texture_desc(const hud::seq::Header &h)
{
    D3D12_RESOURCE_DESC rd{};
    rd.Dimension = D3D12_RESOURCE_DIMENSION_TEXTURE2D;
    rd.Width = h.width;
    rd.Height = h.height;
    rd.DepthOrArraySize = 1;
    rd.MipLevels = 1;
    rd.Format = FORMAT;
    rd.SampleDesc.Count = 1;
    return rd;
}

UINT descriptor_of(UINT group, UINT slot) { return TEX_MAX + group * MAX_SLOTS + slot; }

}

struct Sequences::Seq {
    std::string owner, key;
    // The registry slot the id draws from: its batches sample texture image + 1.
    int image = -1;
    UINT group = 0;
    hud::seq::Player player;
    ID3D12Resource *upload[hud::seq::BUFS] = {};
    ID3D12Resource *tex[MAX_SLOTS] = {};
    // The frame each texture holds plus one, 0 for none.
    int32_t tex_frame[MAX_SLOTS] = {};
    bool readable[MAX_SLOTS] = {};
    D3D12_PLACED_SUBRESOURCE_FOOTPRINT fp{};
    bool gpu = false, gpu_failed = false, closing = false;
};

bool Sequences::enabled() { return settings().sequences; }

UINT Sequences::descriptors() { return enabled() ? SEQ_GROUPS * MAX_SLOTS : 0; }

int Sequences::open(const std::string &owner, const std::string &key, const std::wstring &path, std::string &why)
{
    auto s = std::make_unique<Seq>();
    auto src = std::make_unique<FileSource>(path);
    if (!src->ok())
        return why = "the file could not be opened", SWOFTY_ASSET_INVALID;
    if (!s->player.open(std::move(src), why))
        return SWOFTY_ASSET_INVALID;
    s->owner = owner;
    s->key = key;
    std::lock_guard<std::mutex> g(lock_);
    bool used[SEQ_GROUPS] = {};
    UINT open = 0;
    for (auto &o : seqs_) {
        used[o->group] = true;
        if (o->closing)
            continue;
        open++;
        if (o->key == key)
            return why = "a sequence under this id is open; close it first", SWOFTY_ASSET_INVALID;
    }
    if (open >= SEQ_MAX)
        return why = "two sequences are open already", SWOFTY_ASSET_INVALID;
    UINT group = 0;
    while (group < SEQ_GROUPS && used[group])
        group++;
    if (group == SEQ_GROUPS)
        return why = "the sequences closed since the last frame are not freed yet; open it again next frame",
               SWOFTY_ASSET_INVALID;
    {
        std::lock_guard<std::mutex> r(overlay.reg_lock);
        s->image = overlay.reg.set_sequence(key, s->player.header().width, s->player.header().height);
    }
    if (s->image < 0)
        return why = "the overlay holds its most images already", SWOFTY_ASSET_INVALID;
    s->group = group;
    seqs_.push_back(s.release());
    live_.store(unsigned(seqs_.size()));
    return SWOFTY_ASSET_OK;
}

int Sequences::play(const std::string &key)
{
    std::lock_guard<std::mutex> g(lock_);
    for (auto &s : seqs_)
        if (!s->closing && s->key == key) {
            s->player.play();
            return SWOFTY_ASSET_OK;
        }
    return SWOFTY_ASSET_INVALID;
}

int Sequences::state(const std::string &key, SwoftySequenceState *out)
{
    std::lock_guard<std::mutex> g(lock_);
    for (auto &s : seqs_) {
        if (s->closing || s->key != key)
            continue;
        hud::seq::Status st = s->player.status();
        const hud::seq::Header &h = s->player.header();
        SwoftySequenceState full{};
        full.size = sizeof full;
        full.state = uint32_t(st.state);
        full.frame = st.frame;
        full.frames = st.frames;
        full.fps_num = h.fps_num;
        full.fps_den = h.fps_den;
        full.dropped = st.dropped;
        full.bad = st.bad;
        uint32_t size = std::min<uint32_t>(out->size, sizeof full);
        memcpy(reinterpret_cast<uint8_t *>(out) + sizeof out->size, reinterpret_cast<uint8_t *>(&full) + sizeof full.size,
               size > sizeof out->size ? size - sizeof out->size : 0);
        return SWOFTY_ASSET_OK;
    }
    return SWOFTY_ASSET_INVALID;
}

int Sequences::close(const std::string &key)
{
    std::lock_guard<std::mutex> g(lock_);
    for (auto &s : seqs_)
        if (!s->closing && s->key == key) {
            s->closing = true;
            s->player.stop();
            return SWOFTY_ASSET_OK;
        }
    return SWOFTY_ASSET_INVALID;
}

void Sequences::lost()
{
    std::lock_guard<std::mutex> g(lock_);
    for (auto &s : seqs_)
        s->player.stop(true);
}

// The game shows a menu, a cutscene or a replay, not photo mode and not a pause alone (hud::seq::coverable), and has
// for SHOWN_MS: a sequence may cover the screen. The menu reads for two or three frames at lights out, which the wait
// rides over.
bool Sequences::view_allows(ULONGLONG now_ms)
{
    namespace lh = swofty_core::live::hud;
    lh::Shown h = lh::from_view(frontend::view::flow_seen(), frontend::view::current().flags, frontend::view::pause_reasons());
    if (!hud::seq::coverable(h.known, h.hidden_by)) {
        coverable_since_ = 0;
        return false;
    }
    if (!coverable_since_)
        coverable_since_ = now_ms;
    return now_ms - coverable_since_ >= SHOWN_MS;
}

// Once a second: a sequence whose addon no longer paints (it removed its paint callbacks, or was switched off) closes.
void Sequences::close_orphans(ULONGLONG now_ms)
{
    if (now_ms - owners_checked_ < 1000)
        return;
    owners_checked_ = now_ms;
    std::vector<std::string> painting;
    {
        std::lock_guard<std::mutex> g(overlay.reg_lock);
        for (const auto &sub : overlay.reg.subs())
            painting.push_back(sub.owner);
    }
    std::lock_guard<std::mutex> g(lock_);
    for (auto &s : seqs_)
        if (!s->closing && std::find(painting.begin(), painting.end(), s->owner) == painting.end()) {
            s->closing = true;
            s->player.stop();
            swofty::log("[overlay] sequence %s closed: its addon paints no more", s->key.substr(s->key.find('\n') + 1).c_str());
        }
}

// A slot the renderer adds later gets its texture when it first records this sequence.
bool Sequences::make_texture(Renderer &r, Seq &s, UINT slot)
{
    D3D12_RESOURCE_DESC rd = texture_desc(s.player.header());
    D3D12_SHADER_RESOURCE_VIEW_DESC sv{};
    sv.Format = FORMAT;
    sv.ViewDimension = D3D12_SRV_DIMENSION_TEXTURE2D;
    sv.Shader4ComponentMapping = D3D12_DEFAULT_SHADER_4_COMPONENT_MAPPING;
    sv.Texture2D.MipLevels = 1;
    if (FAILED(render::d3d12::create_filled_texture(r.dev, rd, D3D12_RESOURCE_STATE_COPY_DEST, &s.tex[slot])))
        return false;
    r.dev->CreateShaderResourceView(s.tex[slot], &sv, r.tex_cpu(descriptor_of(s.group, slot)));
    return true;
}

bool Sequences::make_gpu(Renderer &r, Seq &s)
{
    const hud::seq::Header &h = s.player.header();
    D3D12_RESOURCE_DESC rd = texture_desc(h);
    UINT64 total = 0;
    r.dev->GetCopyableFootprints(&rd, 0, 1, 0, &s.fp, nullptr, nullptr, &total);
    hud::seq::Buffers out;
    out.pitch = s.fp.Footprint.RowPitch;
    for (int b = 0; b < hud::seq::BUFS; b++) {
        s.upload[b] = r.buffer(D3D12_HEAP_TYPE_UPLOAD, total, D3D12_RESOURCE_STATE_GENERIC_READ);
        void *map = nullptr;
        D3D12_RANGE none{0, 0};
        if (!s.upload[b] || FAILED(s.upload[b]->Map(0, &none, &map)) || !map)
            return false;
        out.mem[b] = static_cast<uint8_t *>(map) + s.fp.Offset;
    }
    for (UINT k = 0; k < r.slot_count; k++)
        if (!make_texture(r, s, k))
            return false;
    // The decoder only reads the fence; release_all and free_gpu end it before the renderer lets the fence go.
    ID3D12Fence *fence = r.fence;
    out.gpu_done = [fence](uint64_t v) { return fence->GetCompletedValue() >= v; };
    s.player.start(std::move(out));
    s.gpu = true;
    return true;
}

// The resources go to the renderer's graveyard (freed once lists that may use them are done), or at once when there
// is no renderer (shutdown). The group's descriptors are not written again until then. Called between lists, or
// while recording one for a sequence that list never copies to, so the last list that may use them is fence_val's.
void Sequences::free_gpu(Renderer *r, Seq &s)
{
    auto drop = [r](ID3D12Resource *&res) {
        if (!res)
            return;
        if (r)
            r->graveyard.push_back({r->fence_val, res});
        else
            res->Release();
        res = nullptr;
    };
    for (auto &u : s.upload)
        drop(u);
    for (auto &t : s.tex)
        drop(t);
    if (r)
        group_free_at_[s.group] = r->fence_val;
    s.gpu = false;
}

// Frees nothing: the decoder may still be writing the upload buffers. tidy frees them once it has ended.
void Sequences::fail_gpu(Seq &s)
{
    s.gpu = false;
    s.gpu_failed = true;
    s.player.stop(true);
    swofty::log("[overlay] sequence %s failed: its textures or upload buffers could not be made",
                s.key.substr(s.key.find('\n') + 1).c_str());
}

bool Sequences::tidy(Renderer &r)
{
    close_orphans(GetTickCount64());
    bool freed = false;
    std::lock_guard<std::mutex> g(lock_);
    for (size_t i = 0; i < seqs_.size();) {
        Seq &s = *seqs_[i];
        const hud::seq::Reap what = hud::seq::reap(s.closing, s.gpu_failed, s.upload[0] != nullptr, s.player.stopped());
        if (what == hud::seq::Reap::nothing) {
            i++;
            continue;
        }
        s.player.join();
        free_gpu(&r, s);
        if (what == hud::seq::Reap::buffers) {
            freed = true;
            i++;
            continue;
        }
        delete seqs_[i];
        seqs_.erase(seqs_.begin() + long(i));
        freed = true;
    }
    if (r.ready && r.dev && r.fence)
        for (Seq *p : seqs_) {
            Seq &s = *p;
            if (s.closing || s.gpu || s.gpu_failed || r.fence->GetCompletedValue() < group_free_at_[s.group] || make_gpu(r, s))
                continue;
            fail_gpu(s);
        }
    live_.store(unsigned(seqs_.size()));
    return freed;
}

void Sequences::sync(Renderer &r, ID3D12GraphicsCommandList *l, UINT slot)
{
    mapped_ = 0;
    if (!live_.load())
        return;
    bool view = view_allows(GetTickCount64());
    uint64_t now = now_us();
    std::lock_guard<std::mutex> g(lock_);
    for (Seq *p : seqs_) {
        Seq &s = *p;
        if (s.closing || !s.gpu)
            continue;
        hud::seq::Pick k = s.player.pick(now);
        if (!s.tex[slot] && !make_texture(r, s, slot)) {
            fail_gpu(s);
            continue;
        }
        if (k.buf >= 0 && s.tex_frame[slot] != k.frame + 1) {
            if (s.readable[slot])
                Renderer::transition(l, s.tex[slot], D3D12_RESOURCE_STATE_PIXEL_SHADER_RESOURCE, D3D12_RESOURCE_STATE_COPY_DEST);
            D3D12_TEXTURE_COPY_LOCATION dst{}, src{};
            dst.pResource = s.tex[slot];
            dst.Type = D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX;
            src.pResource = s.upload[k.buf];
            src.Type = D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT;
            src.PlacedFootprint = s.fp;
            l->CopyTextureRegion(&dst, 0, 0, 0, &src, nullptr);
            Renderer::transition(l, s.tex[slot], D3D12_RESOURCE_STATE_COPY_DEST, D3D12_RESOURCE_STATE_PIXEL_SHADER_RESOURCE);
            s.readable[slot] = true;
            s.tex_frame[slot] = k.frame + 1;
            s.player.used(k.buf, r.fence_val + 1);
        }
        if (mapped_ < SEQ_MAX)
            map_[mapped_++] = {UINT(s.image + 1), descriptor_of(s.group, slot),
                               view && k.buf >= 0 && s.tex_frame[slot] == k.frame + 1};
    }
}

bool Sequences::remap(UINT tex, UINT &descriptor, bool &draw) const
{
    for (UINT i = 0; i < mapped_; i++)
        if (map_[i].tex == tex) {
            descriptor = map_[i].descriptor;
            draw = map_[i].draw;
            return true;
        }
    return false;
}

void Sequences::release_all()
{
    std::lock_guard<std::mutex> g(lock_);
    for (Seq *s : seqs_) {
        s->player.stop();
        s->player.join();
        free_gpu(nullptr, *s);
        delete s;
    }
    seqs_.clear();
    live_.store(0);
    mapped_ = 0;
}

}
