#include "core/render/d3d12/removal_trace.hpp"

#include "core/diagnostics/crash/dred.hpp"
#include "core/diagnostics/perf/sysmem.hpp"
#include "core/hud/hardware_settings.hpp"
#include "core/hud/overlay/settings.hpp"
#include "core/render/d3d12/device_hooks.hpp"
#include "core/render/d3d12/fence_trace.hpp"
#include "core/render/d3d12/hooking.hpp"
#include "core/render/d3d12_hooks.hpp"
#include "core/render/fence_trace_logic.hpp"
#include "core/render/removal_trace_logic.hpp"
#include "core/runtime/runtime.hpp"

#include <dxgi1_4.h>
#include <safetyhook.hpp>
#include <swofty/mixin.hpp>

#include <atomic>
#include <mutex>
#include <string>

namespace render::d3d12 {

namespace {

namespace rt = removal_trace;
namespace ft = fence_trace;

constexpr size_t TILES_SLOT = 8, SIGNAL_SLOT = 14, WAIT_SLOT = 15;
constexpr size_t CLOSE_SLOT = 9;
constexpr size_t EVENT_SLOT = 9, CPU_SIGNAL_SLOT = 10;
constexpr size_t GRAPHICS_PSO_SLOT = 10, COMPUTE_PSO_SLOT = 11, COMMITTED_SLOT = 27, HEAP_SLOT = 28, PLACED_SLOT = 29,
                 STREAM_PSO_SLOT = 47;
constexpr int DEVICES = 4;
constexpr uint32_t LINES_PER_KIND = 16;
// WKPDID_D3DDebugObjectNameW and WKPDID_D3DDebugObjectName, spelled out so no GUID library is needed.
constexpr GUID WIDE_NAME{0x4cca5fd8, 0x921f, 0x42c8, {0x85, 0x66, 0x70, 0xca, 0xf2, 0xa9, 0xb7, 0x41}};
constexpr GUID NARROW_NAME{0x429b8c22, 0x9188, 0x4b0c, {0x87, 0x42, 0xac, 0xb0, 0xbf, 0x85, 0xc2, 0x00}};

struct TraceHooks : runtime::loader::HookSet<> {
    safetyhook::InlineHook close, tiles, signal, wait, committed, heap, placed, graphics, compute, stream, fence_event,
        fence_signal;
};

TraceHooks hooks;
constinit std::atomic<bool> armed{false}, watching{false};
constinit std::atomic<const char *> last_healthy{"none"};
constinit std::atomic<ID3D12Device *> seen_devices[DEVICES]{};
constinit std::mutex failed_lock;
constinit rt::FailedLists failed;
constinit std::atomic<uint32_t> failed_count{0};
constinit std::mutex report_lock;
std::string report;
constinit rt::Cap close_cap{LINES_PER_KIND}, submit_cap{LINES_PER_KIND}, committed_cap{LINES_PER_KIND}, heap_cap{LINES_PER_KIND},
    placed_cap{LINES_PER_KIND}, pipeline_cap{LINES_PER_KIND}, queue_cap{LINES_PER_KIND};
thread_local bool present_healthy;

std::string debug_name(ID3D12Object *o)
{
    if (!o)
        return {};
    wchar_t wide[96] = {};
    UINT bytes = sizeof wide - sizeof(wchar_t);
    std::string out;
    if (SUCCEEDED(o->GetPrivateData(WIDE_NAME, &bytes, wide)) && bytes) {
        for (const wchar_t *c = wide; *c; c++)
            out += *c >= 0x20 && *c < 0x7f ? char(*c) : '?';
        return out;
    }
    char narrow[96] = {};
    bytes = sizeof narrow - 1;
    if (SUCCEEDED(o->GetPrivateData(NARROW_NAME, &bytes, narrow)) && bytes)
        for (const char *c = narrow; *c; c++)
            out += *c >= 0x20 && *c < 0x7f ? *c : '?';
    return out;
}

void remember(ID3D12Device *dev)
{
    for (auto &slot : seen_devices) {
        ID3D12Device *held = slot.load(std::memory_order_acquire);
        if (held == dev)
            return;
        if (!held && slot.compare_exchange_strong(held, dev)) {
            dev->AddRef();
            return;
        }
        if (held == dev)
            return;
    }
}

// Tried only, since the crash report can ask while a crashed thread holds the lock.
std::string failed_text()
{
    std::unique_lock<std::mutex> g(failed_lock, std::try_to_lock);
    return g ? failed.text() : "unknown";
}

std::string memory_text()
{
    perf::logic::MemoryMinute m = perf::sysmem::sample(0);
    std::string line = perf::logic::memory_line(m);
    size_t at = line.find("memory:");
    std::string out = std::string(rt::TAG) + "at removal: " + (at == std::string::npos ? line : line.substr(at));
    if (m.system_known)
        out += "; commit free " + perf::logic::mib(m.commit_free) + " MiB";
    return out;
}

// Writes the removal once, from whichever check sees it first.
void report_removal(rt::Verdict verdict, const rt::Call &call, int32_t reason)
{
    if (!watching.exchange(false))
        return;
    std::string line = rt::removal_line(verdict, call, reason, last_healthy.load(), failed_text());
    swofty::log("%s", line.c_str());
    std::string memory = memory_text();
    swofty::log("%s", memory.c_str());
    std::lock_guard<std::mutex> g(report_lock);
    report = line + "\n" + memory + "\n";
}

HRESULT STDMETHODCALLTYPE close_hook(ID3D12GraphicsCommandList *list)
{
    HRESULT hr = hooks.close.unsafe_call<HRESULT>(list);
    if (SUCCEEDED(hr)) {
        if (failed_count.load(std::memory_order_relaxed)) {
            std::lock_guard<std::mutex> g(failed_lock);
            failed.drop(reinterpret_cast<uintptr_t>(list));
            failed_count.store(uint32_t(failed.size()), std::memory_order_relaxed);
        }
        return hr;
    }
    {
        std::lock_guard<std::mutex> g(failed_lock);
        failed.add(reinterpret_cast<uintptr_t>(list));
        failed_count.store(uint32_t(failed.size()), std::memory_order_relaxed);
    }
    if (uint32_t n = close_cap.take())
        swofty::log("%sClose failed %s on list 0x%llx (type %d) %s%s", rt::TAG, rt::hresult_text(hr).c_str(),
                    (unsigned long long)reinterpret_cast<uintptr_t>(list), int(list->GetType()),
                    rt::named(debug_name(list)).c_str(), close_cap.suffix(n));
    return hr;
}

void log_queue_failure(const char *call, ID3D12CommandQueue *q, HRESULT hr)
{
    if (uint32_t n = queue_cap.take())
        swofty::log("%s%s failed %s on queue 0x%llx %s%s", rt::TAG, call, rt::hresult_text(hr).c_str(),
                    (unsigned long long)reinterpret_cast<uintptr_t>(q), rt::named(debug_name(q)).c_str(), queue_cap.suffix(n));
}

void STDMETHODCALLTYPE tiles_hook(ID3D12CommandQueue *q, ID3D12Resource *resource, UINT regions,
                                  const D3D12_TILED_RESOURCE_COORDINATE *starts, const D3D12_TILE_REGION_SIZE *sizes,
                                  ID3D12Heap *heap, UINT ranges, const D3D12_TILE_RANGE_FLAGS *range_flags, const UINT *offsets,
                                  const UINT *counts, D3D12_TILE_MAPPING_FLAGS flags)
{
    TraceCheck check("ID3D12CommandQueue::UpdateTileMappings", q);
    hooks.tiles.unsafe_call<void>(q, resource, regions, starts, sizes, heap, ranges, range_flags, offsets, counts, flags);
}

HRESULT STDMETHODCALLTYPE signal_hook(ID3D12CommandQueue *q, ID3D12Fence *fence, UINT64 value)
{
    TraceCheck check("ID3D12CommandQueue::Signal", q);
    HRESULT hr = hooks.signal.unsafe_call<HRESULT>(q, fence, value);
    check.returned(hr);
    if (FAILED(hr))
        log_queue_failure("Signal", q, hr);
    else
        fences::queue_signalled(q, fence, value);
    return hr;
}

HRESULT STDMETHODCALLTYPE wait_hook(ID3D12CommandQueue *q, ID3D12Fence *fence, UINT64 value)
{
    TraceCheck check("ID3D12CommandQueue::Wait", q);
    HRESULT hr = hooks.wait.unsafe_call<HRESULT>(q, fence, value);
    check.returned(hr);
    if (FAILED(hr))
        log_queue_failure("Wait", q, hr);
    else
        fences::queue_waiting(q, fence, value);
    return hr;
}

HRESULT STDMETHODCALLTYPE fence_event_hook(ID3D12Fence *fence, UINT64 value, HANDLE event)
{
    HRESULT hr = hooks.fence_event.unsafe_call<HRESULT>(fence, value, event);
    if (SUCCEEDED(hr))
        fences::event_set(fence, value, event);
    return hr;
}

HRESULT STDMETHODCALLTYPE fence_signal_hook(ID3D12Fence *fence, UINT64 value)
{
    HRESULT hr = hooks.fence_signal.unsafe_call<HRESULT>(fence, value);
    if (SUCCEEDED(hr))
        fences::cpu_signalled(fence, value);
    return hr;
}

std::string shape_text(const D3D12_RESOURCE_DESC *d)
{
    if (!d)
        return "no description";
    rt::ResourceShape r;
    r.dimension = int(d->Dimension);
    r.format = int(d->Format);
    r.flags = int(d->Flags);
    r.layout = int(d->Layout);
    r.width = d->Width;
    r.height = d->Height;
    r.depth = d->DepthOrArraySize;
    r.mips = d->MipLevels;
    r.samples = d->SampleDesc.Count;
    return rt::resource_text(r);
}

void log_create(rt::Cap &cap, const char *what, ID3D12Device *dev, HRESULT hr, const std::string &detail)
{
    if (uint32_t n = cap.take())
        swofty::log("%s%s failed %s (device reason %s): %s%s", rt::TAG, what, rt::hresult_text(hr).c_str(),
                    rt::hresult_text(dev->GetDeviceRemovedReason()).c_str(), detail.c_str(), cap.suffix(n));
}

HRESULT STDMETHODCALLTYPE committed_hook(ID3D12Device *dev, const D3D12_HEAP_PROPERTIES *heap, D3D12_HEAP_FLAGS heap_flags,
                                         const D3D12_RESOURCE_DESC *desc, D3D12_RESOURCE_STATES state,
                                         const D3D12_CLEAR_VALUE *clear, REFIID riid, void **out)
{
    TraceCheck check("ID3D12Device::CreateCommittedResource", dev);
    HRESULT hr = hooks.committed.unsafe_call<HRESULT>(dev, heap, heap_flags, desc, state, clear, riid, out);
    check.returned(hr);
    if (FAILED(hr))
        log_create(committed_cap, "CreateCommittedResource", dev, hr,
                   shape_text(desc) + " heap type " + std::to_string(heap ? int(heap->Type) : -1) + " heap flags " +
                       std::to_string(int(heap_flags)) + " state " + std::to_string(int(state)));
    return hr;
}

HRESULT STDMETHODCALLTYPE heap_hook(ID3D12Device *dev, const D3D12_HEAP_DESC *desc, REFIID riid, void **out)
{
    TraceCheck check("ID3D12Device::CreateHeap", dev);
    HRESULT hr = hooks.heap.unsafe_call<HRESULT>(dev, desc, riid, out);
    check.returned(hr);
    if (FAILED(hr))
        log_create(heap_cap, "CreateHeap", dev, hr,
                   desc ? std::to_string(desc->SizeInBytes >> 10) + " KiB, type " + std::to_string(int(desc->Properties.Type)) +
                              " flags " + std::to_string(int(desc->Flags)) + " alignment " + std::to_string(desc->Alignment)
                        : std::string("no description"));
    return hr;
}

HRESULT STDMETHODCALLTYPE placed_hook(ID3D12Device *dev, ID3D12Heap *heap, UINT64 offset, const D3D12_RESOURCE_DESC *desc,
                                      D3D12_RESOURCE_STATES state, const D3D12_CLEAR_VALUE *clear, REFIID riid, void **out)
{
    TraceCheck check("ID3D12Device::CreatePlacedResource", dev);
    HRESULT hr = hooks.placed.unsafe_call<HRESULT>(dev, heap, offset, desc, state, clear, riid, out);
    check.returned(hr);
    if (FAILED(hr)) {
        std::string where = " at offset " + std::to_string(offset);
        if (heap)
            where += " of a " + std::to_string(heap->GetDesc().SizeInBytes >> 10) + " KiB heap " + rt::named(debug_name(heap));
        log_create(placed_cap, "CreatePlacedResource", dev, hr,
                   shape_text(desc) + where + " state " + std::to_string(int(state)));
    }
    return hr;
}

HRESULT STDMETHODCALLTYPE graphics_hook(ID3D12Device *dev, const D3D12_GRAPHICS_PIPELINE_STATE_DESC *desc, REFIID riid,
                                        void **out)
{
    TraceCheck check("ID3D12Device::CreateGraphicsPipelineState", dev);
    HRESULT hr = hooks.graphics.unsafe_call<HRESULT>(dev, desc, riid, out);
    check.returned(hr);
    if (FAILED(hr))
        log_create(pipeline_cap, "CreateGraphicsPipelineState", dev, hr,
                   desc ? "VS " + std::to_string(desc->VS.BytecodeLength) + " B, PS " + std::to_string(desc->PS.BytecodeLength) +
                              " B, " + std::to_string(desc->NumRenderTargets) + " target(s), format " +
                              std::to_string(int(desc->RTVFormats[0])) + ", depth " + std::to_string(int(desc->DSVFormat)) +
                              ", samples " + std::to_string(desc->SampleDesc.Count)
                        : std::string("no description"));
    return hr;
}

HRESULT STDMETHODCALLTYPE compute_hook(ID3D12Device *dev, const D3D12_COMPUTE_PIPELINE_STATE_DESC *desc, REFIID riid, void **out)
{
    TraceCheck check("ID3D12Device::CreateComputePipelineState", dev);
    HRESULT hr = hooks.compute.unsafe_call<HRESULT>(dev, desc, riid, out);
    check.returned(hr);
    if (FAILED(hr))
        log_create(pipeline_cap, "CreateComputePipelineState", dev, hr,
                   desc ? "CS " + std::to_string(desc->CS.BytecodeLength) + " B" : std::string("no description"));
    return hr;
}

HRESULT STDMETHODCALLTYPE stream_hook(ID3D12Device2 *dev, const D3D12_PIPELINE_STATE_STREAM_DESC *desc, REFIID riid, void **out)
{
    TraceCheck check("ID3D12Device2::CreatePipelineState", static_cast<ID3D12Device *>(dev));
    HRESULT hr = hooks.stream.unsafe_call<HRESULT>(dev, desc, riid, out);
    check.returned(hr);
    if (FAILED(hr))
        log_create(pipeline_cap, "CreatePipelineState", dev, hr,
                   desc ? "a " + std::to_string(desc->SizeInBytes) + " B pipeline stream" : std::string("no description"));
    return hr;
}

// The device behind a swapchain, with a reference; null when it has none.
ID3D12Device *device_of(IDXGISwapChain3 *sc)
{
    ID3D12CommandQueue *q = nullptr;
    ID3D12Device *dev = nullptr;
    if (SUCCEEDED(sc->GetDevice(__uuidof(ID3D12CommandQueue), reinterpret_cast<void **>(&q))) && q) {
        if (FAILED(q->GetDevice(IID_PPV_ARGS(&dev))))
            dev = nullptr;
        release(q);
    }
    return dev;
}

void present_check(IDXGISwapChain3 *sc, rt::Verdict if_removed, const HRESULT *result = nullptr)
{
    ID3D12Device *dev = device_of(sc);
    if (!dev)
        return;
    remember(dev);
    HRESULT reason = dev->GetDeviceRemovedReason();
    if (FAILED(reason)) {
        rt::Call call{"IDXGISwapChain::Present", uint64_t(reinterpret_cast<uintptr_t>(sc))};
        if (result) {
            call.returned = true;
            call.result = *result;
        }
        report_removal(if_removed, call, reason);
    }
    release(dev);
}

// Present is checked through the core's present hook: the reason before it here, and after it in presented().
void presenting(IDXGISwapChain3 *sc, const Swapchain *, void *)
{
    present_healthy = false;
    if (!watching.load(std::memory_order_relaxed))
        return;
    present_check(sc, rt::Verdict::already_removed);
    present_healthy = watching.load(std::memory_order_relaxed);
}

void presented(IDXGISwapChain3 *sc, HRESULT hr)
{
    if (!watching.load(std::memory_order_relaxed))
        return;
    if (FAILED(hr))
        if (uint32_t n = queue_cap.take())
            swofty::log("%sPresent returned %s%s", rt::TAG, rt::hresult_text(hr).c_str(), queue_cap.suffix(n));
    present_check(sc, present_healthy ? rt::Verdict::flipped : rt::Verdict::already_removed, &hr);
    present_healthy = false;
    if (watching.load(std::memory_order_relaxed))
        last_healthy.store("IDXGISwapChain::Present", std::memory_order_relaxed);
}

ID3D12CommandQueue *probe_queue(ID3D12Device *dev)
{
    D3D12_COMMAND_QUEUE_DESC qd{};
    qd.Type = D3D12_COMMAND_LIST_TYPE_DIRECT;
    ID3D12CommandQueue *q = nullptr;
    return SUCCEEDED(dev->CreateCommandQueue(&qd, IID_PPV_ARGS(&q))) ? q : nullptr;
}

// Signal and Wait, which the removal trace and the fence trace share.
bool hook_sync(ID3D12Device *dev)
{
    ID3D12CommandQueue *q = probe_queue(dev);
    if (!q)
        return false;
    void **vt = *reinterpret_cast<void ***>(q);
    bool signal = install(hooks.signal, vt[SIGNAL_SLOT], reinterpret_cast<void *>(&signal_hook), "ID3D12CommandQueue::Signal");
    bool wait = install(hooks.wait, vt[WAIT_SLOT], reinterpret_cast<void *>(&wait_hook), "ID3D12CommandQueue::Wait");
    release(q);
    return signal && wait;
}

bool hook_queue(ID3D12Device *dev)
{
    ID3D12CommandQueue *q = probe_queue(dev);
    if (!q)
        return false;
    void **vt = *reinterpret_cast<void ***>(q);
    bool exec = observe_exec(q);
    bool tiles =
        install(hooks.tiles, vt[TILES_SLOT], reinterpret_cast<void *>(&tiles_hook), "ID3D12CommandQueue::UpdateTileMappings");
    release(q);
    return exec && tiles;
}

bool hook_fence(ID3D12Device *dev)
{
    ID3D12Fence *fence = nullptr;
    if (FAILED(dev->CreateFence(0, D3D12_FENCE_FLAG_NONE, IID_PPV_ARGS(&fence))))
        return false;
    void **vt = *reinterpret_cast<void ***>(fence);
    bool event = install(hooks.fence_event, vt[EVENT_SLOT], reinterpret_cast<void *>(&fence_event_hook),
                         "ID3D12Fence::SetEventOnCompletion");
    bool signal =
        install(hooks.fence_signal, vt[CPU_SIGNAL_SLOT], reinterpret_cast<void *>(&fence_signal_hook), "ID3D12Fence::Signal");
    release(fence);
    return event && signal;
}

bool fences_wanted()
{
    char env[8] = {};
    DWORD n = GetEnvironmentVariableA(ft::ENV, env, sizeof env);
    std::wstring path = hud::hardware_settings::path();
    hud::arm_policy::FgSetting game;
    if (!path.empty())
        game = hud::hardware_settings::frame_gen(path);
    return ft::wanted(n && n < sizeof env ? env : nullptr, game.on(), !hud::overlay::device_hook_rival().empty());
}

bool hook_list(ID3D12Device *dev)
{
    ID3D12CommandAllocator *alloc = nullptr;
    ID3D12GraphicsCommandList *list = nullptr;
    bool ok = false;
    if (SUCCEEDED(dev->CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_DIRECT, IID_PPV_ARGS(&alloc))) &&
        SUCCEEDED(dev->CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, alloc, nullptr, IID_PPV_ARGS(&list)))) {
        list->Close();
        ok = install(hooks.close, (*reinterpret_cast<void ***>(list))[CLOSE_SLOT], reinterpret_cast<void *>(&close_hook),
                     "ID3D12GraphicsCommandList::Close");
    }
    release(list);
    release(alloc);
    return ok;
}

