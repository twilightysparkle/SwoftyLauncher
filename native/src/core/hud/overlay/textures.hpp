#pragma once
#include <windows.h>

#include "core/hud/drawlist/frame.hpp"
#include "core/hud/font_upload.hpp"
#include "core/hud/hud_image.hpp"
#include "core/hud/overlay/texture_check.hpp"

#include <d3d12.h>

#include <cstdint>
#include <string>
#include <vector>

namespace hud::overlay {

constexpr UINT TEX_MAX = drawlist::TEXTURE_SLOTS;

struct Renderer;

// What the batches sample: the built-in SDF font atlas and the addons' images, one texture per slot. Each uploads on
// the overlay's own command list the first frame after it loads. The first upload of each slot is checked: about a
// second after the upload's fence completes, a later frame's list copies a few rows back to a readback buffer, and
// when that copy is done they are compared with the source. A texture that read back zero or wrong is copied again,
// then created again, each followed by the same delayed check, so a session cannot stay blank. One loader.log line
// says what each check found.
class Textures {
public:
    void reset()
    {
        drop_checks();
        entries.assign(TEX_MAX, {});
    }
    void sync(Renderer &r, ID3D12GraphicsCommandList *l);
    void release_all();

private:
    static constexpr unsigned CHECK_ATTEMPTS = 3;
    static constexpr ULONGLONG CHECK_DELAY_MS = 1000;

    struct Check {
        UINT index = 0;
        ID3D12Resource *tex = nullptr, *readback = nullptr;
        D3D12_PLACED_SUBRESOURCE_FOOTPRINT fp{};
        texcheck::Band band;
        UINT64 fence = 0;
        ULONGLONG due = 0;
        bool reading = false;
        unsigned attempt = 1;
        DXGI_FORMAT fmt = DXGI_FORMAT_UNKNOWN;
        UINT w = 0, h = 0, bpp = 0;
        std::string name;
        std::vector<uint8_t> src;
    };

    bool upload(Renderer &r, ID3D12GraphicsCommandList *l, UINT index, DXGI_FORMAT fmt, UINT w, UINT h, UINT bpp,
                const uint8_t *pixels, const std::string &name);
    ID3D12Resource *fill(Renderer &r, ID3D12GraphicsCommandList *l, DXGI_FORMAT fmt, UINT w, UINT h, UINT bpp,
                         const uint8_t *pixels);
    ID3D12Resource *stage(Renderer &r, ID3D12GraphicsCommandList *l, ID3D12Resource *tex, const D3D12_RESOURCE_DESC &rd, UINT w,
                          UINT h, UINT bpp, const uint8_t *pixels);
    void adopt(Renderer &r, UINT index, ID3D12Resource *tex, DXGI_FORMAT fmt);
    bool begin_check(Renderer &r, UINT index, DXGI_FORMAT fmt, UINT w, UINT h, UINT bpp, const uint8_t *pixels,
                     const std::string &name, Check &c);
    void record_readback(ID3D12GraphicsCommandList *l, const Check &c);
    void verify(Renderer &r, ID3D12GraphicsCommandList *l);
    void retry(Renderer &r, ID3D12GraphicsCommandList *l, Check &c);
    void drop_checks();

    struct Tex {
        ID3D12Resource *res = nullptr;
        uint32_t generation = 0;
        bool checked = false;
    };
    std::vector<Tex> entries;
    std::vector<Check> checks;
    unsigned batch_ok = 0, batch_healed = 0, batch_bad = 0, batch_skipped = 0;
    hud::FontUpload font;
    unsigned uploads = 0;
};

}
