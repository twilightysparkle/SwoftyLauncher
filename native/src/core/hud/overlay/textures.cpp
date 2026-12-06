#include "core/hud/overlay/textures.hpp"

#include "core/diagnostics/steps.hpp"
#include "core/hud/hud_font_atlas.hpp"
#include "core/hud/overlay/overlay.hpp"
#include "core/hud/overlay/renderer.hpp"
#include "core/render/d3d12/filled_texture.hpp"

#include <swofty/mixin.hpp>

#include <cstring>

namespace hud::overlay {

namespace {

void decode_font(hud::img::Pixels &px)
{
    perf::Stopwatch font;
    if (!hud::img::grey(hud::font::ATLAS_PNG, hud::font::ATLAS_PNG_SIZE, px))
        swofty::log("[overlay] decoding the built-in font atlas failed; text draws nothing");
    swofty::log(perf::STEP_LINE, font.total_ms(), "overlay font atlas decode");
}

D3D12_RESOURCE_DESC desc_for(DXGI_FORMAT fmt, UINT w, UINT h)
{
    D3D12_RESOURCE_DESC rd{};
    rd.Dimension = D3D12_RESOURCE_DIMENSION_TEXTURE2D;
    rd.Width = w;
    rd.Height = h;
    rd.DepthOrArraySize = 1;
    rd.MipLevels = 1;
    rd.Format = fmt;
    rd.SampleDesc.Count = 1;
    return rd;
}

}

ID3D12Resource *Textures::stage(Renderer &r, ID3D12GraphicsCommandList *l, ID3D12Resource *tex, const D3D12_RESOURCE_DESC &rd,
                                UINT w, UINT h, UINT bpp, const uint8_t *pixels)
{
    D3D12_PLACED_SUBRESOURCE_FOOTPRINT fp{};
    UINT64 total = 0;
    r.dev->GetCopyableFootprints(&rd, 0, 1, 0, &fp, nullptr, nullptr, &total);
    ID3D12Resource *staging = r.buffer(D3D12_HEAP_TYPE_UPLOAD, total, D3D12_RESOURCE_STATE_GENERIC_READ);
    uint8_t *map = nullptr;
    D3D12_RANGE none{0, 0};
    if (!staging || FAILED(staging->Map(0, &none, reinterpret_cast<void **>(&map))) || !map) {
        release(staging);
        return nullptr;
    }
    for (UINT y = 0; y < h; y++)
        memcpy(map + fp.Offset + SIZE_T(y) * fp.Footprint.RowPitch, pixels + SIZE_T(y) * w * bpp, SIZE_T(w) * bpp);
    staging->Unmap(0, nullptr);
    D3D12_TEXTURE_COPY_LOCATION dst{}, src{};
    dst.pResource = tex;
    dst.Type = D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX;
    src.pResource = staging;
    src.Type = D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT;
    src.PlacedFootprint = fp;
    l->CopyTextureRegion(&dst, 0, 0, 0, &src, nullptr);
    r.graveyard.push_back({r.fence_val + 1, staging});
    return staging;
}

void Textures::record_readback(ID3D12GraphicsCommandList *l, const Check &c)
{
    D3D12_TEXTURE_COPY_LOCATION dst{}, src{};
    dst.pResource = c.readback;
    dst.Type = D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT;
    dst.PlacedFootprint = c.fp;
    src.pResource = c.tex;
    src.Type = D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX;
    D3D12_BOX box{0, c.band.y, 0, c.w, c.band.y + c.band.rows, 1};
    l->CopyTextureRegion(&dst, 0, 0, 0, &src, &box);
}

ID3D12Resource *Textures::fill(Renderer &r, ID3D12GraphicsCommandList *l, DXGI_FORMAT fmt, UINT w, UINT h, UINT bpp,
                               const uint8_t *pixels)
{
    D3D12_RESOURCE_DESC rd = desc_for(fmt, w, h);
    ID3D12Resource *tex = nullptr;
    if (FAILED(render::d3d12::create_filled_texture(r.dev, rd, D3D12_RESOURCE_STATE_COPY_DEST, &tex)))
        return nullptr;
    if (!stage(r, l, tex, rd, w, h, bpp, pixels)) {
        tex->Release();
        return nullptr;
    }
    Renderer::transition(l, tex, D3D12_RESOURCE_STATE_COPY_DEST, D3D12_RESOURCE_STATE_PIXEL_SHADER_RESOURCE);
    return tex;
}

void Textures::adopt(Renderer &r, UINT index, ID3D12Resource *tex, DXGI_FORMAT fmt)
{
    D3D12_SHADER_RESOURCE_VIEW_DESC sv{};
    sv.Format = fmt;
    sv.ViewDimension = D3D12_SRV_DIMENSION_TEXTURE2D;
    sv.Shader4ComponentMapping = D3D12_DEFAULT_SHADER_4_COMPONENT_MAPPING;
    sv.Texture2D.MipLevels = 1;
    r.dev->CreateShaderResourceView(tex, &sv, r.tex_cpu(index));
    if (entries[index].res)
        r.graveyard.push_back({r.fence_val + 1, entries[index].res});
    entries[index].res = tex;
}

bool Textures::begin_check(Renderer &r, UINT index, DXGI_FORMAT fmt, UINT w, UINT h, UINT bpp, const uint8_t *pixels,
                           const std::string &name, Check &c)
{
    texcheck::Band band = texcheck::pick_band(pixels, w, h, bpp);
    if (!band.rows)
        return false;
    UINT pitch = texcheck::aligned_pitch(w, bpp);
    c.readback = r.buffer(D3D12_HEAP_TYPE_READBACK, UINT64(pitch) * band.rows, D3D12_RESOURCE_STATE_COPY_DEST);
    if (!c.readback)
        return false;
    c.index = index;
    c.band = band;
    c.fmt = fmt;
    c.w = w;
    c.h = h;
    c.bpp = bpp;
    c.name = name;
    c.fp.Offset = 0;
    c.fp.Footprint = {fmt, w, band.rows, 1, pitch};
    c.src.assign(pixels, pixels + size_t(w) * h * bpp);
    return true;
}

bool Textures::upload(Renderer &r, ID3D12GraphicsCommandList *l, UINT index, DXGI_FORMAT fmt, UINT w, UINT h, UINT bpp,
                      const uint8_t *pixels, const std::string &name)
{
    Check c;
    bool check = !entries[index].checked && begin_check(r, index, fmt, w, h, bpp, pixels, name, c);
    ID3D12Resource *tex = fill(r, l, fmt, w, h, bpp, pixels);
    if (!tex) {
        release(c.readback);
        return false;
    }
    adopt(r, index, tex, fmt);
    uploads++;
    if (check) {
        entries[index].checked = true;
        c.fence = r.fence_val + 1;
        c.tex = tex;
        tex->AddRef();
        checks.push_back(std::move(c));
    }
    return true;
}

void Textures::retry(Renderer &r, ID3D12GraphicsCommandList *l, Check &c)
{
    if (c.attempt == 1) {
        D3D12_RESOURCE_DESC rd = desc_for(c.fmt, c.w, c.h);
        Renderer::transition(l, c.tex, D3D12_RESOURCE_STATE_PIXEL_SHADER_RESOURCE, D3D12_RESOURCE_STATE_COPY_DEST);
        stage(r, l, c.tex, rd, c.w, c.h, c.bpp, c.src.data());
        Renderer::transition(l, c.tex, D3D12_RESOURCE_STATE_COPY_DEST, D3D12_RESOURCE_STATE_PIXEL_SHADER_RESOURCE);
    } else {
        ID3D12Resource *tex = fill(r, l, c.fmt, c.w, c.h, c.bpp, c.src.data());
        if (!tex) {
            c.attempt = CHECK_ATTEMPTS + 1;
            return;
        }
        adopt(r, c.index, tex, c.fmt);
        tex->AddRef();
        c.tex->Release();
        c.tex = tex;
    }
    c.fence = r.fence_val + 1;
    c.due = 0;
    c.reading = false;
    c.attempt++;
}

void Textures::verify(Renderer &r, ID3D12GraphicsCommandList *l)
{
    UINT64 done = r.fence->GetCompletedValue();
    ULONGLONG now = GetTickCount64();
    for (size_t i = 0; i < checks.size();) {
        Check &c = checks[i];
        if (done < c.fence) {
            i++;
            continue;
        }
        if (!c.reading && entries[c.index].res == c.tex) {
            if (!c.due)
                c.due = now + CHECK_DELAY_MS;
            if (now >= c.due) {
                Renderer::transition(l, c.tex, D3D12_RESOURCE_STATE_PIXEL_SHADER_RESOURCE, D3D12_RESOURCE_STATE_COPY_SOURCE);
                record_readback(l, c);
                Renderer::transition(l, c.tex, D3D12_RESOURCE_STATE_COPY_SOURCE, D3D12_RESOURCE_STATE_PIXEL_SHADER_RESOURCE);
                c.fence = r.fence_val + 1;
                c.reading = true;
            }
            i++;
            continue;
        }
        bool finished = true;
        if (entries[c.index].res != c.tex) {
            batch_skipped++;
        } else {
            const size_t bytes = size_t(c.fp.Footprint.RowPitch) * c.band.rows;
            D3D12_RANGE range{0, bytes};
            uint8_t *mapped = nullptr;
            if (FAILED(c.readback->Map(0, &range, reinterpret_cast<void **>(&mapped))) || !mapped) {
                swofty::log("[overlay] texture check: %s (%ux%u) could not map its readback buffer; not checked", c.name.c_str(),
                            c.w, c.h);
                batch_skipped++;
            } else {
                texcheck::Verdict v = texcheck::compare_band(c.src.data(), c.w, c.bpp, c.band, mapped, c.fp.Footprint.RowPitch);
                D3D12_RANGE none{0, 0};
                c.readback->Unmap(0, &none);
                if (v == texcheck::Verdict::match) {
                    if (c.attempt == 1) {
                        batch_ok++;
                    } else {
                        batch_healed++;
                        swofty::log("[overlay] texture check: %s (%ux%u) read back %s after %s (upload %u of %u); "
                                    "healed",
                                    c.name.c_str(), c.w, c.h, texcheck::verdict_name(v),
                                    c.attempt == 2 ? "copying it again" : "creating it again", c.attempt, CHECK_ATTEMPTS);
                    }
                } else {
                    swofty::log("[overlay] texture check: %s (%ux%u) read back %s in rows %u-%u (upload %u of %u)%s",
                                c.name.c_str(), c.w, c.h, texcheck::verdict_name(v), c.band.y, c.band.y + c.band.rows - 1,
                                c.attempt, CHECK_ATTEMPTS,
                                c.attempt < CHECK_ATTEMPTS ? "; uploading it again" : "; giving up, it draws wrong");
                    if (c.attempt < CHECK_ATTEMPTS) {
                        retry(r, l, c);
                        finished = c.attempt > CHECK_ATTEMPTS;
                    }
                    if (finished)
                        batch_bad++;
                }
            }
        }
        if (!finished) {
            i++;
            continue;
        }
        c.tex->Release();
        release(c.readback);
        checks.erase(checks.begin() + std::ptrdiff_t(i));
    }
    if (checks.empty() && (batch_ok || batch_healed || batch_bad || batch_skipped)) {
        swofty::log("[overlay] texture check: %u texture(s) read back as their source, %u healed by uploading again, "
                    "%u still wrong, %u not checked",
                    batch_ok, batch_healed, batch_bad, batch_skipped);
        batch_ok = batch_healed = batch_bad = batch_skipped = 0;
    }
}

void Textures::drop_checks()
{
    for (Check &c : checks) {
        c.tex->Release();
        release(c.readback);
    }
    checks.clear();
    batch_ok = batch_healed = batch_bad = batch_skipped = 0;
}

void Textures::sync(Renderer &r, ID3D12GraphicsCommandList *l)
{
    if (!checks.empty())
        verify(r, l);
    if (const hud::img::Pixels *px = font.pending(decode_font)) {
        if (upload(r, l, hud::drawlist::TEX_FONT, DXGI_FORMAT_R8_UNORM, px->width, px->height, 1, px->rgba.data(), "font atlas"))
            swofty::log("[overlay] font atlas uploaded: %s, %ux%u SDF", hud::font::NAME, px->width, px->height);
        else
            swofty::log("[overlay] uploading the font atlas failed; text draws nothing");
        font.done();
    }
    std::lock_guard<std::mutex> g(overlay.reg_lock);
    for (size_t slot = 0; slot < overlay.reg.image_count(); slot++) {
        hud::drawlist::Image *im = overlay.reg.image(int(slot));
        UINT index = UINT(slot + 1);
        if (!im || im->rgba.empty() || index >= TEX_MAX || entries[index].generation == im->generation)
            continue;
        bool grey = im->channels == 1;
        bool ok = upload(r, l, index, grey ? DXGI_FORMAT_R8_UNORM : DXGI_FORMAT_R8G8B8A8_UNORM, im->width, im->height,
                         grey ? 1 : 4, im->rgba.data(), im->id.substr(im->id.find('\n') + 1));
        if (!im->keep || !ok)
            swofty::log("[overlay] %s %s (%ux%u) %s", im->keep ? "font page" : "image",
                        im->id.substr(im->id.find('\n') + 1).c_str(), im->width, im->height,
                        ok ? "uploaded" : "upload failed; it draws nothing");
        entries[index].generation = im->generation;
        if (!im->keep) {
            im->rgba.clear();
            im->rgba.shrink_to_fit();
        }
    }
}

void Textures::release_all()
{
    drop_checks();
    for (auto &t : entries)
        release(t.res);
    entries.clear();
}

}