bool hook_device(ID3D12Device *dev)
{
    void **vt = *reinterpret_cast<void ***>(dev);
    bool committed = install(hooks.committed, vt[COMMITTED_SLOT], reinterpret_cast<void *>(&committed_hook),
                             "ID3D12Device::CreateCommittedResource");
    bool heap = install(hooks.heap, vt[HEAP_SLOT], reinterpret_cast<void *>(&heap_hook), "ID3D12Device::CreateHeap");
    bool placed =
        install(hooks.placed, vt[PLACED_SLOT], reinterpret_cast<void *>(&placed_hook), "ID3D12Device::CreatePlacedResource");
    bool graphics = install(hooks.graphics, vt[GRAPHICS_PSO_SLOT], reinterpret_cast<void *>(&graphics_hook),
                            "ID3D12Device::CreateGraphicsPipelineState");
    bool compute = install(hooks.compute, vt[COMPUTE_PSO_SLOT], reinterpret_cast<void *>(&compute_hook),
                           "ID3D12Device::CreateComputePipelineState");
    ID3D12Device2 *dev2 = nullptr;
    bool stream = true;
    if (SUCCEEDED(dev->QueryInterface(IID_PPV_ARGS(&dev2)))) {
        stream = install(hooks.stream, (*reinterpret_cast<void ***>(dev2))[STREAM_PSO_SLOT],
                         reinterpret_cast<void *>(&stream_hook), "ID3D12Device2::CreatePipelineState");
        release(dev2);
    }
    return committed && heap && placed && graphics && compute && stream;
}

