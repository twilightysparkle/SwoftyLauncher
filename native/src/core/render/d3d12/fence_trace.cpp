#include "core/render/d3d12/fence_trace.hpp"

#include "core/diagnostics/crash/dred_logic.hpp"
#include "core/render/d3d12_hooks.hpp"
#include "core/render/fence_trace_logic.hpp"

#include <atomic>
#include <cstdio>
#include <mutex>
#include <new>

namespace render::d3d12::fences {

namespace {

namespace ft = render::fence_trace;

constexpr GUID DESTRUCTION_NOTE{0x8f0d6a51, 0x3c2e, 0x4b7a, {0x9d, 0x14, 0x6e, 0x2b, 0x51, 0xc7, 0xa0, 0x3f}};

constinit std::atomic<bool> recording{false};
constinit std::mutex lock;
constinit ft::Table table;

// Held by a fence as private data, so its last release forgets the fence without the trace holding a reference to it.
class Note final : public IUnknown {
public:
    explicit Note(uintptr_t fence) : fence_(fence) {}
    HRESULT STDMETHODCALLTYPE QueryInterface(REFIID riid, void **out) override
    {
        if (!out)
            return E_POINTER;
        if (!IsEqualGUID(riid, __uuidof(IUnknown))) {
            *out = nullptr;
            return E_NOINTERFACE;
        }
        *out = this;
        AddRef();
        return S_OK;
    }
    ULONG STDMETHODCALLTYPE AddRef() override { return ++refs_; }
    ULONG STDMETHODCALLTYPE Release() override
    {
        ULONG left = --refs_;
        if (!left) {
            {
                std::lock_guard<std::mutex> g(lock);
                table.forget(fence_);
            }
            delete this;
        }
        return left;
    }

private:
    uintptr_t fence_;
    std::atomic<ULONG> refs_{1};
};

template <class Record> void record(ID3D12Fence *fence, Record into)
{
    if (!recording.load(std::memory_order_relaxed) || !fence)
        return;
    uintptr_t at = reinterpret_cast<uintptr_t>(fence);
    ft::Table::Fence seen;
    {
        std::lock_guard<std::mutex> g(lock);
        seen = table.fence(at);
        into(seen.slot, GetTickCount64());
    }
    if (!seen.fresh)
        return;
    // Outside the lock: a refused note is released at once, which takes it.
    if (Note *note = new (std::nothrow) Note(at)) {
        fence->SetPrivateDataInterface(DESTRUCTION_NOTE, note);
        note->Release();
    } else {
        std::lock_guard<std::mutex> g(lock);
        table.forget(at);
    }
}

void queue_call(ID3D12CommandQueue *queue, ID3D12Fence *fence, UINT64 value, bool wait)
{
    if (!recording.load(std::memory_order_relaxed) || !queue)
        return;
    int type = int(queue->GetDesc().Type);
    uintptr_t at = reinterpret_cast<uintptr_t>(queue);
    record(fence, [&](int slot, uint64_t now) {
        if (wait)
            table.queue_waits(slot, at, type, value, now);
        else
            table.signal(slot, at, type, value, now);
    });
}

}

void start() { recording.store(true); }

void event_set(ID3D12Fence *fence, UINT64 value, HANDLE event)
{
    if (!event)
        return;
    record(fence, [&](int slot, uint64_t now) {
        table.event(slot, reinterpret_cast<uintptr_t>(event), value, GetCurrentThreadId(), now);
    });
}

void queue_signalled(ID3D12CommandQueue *queue, ID3D12Fence *fence, UINT64 value) { queue_call(queue, fence, value, false); }

void queue_waiting(ID3D12CommandQueue *queue, ID3D12Fence *fence, UINT64 value) { queue_call(queue, fence, value, true); }

void cpu_signalled(ID3D12Fence *fence, UINT64 value)
{
    record(fence, [&](int slot, uint64_t now) { table.signal(slot, 0, ft::Table::kCpu, value, now); });
}

size_t fence_report(char *out, size_t cap)
{
    if (!recording.load() || !cap)
        return 0;
    std::unique_lock<std::mutex> g(lock, std::try_to_lock);
    if (!g) {
        int n = std::snprintf(out, cap, "\n== GPU fences\n  not read: a thread holds the trace's lock\n");
        return n < 0 ? 0 : size_t(n) < cap ? size_t(n) : cap - 1;
    }
    size_t n = table.report(out, cap, reinterpret_cast<uintptr_t>(window_wait_object()), GetTickCount64(),
                            [](uintptr_t fence) { return reinterpret_cast<ID3D12Fence *>(fence)->GetCompletedValue(); });
    ID3D12Device *dev = nullptr;
    auto *fence = reinterpret_cast<ID3D12Fence *>(table.first_fence());
    if (fence && SUCCEEDED(fence->GetDevice(IID_PPV_ARGS(&dev))) && dev) {
        uint32_t reason = uint32_t(dev->GetDeviceRemovedReason());
        int wrote = std::snprintf(out + n, cap - n, "  device removed reason: 0x%08x %s\n", reason,
                                  reason ? runtime::dred::removal_name(reason) : "S_OK");
        if (wrote > 0)
            n = size_t(wrote) < cap - n ? n + size_t(wrote) : cap - 1;
        dev->Release();
    }
    return n;
}

}
