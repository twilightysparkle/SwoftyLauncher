#pragma once
#include <windows.h>
#include <d3d12.h>
#include <array>
#include <bit>
#include <cstdint>

namespace render::d3d12::scene_lighting {

inline constexpr unsigned buffer_counts[] = {0, 16, 4, 256, 256, 0, 128, 0};
inline constexpr unsigned buffer_strides[] = {0, 4, 80, 48, 128, 0, 160, 0};

inline D3D12_SHADER_RESOURCE_VIEW_DESC null_lighting_view(unsigned slot)
{
    D3D12_SHADER_RESOURCE_VIEW_DESC desc{};
    desc.Shader4ComponentMapping = D3D12_DEFAULT_SHADER_4_COMPONENT_MAPPING;
    if (slot == 0) {
        desc.Format = DXGI_FORMAT_R16G16B16A16_FLOAT;
        desc.ViewDimension = D3D12_SRV_DIMENSION_TEXTURE3D;
        desc.Texture3D.MipLevels = 1;
    } else if (slot == 5 || slot == 9) {
        desc.Format = DXGI_FORMAT_R16G16B16A16_FLOAT;
        desc.ViewDimension = D3D12_SRV_DIMENSION_TEXTURECUBEARRAY;
        desc.TextureCubeArray.MipLevels = 1;
        desc.TextureCubeArray.NumCubes = 1;
    } else if (slot == 7) {
        desc.Format = DXGI_FORMAT_R32_FLOAT;
        desc.ViewDimension = D3D12_SRV_DIMENSION_TEXTURE2DARRAY;
        desc.Texture2DArray.MipLevels = 1;
        desc.Texture2DArray.ArraySize = 1;
    } else if (slot == 8) {
        desc.Format = DXGI_FORMAT_BC6H_UF16;
        desc.ViewDimension = D3D12_SRV_DIMENSION_TEXTURE2D;
        desc.Texture2D.MipLevels = 1;
    } else {
        desc.Format = DXGI_FORMAT_UNKNOWN;
        desc.ViewDimension = D3D12_SRV_DIMENSION_BUFFER;
        desc.Buffer.NumElements = 1;
        desc.Buffer.StructureByteStride = buffer_strides[slot];
    }
    return desc;
}

// Match the public HLSL register contract, not merely another known lighting view.
inline bool valid_description(unsigned slot, const D3D12_RESOURCE_DESC &resource, const D3D12_SHADER_RESOURCE_VIEW_DESC &view)
{
    if (resource.Flags & D3D12_RESOURCE_FLAG_DENY_SHADER_RESOURCE)
        return false;
    if (slot == 0)
        return resource.Dimension == D3D12_RESOURCE_DIMENSION_TEXTURE3D && view.ViewDimension == D3D12_SRV_DIMENSION_TEXTURE3D &&
               view.Format == DXGI_FORMAT_R16G16B16A16_FLOAT && resource.Width == 224 && resource.Height == 32 &&
               resource.DepthOrArraySize == 32 && view.Texture3D.MostDetailedMip == 0 && view.Texture3D.MipLevels != 0;
    if (slot == 5)
        return resource.Dimension == D3D12_RESOURCE_DIMENSION_TEXTURE2D &&
               view.ViewDimension == D3D12_SRV_DIMENSION_TEXTURECUBEARRAY && view.Format == DXGI_FORMAT_R16G16B16A16_FLOAT &&
               resource.Width == 16 && resource.Height == 16 && view.TextureCubeArray.MostDetailedMip == 0 &&
               view.TextureCubeArray.MipLevels != 0 && view.TextureCubeArray.NumCubes != 0;
    if (slot == 9)
        return resource.Dimension == D3D12_RESOURCE_DIMENSION_TEXTURE2D && resource.Format == DXGI_FORMAT_R16G16B16A16_FLOAT &&
               view.ViewDimension == D3D12_SRV_DIMENSION_TEXTURECUBEARRAY && view.Format == DXGI_FORMAT_R16G16B16A16_FLOAT &&
               resource.Width == 64 && resource.Height == 64 && resource.DepthOrArraySize % 6 == 0 &&
               view.TextureCubeArray.First2DArrayFace == 0 && view.TextureCubeArray.NumCubes > 0 &&
               view.TextureCubeArray.NumCubes <= resource.DepthOrArraySize / 6 && view.TextureCubeArray.MostDetailedMip == 0 &&
               view.TextureCubeArray.MipLevels != 0 &&
               (view.TextureCubeArray.MipLevels == UINT_MAX || view.TextureCubeArray.MipLevels <= resource.MipLevels) &&
               view.TextureCubeArray.ResourceMinLODClamp == 0;
    if (slot == 7)
        return resource.Dimension == D3D12_RESOURCE_DIMENSION_TEXTURE2D &&
               view.ViewDimension == D3D12_SRV_DIMENSION_TEXTURE2DARRAY && view.Format == DXGI_FORMAT_R32_FLOAT &&
               resource.DepthOrArraySize >= 4 && view.Texture2DArray.FirstArraySlice == 0 && view.Texture2DArray.ArraySize >= 4 &&
               view.Texture2DArray.MostDetailedMip == 0 && view.Texture2DArray.MipLevels != 0 &&
               view.Texture2DArray.PlaneSlice == 0 && view.Texture2DArray.ResourceMinLODClamp == 0;
    if (slot == 8)
        return resource.Flags == D3D12_RESOURCE_FLAG_NONE && resource.Dimension == D3D12_RESOURCE_DIMENSION_TEXTURE2D &&
               resource.DepthOrArraySize == 1 && resource.Width > 1 && resource.Height > 1 &&
               resource.Format == DXGI_FORMAT_BC6H_UF16 && view.ViewDimension == D3D12_SRV_DIMENSION_TEXTURE2D &&
               view.Format == DXGI_FORMAT_BC6H_UF16 && view.Texture2D.MostDetailedMip == 0 && view.Texture2D.MipLevels != 0 &&
               view.Texture2D.PlaneSlice == 0 && view.Texture2D.ResourceMinLODClamp == 0;
    return slot < std::size(buffer_counts) && buffer_counts[slot] != 0 && resource.Dimension == D3D12_RESOURCE_DIMENSION_BUFFER &&
           view.ViewDimension == D3D12_SRV_DIMENSION_BUFFER && view.Format == DXGI_FORMAT_UNKNOWN &&
           view.Buffer.FirstElement == 0 && view.Buffer.Flags == D3D12_BUFFER_SRV_FLAG_NONE &&
           view.Buffer.NumElements == buffer_counts[slot] && view.Buffer.StructureByteStride == buffer_strides[slot] &&
           resource.Width >= uint64_t(buffer_counts[slot]) * buffer_strides[slot];
}

// Normalize only the active union members. The spare bytes in native SRV
// descriptions need not compare equal for otherwise identical views.
struct ViewIdentity {
    uintptr_t resource = 0;
    DXGI_FORMAT format{};
    D3D12_SRV_DIMENSION dimension{};
    UINT mapping = 0;
    std::array<uint64_t, 5> fields{};
    bool operator==(const ViewIdentity &) const = default;
};
inline ViewIdentity view_identity(uintptr_t resource, const D3D12_SHADER_RESOURCE_VIEW_DESC &view)
{
    if (!resource)
        return {};
    ViewIdentity result{resource, view.Format, view.ViewDimension, view.Shader4ComponentMapping, {}};
    switch (view.ViewDimension) {
    case D3D12_SRV_DIMENSION_BUFFER:
        result.fields = {view.Buffer.FirstElement, view.Buffer.NumElements, view.Buffer.StructureByteStride, view.Buffer.Flags};
        break;
    case D3D12_SRV_DIMENSION_TEXTURE3D:
        result.fields = {view.Texture3D.MostDetailedMip, view.Texture3D.MipLevels,
                         std::bit_cast<uint32_t>(view.Texture3D.ResourceMinLODClamp)};
        break;
    case D3D12_SRV_DIMENSION_TEXTURECUBEARRAY:
        result.fields = {view.TextureCubeArray.MostDetailedMip, view.TextureCubeArray.MipLevels,
                         view.TextureCubeArray.First2DArrayFace, view.TextureCubeArray.NumCubes,
                         std::bit_cast<uint32_t>(view.TextureCubeArray.ResourceMinLODClamp)};
        break;
    case D3D12_SRV_DIMENSION_TEXTURE2D:
        result.fields = {view.Texture2D.MostDetailedMip, view.Texture2D.MipLevels, view.Texture2D.PlaneSlice,
                         std::bit_cast<uint32_t>(view.Texture2D.ResourceMinLODClamp)};
        break;
    case D3D12_SRV_DIMENSION_TEXTURE2DARRAY:
        result.fields = {view.Texture2DArray.MostDetailedMip, view.Texture2DArray.MipLevels, view.Texture2DArray.FirstArraySlice,
                         view.Texture2DArray.ArraySize,
                         uint64_t(view.Texture2DArray.PlaneSlice) << 32 |
                             std::bit_cast<uint32_t>(view.Texture2DArray.ResourceMinLODClamp)};
        break;
    default:
        break;
    }
    return result;
}
}
