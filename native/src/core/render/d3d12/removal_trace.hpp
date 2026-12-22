#pragma once
#include <windows.h>

#include <d3d12.h>

#include <cstdint>

namespace render::d3d12 {

// Checks GetDeviceRemovedReason around one call while the GPU call trace watches, and logs the first call that sees
// it fail. It costs one relaxed load when the trace is not armed or the removal has been reported.
class TraceCheck {
public:
    TraceCheck(const char *call, ID3D12CommandQueue *queue, UINT count = 0, ID3D12CommandList *const *lists = nullptr);
    TraceCheck(const char *call, ID3D12Device *device);
    ~TraceCheck();
    void returned(int32_t hr)
    {
        returned_ = true;
        result_ = hr;
    }
    TraceCheck(const TraceCheck &) = delete;
    TraceCheck &operator=(const TraceCheck &) = delete;

private:
    void start(ID3D12Device *device);

    const char *call_;
    ID3D12Object *object_ = nullptr;
    ID3D12Device *device_ = nullptr;
    int32_t before_ = 0;
    UINT count_ = 0;
    bool submitted_failed_ = false;
    bool returned_ = false;
    int32_t result_ = 0;
};

}
