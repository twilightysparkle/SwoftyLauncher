#pragma once
#include <windows.h>

#include <d3d12.h>

#include <cstddef>

// What the hooks on fences and queues record for a load-stall report (fence_trace_logic.hpp). Each call returns at once
// until start().
namespace render::d3d12::fences {

void start();
void event_set(ID3D12Fence *fence, UINT64 value, HANDLE event);
void queue_signalled(ID3D12CommandQueue *queue, ID3D12Fence *fence, UINT64 value);
void queue_waiting(ID3D12CommandQueue *queue, ID3D12Fence *fence, UINT64 value);
void cpu_signalled(ID3D12Fence *fence, UINT64 value);

// The "GPU fences" section, written into `out`; returns its length, 0 until start(). Takes no lock it would wait for.
size_t fence_report(char *out, size_t cap);

}
