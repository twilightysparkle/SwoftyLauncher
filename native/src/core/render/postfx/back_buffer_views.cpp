#include "core/render/postfx/back_buffer_views.hpp"

#include <algorithm>
#include <iterator>
#include <mutex>

namespace render::postfx {

void BackBufferViews::named(ID3D12Resource *res)
{
    std::unique_lock g(lock);
    for (const auto &v : recent_views)
        if (v.res == res)
            pin(v.at, res);
}

void BackBufferViews::pin(SIZE_T at, ID3D12Resource *res)
{
    if (!at)
        return;
    for (auto &v : back_views)
        if (v.at == at) {
            // A descriptor overwritten with another texture releases its entry for reuse.
            v = res ? ViewAt{at, res, ++serial} : ViewAt{};
            return;
        }
    if (!res)
        return;
    // Old descriptor heaps can disappear without a call that overwrites their slots.
    // Keep the newest backbuffer views when the game recreates its buffers.
    auto oldest = std::min_element(std::begin(back_views), std::end(back_views),
                                   [](const ViewAt &a, const ViewAt &b) { return a.serial < b.serial; });
    *oldest = {at, res, ++serial};
    views_lo.store(std::min(views_lo.load(std::memory_order_relaxed), at), std::memory_order_relaxed);
    views_hi.store(std::max(views_hi.load(std::memory_order_relaxed), at), std::memory_order_relaxed);
}

void BackBufferViews::created(ID3D12Resource *res, D3D12_CPU_DESCRIPTOR_HANDLE at, const ResourceWatch &watched)
{
    std::unique_lock g(lock);
    // A name can be assigned after CreateRenderTargetView. Retain only the newest value at each address.
    auto it = std::find_if(std::begin(recent_views), std::end(recent_views), [&](const ViewAt &v) { return v.at == at.ptr; });
    if (it == std::end(recent_views))
        it = recent_views + (recent_next++ % std::size(recent_views));
    *it = {at.ptr, res};
    pin(at.ptr, res && (watched.bits(res) & W_BACK) ? res : nullptr);
}

ID3D12Resource *BackBufferViews::bound(SIZE_T at) const
{
    if (at < views_lo.load(std::memory_order_relaxed) || at > views_hi.load(std::memory_order_relaxed))
        return nullptr;
    std::shared_lock g(lock);
    for (const auto &v : back_views)
        if (v.at == at)
            return v.res;
    return nullptr;
}

}
