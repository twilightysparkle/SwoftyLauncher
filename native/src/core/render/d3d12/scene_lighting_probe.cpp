#include "core/render/d3d12/scene_lighting_probe.hpp"
#include "core/render/d3d12/scene_lighting_logic.hpp"
#include "core/render/d3d12/scene_lighting_address_filter.hpp"
#include "core/render/d3d12/scene_lighting_context.hpp"
#include "core/render/d3d12/scene_lighting_views.hpp"
#include "core/render/d3d12/scene_lighting_baked_state.hpp"
#include "core/render/d3d12/device_hooks.hpp"
#include "core/render/d3d12_hooks.hpp"
#include "core/runtime/loader/mixins.hpp"

#include <swofty/mixin.hpp>
#include <algorithm>
#include <atomic>
#include <map>
#include <mutex>
#include <string>
#include <string_view>
#include <climits>
#include <cstddef>
#include <unordered_map>
#include <vector>

namespace render::d3d12::scene_lighting {
namespace {
using Resource = std::shared_ptr<ID3D12Resource>;
Resource hold(ID3D12Resource *resource)
{
    if (!resource)
        return {};
    resource->AddRef();
    return Resource(resource, [](ID3D12Resource *r) { r->Release(); });
}
enum class Kind { none, primary, tonemap, volume, exposure, sky, point, spot, diffuse, probes, shadow, baked, specular };
Kind name_kind(LPCWSTR name)
{
    if (!name)
        return Kind::none;
    const std::wstring_view n(name);
    if (n == L"eaid://ego_package/mainRenderTarget.image")
        return Kind::primary;
    if (n == L"eaid://ego_package/tonemap_output.image")
        return Kind::tonemap;
    if (n == L"eaid://ego_package/IBL_VolumeTexture.image")
        return Kind::volume;
    if (n == L"eaid://ego_package/sceneExposureAndLuminance")
        return Kind::exposure;
    if (n.starts_with(L"eaid://ego_package/skyLight_buffer.srv"))
        return Kind::sky;
    if (n.starts_with(L"eaid://ego_package/pointLight_buffer.srv"))
        return Kind::point;
    if (n.starts_with(L"eaid://ego_package/spotLight_buffer.srv"))
        return Kind::spot;
    if (n == L"eaid://ego_package/IBL_interpolated_diffuse")
        return Kind::diffuse;
    if (n.starts_with(L"eaid://ego_package/imageBasedLight_buffer.srv"))
        return Kind::probes;
    if (n == L"eaid://ego_package/g_skyShadowTex.image")
        return Kind::shadow;
    if (n == L"eaid://ego_package/IBL_interpolated_specular")
        return Kind::specular;
    if (is_baked_lightmap_name(n))
        return Kind::baked;
    return Kind::none;
}
struct Descriptor {
    ID3D12Resource *resource = nullptr;
    D3D12_SHADER_RESOURCE_VIEW_DESC srv{};
    D3D12_GPU_VIRTUAL_ADDRESS address = 0;
    UINT bytes = 0;
    Resource owned;
};
struct Mapping {
    D3D12_GPU_VIRTUAL_ADDRESS base;
    UINT64 bytes;
    const std::byte *data;
    std::shared_ptr<std::atomic<bool>> lifetime;
    bool alive() const { return lifetime->load(std::memory_order_acquire); }
};

// D3D12 allows persistently mapped buffers to be destroyed without Unmap.
// Private data owns this marker and releases it with the resource. The callback
// only invalidates the marker, so it can run while the observer mutex is held.
class MappingLifetime final : public IUnknown {
public:
    explicit MappingLifetime(std::shared_ptr<std::atomic<bool>> alive) : alive_(std::move(alive)) {}
    HRESULT STDMETHODCALLTYPE QueryInterface(REFIID iid, void **out) override
    {
        if (!out)
            return E_POINTER;
        *out = nullptr;
        if (iid != __uuidof(IUnknown))
            return E_NOINTERFACE;
        *out = static_cast<IUnknown *>(this);
        AddRef();
        return S_OK;
    }
    ULONG STDMETHODCALLTYPE AddRef() override { return ++references_; }
    ULONG STDMETHODCALLTYPE Release() override
    {
        const ULONG references = --references_;
        if (!references) {
            alive_->store(false, std::memory_order_release);
            delete this;
        }
        return references;
    }

private:
    std::atomic<ULONG> references_ = 1;
    std::shared_ptr<std::atomic<bool>> alive_;
};
struct Root {
    std::optional<Slot> scene, grid;
    std::array<std::optional<Slot>, resource_count> views;
};
struct Bindings {
    Descriptor camera, grid;
    std::array<Descriptor, resource_count> views{};
};
struct Source {
    Camera camera;
    Upload data;
    std::array<Descriptor, resource_count> resources;
    ViewIdentity exposure_identity() const
    {
        return view_identity(reinterpret_cast<uintptr_t>(resources[1].resource), resources[1].srv);
    }
    bool same_scene(const Source &other) const
    {
        if (!camera.same_view(other.camera))
            return false;
        if (resources[0].resource && other.resources[0].resource &&
            (!std::equal(std::begin(data.world_to_grid), std::end(data.world_to_grid), std::begin(other.data.world_to_grid)) ||
             !std::equal(std::begin(data.grid_bounds), std::end(data.grid_bounds), std::begin(other.data.grid_bounds))))
            return false;
        if (!std::equal(std::begin(data.light_counts), std::end(data.light_counts), std::begin(other.data.light_counts)) ||
            data.probe_count != other.data.probe_count)
            return false;
        if (resources[7].resource && other.resources[7].resource &&
            !std::equal(std::begin(data.sky_cascade), std::end(data.sky_cascade), std::begin(other.data.sky_cascade)))
            return false;
        if (resources[8].resource && other.resources[8].resource &&
            (!std::equal(std::begin(data.baked_scale_bias), std::end(data.baked_scale_bias),
                         std::begin(other.data.baked_scale_bias)) ||
             !std::equal(std::begin(data.baked_factors), std::end(data.baked_factors), std::begin(other.data.baked_factors))))
            return false;
        if (resources[9].resource && other.resources[9].resource &&
            data.ibl_reflection_intensity != other.data.ibl_reflection_intensity)
            return false;
        for (unsigned i = 0; i < resource_count; ++i)
            if (resources[i].resource && other.resources[i].resource &&
                view_identity(reinterpret_cast<uintptr_t>(resources[i].resource), resources[i].srv) !=
                    view_identity(reinterpret_cast<uintptr_t>(other.resources[i].resource), other.resources[i].srv))
                return false;
        return true;
    }
    // Materials bind complementary subsets of a single scene's lights.
    // Merge only bindings proven to belong to the same scene and picture.
    void merge(Source other)
    {
        if (!resources[0].resource && other.resources[0].resource) {
            std::copy(std::begin(other.data.world_to_grid), std::end(other.data.world_to_grid), data.world_to_grid);
            std::copy(std::begin(other.data.grid_bounds), std::end(other.data.grid_bounds), data.grid_bounds);
        }
        if (!resources[7].resource && other.resources[7].resource)
            std::copy(std::begin(other.data.sky_cascade), std::end(other.data.sky_cascade), data.sky_cascade);
        if (!resources[8].resource && other.resources[8].resource) {
            std::copy(std::begin(other.data.baked_scale_bias), std::end(other.data.baked_scale_bias), data.baked_scale_bias);
            std::copy(std::begin(other.data.baked_factors), std::end(other.data.baked_factors), data.baked_factors);
        }
        if (!resources[9].resource && other.resources[9].resource)
            data.ibl_reflection_intensity = other.data.ibl_reflection_intensity;
        for (unsigned i = 0; i < resource_count; ++i)
            if (!resources[i].resource && other.resources[i].resource)
                resources[i] = std::move(other.resources[i]);
    }
};
enum class EventKind { forward, tone, barrier, read, baked_copy };
struct Event {
    EventKind kind;
    std::unique_ptr<Bindings> bindings;
    Resource resource;
    D3D12_RESOURCE_STATES state{};
    bool known = false;
    std::weak_ptr<Pending> pending;
};
struct DrawIdentity {
    uintptr_t camera = 0, grid = 0;
    std::array<ViewIdentity, resource_count> views{};
    bool operator==(const DrawIdentity &) const = default;
};
struct List {
    Kind target = Kind::none;
    History<Event> events;
    DrawIdentity last{};
};
struct Queue {
    Timeline<Source> timeline;
    std::optional<Source> sample;
    uint64_t frame_key = 0;
    const char *reason = "no tone map";
};
struct Named {
    Kind kind;
    Resource resource;
    D3D12_RESOURCE_DESC description{};
};
struct State {
    engine_context::Bindings bindings;
    AddressMembershipFilter lighting_resources;
    AddressMembershipFilter target_views;
    AddressMembershipFilter target_lists;
    std::mutex lock;
    std::unordered_map<ID3D12Resource *, Mapping> mappings;
    std::unordered_map<ID3D12RootSignature *, Root> roots;
    std::map<std::wstring, Named> names;
    std::unordered_map<ID3D12Resource *, Named> named;
    std::unordered_map<SIZE_T, ID3D12Resource *> rtvs;
    std::unordered_map<ID3D12CommandList *, List> lists;
    std::unordered_map<ID3D12CommandQueue *, Queue> queues;
    std::unordered_map<ID3D12Resource *, ResourceState> states;
    std::unordered_map<ID3D12Resource *, BakedMapState<std::shared_ptr<ID3D12Fence>>> baked_states;
    // Keep the private GPU signals alive even if the track is unloaded during upload.
    std::vector<std::shared_ptr<ID3D12Fence>> baked_copy_fences;
    unsigned wildcard_aliases = 0, cross_queue_resources = 0;
    unsigned reports = 0, rejected_views = 0;
    unsigned context_failures = 0;
    bool trace = false, overflow_reported = false;
};
State &state()
{
    static auto *value = new State;
    return *value;
}
std::atomic<bool> active = false;
thread_local ID3D12GraphicsCommandList *target_list = nullptr;
thread_local Kind target_kind = Kind::none;
constexpr Kind expected[] = {Kind::volume,  Kind::exposure, Kind::sky,    Kind::point, Kind::spot,
                             Kind::diffuse, Kind::probes,   Kind::shadow, Kind::baked, Kind::specular};
constexpr UINT registers[] = {48, 39, 77, 78, 79, 26, 81, 32, 38, 27};
bool is_scene_target(Kind kind) { return kind == Kind::primary || kind == Kind::tonemap; }
Kind kind_of(State &s, ID3D12Resource *r)
{
    auto it = s.named.find(r);
    return it == s.named.end() ? Kind::none : it->second.kind;
}
void on_name(ID3D12Object *object, LPCWSTR name)
{
    if (!enabled() || !name)
        return;
    auto &s = state();
    std::lock_guard guard(s.lock);
    if (!enabled())
        return;
    const auto kind = name_kind(name);
    auto *candidate = reinterpret_cast<ID3D12Resource *>(object);
    if (kind == Kind::none && !s.named.contains(candidate))
        return;
    ID3D12Resource *resource = nullptr;
    if (FAILED(object->QueryInterface(IID_PPV_ARGS(&resource))))
        return;
    auto reference = hold(resource);
    resource->Release();
    for (auto it = s.names.begin(); it != s.names.end();) {
        if (it->second.resource.get() == resource || it->first == name ||
            (kind == Kind::baked && it->second.kind == Kind::baked)) {
            auto *old = it->second.resource.get();
            s.named.erase(old);
            if (old != resource || kind != it->second.kind || (kind == Kind::baked && it->first != name)) {
                s.states.erase(old);
                s.baked_states.erase(old);
            }
            it = s.names.erase(it);
        } else
            ++it;
    }
    if (kind != Kind::none) {
        if (s.trace && kind == Kind::baked)
            swofty::log("[scene-lighting] baked map resource=%p %ls", static_cast<void *>(resource), name);
        if (kind >= Kind::volume)
            s.lighting_resources.insert(reinterpret_cast<uintptr_t>(resource));
        if (is_scene_target(kind)) {
            // A resource can be named after its RTV has already been created.
            for (const auto &[handle, target] : s.rtvs)
                if (target == resource)
                    s.target_views.insert(handle);
        }
        s.named[resource] = {kind, reference, resource->GetDesc()};
        s.names.emplace(name, Named{kind, std::move(reference)});
    }
}
// Complete mip-zero uploads establish actual contents. Partial copies of an
// already initialized map are allowed after their own completion.
bool full_baked_copy(const D3D12_RESOURCE_DESC &dst, UINT x, UINT y, UINT z, const D3D12_TEXTURE_COPY_LOCATION *src,
                     const D3D12_BOX *box)
{
    if (x || y || z || !src || !src->pResource)
        return false;
    if (box)
        return box->right >= box->left && box->bottom >= box->top && box->back >= box->front &&
               box->right - box->left == dst.Width && box->bottom - box->top == dst.Height && box->back - box->front == 1;
    if (src->Type == D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT) {
        const auto &footprint = src->PlacedFootprint.Footprint;
        return footprint.Width == dst.Width && footprint.Height == dst.Height && footprint.Depth == 1;
    }
    const auto desc = src->pResource->GetDesc();
    return src->SubresourceIndex == 0 && desc.Width == dst.Width && desc.Height == dst.Height && desc.DepthOrArraySize == 1;
}
void on_baked_copy(ID3D12GraphicsCommandList *list, const D3D12_TEXTURE_COPY_LOCATION *dst, UINT x, UINT y, UINT z,
                   const D3D12_TEXTURE_COPY_LOCATION *src, const D3D12_BOX *box)
{
    if (!enabled() || !dst || !dst->pResource || dst->Type != D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX ||
        dst->SubresourceIndex != 0)
        return;
    auto &s = state();
    if (!s.lighting_resources.may_contain(reinterpret_cast<uintptr_t>(dst->pResource)))
        return;
    std::lock_guard guard(s.lock);
    auto it = s.named.find(dst->pResource);
    if (it == s.named.end() || it->second.kind != Kind::baked)
        return;
    const bool full = full_baked_copy(it->second.description, x, y, z, src, box);
    s.lists[list].events.push(Event{EventKind::baked_copy, {}, hold(dst->pResource), {}, full, {}});
}
void on_rtv(ID3D12Resource *resource, D3D12_CPU_DESCRIPTOR_HANDLE at)
{
    if (!enabled())
        return;
    auto &s = state();
    std::lock_guard guard(s.lock);
    if (resource) {
        if (is_scene_target(kind_of(s, resource)))
            s.target_views.insert(at.ptr);
        s.rtvs[at.ptr] = resource;
    } else
        s.rtvs.erase(at.ptr);
}
void on_targets(ID3D12GraphicsCommandList *list, UINT count, const D3D12_CPU_DESCRIPTOR_HANDLE *rtvs, BOOL)
{
    if (!enabled())
        return;
    auto &s = state();
    const bool possible_target = count && rtvs && s.target_views.may_contain(rtvs[0].ptr);
    target_list = list;
    target_kind = Kind::none;
    // A command list that has never bound a scene target has no target state
    // to clear. This is safe across recording threads and list reuse.
    if (!possible_target && !s.target_lists.may_contain(reinterpret_cast<uintptr_t>(list)))
        return;
    std::lock_guard guard(s.lock);
    if (possible_target) {
        auto it = s.rtvs.find(rtvs[0].ptr);
        if (it != s.rtvs.end()) {
            const auto kind = kind_of(s, it->second);
            if (is_scene_target(kind)) {
                s.target_lists.insert(reinterpret_cast<uintptr_t>(list));
                target_kind = kind;
            }
        }
    }
    auto found = s.lists.find(list);
    if (found == s.lists.end()) {
        if (target_kind == Kind::none)
            return;
        found = s.lists.try_emplace(list).first;
    }
    auto &l = found->second;
    if (target_kind != l.target)
        l.last = {};
    l.target = target_kind;
}
bool may_affect_lighting(const AddressMembershipFilter &resources, const D3D12_RESOURCE_BARRIER &barrier)
{
    if (barrier.Type == D3D12_RESOURCE_BARRIER_TYPE_TRANSITION)
        return resources.may_contain(reinterpret_cast<uintptr_t>(barrier.Transition.pResource));
    if (barrier.Type != D3D12_RESOURCE_BARRIER_TYPE_ALIASING)
        return false;
    const auto before = reinterpret_cast<uintptr_t>(barrier.Aliasing.pResourceBefore);
    const auto after = reinterpret_cast<uintptr_t>(barrier.Aliasing.pResourceAfter);
    return may_affect_alias(resources, before, after);
}
void on_barriers(ID3D12GraphicsCommandList *list, UINT count, const D3D12_RESOURCE_BARRIER *barriers)
{
    if (!enabled() || !count || !barriers)
        return;
    auto &s = state();
    if (std::none_of(barriers, barriers + count,
                     [&](const auto &barrier) { return may_affect_lighting(s.lighting_resources, barrier); }))
        return;
    std::lock_guard guard(s.lock);
    if (!enabled())
        return;
    for (UINT i = 0; i < count; ++i) {
        const auto &b = barriers[i];
        if (b.Type == D3D12_RESOURCE_BARRIER_TYPE_ALIASING) {
            if (!b.Aliasing.pResourceBefore || !b.Aliasing.pResourceAfter) {
                s.lists[list].events.push(Event{EventKind::barrier, {}, {}, {}, false, {}});
                continue;
            }
            for (auto *resource : {b.Aliasing.pResourceBefore, b.Aliasing.pResourceAfter}) {
                if (kind_of(s, resource) >= Kind::volume)
                    s.lists[list].events.push(Event{EventKind::barrier, {}, hold(resource), {}, false, {}});
            }
            continue;
        }
        if (b.Type != D3D12_RESOURCE_BARRIER_TYPE_TRANSITION)
            continue;
        const auto &t = b.Transition;
        const auto kind = kind_of(s, t.pResource);
        if (kind < Kind::volume)
            continue;
        const auto desc = t.pResource->GetDesc();
        // The shadow consumer binds slice zero only. Other array resources
        // are read as arrays and require a whole-resource state transition.
        if ((kind == Kind::shadow || kind == Kind::baked) && t.Subresource != 0 &&
            t.Subresource != D3D12_RESOURCE_BARRIER_ALL_SUBRESOURCES)
            continue;
        const bool whole =
            t.Subresource == D3D12_RESOURCE_BARRIER_ALL_SUBRESOURCES ||
            (t.Subresource == 0 &&
             (kind == Kind::shadow || kind == Kind::baked ||
              (desc.MipLevels == 1 && (desc.Dimension == D3D12_RESOURCE_DIMENSION_BUFFER ||
                                       desc.Dimension == D3D12_RESOURCE_DIMENSION_TEXTURE3D || desc.DepthOrArraySize == 1))));
        const bool known = whole && b.Flags != D3D12_RESOURCE_BARRIER_FLAG_BEGIN_ONLY;
        if (s.trace && kind == Kind::baked)
            swofty::log("[scene-lighting] baked barrier resource=%p before=%u after=%u subresource=%u flags=%u",
                        static_cast<void *>(t.pResource), unsigned(t.StateBefore), unsigned(t.StateAfter), t.Subresource,
                        unsigned(b.Flags));
        Event event{EventKind::barrier, {}, hold(t.pResource), t.StateAfter, known, {}};
        s.lists[list].events.push(std::move(event));
    }
}
bool bound(const ListState &list, const std::optional<Slot> &slot)
{
    return slot && slot->table < list.tables && (list.live_graphics_tables & (uint64_t{1} << slot->table));
}
bool read_bytes(State &s, D3D12_GPU_VIRTUAL_ADDRESS address, void *out, SIZE_T size)
{
    const auto found = find_mapping(s.mappings, address, size);
    if (found == s.mappings.end())
        return false;
    const auto &mapping = found->second;
    SIZE_T got = 0;
    return ReadProcessMemory(GetCurrentProcess(), mapping.data + (address - mapping.base), out, size, &got) && got == size &&
           mapping.alive();
}
bool read_camera(State &s, const Descriptor &descriptor, Camera &camera)
{
    if (descriptor.bytes != 5888)
        return false;
    return read_bytes(s, descriptor.address + 512, camera.inverse_view.data(), sizeof camera.inverse_view) &&
           read_bytes(s, descriptor.address + 880, camera.position.data(), sizeof camera.position) && camera.valid();
}
bool valid_view(State &s, const Descriptor *d, unsigned index)
{
    return d && d->resource && kind_of(s, d->resource) == expected[index];
}
std::optional<Source> source_of(State &s, const Bindings &h)
{
    Source value;
    const auto &camera_descriptor = h.camera;
    if (!read_camera(s, camera_descriptor, value.camera))
        return {};
    const auto &grid = h.grid;
    const bool grid_context = grid.bytes == 256 && read_bytes(s, grid.address, value.data.world_to_grid, 80) &&
                              all_finite(value.data.world_to_grid) &&
                              std::all_of(value.data.grid_bounds, value.data.grid_bounds + 3,
                                          [](float v) { return std::isfinite(v) && v >= 0 && v <= 32; });
    if (!grid_context) {
        std::fill(std::begin(value.data.world_to_grid), std::end(value.data.world_to_grid), 0.0f);
        std::fill(std::begin(value.data.grid_bounds), std::end(value.data.grid_bounds), 0.0f);
    }
    std::copy(value.camera.inverse_view.begin(), value.camera.inverse_view.end(), value.data.inverse_view);
    std::copy(value.camera.position.begin(), value.camera.position.end(), value.data.camera_position);
    uint32_t light_counts[8]{};
    if (read_bytes(s, camera_descriptor.address + 4816, light_counts, sizeof light_counts)) {
        value.data.light_counts[0] = light_counts[0];
        value.data.light_counts[1] = light_counts[2];
        value.data.light_counts[2] = light_counts[4];
        value.data.light_counts[3] = light_counts[5];
        value.data.probe_count = light_counts[6];
    } else {
        value.data.light_counts[0] = UINT32_MAX;
        value.data.probe_count = UINT32_MAX;
    }
    const bool shadow_context =
        read_bytes(s, camera_descriptor.address + 2560, value.data.sky_cascade, sizeof value.data.sky_cascade) &&
        all_finite(value.data.sky_cascade);
    if (!shadow_context)
        std::fill(std::begin(value.data.sky_cascade), std::end(value.data.sky_cascade), 0.0f);
    uint32_t feature_flags = 0;
    const bool baked_context =
        read_bytes(s, camera_descriptor.address + 4896, &feature_flags, sizeof feature_flags) && (feature_flags & 0x800u) &&
        read_bytes(s, camera_descriptor.address + 5264, value.data.baked_scale_bias, sizeof value.data.baked_scale_bias) &&
        read_bytes(s, camera_descriptor.address + 5280, value.data.baked_factors, sizeof value.data.baked_factors) &&
        all_finite(value.data.baked_scale_bias) && all_finite(value.data.baked_factors) && value.data.baked_scale_bias[0] > 0 &&
        value.data.baked_scale_bias[1] > 0 && value.data.baked_factors[0] > 0 && value.data.baked_factors[1] > 0;
    const bool specular_context =
        h.views[9].resource &&
        read_bytes(s, camera_descriptor.address + 4904, &value.data.ibl_reflection_intensity, sizeof(float)) &&
        std::isfinite(value.data.ibl_reflection_intensity) && value.data.ibl_reflection_intensity >= 0;
    for (unsigned i = 0; i < resource_count; ++i) {
        const auto *d = &h.views[i];
        if ((i == 0 && !grid_context) || (i == 7 && !shadow_context) || (i == 8 && !baked_context) ||
            (i == 9 && !specular_context))
            continue;
        if (valid_view(s, d, i))
            value.resources[i] = *d;
    }
    if (!qualifies_forward([&](unsigned slot) { return value.resources[slot].resource != nullptr; }))
        return {};
    return value;
}
void invalidate_states(State &s, ID3D12CommandQueue *queue)
{
    for (auto &[resource, tracked] : s.baked_states)
        tracked.invalidate();
    for (auto &[resource, tracked] : s.states) {
        const bool was_shared = tracked.shared;
        tracked.observe(reinterpret_cast<uintptr_t>(queue), 0, false);
        if (!was_shared && tracked.shared)
            ++s.cross_queue_resources;
    }
}
bool baked_fence_complete(const std::shared_ptr<ID3D12Fence> &fence)
{
    const auto value = fence->GetCompletedValue();
    return value != UINT64_MAX && value >= 1;
}
bool baked_readable(State &s, ID3D12CommandQueue *queue, const Descriptor &descriptor)
{
    if (!descriptor.resource || !texture_copy_hooks_armed() || kind_of(s, descriptor.resource) != Kind::baked)
        return false;
    auto it = s.baked_states.find(descriptor.resource);
    if (it == s.baked_states.end())
        return false;
    it->second.retire(baked_fence_complete);
    if (!s.baked_copy_fences.empty())
        std::erase_if(s.baked_copy_fences, baked_fence_complete);
    return it->second.readable_on(reinterpret_cast<uintptr_t>(queue), D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE);
}
bool shader_readable(State &s, ID3D12CommandQueue *queue, const Descriptor &descriptor)
{
    if (!descriptor.resource)
        return false;
    D3D12_HEAP_PROPERTIES heap{};
    D3D12_HEAP_FLAGS flags{};
    if (SUCCEEDED(descriptor.resource->GetHeapProperties(&heap, &flags)) && heap.Type == D3D12_HEAP_TYPE_UPLOAD)
        return true;
    auto it = s.states.find(descriptor.resource);
    return it != s.states.end() &&
           it->second.readable_on(reinterpret_cast<uintptr_t>(queue), D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE);
}
}

struct Pending {
    ID3D12Device *device;
    Upload *upload;
    D3D12_CPU_DESCRIPTOR_HANDLE first;
    UINT stride;
    std::array<Descriptor, resource_count> held{};
    uint64_t frame_key = 0;
    bool submitted = false;
};

bool enabled() { return active.load(std::memory_order_acquire); }
void setup()
{
    const engine_context::Bindings bindings{runtime::loader::resolve_for_addon("g_Render_CommandContextTlsIndex"),
                                            runtime::loader::resolve_for_addon("g_Render_GfxDevice")};
    if (!bindings) {
        swofty::log("[scene-lighting] native engine context unavailable on this executable");
        return;
    }
    state().bindings = bindings;
    wchar_t trace[2]{};
    state().trace = GetEnvironmentVariableW(L"SWOFTY_SCENE_LIGHTING_TRACE", trace, 2) == 1 && trace[0] == L'1';
    active.store(true, std::memory_order_release);
    on_setname(on_name);
    on_create_rtv(on_rtv);
    on_render_targets(on_targets);
    on_barrier_observe(on_barriers);
    on_texture_copy(on_baked_copy);
    swofty::log("[scene-lighting] native engine context enabled");
}
void disable(const char *why)
{
    if (!active.exchange(false, std::memory_order_acq_rel))
        return;
    auto &s = state();
    std::lock_guard guard(s.lock);
    s.lists.clear();
    s.queues.clear();
    s.states.clear();
    s.baked_states.clear();
    s.named.clear();
    s.names.clear();
    s.mappings.clear();
    swofty::log("[scene-lighting] off: %s", why);
}
void root(ID3D12RootSignature *signature, const void *blob, SIZE_T size)
{
    if (!enabled())
        return;
    auto deserialize = reinterpret_cast<decltype(&D3D12CreateVersionedRootSignatureDeserializer)>(
        GetProcAddress(GetModuleHandleW(L"d3d12.dll"), "D3D12CreateVersionedRootSignatureDeserializer"));
    if (!deserialize)
        return;
    ID3D12VersionedRootSignatureDeserializer *reader = nullptr;
    if (FAILED(deserialize(blob, size, IID_PPV_ARGS(&reader))))
        return;
    const D3D12_VERSIONED_ROOT_SIGNATURE_DESC *desc = nullptr;
    std::vector<Range> ranges;
    if (SUCCEEDED(reader->GetRootSignatureDescAtVersion(D3D_ROOT_SIGNATURE_VERSION_1_1, &desc))) {
        const auto &signature_desc = desc->Desc_1_1;
        for (UINT a = 0; a < signature_desc.NumParameters; ++a) {
            const auto &param = signature_desc.pParameters[a];
            if (param.ParameterType != D3D12_ROOT_PARAMETER_TYPE_DESCRIPTOR_TABLE ||
                (param.ShaderVisibility != D3D12_SHADER_VISIBILITY_ALL &&
                 param.ShaderVisibility != D3D12_SHADER_VISIBILITY_PIXEL))
                continue;
            UINT offset = 0;
            for (UINT i = 0; i < param.DescriptorTable.NumDescriptorRanges; ++i) {
                const auto &range = param.DescriptorTable.pDescriptorRanges[i];
                if (range.OffsetInDescriptorsFromTableStart != D3D12_DESCRIPTOR_RANGE_OFFSET_APPEND)
                    offset = range.OffsetInDescriptorsFromTableStart;
                ranges.push_back(
                    {a, offset, range.BaseShaderRegister, range.NumDescriptors, unsigned(range.RangeType), range.RegisterSpace});
                if (range.NumDescriptors == UINT_MAX)
                    break;
                offset += range.NumDescriptors;
            }
        }
    }
    reader->Release();
    Root layout;
    layout.scene = resolve(ranges, D3D12_DESCRIPTOR_RANGE_TYPE_CBV, 4);
    layout.grid = resolve(ranges, D3D12_DESCRIPTOR_RANGE_TYPE_CBV, 9);
    for (unsigned i = 0; i < resource_count; ++i)
        layout.views[i] = resolve(ranges, D3D12_DESCRIPTOR_RANGE_TYPE_SRV, registers[i]);
    auto &s = state();
    std::lock_guard guard(s.lock);
    if (layout.scene && layout.views[1])
        s.roots[signature] = layout;
    else
        s.roots.erase(signature);
}
void mapped(ID3D12Resource *resource, const void *Bytes)
{
    if (!enabled() || !Bytes)
        return;
    const auto desc = resource->GetDesc();
    if (desc.Dimension != D3D12_RESOURCE_DIMENSION_BUFFER)
        return;
    auto alive = std::make_shared<std::atomic<bool>>(true);
    auto *lifetime = new MappingLifetime(alive);
    constexpr GUID key = {0x6beb7114, 0x89b8, 0x4ce4, {0xa2, 0x5d, 0x34, 0x19, 0xa9, 0x31, 0x64, 0x3f}};
    const bool attached = SUCCEEDED(resource->SetPrivateDataInterface(key, lifetime));
    lifetime->Release();
    auto &s = state();
    std::lock_guard guard(s.lock);
    std::erase_if(s.mappings, [](const auto &entry) { return !entry.second.alive(); });
    if (attached && enabled())
        s.mappings.insert_or_assign(resource, Mapping{resource->GetGPUVirtualAddress(), desc.Width,
                                                      static_cast<const std::byte *>(Bytes), std::move(alive)});
    else
        s.mappings.erase(resource);
}
void unmapped(ID3D12Resource *resource)
{
    if (!enabled())
        return;
    auto &s = state();
    std::lock_guard guard(s.lock);
    s.mappings.erase(resource);
}
bool wants_draw(ID3D12GraphicsCommandList *list) { return enabled() && target_list == list && is_scene_target(target_kind); }
void draw(ID3D12GraphicsCommandList *list, const ListState *bindings)
{
    if (!bindings || !bindings->known || !wants_draw(list))
        return;
    auto &s = state();
    std::lock_guard guard(s.lock);
    auto found = s.lists.find(list);
    if (found == s.lists.end())
        return;
    auto &l = found->second;
    if (l.target != Kind::primary && l.target != Kind::tonemap)
        return;
    auto root = s.roots.find(bindings->graphics_root);
    if (root == s.roots.end())
        return;
    const auto &layout = root->second;
    if (!bound(*bindings, layout.scene) || !bound(*bindings, layout.views[1]))
        return;
    const bool forward = l.target == Kind::primary;
    const auto kind = forward ? EventKind::forward : EventKind::tone;
    engine_context::Context context;
    if (!engine_context::current(s.bindings, list, context)) {
        if (s.trace && s.context_failures++ < 16)
            swofty::log("[scene-lighting] mismatched native command context");
        l.last = {};
        l.events.push(Event{kind, {}, {}, {}, false, {}});
        return;
    }
    Bindings captured;
    if (!engine_context::constant(context, 4, captured.camera.address, captured.camera.bytes) || captured.camera.bytes != 5888)
        return;
    if (forward && bound(*bindings, layout.grid) &&
        (!engine_context::constant(context, 9, captured.grid.address, captured.grid.bytes) || captured.grid.bytes != 256))
        captured.grid = {};
    DrawIdentity identity{};
    identity.camera = captured.camera.address;
    identity.grid = captured.grid.address;
    for (unsigned i = 0; i < resource_count; ++i) {
        if ((!forward && i != 1) || (i == 0 && !captured.grid.address) || !bound(*bindings, layout.views[i]))
            continue;
        uintptr_t resource = 0;
        auto &view = captured.views[i];
        if (!engine_context::resource(context, registers[i], resource, view.srv))
            continue;
        auto *candidate = reinterpret_cast<ID3D12Resource *>(resource);
        auto named = s.named.find(candidate);
        if (named == s.named.end() || named->second.kind != expected[i])
            continue;
        if (!valid_description(i, named->second.description, view.srv)) {
            if (s.trace && s.rejected_views++ < 32) {
                const auto detail = view_identity(resource, view.srv);
                swofty::log("[scene-lighting] rejected view slot=%u dimension=%u format=%u fields=%llu/%llu/%llu/%llu/%llu", i,
                            unsigned(detail.dimension), unsigned(detail.format), (unsigned long long)detail.fields[0],
                            (unsigned long long)detail.fields[1], (unsigned long long)detail.fields[2],
                            (unsigned long long)detail.fields[3], (unsigned long long)detail.fields[4]);
            }
            continue;
        }
        view.resource = candidate;
        identity.views[i] = view_identity(resource, view.srv);
    }
    if (!identity.views[1].resource ||
        (forward && !qualifies_forward([&](unsigned slot) { return identity.views[slot].resource != 0; })))
        return;
    if (l.last == identity)
        return;
    for (auto &view : captured.views)
        if (view.resource)
            view.owned = s.named.at(view.resource).resource;
    l.last = identity;
    l.events.push(Event{kind, std::make_unique<Bindings>(std::move(captured)), {}, {}, false, {}});
}
void reset(ID3D12GraphicsCommandList *list)
{
    if (!enabled())
        return;
    if (target_list == list) {
        target_list = nullptr;
        target_kind = Kind::none;
    }
    auto &s = state();
    std::lock_guard guard(s.lock);
    s.lists.erase(list);
}
bool has_events(UINT count, ID3D12CommandList *const *lists)
{
    if (!enabled())
        return false;
    auto &s = state();
    std::lock_guard guard(s.lock);
    for (UINT i = 0; i < count; ++i) {
        auto found = s.lists.find(lists[i]);
        if (found != s.lists.end() && found->second.events.pending())
            return true;
    }
    return false;
}
PendingPtr read(ID3D12GraphicsCommandList *list, ID3D12Device *device, Upload *upload, D3D12_CPU_DESCRIPTOR_HANDLE first,
                UINT stride, uint64_t frame_key)
{
    if (!enabled())
        return {};
    auto pending = std::make_shared<Pending>(Pending{device, upload, first, stride, {}, frame_key, false});
    auto &s = state();
    std::lock_guard guard(s.lock);
    s.lists[list].events.push(Event{EventKind::read, {}, {}, {}, false, pending});
    return pending;
}
void abandon(PendingPtr &pending)
{
    if (!pending)
        return;
    std::lock_guard guard(state().lock);
    pending->upload = nullptr;
    pending.reset();
}
bool submit(ID3D12CommandQueue *queue, UINT count, ID3D12CommandList *const *lists)
{
    if (!enabled())
        return false;
    bool baked_copy = false;
    auto &s = state();
    std::vector<std::pair<std::shared_ptr<Pending>, uint32_t>> updates;
    {
        std::lock_guard guard(s.lock);
        auto &owner = s.queues[queue];
        auto &timeline = owner.timeline;
        for (UINT i = 0; i < count; ++i) {
            auto found = s.lists.find(lists[i]);
            if (found == s.lists.end())
                continue;
            if (found->second.events.overflowed()) {
                if (!s.overflow_reported)
                    swofty::log("[scene-lighting] a command list outgrew its history; its lighting is withheld");
                s.overflow_reported = true;
                owner.sample.reset();
                timeline.reset();
                invalidate_states(s, queue);
                continue;
            }
            for (auto &event : found->second.events) {
                switch (event.kind) {
                case EventKind::forward: {
                    owner.sample.reset();
                    auto source = event.bindings ? source_of(s, *event.bindings) : std::nullopt;
                    if (source)
                        timeline.forward(std::move(*source));
                    else
                        timeline.unknown_forward();
                    break;
                }
                case EventKind::tone: {
                    owner.sample.reset();
                    Camera camera;
                    const auto *captured = event.bindings.get();
                    if (captured && read_camera(s, captured->camera, camera) && valid_view(s, &captured->views[1], 1))
                        timeline.tonemap(camera, view_identity(reinterpret_cast<uintptr_t>(captured->views[1].resource),
                                                               captured->views[1].srv));
                    else
                        timeline.reset();
                    break;
                }
                case EventKind::baked_copy: {
                    if (kind_of(s, event.resource.get()) != Kind::baked)
                        break;
                    auto &tracked = s.baked_states[event.resource.get()];
                    tracked.retire(baked_fence_complete);
                    const bool copy_queue = queue->GetDesc().Type == D3D12_COMMAND_LIST_TYPE_COPY;
                    baked_copy |= tracked.copy(reinterpret_cast<uintptr_t>(queue), copy_queue, event.known);
                    if (s.trace)
                        swofty::log("[scene-lighting] baked copy resource=%p queue=%p type=%u full=%d",
                                    static_cast<void *>(event.resource.get()), static_cast<void *>(queue),
                                    unsigned(queue->GetDesc().Type), event.known);
                    break;
                }
                case EventKind::barrier:
                    if (!event.resource) {
                        if (s.trace && s.wildcard_aliases < 16)
                            swofty::log("[scene-lighting] wildcard alias queue=%p type=%u tracked=%zu",
                                        static_cast<void *>(queue), unsigned(queue->GetDesc().Type), s.states.size());
                        ++s.wildcard_aliases;
                        invalidate_states(s, queue);
                    } else {
                        if (kind_of(s, event.resource.get()) == Kind::baked) {
                            auto &tracked = s.baked_states[event.resource.get()];
                            tracked.retire(baked_fence_complete);
                            const bool copy_queue = queue->GetDesc().Type == D3D12_COMMAND_LIST_TYPE_COPY;
                            baked_copy |=
                                tracked.transition(reinterpret_cast<uintptr_t>(queue), copy_queue, event.state, event.known);
                            if (s.trace)
                                swofty::log("[scene-lighting] baked transition resource=%p queue=%p type=%u state=%u known=%d",
                                            static_cast<void *>(event.resource.get()), static_cast<void *>(queue),
                                            unsigned(queue->GetDesc().Type), unsigned(event.state), event.known);
                            break;
                        }
                        auto &tracked = s.states[event.resource.get()];
                        if (s.trace && !tracked.queue)
                            swofty::log("[scene-lighting] state owner kind=%u queue=%p type=%u",
                                        unsigned(kind_of(s, event.resource.get())), static_cast<void *>(queue),
                                        unsigned(queue->GetDesc().Type));
                        const bool was_shared = tracked.shared;
                        tracked.observe(reinterpret_cast<uintptr_t>(queue), event.state, event.known);
                        if (!was_shared && tracked.shared) {
                            ++s.cross_queue_resources;
                            if (s.trace)
                                swofty::log("[scene-lighting] cross-queue barrier kind=%u prior=%p new=%p type=%u",
                                            unsigned(kind_of(s, event.resource.get())), reinterpret_cast<void *>(tracked.queue),
                                            static_cast<void *>(queue), unsigned(queue->GetDesc().Type));
                        }
                    }
                    break;
                case EventKind::read: {
                    auto pending = event.pending.lock();
                    if (!pending || !pending->upload || pending->submitted)
                        break;
                    pending->submitted = true;
                    if (!owner.sample || owner.frame_key != pending->frame_key) {
                        owner.reason = timeline.reason();
                        owner.sample = timeline.take();
                        owner.frame_key = pending->frame_key;
                    }
                    auto source = owner.sample;
                    *pending->upload = {};
                    const uint32_t valid = source ? validity(source->data.light_counts, source->data.probe_count,
                                                             [&](unsigned slot) {
                                                                 return slot == 8
                                                                            ? baked_readable(s, queue, source->resources[slot])
                                                                            : shader_readable(s, queue, source->resources[slot]);
                                                             })
                                                  : 0;
                    if (source) {
                        source->data.camera_valid = 1;
                        source->data.valid = valid;
                        *pending->upload = source->data;
                        if (valid) {
                            pending->held = std::move(source->resources);
                            updates.emplace_back(pending, valid);
                        }
                    }
                    if (s.trace && source && source->resources[8].resource)
                        swofty::log(
                            "[world-lightmap] available=%d scale=%g,%g bias=%g,%g factors=%g,%g", (valid & VALID_BAKED) != 0,
                            source->data.baked_scale_bias[0], source->data.baked_scale_bias[1], source->data.baked_scale_bias[2],
                            source->data.baked_scale_bias[3], source->data.baked_factors[0], source->data.baked_factors[1]);
                    if (s.trace || s.reports++ < 120)
                        swofty::log("[scene-lighting] sample valid=%u association=%s readable volume=%d exposure=%d probe=%d "
                                    "shadow=%d wildcard_aliases=%u cross_queue_resources=%u rejected_views=%u",
                                    pending->upload->valid, owner.reason,
                                    source && shader_readable(s, queue, source->resources[0]),
                                    source && shader_readable(s, queue, source->resources[1]),
                                    source && shader_readable(s, queue, source->resources[5]),
                                    source && shader_readable(s, queue, source->resources[7]), s.wildcard_aliases,
                                    s.cross_queue_resources, s.rejected_views);
                    break;
                }
                }
            }
        }
    }
    // Descriptor callbacks can re-enter the probe. Their resources are held
    // until the consuming postfx slot's fence has completed.
    for (const auto &[pending, valid] : updates) {
        for (unsigned k = 0; k < resource_count; ++k) {
            const auto &view = pending->held[k];
            if (!view.resource || !(valid & SLOT_GROUPS[k]))
                continue;
            D3D12_CPU_DESCRIPTOR_HANDLE at{pending->first.ptr + SIZE_T(k) * pending->stride};
            auto desc = view.srv;
            if (k == 7) {
                desc.Texture2DArray.ArraySize = 1;
                desc.Texture2DArray.MipLevels = 1;
            } else if (k == 8) {
                desc.Texture2D.MipLevels = 1;
            }
            pending->device->CreateShaderResourceView(view.resource, &desc, at);
        }
    }
    return baked_copy;
}

void baked_copy_submitted(ID3D12CommandQueue *queue)
{
    // This call runs after the game's ExecuteCommandLists, under its existing
    // per-queue submit lock. A private signal supplies completion proof without
    // waiting on the GPU or modifying the game's resources or fences.
    ID3D12Device *device = nullptr;
    ID3D12Fence *created = nullptr;
    if (SUCCEEDED(queue->GetDevice(IID_PPV_ARGS(&device)))) {
        device->CreateFence(0, D3D12_FENCE_FLAG_NONE, IID_PPV_ARGS(&created));
        device->Release();
    }
    std::shared_ptr<ID3D12Fence> fence;
    if (created) {
        fence = {created, [](ID3D12Fence *value) { value->Release(); }};
        if (FAILED(queue->Signal(created, 1)))
            fence.reset();
    }
    auto &s = state();
    std::lock_guard guard(s.lock);
    if (fence) {
        std::erase_if(s.baked_copy_fences, baked_fence_complete);
        s.baked_copy_fences.push_back(fence);
    }
    for (auto &[resource, tracked] : s.baked_states)
        tracked.submitted(reinterpret_cast<uintptr_t>(queue), fence);
    if (s.trace)
        swofty::log("[scene-lighting] baked copy completion queue=%p fence=%p", static_cast<void *>(queue),
                    static_cast<void *>(fence.get()));
}
}
