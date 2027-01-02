#pragma once
#include <swofty/game/base.hpp>

namespace swofty::game {

struct CameraDescription {
    uint8_t _pad_0x0[0x2c];
    float near_plane; // L2 experimental
    float far_plane; // L2 experimental
    uint8_t _pad_0x34[0x3c];
    float projection[16]; // L2 experimental
    float world_to_view[16]; // L2 experimental
    float camera_to_world[16]; // L2 experimental
    uint8_t _pad_0x130[0x20];
};
static_assert(offsetof(CameraDescription, near_plane) == 0x2c);
static_assert(offsetof(CameraDescription, far_plane) == 0x30);
static_assert(offsetof(CameraDescription, projection) == 0x70);
static_assert(offsetof(CameraDescription, world_to_view) == 0xb0);
static_assert(offsetof(CameraDescription, camera_to_world) == 0xf0);
static_assert(sizeof(CameraDescription) == 0x150);

struct SceneViewParams {
    uint8_t _pad_0x0[0x10];
    CameraDescription camera; // L2 experimental
    uint8_t _pad_0x160[0x6b0];
};
static_assert(offsetof(SceneViewParams, camera) == 0x10);
static_assert(sizeof(SceneViewParams) == 0x810);

struct ViewSet {
    uint8_t _pad_0x0[0x168];
    SceneViewParams *views[28]; // L2 experimental
};
static_assert(offsetof(ViewSet, views) == 0x168);

inline constexpr address<"Render_BackBuffer_CopyToCpu"> Render_BackBuffer_CopyToCpu{}; // L2 experimental
inline constexpr address<"Render_Batch_Submit"> Render_Batch_Submit{}; // L2 experimental
inline constexpr address<"Render_CloudGenerator_Update"> Render_CloudGenerator_Update{}; // L2 experimental
inline constexpr address<"Render_DDGISystem_Render"> Render_DDGISystem_Render{}; // L2 experimental
inline constexpr address<"Render_DamageMaskGenerator_Render"> Render_DamageMaskGenerator_Render{}; // L2 experimental
inline constexpr address<"Render_Draw_ComputeInstanceLodScale"> Render_Draw_ComputeInstanceLodScale{}; // L2 experimental
inline constexpr address<"Render_Gfx2Buffer_Construct"> Render_Gfx2Buffer_Construct{}; // L2 experimental
inline constexpr address<"Render_Gfx2Buffer_Destroy"> Render_Gfx2Buffer_Destroy{}; // L2 experimental
inline constexpr address<"Render_Gfx2Device_Initialise"> Render_Gfx2Device_Initialise{}; // L2 experimental
inline constexpr address<"Render_GroundCoverPlugin_Render"> Render_GroundCoverPlugin_Render{}; // L2 experimental
inline constexpr address<"Render_Hbcn_OnCompressRequest"> Render_Hbcn_OnCompressRequest{}; // L2 experimental
inline constexpr address<"Render_LightListResource_Create"> Render_LightListResource_Create{}; // L2 experimental
inline constexpr address<"Render_Material_CountResourceSlots"> Render_Material_CountResourceSlots{}; // L2 experimental
inline constexpr address<"Render_Model_ValidateMaterialParams"> Render_Model_ValidateMaterialParams{}; // L2 experimental
inline constexpr address<"Render_OnRaytracingValidationMsg"> Render_OnRaytracingValidationMsg{}; // L2 experimental
inline constexpr address<"Render_ParticleManager_DrawMeshParticles"> Render_ParticleManager_DrawMeshParticles{}; // L2 experimental
inline constexpr address<"Render_Particles_ReadbackVertexBuffer"> Render_Particles_ReadbackVertexBuffer{}; // L2 experimental
inline constexpr address<"Render_RainFile_Load"> Render_RainFile_Load{}; // L2 experimental
inline constexpr address<"Render_RainFile_ParseMaterials"> Render_RainFile_ParseMaterials{}; // L2 experimental
inline constexpr address<"Render_SceneView_BuildViewParams"> Render_SceneView_BuildViewParams{}; // L2 experimental
inline constexpr address<"Render_SceneView_SubmitCamera"> Render_SceneView_SubmitCamera{}; // L2 experimental
inline constexpr address<"Render_Screenshot_CaptureAndSave"> Render_Screenshot_CaptureAndSave{}; // L2 experimental
inline constexpr address<"Render_TerrainPlugin_Render"> Render_TerrainPlugin_Render{}; // L2 experimental
inline constexpr address<"Render_Texture_CreateFromResource"> Render_Texture_CreateFromResource{}; // L2 experimental
using Render_VfxJob_RunParallelForEach_t = void(void *ctx, void *jobs, const uint32_t *groups, uint32_t nGroups, float arg5, float arg6);
inline constexpr fn<"Render_VfxJob_RunParallelForEach", Render_VfxJob_RunParallelForEach_t> Render_VfxJob_RunParallelForEach{}; // L2 experimental
inline constexpr address<"Render_Write_PngFile"> Render_Write_PngFile{}; // L2 experimental
inline constexpr address<"Render_XeSS_Evaluate"> Render_XeSS_Evaluate{}; // L2 experimental
inline constexpr address<"Render_XeSS_PrepareInputs"> Render_XeSS_PrepareInputs{}; // L2 experimental
inline constexpr data<"g_Render_CommandContextTlsIndex", uint32_t> g_Render_CommandContextTlsIndex{}; // L2 experimental
inline constexpr data<"g_Render_GfxDevice", void *> g_Render_GfxDevice{}; // L2 experimental
inline constexpr call<"site_Render_MainViewParamsCall"> site_Render_MainViewParamsCall{}; // L2 experimental

}
