#pragma once
#include <windows.h>

#include "core/hud/overlay/seq_player.hpp"

#include <d3d12.h>

#include <swofty_api.h>

#include <atomic>
#include <memory>
#include <mutex>
#include <string>
#include <vector>

namespace hud::overlay {

struct Renderer;

// Videos the addons play from .swseq packs (overlay v8), at most SEQ_MAX at once, each drawn through its image id.
// A sequence has three upload buffers its decoder writes frames into and one texture per command list slot, so a
// slot's copy never touches a texture an earlier slot's list may still sample; each buffer is written again only
// once the fence of the last list that copied from it has completed. A sequence draws only while the game shows a
// menu, a cutscene or a replay and has for SHOWN_MS (seq_view.hpp: never photo mode or a pause alone), never over
// driving, and never before its first frame.
// Always on; overlay_kill / SWOFTY_OVERLAY_KILL "sequences" turns it off, and then the renderer reserves nothing for
// it.
constexpr UINT SEQ_MAX = 2;
// Descriptor groups: a closed sequence holds its group until the next present frees it, so an addon may close one
// and open the next at once.
constexpr UINT SEQ_GROUPS = 2 * SEQ_MAX;

class Sequences {
public:
    static constexpr ULONGLONG SHOWN_MS = 250;

    // Constant-initialized with the overlay. Its destructor frees no sequence: at exit the decoder threads are gone
    // with the process, and joining them under the loader lock could hang it. Renderer::shutdown frees them.
    Sequences() = default;
    Sequences(const Sequences &) = delete;
    Sequences &operator=(const Sequences &) = delete;

    static bool enabled();
    // Descriptors the renderer reserves after the textures' for sequence textures: none while switched off.
    static UINT descriptors();

    // Any thread. Return SWOFTY_ASSET_*; why says what was wrong.
    int open(const std::string &owner, const std::string &key, const std::wstring &path, std::string &why);
    int play(const std::string &key);
    int state(const std::string &key, SwoftySequenceState *out);
    int close(const std::string &key);
    // The device was removed: every sequence fails and its decoder ends.
    void lost();

    // A sequence is open or still being freed.
    bool any() const { return live_.load() != 0; }
    // Render thread, under the render lock, at every present while any() holds, whether the overlay draws or not:
    // closes the sequences of addons that paint no more, frees closed ones whose decoder has ended, and once the
    // renderer is up makes a newly opened one's textures and starts its decoder, so it reaches ready before anything
    // draws it. True when it freed one.
    bool tidy(Renderer &r);
    // Render thread, while recording slot's list after the textures' uploads: records this frame's copies.
    void sync(Renderer &r, ID3D12GraphicsCommandList *l, UINT slot);
    // Render thread, per batch: true when texture tex is a sequence's, with the descriptor (an index for
    // Renderer::tex_gpu) its batches use in this slot and whether it draws this frame.
    bool remap(UINT tex, UINT &descriptor, bool &draw) const;
    // Device shutdown: ends every decoder, waits for it and releases everything.
    void release_all();

private:
    struct Seq;
    struct Map {
        UINT tex = 0, descriptor = 0;
        bool draw = false;
    };

    bool view_allows(ULONGLONG now_ms);
    void close_orphans(ULONGLONG now_ms);
    bool make_texture(Renderer &r, Seq &s, UINT slot);
    void fail_gpu(Seq &s);
    bool make_gpu(Renderer &r, Seq &s);
    void free_gpu(Renderer *r, Seq &s);

    std::mutex lock_;
    std::vector<Seq *> seqs_;
    std::atomic<unsigned> live_{0};
    // Render thread only.
    Map map_[SEQ_MAX];
    UINT mapped_ = 0;
    ULONGLONG coverable_since_ = 0, owners_checked_ = 0;
    // The fence value after which a closed sequence's descriptor group may be written again.
    UINT64 group_free_at_[SEQ_GROUPS] = {};
};

}
