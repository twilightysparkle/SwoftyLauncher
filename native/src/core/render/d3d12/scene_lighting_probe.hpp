#pragma once

#include <windows.h>
#include <d3d12.h>
#include <array>
#include <cstddef>
#include <memory>
#include <optional>

namespace render::d3d12 {
struct ListState;
}
namespace render::d3d12::scene_lighting {

// The valid bits are written at submission. Game resources stay alive in the
// pending object until the postfx slot's fence completes.
struct Upload {
    uint32_t valid = 0;
    uint32_t camera_valid = 0;
    uint32_t reserved[2]{};
    float world_to_grid[16]{};
    float grid_bounds[4]{};
    float inverse_view[16]{};
    float camera_position[4]{};
    uint32_t light_counts[4]{};
    uint32_t probe_count = 0;
    float ibl_reflection_intensity = 0;
    uint32_t probe_padding[2]{};
    float sky_cascade[52]{};
    float baked_scale_bias[4]{};
    float baked_factors[4]{};
};
static_assert(sizeof(Upload) == 448);
static_assert(offsetof(Upload, ibl_reflection_intensity) == 196);
inline constexpr unsigned resource_count =
    10; // volume, exposure, sky, point, spot, diffuse cube array, probe records, near sky shadow, baked map, specular cube array
struct Pending;
using PendingPtr = std::shared_ptr<Pending>;

bool enabled();
void setup();
void disable(const char *why);
void root(ID3D12RootSignature *signature, const void *blob, SIZE_T size);
void mapped(ID3D12Resource *resource, const void *bytes);
void unmapped(ID3D12Resource *resource);
bool wants_draw(ID3D12GraphicsCommandList *list);
void draw(ID3D12GraphicsCommandList *list, const ListState *state);
void reset(ID3D12GraphicsCommandList *list);
bool has_events(UINT count, ID3D12CommandList *const *lists);
bool submit(ID3D12CommandQueue *queue, UINT count, ID3D12CommandList *const *lists);
void baked_copy_submitted(ID3D12CommandQueue *queue);
PendingPtr read(ID3D12GraphicsCommandList *list, ID3D12Device *device, Upload *upload, D3D12_CPU_DESCRIPTOR_HANDLE first,
                UINT stride, uint64_t frame_key);
void abandon(PendingPtr &pending);
}