void arm_removal_trace()
{
    if (!hooks.gate.offer())
        return;
    char env[8] = {};
    DWORD n = GetEnvironmentVariableA(rt::ENV, env, sizeof env);
    bool prior = runtime::dred::prior_removal();
    rt::Decision d = rt::decide(n && n < sizeof env ? env : nullptr, prior, runtime::dred::prior_removal_repeats(),
                                prior ? hud::overlay::device_hook_rival() : std::string());
    bool fencing = fences_wanted();
    if (!d.on && d.told)
        swofty::log("%snot armed: %s", rt::TAG, d.why.c_str());
    if (!d.on && !fencing) {
        settle(hooks, false, "not armed");
        return;
    }
    ID3D12Device *dev = probe_device();
    bool sync = false, fenced = false, queue = false, list = false, device = false;
    if (dev) {
        sync = hook_sync(dev);
        if (fencing)
            fenced = hook_fence(dev);
        if (d.on) {
            queue = hook_queue(dev) && sync;
            list = hook_list(dev);
            device = hook_device(dev);
        }
        release(dev);
    }
    if (fencing) {
        if (sync || fenced)
            fences::start();
        swofty::log("%sarmed: queue Signal and Wait %s, fence SetEventOnCompletion and Signal %s", ft::TAG,
                    sync ? "hooked" : "NOT hooked", fenced ? "hooked" : "NOT hooked");
    }
    bool any = queue || list || device;
    if (any) {
        on_present(presenting);
        on_presented(presented);
        watching.store(true);
        armed.store(true);
    }
    if (d.on)
        swofty::log("%sarmed (%s): command queue %s, command list Close %s, device creations %s; Present is checked while "
                    "the core's present hook is in",
                    rt::TAG, d.why.c_str(), queue ? "hooked" : "NOT hooked", list ? "hooked" : "NOT hooked",
                    device ? "hooked" : "NOT hooked");
    settle(hooks, any || (fencing && (sync || fenced)));
}

}

