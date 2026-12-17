// Opt-in onboard spray producer for Steam depot 26566308.
#include "core/runtime/build.hpp"
#include "core/runtime/hook_errors.hpp"

#include <safetyhook.hpp>

#include <array>
#include <cmath>
#include <cstring>
#include <cwchar>
#include <filesystem>
#include <fstream>
#include <mutex>
#include <memory>
#include <thread>

namespace live_spray_readback {
constexpr UINT64 row_capacity = 10240, row_stride = 672;
constexpr UINT64 render_bytes = row_capacity * row_stride, instance_bytes = 101376, definition_bytes = 1408;
constexpr GUID debug_name = {0x4cca5fd8,0x921f,0x42c8,{0x85,0x66,0x70,0xca,0xf2,0xa9,0xb7,0x41}};
using render::d3d12::barrier_original;

#include "live_capped_wake.inl"

struct State {
    CappedWake *gpu = nullptr;
    safetyhook::MidHook camera_hook;
    ID3D12Resource *game_atlas = nullptr;
    float spawn_exposure = -1;
    std::shared_ptr<CappedWake::Sample> writing, finished;
    uint32_t pose_view = 0, writing_view = 0, finished_view = 0;
    UINT64 finished_at = 0;
    std::atomic<bool> gpu_ready{false};
    std::atomic<UINT64> gpu_next{0};
    std::mutex mutex;
    std::filesystem::path output;
    ID3D12Resource *readback = nullptr, *instances = nullptr, *definitions = nullptr;
    ID3D12Resource *recorded_instances = nullptr, *recorded_definitions = nullptr;
    ID3D12Fence *fence = nullptr;
    ID3D12GraphicsCommandList *list = nullptr;
    ID3D12CommandQueue *queue = nullptr;
    UINT64 fence_value = 0, pending = 0, published = 0, recorded_at = 0, view_at = 0;
    std::array<float, 12> view{};
    bool failed = false;
};
static State *state;

static bool onboard_view(const frontend::view::State &camera) {
    using namespace frontend::view;
    return camera.valid && !(camera.flags & (MENU | PHOTO | CUTSCENE)) &&
           (camera.kind == COCKPIT || camera.kind == TCAM || camera.kind == TCAM_OFFSET ||
            camera.kind == NOSE || camera.kind == NOSE_ALT || camera.kind == WING);
}

static void save_pose(const float *pose, uint32_t serial, UINT64 now) {
    auto &s = *state;
    for (size_t i = 0; i < s.view.size(); ++i)
        if (!std::isfinite(pose[i])) return;
    std::lock_guard lock(s.mutex);
    if (now < s.view_at) return;
    std::memcpy(s.view.data(), pose, sizeof s.view);
    if (!s.view_at) swofty::log("[live-spray] received first camera pose");
    s.pose_view = serial;
    s.view_at = now;
}

template <class T> static bool read_camera_memory(uintptr_t address, T &out) {
    SIZE_T read = 0;
    return address && ReadProcessMemory(GetCurrentProcess(), reinterpret_cast<const void *>(address), &out,
                                        sizeof(out), &read) && read == sizeof(out);
}

// This site processes the ordered wheel VFX rows. Only the first row in the primary view gives the camera used
// for that view's volumes. The field offsets and register use were checked on Steam depot 26566308.
static void observe_camera(safetyhook::Context &ctx) {
    if (ctx.r13 || !ctx.r11) return;
    const auto camera_view = frontend::view::current();
    if (!onboard_view(camera_view)) return;
    unsigned base = 0;
    if (!read_camera_memory(ctx.r11 + 0x1d4, base) || unsigned(ctx.rbx) != base) return;
    // Keep the pose current every frame. Throttling this read to the GPU dispatch cadence can
    // leave a full update interval between the sampled camera and the volume rows.
    const UINT64 now = GetTickCount64();
    uintptr_t views = 0, begin = 0, end = 0, camera = 0;
    if (!read_camera_memory(ctx.r11 + 0xf0d20, views) || !views ||
        !read_camera_memory(views + 8, begin) || !read_camera_memory(views + 16, end) ||
        begin >= end || !read_camera_memory(begin, camera) || !camera) return;
    std::array<float, 16> transform{};
    if (!read_camera_memory(camera + 0xf0, transform)) return;
    const float pose[] = {transform[12], transform[13], transform[14], transform[0], transform[1], transform[2],
                          transform[4], transform[5], transform[6], transform[8], transform[9], transform[10]};
    if (frontend::view::current().serial == camera_view.serial) save_pose(pose, camera_view.serial, now);
}

static bool install_camera_hook(State &s) {
    using namespace runtime::build_proof;
    static constexpr Proof layout{"the primary render camera in the wheel VFX job", bit(Build::steam_1_0_145)};
    static constexpr Gate gate{"onboard spray camera", &layout};
    if (!runtime::holds(gate)) return false;
    constexpr runtime::Sig site{"site_Render_WheelVfxOrderedRow",
        "C5 F8 28 45 00 C5 F8 28 4D 10 C5 F8 14 45 20 C5 F0 14 4D 30",
        0x3b27522, runtime::Sig::addr, 0, 0, 0, ".tls$"};
    const auto at = runtime::find(site, "primary spray camera", "live-spray");
    if (!at || at != swofty::api->module_base() + site.rva) return false;
    auto hook = safetyhook::MidHook::create(reinterpret_cast<void *>(at), observe_camera);
    if (!hook) {
        swofty::log("[live-spray] primary camera hook failed: %s", runtime::hook_error(hook.error()).c_str());
        return false;
    }
    s.camera_hook = std::move(*hook);
    swofty::log("[live-spray] primary camera hook armed in core");
    return true;
}

static bool named(ID3D12Resource *res, const wchar_t *expected) {
    wchar_t text[128]{};
    UINT size = sizeof text;
    return SUCCEEDED(res->GetPrivateData(debug_name, &size, text)) && size < sizeof text && std::wcscmp(text, expected) == 0;
}

static bool upload(ID3D12Resource *res, UINT64 width) {
    const auto desc = res->GetDesc();
    D3D12_HEAP_PROPERTIES properties{};
    D3D12_HEAP_FLAGS flags{};
    return desc.Dimension == D3D12_RESOURCE_DIMENSION_BUFFER && desc.Width == width &&
           SUCCEEDED(res->GetHeapProperties(&properties, &flags)) &&
           (properties.Type == D3D12_HEAP_TYPE_UPLOAD ||
            (properties.Type == D3D12_HEAP_TYPE_CUSTOM &&
             properties.CPUPageProperty == D3D12_CPU_PAGE_PROPERTY_WRITE_COMBINE &&
             properties.MemoryPoolPreference == D3D12_MEMORY_POOL_L0));
}

static void on_name(ID3D12Object *object, const wchar_t *name) {
    if (!state || !name) return;
    if (std::wcscmp(name, L"eaid://vfx_package/param_particles/textures/kickup_volume_dense.DDS.image") == 0) {
        ID3D12Resource *texture = nullptr;
        if (FAILED(object->QueryInterface(IID_PPV_ARGS(&texture)))) return;
        const auto desc = texture->GetDesc();
        if (desc.Dimension != D3D12_RESOURCE_DIMENSION_TEXTURE2D || desc.Width != 128 || desc.Height != 128 ||
            desc.DepthOrArraySize != 64 || (desc.Format != DXGI_FORMAT_BC5_UNORM && desc.Format != DXGI_FORMAT_BC5_TYPELESS)) {
            texture->Release();
            return;
        }
        std::lock_guard lock(state->mutex);
        if (state->game_atlas) state->game_atlas->Release();
        state->game_atlas = texture;
        swofty::log("[live-spray] found the game's dense spray atlas");
        return;
    }
    const bool authored = std::wcscmp(name, L"eaid://ego_package/volume_instance_buffer") == 0;
    const bool definitions = std::wcscmp(name, L"eaid://ego_package/volume_buffer") == 0;
    if (!authored && !definitions) return;
    ID3D12Resource *res = nullptr;
    if (FAILED(object->QueryInterface(IID_PPV_ARGS(&res)))) return;
    if (!upload(res, authored ? instance_bytes : definition_bytes)) {
        res->Release();
        return;
    }
    std::lock_guard lock(state->mutex);
    auto *&target = authored ? state->instances : state->definitions;
    if (!target) swofty::log(authored ? "[live-spray] found authored instances" : "[live-spray] found volume definitions");
    if (target) target->Release();
    target = res;
}

static bool allocate(State &s, ID3D12Resource *source, ID3D12Resource *game_atlas = nullptr) {
    if (s.fence) return true;
    ID3D12Device *device = nullptr;
    if (FAILED(source->GetDevice(IID_PPV_ARGS(&device)))) return false;
    D3D12_RESOURCE_DESC desc{};
    desc.Dimension = D3D12_RESOURCE_DIMENSION_BUFFER;
    desc.Width = sizeof(float);
    desc.Height = 1;
    desc.DepthOrArraySize = 1;
    desc.MipLevels = 1;
    desc.SampleDesc.Count = 1;
    desc.Layout = D3D12_TEXTURE_LAYOUT_ROW_MAJOR;
    D3D12_HEAP_PROPERTIES heap{};
    heap.Type = D3D12_HEAP_TYPE_READBACK;
    heap.CreationNodeMask = heap.VisibleNodeMask = 1;
    const bool ok = SUCCEEDED(device->CreateFence(0, D3D12_FENCE_FLAG_NONE, IID_PPV_ARGS(&s.fence))) &&
                    SUCCEEDED(device->CreateCommittedResource(&heap, D3D12_HEAP_FLAG_NONE, &desc,
                        D3D12_RESOURCE_STATE_COPY_DEST, nullptr, IID_PPV_ARGS(&s.readback)));
    const bool ready = ok && s.gpu->initialize(device, s.output, game_atlas);
    device->Release();
    return ready;
}

static void on_barrier(ID3D12GraphicsCommandList *list, UINT count, const D3D12_RESOURCE_BARRIER *barriers) {
    if (!state || count < 2 || list->GetType() != D3D12_COMMAND_LIST_TYPE_DIRECT) return;
    if (!state->gpu_ready.load(std::memory_order_acquire) ||
        GetTickCount64() < state->gpu_next.load(std::memory_order_relaxed)) return;
    const auto camera = frontend::view::current();
    if (!onboard_view(camera)) return;
    ID3D12Resource *rows = nullptr, *counter = nullptr;
    for (UINT i = 0; i < count; ++i) {
        const auto &b = barriers[i];
        if (b.Type != D3D12_RESOURCE_BARRIER_TYPE_TRANSITION || b.Flags != D3D12_RESOURCE_BARRIER_FLAG_NONE ||
            b.Transition.Subresource != D3D12_RESOURCE_BARRIER_ALL_SUBRESOURCES ||
            b.Transition.StateBefore != D3D12_RESOURCE_STATE_UNORDERED_ACCESS ||
            b.Transition.StateAfter != D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE) continue;
        auto *r = b.Transition.pResource;
        const auto desc = r->GetDesc();
        if (desc.Dimension != D3D12_RESOURCE_DIMENSION_BUFFER) continue;
        if (desc.Width == render_bytes && named(r,L"eaid://ego_package/render_instance_buffer")) rows = r;
        if (desc.Width == 4 && named(r,L"eaid://ego_package/render_instance_index_count_buffer")) counter = r;
    }
    if (!rows || !counter) return;
    auto &s = *state;
    std::lock_guard lock(s.mutex);
    const auto now = GetTickCount64();
    static bool matched = false;
    if (!matched) {
        matched = true;
        swofty::log("[live-spray] matched wake export barrier, pose=%d instances=%d definitions=%d",
            s.view_at != 0, s.instances != nullptr, s.definitions != nullptr);
    }
    if (s.pose_view != camera.serial) return;
    if (s.gpu->atlas != s.game_atlas) return;
    if (s.failed || s.list || s.pending != s.published || now - s.recorded_at < 66 ||
        !s.view_at || now - s.view_at > 200 || !s.instances || !s.definitions) return;
    render::d3d12::ListState saved;
    if (!render::d3d12::list_state(list, saved) || !saved.known || !saved.pso || !saved.compute_root ||
        saved.state_object) return;
    ID3D12Resource *inputs[] = {rows, counter, s.instances, s.definitions};
    const auto slot = std::find_if(s.gpu->pool.begin(), s.gpu->pool.end(),
                                   [](const auto &sample) { return sample.use_count() == 1; });
    if (slot == s.gpu->pool.end()) return;
    s.writing = *slot;
    s.writing_view = camera.serial;
    const bool continuous = s.writing && s.finished && s.finished_view == camera.serial && now - s.finished_at <= 250;
    s.gpu->record(list, saved, inputs, s.view, s.readback, s.writing ? s.writing->resource : nullptr,
                  continuous ? s.finished->resource : nullptr,
                  continuous ? float(now - s.finished_at) * .001f : .066f);
    s.instances->AddRef();
    s.definitions->AddRef();
    s.recorded_instances = s.instances;
    s.recorded_definitions = s.definitions;
    s.recorded_at = now;
    s.gpu_next.store(now + 66, std::memory_order_relaxed);
    s.list = list;
    s.queue = nullptr;
}

static void on_exec(ID3D12CommandQueue *queue, UINT count, ID3D12CommandList *const *lists, render::d3d12::ExecPlan &plan) {
    auto &s = *state;
    std::lock_guard lock(s.mutex);
    if (!s.list || s.failed) return;
    for (UINT i = 0; i < count; ++i) {
        if (lists[i] != s.list) continue;
        if (s.queue && s.queue != queue) { s.failed = true; return; }
        s.queue = queue;
        const auto value = ++s.fence_value;
        s.pending = value;
        plan.after(i, [value](ID3D12CommandQueue *q) {
            std::lock_guard signal_lock(state->mutex);
            if (FAILED(q->Signal(state->fence, value))) state->failed = true;
        });
    }
}

static void on_reset(ID3D12GraphicsCommandList *list) {
    std::lock_guard lock(state->mutex);
    if (state->list != list) return;
    state->list = nullptr;
    if (state->pending == state->published) {
        state->writing.reset();
        state->recorded_instances->Release();
        state->recorded_definitions->Release();
        state->recorded_instances = state->recorded_definitions = nullptr;
    }
}

static void gpu_worker() {
    auto &s = *state;
    ID3D12Resource *source = nullptr;
    ID3D12Resource *atlas = nullptr;
    while (!source) {
        Sleep(25);
        std::lock_guard lock(s.mutex);
        if (!s.game_atlas) continue;
        source = s.instances;
        if (source) {
            source->AddRef();
            atlas = s.game_atlas;
            if (atlas) atlas->AddRef();
        }
    }
    const bool ready = allocate(s, source, atlas);
    if (atlas) atlas->Release();
    source->Release();
    if (!ready) {
        swofty::log("[live-spray] capped GPU wake setup failed");
        return;
    }
    s.gpu_ready.store(true, std::memory_order_release);
    swofty::log("[live-spray] capped GPU wake resources prepared on the worker");
    swofty::log("[live-spray] bound the game's dense spray atlas");
    for (;;) {
        Sleep(4);
        std::lock_guard lock(s.mutex);
        if (s.failed) return;
        if (s.list || s.pending == s.published || s.fence->GetCompletedValue() < s.pending) continue;
        s.finished = std::move(s.writing);
        s.finished_view = s.writing_view;
        s.finished_at = s.recorded_at;
        const D3D12_RANGE range{0, sizeof(float)};
        void *mapped = nullptr;
        s.spawn_exposure = -1;
        if (SUCCEEDED(s.readback->Map(0, &range, &mapped))) {
            float target = 0;
            std::memcpy(&target, mapped, sizeof(target));
            const D3D12_RANGE none{0, 0};
            s.readback->Unmap(0, &none);
            if (std::isfinite(target) && target >= 0 && target <= 1) s.spawn_exposure = target;
        }
        s.recorded_instances->Release();
        s.recorded_definitions->Release();
        s.recorded_instances = s.recorded_definitions = nullptr;
        if (!s.published) swofty::log("[live-spray] published first GPU-only wake sample");
        s.published = s.pending;
    }
}

static void init(bool declared_spray) {
    if (!declared_spray) return;
    const auto directory = std::filesystem::path(runtime::swofty_root()) / L"postfx" / L"spray";
    std::error_code error;
    if (!std::filesystem::is_regular_file(directory / L"live.dxil", error) ||
        !std::filesystem::is_regular_file(directory / L"reduce.dxil", error)) {
        swofty::log("[live-spray] onboard spray shaders were not staged");
        return;
    }
    state = new State;
    if (!install_camera_hook(*state)) {
        delete state;
        state = nullptr;
        return;
    }
    state->output = directory;
    state->gpu = new CappedWake;
    render::d3d12::on_setname(on_name);
    render::d3d12::on_barrier_observe(on_barrier);
    render::d3d12::on_exec(on_exec);
    render::d3d12::on_reset(on_reset);
    std::thread(gpu_worker).detach();
    swofty::log("[live-spray] enabled the staged onboard spray producer");
}

} // namespace live_spray_readback

extern "C" __declspec(dllexport) int SwoftyCoreSpraySpawnExposure(float *out) {
    auto *s = live_spray_readback::state;
    if (!s || !out) return 0;
    const auto camera = frontend::view::current();
    if (!live_spray_readback::onboard_view(camera)) return 0;
    std::lock_guard lock(s->mutex);
    if (s->spawn_exposure < 0 || camera.serial != s->finished_view || GetTickCount64() - s->finished_at > 250 ||
        s->game_atlas != s->gpu->atlas) return 0;
    *out = s->spawn_exposure;
    return 1;
}

ID3D12Resource *find_spray_exposure(uint32_t view, std::shared_ptr<void> &held, UINT &offset) {
    auto *s = live_spray_readback::state;
    if (!s) return nullptr;
    std::lock_guard lock(s->mutex);
    if (!s->finished || view != s->finished_view || GetTickCount64() - s->finished_at > 250 ||
        s->game_atlas != s->gpu->atlas) return nullptr;
    held = s->finished;
    offset = live_spray_readback::CappedWake::film_offset;
    return s->finished->resource;
}
