#pragma once
#include "core/render/com.hpp"
#include "core/render/d3d12/refused_resize_logic.hpp"

#include <windows.h>

#include <d3d12.h>
#include <dxgi1_6.h>

#include <algorithm>
#include <vector>

namespace render::refused_resize {

struct State {
    HRESULT described = E_FAIL, device_found = E_FAIL, removed = S_OK;
    Shape shape{};
    std::vector<long> references;
};

// Reads a swapchain after its resize failed. It gives back every reference it takes, and the count that Release
// returns is what others still hold.
inline State read(IDXGISwapChain3 *sc)
{
    State s;
    DXGI_SWAP_CHAIN_DESC1 d{};
    s.described = sc->GetDesc1(&d);
    if (SUCCEEDED(s.described))
        s.shape = {d.BufferCount, d.Width, d.Height, uint32_t(d.Format), d.Flags};
    ID3D12Device *device = nullptr;
    s.device_found = sc->GetDevice(IID_PPV_ARGS(&device));
    if (SUCCEEDED(s.device_found) && device)
        s.removed = device->GetDeviceRemovedReason();
    com::release(device);
    for (UINT i = 0, n = std::min<UINT>(s.shape.buffers, DXGI_MAX_SWAP_CHAIN_BUFFERS); i < n; i++) {
        ID3D12Resource *buffer = nullptr;
        bool got = SUCCEEDED(sc->GetBuffer(i, IID_PPV_ARGS(&buffer))) && buffer;
        s.references.push_back(got ? long(buffer->Release()) : UNREADABLE);
    }
    return s;
}

}