TraceCheck::TraceCheck(const char *call, ID3D12CommandQueue *queue, UINT count, ID3D12CommandList *const *lists)
    : call_(call), count_(count)
{
    if (!watching.load(std::memory_order_relaxed) || !queue)
        return;
    object_ = queue;
    if (lists && failed_count.load(std::memory_order_relaxed)) {
        std::lock_guard<std::mutex> g(failed_lock);
        for (UINT i = 0; i < count && !submitted_failed_; i++)
            if (failed.has(reinterpret_cast<uintptr_t>(lists[i]))) {
                submitted_failed_ = true;
                if (uint32_t n = submit_cap.take())
                    swofty::log("%s%s submits list 0x%llx whose Close failed%s", rt::TAG, call,
                                (unsigned long long)reinterpret_cast<uintptr_t>(lists[i]), submit_cap.suffix(n));
            }
    }
    ID3D12Device *dev = nullptr;
    if (SUCCEEDED(queue->GetDevice(IID_PPV_ARGS(&dev))))
        start(dev);
}

TraceCheck::TraceCheck(const char *call, ID3D12Device *device) : call_(call)
{
    if (!watching.load(std::memory_order_relaxed) || !device)
        return;
    object_ = device;
    device->AddRef();
    start(device);
}

// Takes over one reference on `device`.
void TraceCheck::start(ID3D12Device *device)
{
    device_ = device;
    remember(device);
    before_ = device->GetDeviceRemovedReason();
}

