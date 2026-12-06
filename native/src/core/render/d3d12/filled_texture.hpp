#pragma once
#include <d3d12.h>

namespace render::d3d12 {

// A committed default-heap texture of one subresource that a copy fills completely before anything reads it.
// It is created with D3D12_HEAP_FLAG_CREATE_NOT_ZEROED, which vkd3d-proton honours only for the image's initial layout
// (UNDEFINED instead of ZERO_INITIALIZED_EXT): it strips the flag before it allocates a committed texture's memory, so
// the driver's zero-initialised allocation still happens. That did not stop overlay textures reading as zero for a whole
// session, so the overlay reads a few rows of each texture back after the upload and uploads it again when they differ
// (hud/overlay/textures.cpp). A texture of more than one subresource, or a runtime that rejects the flag, gets a zeroed
// texture.
inline HRESULT create_filled_texture(ID3D12Device *dev, const D3D12_RESOURCE_DESC &desc, D3D12_RESOURCE_STATES state,
                                     ID3D12Resource **out)
{
    D3D12_HEAP_PROPERTIES heap{};
    heap.Type = D3D12_HEAP_TYPE_DEFAULT;
    bool one = desc.MipLevels == 1 && (desc.Dimension == D3D12_RESOURCE_DIMENSION_TEXTURE3D || desc.DepthOrArraySize == 1);
    if (one && SUCCEEDED(dev->CreateCommittedResource(&heap, D3D12_HEAP_FLAG_CREATE_NOT_ZEROED, &desc, state, nullptr,
                                                      IID_PPV_ARGS(out))))
        return S_OK;
    return dev->CreateCommittedResource(&heap, D3D12_HEAP_FLAG_NONE, &desc, state, nullptr, IID_PPV_ARGS(out));
}

}