TraceCheck::~TraceCheck()
{
    if (!device_)
        return;
    int32_t after = device_->GetDeviceRemovedReason();
    rt::Verdict verdict = rt::judge(before_, after);
    if (verdict == rt::Verdict::healthy)
        last_healthy.store(call_, std::memory_order_relaxed);
    else if (watching.load(std::memory_order_relaxed))
        report_removal(verdict,
                       rt::Call{call_, uint64_t(reinterpret_cast<uintptr_t>(object_)), debug_name(object_), count_,
                                submitted_failed_, returned_, result_},
                       after);
    device_->Release();
}

std::string removal_trace_text()
{
    if (!armed.load())
        return {};
    std::string head = "\n== GPU call trace\n";
    if (watching.load())
        for (auto &slot : seen_devices) {
            ID3D12Device *dev = slot.load();
            HRESULT reason = dev ? dev->GetDeviceRemovedReason() : S_OK;
            if (FAILED(reason)) {
                report_removal(rt::Verdict::already_removed,
                               rt::Call{"the crash report", uint64_t(reinterpret_cast<uintptr_t>(dev)), {}, 0, false}, reason);
                break;
            }
        }
    std::unique_lock<std::mutex> g(report_lock, std::try_to_lock);
    if (!g || report.empty())
        return head + "  armed; no checked device reports removal\n";
    return head + report;
}

}

namespace runtime {

void removal_trace_setup() { render::d3d12::arm_removal_trace(); }

}
