// Swofty post-process pass contract (postfx v2). The launcher compiles a pass as a cs_6_0 compute
// shader with this header on the include path, and the core runs it on the game's picture after the
// tonemap and before the HUD, inside the game's own frame, so the HUD draws over the result.
//
// A pass defines `float4 effect(float2 uv, uint2 pixel)` and returns the colour for that pixel of its
// output: the picture, or one of the addon's own textures. A pass with "entry" in the manifest names
// another function of the same shape. A pass with "raw": true defines its own [numthreads] compute
// entry point and writes swofty_output itself. The addon's code can give a pass bytes every frame
// (swofty/postfx.hpp), which it reads with data_size() and data_uint().

#ifndef SWOFTY_POSTFX_HLSLI
#define SWOFTY_POSTFX_HLSLI

#define SWOFTY_POSTFX_SDR 0
#define SWOFTY_POSTFX_HDR10 1
#define SWOFTY_POSTFX_SCRGB 2

#define SWOFTY_VIEW_UNKNOWN 0
#define SWOFTY_VIEW_COCKPIT 1
#define SWOFTY_VIEW_TCAM 2
#define SWOFTY_VIEW_TCAM_OFFSET 3
#define SWOFTY_VIEW_CHASE_NEAR 4
#define SWOFTY_VIEW_CHASE_FAR 5
#define SWOFTY_VIEW_OTHER 6
#define SWOFTY_VIEW_TRACKSIDE 7
#define SWOFTY_VIEW_REVERSE_POD 8
#define SWOFTY_VIEW_NOSE 9
#define SWOFTY_VIEW_NOSE_ALT 10
#define SWOFTY_VIEW_WING 11

#define SWOFTY_VIEW_PAUSED 1
#define SWOFTY_VIEW_REPLAY 2
#define SWOFTY_VIEW_PHOTO 4
#define SWOFTY_VIEW_MENU 8
#define SWOFTY_VIEW_CUTSCENE 16
#define SWOFTY_VIEW_SPECTATING 32

#define SWOFTY_INPUTS 8

cbuffer SwoftyPostFx : register(b0)
{
    uint2 swofty_size;
    float2 swofty_texel;
    float swofty_time;
    uint swofty_frame;
    uint swofty_encoding;
    uint swofty_pass;
    float4 swofty_options[4];
    uint2 swofty_depth_size;
    uint swofty_has_depth;
    float swofty_frametime;
    uint2 swofty_scene_size;
    uint swofty_random;
    uint swofty_view;
    uint swofty_view_flags;
    uint swofty_view_valid;
    uint swofty_has_previous;
    uint swofty_data_size;
    float4 swofty_params[4];
    uint swofty_has_spray_exposure;
    uint swofty_scene_lighting_offset;
};

Texture2D<float4> swofty_scene : register(t0);
Texture2D<float> swofty_depth : register(t1);
#ifdef __spirv__
Texture2D<float4> swofty_input0 : register(t2);
Texture2D<float4> swofty_input1 : register(t3);
Texture2D<float4> swofty_input2 : register(t4);
Texture2D<float4> swofty_input3 : register(t5);
Texture2D<float4> swofty_input4 : register(t6);
Texture2D<float4> swofty_input5 : register(t7);
Texture2D<float4> swofty_input6 : register(t8);
Texture2D<float4> swofty_input7 : register(t9);
#else
Texture2D<float4> swofty_inputs[SWOFTY_INPUTS] : register(t2);
// The bytes the addon's code gave this pass (swofty/postfx.hpp set_data); read with data_uint and the others.
ByteAddressBuffer swofty_data : register(t10);
ByteAddressBuffer swofty_spray_exposure : register(t11);
Texture3D<float4> swofty_irradiance_volume : register(t12);
StructuredBuffer<float> swofty_scene_exposure : register(t13);
struct SwoftySkyLight { float3 direction; float diffuseScale; float3 colour; float shadowBias; float3 ambientColour; int cascades; int shadowFilterQuality; int shadowsEnabled; float billboardShadowLean; int padding0; float nightSpecularScale; float tanSunAngularRadius; int2 padding1; };
struct SwoftyPointLight { float3 position; float range; float3 colour; float diffuseScale; uint geoLightGroupMask; uint3 padding; };
struct SwoftySpotLight { uint geoLightGroupMask; uint useVideoForColour; uint shadowMapIndex; int iesIndex; float3 position; float range; float3 direction; float cosCutoff; float recipCosAngleRange; float recipRangeSqr; float cosFalloffFolded; float cosFalloff; float3 colour; float diffuseScale; float3 right; uint videoSRVIndex; float3 up; float theta; float3 boundingCentre; float boundingRadius; };
StructuredBuffer<SwoftySkyLight> swofty_sky_lights : register(t14);
StructuredBuffer<SwoftyPointLight> swofty_point_lights : register(t15);
StructuredBuffer<SwoftySpotLight> swofty_spot_lights : register(t16);
TextureCubeArray<float4> swofty_ibl_diffuse : register(t17);
struct SwoftyIBLight { float3 position; float range; float3 obbOffset; uint group; float3 diffuseScale; uint textureIndexPriority; float3 specularScale; uint ignoreWhenUsingRadianceMap; float3 obbWorldToLocal0; float specularMinMipLevel; float3 obbWorldToLocal1; float rangeSq; float3 obbWorldToLocal2; uint padding1; float3 iblRotRow0; uint padding2; float3 iblRotRow1; uint padding3; float3 iblRotRow2; uint padding4; };
StructuredBuffer<SwoftyIBLight> swofty_ibl_probes : register(t18);
Texture2DArray<float> swofty_sky_shadow : register(t19);
Texture2D<float4> swofty_baked_lightmap : register(t20);
TextureCubeArray<float4> swofty_ibl_specular : register(t21);


#endif
#ifdef __spirv__
[[vk::image_format("rgba16f")]] RWTexture2D<float4> swofty_output : register(u0);
#else
RWTexture2D<float4> swofty_output : register(u0);
#endif
SamplerState swofty_linear : register(s0);
SamplerState swofty_point : register(s1);
SamplerState swofty_linear_wrap : register(s2);
SamplerState swofty_point_wrap : register(s3);

float option(uint i)
{
    return i < 16 ? swofty_options[i >> 2][i & 3] : swofty_params[(i - 16) >> 2][i & 3];
}

// The picture this pass works on: the game's picture after the passes before this one.
float4 scene(float2 uv)
{
    return swofty_scene.SampleLevel(swofty_linear, uv, 0);
}

float4 scene_at(int2 pixel)
{
    return swofty_scene.Load(int3(clamp(pixel, int2(0, 0), int2(swofty_scene_size) - 1), 0));
}

// The pass's "inputs", in manifest order: the addon's own textures, "original" (the picture before
// any pass this frame) or "previous" (the last frame's picture after every pass).
#ifdef __spirv__
float4 input(uint i, float2 uv)
{
    switch (i)
    {
    case 0: return swofty_input0.SampleLevel(swofty_linear, uv, 0);
    case 1: return swofty_input1.SampleLevel(swofty_linear, uv, 0);
    case 2: return swofty_input2.SampleLevel(swofty_linear, uv, 0);
    case 3: return swofty_input3.SampleLevel(swofty_linear, uv, 0);
    case 4: return swofty_input4.SampleLevel(swofty_linear, uv, 0);
    case 5: return swofty_input5.SampleLevel(swofty_linear, uv, 0);
    case 6: return swofty_input6.SampleLevel(swofty_linear, uv, 0);
    default: return swofty_input7.SampleLevel(swofty_linear, uv, 0);
    }
}

uint2 input_size(uint i)
{
    uint w, h;
    switch (i)
    {
    case 0: swofty_input0.GetDimensions(w, h); break;
    case 1: swofty_input1.GetDimensions(w, h); break;
    case 2: swofty_input2.GetDimensions(w, h); break;
    case 3: swofty_input3.GetDimensions(w, h); break;
    case 4: swofty_input4.GetDimensions(w, h); break;
    case 5: swofty_input5.GetDimensions(w, h); break;
    case 6: swofty_input6.GetDimensions(w, h); break;
    default: swofty_input7.GetDimensions(w, h); break;
    }
    return uint2(w, h);
}

float4 input_at(uint i, int2 pixel)
{
    int2 p = clamp(pixel, int2(0, 0), int2(input_size(i)) - 1);
    switch (i)
    {
    case 0: return swofty_input0.Load(int3(p, 0));
    case 1: return swofty_input1.Load(int3(p, 0));
    case 2: return swofty_input2.Load(int3(p, 0));
    case 3: return swofty_input3.Load(int3(p, 0));
    case 4: return swofty_input4.Load(int3(p, 0));
    case 5: return swofty_input5.Load(int3(p, 0));
    case 6: return swofty_input6.Load(int3(p, 0));
    default: return swofty_input7.Load(int3(p, 0));
    }
}

float4 input_lod(uint i, float2 uv, float lod)
{
    switch (i)
    {
    case 0: return swofty_input0.SampleLevel(swofty_linear, uv, lod);
    case 1: return swofty_input1.SampleLevel(swofty_linear, uv, lod);
    case 2: return swofty_input2.SampleLevel(swofty_linear, uv, lod);
    case 3: return swofty_input3.SampleLevel(swofty_linear, uv, lod);
    case 4: return swofty_input4.SampleLevel(swofty_linear, uv, lod);
    case 5: return swofty_input5.SampleLevel(swofty_linear, uv, lod);
    case 6: return swofty_input6.SampleLevel(swofty_linear, uv, lod);
    default: return swofty_input7.SampleLevel(swofty_linear, uv, lod);
    }
}

float4 input_lod_point(uint i, float2 uv, float lod)
{
    switch (i)
    {
    case 0: return swofty_input0.SampleLevel(swofty_point, uv, lod);
    case 1: return swofty_input1.SampleLevel(swofty_point, uv, lod);
    case 2: return swofty_input2.SampleLevel(swofty_point, uv, lod);
    case 3: return swofty_input3.SampleLevel(swofty_point, uv, lod);
    case 4: return swofty_input4.SampleLevel(swofty_point, uv, lod);
    case 5: return swofty_input5.SampleLevel(swofty_point, uv, lod);
    case 6: return swofty_input6.SampleLevel(swofty_point, uv, lod);
    default: return swofty_input7.SampleLevel(swofty_point, uv, lod);
    }
}

uint2 input_size_lod(uint i, uint lod)
{
    uint w, h, n;
    switch (i)
    {
    case 0: swofty_input0.GetDimensions(lod, w, h, n); break;
    case 1: swofty_input1.GetDimensions(lod, w, h, n); break;
    case 2: swofty_input2.GetDimensions(lod, w, h, n); break;
    case 3: swofty_input3.GetDimensions(lod, w, h, n); break;
    case 4: swofty_input4.GetDimensions(lod, w, h, n); break;
    case 5: swofty_input5.GetDimensions(lod, w, h, n); break;
    case 6: swofty_input6.GetDimensions(lod, w, h, n); break;
    default: swofty_input7.GetDimensions(lod, w, h, n); break;
    }
    return uint2(w, h);
}
#else
float4 input(uint i, float2 uv)
{
    return swofty_inputs[i].SampleLevel(swofty_linear, uv, 0);
}

float4 input_at(uint i, int2 pixel)
{
    uint w, h;
    swofty_inputs[i].GetDimensions(w, h);
    return swofty_inputs[i].Load(int3(clamp(pixel, int2(0, 0), int2(w, h) - 1), 0));
}

uint2 input_size(uint i)
{
    uint w, h;
    swofty_inputs[i].GetDimensions(w, h);
    return uint2(w, h);
}

float4 input_lod(uint i, float2 uv, float lod)
{
    return swofty_inputs[i].SampleLevel(swofty_linear, uv, lod);
}

float4 input_lod_point(uint i, float2 uv, float lod)
{
    return swofty_inputs[i].SampleLevel(swofty_point, uv, lod);
}

uint2 input_size_lod(uint i, uint lod)
{
    uint w, h, n;
    swofty_inputs[i].GetDimensions(lod, w, h, n);
    return uint2(w, h);
}
#endif

// The game's depth buffer at uv, as stored: 1 at the near plane, falling towards 0 in the distance.
// 0 everywhere when the depth buffer is not available (has_depth() is false).
float scene_depth(float2 uv)
{
    return swofty_depth.SampleLevel(swofty_point, uv, 0);
}

bool has_depth()
{
    return swofty_has_depth != 0;
}

// Projection coefficients of the bound scene depth, in zz, zw, wz, ww order.
// The pass must opt in. Unresolved depth and the launcher preview return false.
bool scene_depth_projection(out float4 coefficients)
{
    coefficients = 0;
#ifdef __spirv__
    return false;
#else
    uint bytes;
    swofty_data.GetDimensions(bytes);
    uint offset = max(4u, (swofty_data_size + 3u) & ~3u);
    if (!has_depth() || bytes < offset + 20 || swofty_data.Load(offset) == 0)
        return false;
    coefficients = asfloat(swofty_data.Load4(offset + 4));
    return true;
#endif
}

// The bytes the addon's code gave this pass with swofty::postfx::set_data (swofty/postfx.hpp), as they were
// when this frame's passes were recorded: data_size() of them, 0 when it gave none. Read them 4 bytes at a
// time at offsets that are multiples of 4; reads past the end return 0. The launcher's preview has no data.
uint data_size()
{
#ifdef __spirv__
    return 0;
#else
    return swofty_data_size;
#endif
}

uint data_uint(uint byte_offset)
{
#ifdef __spirv__
    return 0;
#else
    return byte_offset + 4 <= swofty_data_size ? swofty_data.Load(byte_offset) : 0;
#endif
}

float data_float(uint byte_offset)
{
    return asfloat(data_uint(byte_offset));
}

float4 data_float4(uint byte_offset)
{
#ifdef __spirv__
    return 0;
#else
    return byte_offset + 16 <= swofty_data_size ? asfloat(swofty_data.Load4(byte_offset)) : 0;
#endif
}

// Filtered local spray exposure and lateral bias. Exposure is 0..1 and bias is -1 (left) to 1 (right).
// Opt in with "spray_exposure": true. The preview and views without a valid GPU sample return zero.
bool has_spray_exposure()
{
#ifdef __spirv__
    return false;
#else
    return swofty_has_spray_exposure != 0;
#endif
}

float2 spray_exposure()
{
#ifdef __spirv__
    return 0;
#else
    return has_spray_exposure() ? asfloat(swofty_spray_exposure.Load2(0)) : 0;
#endif
}

// Scene lighting, from the game's own renderer. Opt in with "scene_lighting": true. Each accessor reports
// whether this frame has its value; the preview and unsupported builds never do. The swofty_ functions and
// the swofty_ lighting resources are internal and change with the game's layouts.
uint swofty_scene_lighting_valid()
{
#ifdef __spirv__
    return 0;
#else
    return swofty_scene_lighting_offset ? swofty_data.Load(swofty_scene_lighting_offset) : 0;
#endif
}

float4 swofty_scene_lighting_data(uint byte_offset)
{
#ifdef __spirv__
    return 0;
#else
    return swofty_scene_lighting_offset && byte_offset >= 16 && byte_offset <= 432 && (byte_offset & 15u) == 0
        ? asfloat(swofty_data.Load4(swofty_scene_lighting_offset + byte_offset)) : 0;
#endif
}

// Baked world-space illumination, sampled at mip zero. The map's coordinates
// use X/Z only; the result is unexposed and has no surface direction.
bool scene_baked_illumination(float3 world_position, out float3 illumination)
{
    illumination = 0;
#ifdef __spirv__
    return false;
#else
    if ((swofty_scene_lighting_valid() & 32u) == 0 || !all(isfinite(world_position)))
        return false;
    const float4 scale_bias = swofty_scene_lighting_data(416);
    const float4 factors = swofty_scene_lighting_data(432);
    const float2 uv = (world_position.xz - scale_bias.zw) * scale_bias.xy;
    if (!all(isfinite(uv)) || any(uv < 0) || any(uv > 1))
        return false;
    const float3 value = swofty_baked_lightmap.SampleLevel(swofty_linear, uv, 0).rgb * factors.x * factors.y;
    if (!all(isfinite(value)) || any(value < 0))
        return false;
    illumination = value;
    return true;
#endif
}

// The game's exposure multiplier, from its eye adaptation. The picture is already exposed with it.
bool has_scene_exposure()
{
#ifdef __spirv__
    return false;
#else
    if ((swofty_scene_lighting_valid() & 2u) == 0)
        return false;
    float exposure = swofty_scene_exposure[1];
    return isfinite(exposure) && exposure > 0;
#endif
}

float scene_exposure()
{
#ifdef __spirv__
    return 0;
#else
    return has_scene_exposure() ? swofty_scene_exposure[1] : 0;
#endif
}

// Camera metadata is valid when the primary forward and tone-map views agree.
// It has its own flag, independent of the readability of any lighting resource.
bool swofty_has_scene_camera()
{
#ifdef __spirv__
    return false;
#else
    return swofty_scene_lighting_offset &&
           swofty_data.Load(swofty_scene_lighting_offset + 4) != 0;
#endif
}

bool scene_camera_position(out float3 position)
{
    position = 0;
    if (!swofty_has_scene_camera())
        return false;
    position = swofty_scene_lighting_data(160).xyz;
    return true;
}

bool scene_camera_basis(out float3 right, out float3 up, out float3 forward)
{
    right = up = forward = 0;
    if (!swofty_has_scene_camera())
        return false;
    right = normalize(swofty_scene_lighting_data(96).xyz);
    up = normalize(swofty_scene_lighting_data(112).xyz);
    // The right-handed view matrix stores positive camera Z pointing backwards.
    forward = -normalize(swofty_scene_lighting_data(128).xyz);
    return true;
}

struct SwoftyDirectLightCounts {
    uint sky_count;
    uint point_count;
    uint spot_count;
};

// Direction toward the light and incident linear RGB terms before the exposure
// multiplier, normal/material response or any addon-specific filtering.
struct SwoftyDirectLightSample {
    float3 direction;
    float3 diffuse;
    float3 specular;
};

bool scene_direct_light_counts(out SwoftyDirectLightCounts counts)
{
    counts = (SwoftyDirectLightCounts)0;
#ifdef __spirv__
    return false;
#else
    if ((swofty_scene_lighting_valid() & 4u) == 0)
        return false;
    uint4 active = asuint(swofty_scene_lighting_data(176));
    uint sky_count, point_count, spot_count, stride;
    swofty_sky_lights.GetDimensions(sky_count, stride);
    swofty_point_lights.GetDimensions(point_count, stride);
    swofty_spot_lights.GetDimensions(spot_count, stride);
    if (active.z + active.w > sky_count || active.x > point_count || active.y > spot_count)
        return false;
    counts.sky_count = active.z + active.w;
    counts.point_count = active.x;
    counts.spot_count = active.y;
    return true;
#endif
}

// The game's sun, its first active sky light. colour includes intensity.
struct SwoftySun {
    float3 direction;
    float diffuse_scale;
    float3 colour;
    float3 ambient_colour;
    float tan_angular_radius;
};

bool scene_sun(out SwoftySun sun)
{
    sun = (SwoftySun)0;
#ifdef __spirv__
    return false;
#else
    if ((swofty_scene_lighting_valid() & 4u) == 0)
        return false;
    uint4 active = asuint(swofty_scene_lighting_data(176));
    uint count, stride;
    swofty_sky_lights.GetDimensions(count, stride);
    if (active.z + active.w == 0 || count == 0)
        return false;
    SwoftySkyLight light = swofty_sky_lights[0];
    if (dot(light.direction, light.direction) == 0)
        return false;
    sun.direction = normalize(light.direction);
    sun.diffuse_scale = light.diffuseScale;
    sun.colour = light.colour;
    sun.ambient_colour = light.ambientColour;
    sun.tan_angular_radius = light.tanSunAngularRadius;
    return true;
#endif
}

#ifndef __spirv__
// The game stores seven groups of spherical harmonic coefficients in its
// irradiance volume. Position is shared by every normal in a batch.
float3 swofty_evaluate_irradiance(float4 coefficients[7], float3 normal)
{
    float z = -normal.z;
    float4 first_order = float4(normal.xy, z, 1.0);
    float4 second_order = float4(normal.x * z, normal.y * normal.x, normal.y * z,
                                 normal.x * normal.x - normal.y * normal.y);
    float last_order = 3.0 * normal.z * normal.z - 1.0;
    return max(0.0, float3(dot(coefficients[0], first_order) + dot(coefficients[3], second_order),
                           dot(coefficients[1], first_order) + dot(coefficients[4], second_order),
                           dot(coefficients[2], first_order) + dot(coefficients[5], second_order))
                    + coefficients[6].rgb * last_order);
}

bool swofty_diffuse_irradiance(float3 position, float3 normals[6], uint normal_count,
                               out float3 irradiance[6])
{
    [unroll] for (uint j = 0; j < 6; ++j)
        irradiance[j] = 0;
    if (!all(isfinite(position)))
        return false;
    float3 directions[6];
    [unroll] for (uint j = 0; j < 6; ++j) {
        directions[j] = 0;
        if (j < normal_count) {
            float length_squared = dot(normals[j], normals[j]);
            bool valid_normal = isfinite(length_squared) && length_squared > 0;
            directions[j] = normalize(valid_normal ? normals[j] : float3(0, 0, 1));
            if (!valid_normal)
                return false;
        }
    }
    uint valid = swofty_scene_lighting_valid();
    float4 world = float4(position, 1);
    float3 grid = float3(dot(swofty_scene_lighting_data(16), world),
                         dot(swofty_scene_lighting_data(32), world),
                         dot(swofty_scene_lighting_data(48), world));
    float3 bounds = swofty_scene_lighting_data(80).xyz;
    if ((valid & 1u) != 0 && all(bounds > 0) && all(abs(grid) <= bounds)) {
        float3 uv = frac((grid + 16.5) / 32.0);
        uv.x /= 7.0;
        float4 coefficients[7];
        [unroll] for (uint i = 0; i < 7; ++i)
            coefficients[i] = swofty_irradiance_volume.SampleLevel(swofty_linear, uv + float3(i / 7.0, 0, 0), 0);
        [unroll] for (uint j = 0; j < 6; ++j)
            if (j < normal_count)
                irradiance[j] = swofty_evaluate_irradiance(coefficients, directions[j]);
        return true;
    }
    if ((valid & 8u) == 0)
        return false;

    // Accumulate in probe order, with a linear fade in the outer 20% of
    // the spherical range. Insufficient coverage is an unavailable sample.
    uint count = asuint(swofty_scene_lighting_data(192).x);
    uint entries, stride, width, height, cubes, levels;
    swofty_ibl_probes.GetDimensions(entries, stride);
    swofty_ibl_diffuse.GetDimensions(0, width, height, cubes, levels);
    if (count > entries)
        return false;
    float remaining = 1;
    [loop] for (uint p = 0; p < count && remaining >= .05; ++p) {
        SwoftyIBLight probe = swofty_ibl_probes[p];
        float3 delta = position - probe.position;
        float depth_squared = dot(delta, delta);
        uint cube = probe.textureIndexPriority & 65535u;
        if (probe.range <= 0 || depth_squared > probe.rangeSq || cube >= cubes)
            continue;
        float weight = saturate(5.0 - 5.0 * sqrt(depth_squared) / probe.range);
        [unroll] for (uint j = 0; j < 6; ++j)
            if (j < normal_count)
                irradiance[j] += max(0.0, swofty_ibl_diffuse.SampleLevel(swofty_linear,
                    float4(directions[j], cube), 0).rgb * probe.diffuseScale) * weight * remaining;
        remaining *= 1 - weight;
    }
    if (remaining < .05)
        return true;
    [unroll] for (uint j = 0; j < 6; ++j)
        irradiance[j] = 0;
    return false;
}

// Sample the prefiltered static specular probes using the same spherical
// coverage/order as diffuse IBL. Perceptual roughness selects the mip, with
// the game-provided per-probe minimum mip and scene reflection intensity.
bool swofty_specular_probe_radiance(float3 position, float3 direction, float roughness, out float3 radiance)
{
    radiance = 0;
    float length_squared = dot(direction, direction);
    if ((swofty_scene_lighting_valid() & 64u) == 0 || !all(isfinite(position)) ||
        !isfinite(length_squared) || length_squared <= 0 || !isfinite(roughness) || roughness < 0 || roughness > 1)
        return false;
    direction *= rsqrt(length_squared);
    const float4 context = swofty_scene_lighting_data(192);
    const uint count = asuint(context.x);
    const float intensity = context.y;
    uint entries, stride, width, height, cubes, levels;
    swofty_ibl_probes.GetDimensions(entries, stride);
    swofty_ibl_specular.GetDimensions(0, width, height, cubes, levels);
    if (count > entries || levels == 0 || cubes == 0 || !isfinite(intensity) || intensity < 0)
        return false;

    float remaining = 1;
    float3 accumulated = 0;
    [loop] for (uint i = 0; i < count && remaining >= .05; ++i) {
        SwoftyIBLight probe = swofty_ibl_probes[i];
        float3 delta = position - probe.position;
        float distance_squared = dot(delta, delta);
        if (!isfinite(distance_squared) || !isfinite(probe.range) || !isfinite(probe.rangeSq) ||
            probe.range <= 0 || distance_squared > probe.rangeSq)
            continue;
        const float weight = saturate(5.0 - 5.0 * sqrt(distance_squared) / probe.range);
        if (weight <= 0)
            continue;
        // Dynamic probes use a different cubearray. A spherical query also
        // cannot use an oriented-box probe with its parallax geometry omitted.
        const uint cube = probe.textureIndexPriority & 65535u;
        if ((probe.group & 8u) != 0 || cube >= cubes ||
            all(isfinite(probe.obbWorldToLocal0)) || all(isfinite(probe.obbWorldToLocal1)) ||
            all(isfinite(probe.obbWorldToLocal2)) || !isfinite(probe.specularMinMipLevel) ||
            !all(isfinite(probe.specularScale)) || any(probe.specularScale < 0))
            return false;
        const float mip = clamp(max(probe.specularMinMipLevel, roughness * (levels - 1)), 0.0, float(levels - 1));
        float3 sample = swofty_ibl_specular.SampleLevel(swofty_linear, float4(direction, cube), mip).rgb;
        if (!all(isfinite(sample)))
            return false;
        accumulated += max(0.0, sample) * probe.specularScale * (weight * remaining);
        remaining *= 1 - weight;
    }
    const float3 value = accumulated * intensity;
    if (remaining >= .05 || !all(isfinite(value)))
        return false;
    radiance = value;
    return true;
}

// The near cascade uses the game's remapping, constant depth bias and
// four-texel bilinear comparison. Return unavailable outside the readable slice.
bool swofty_sky_visibility(float3 position, out float visibility)
{
    visibility = 0;
    if ((swofty_scene_lighting_valid() & 16u) == 0)
        return false;
    float4 world = float4(position, 1);
    float4 remap = swofty_scene_lighting_data(208);
    float3 projected = float3(dot(swofty_scene_lighting_data(224), world),
                              dot(swofty_scene_lighting_data(240), world),
                              dot(swofty_scene_lighting_data(256), world));
    float2 uv = (projected.xy * remap.xy + remap.zw) * float2(.5, -.5) + .5;
    float cmp = min(1.0, projected.z + min(swofty_scene_lighting_data(400).z, .1));
    if (!all(isfinite(uv)) || !isfinite(cmp) || !all(uv >= 0) || !all(uv <= 1) || cmp < 0)
        return false;
    uint w, h, slices, levels;
    swofty_sky_shadow.GetDimensions(0, w, h, slices, levels);
    if (w == 0 || h == 0 || slices == 0)
        return false;
    float2 pixel = uv * float2(w, h) - .5;
    int2 base = int2(floor(pixel));
    float2 f = frac(pixel);
    [unroll] for (uint y = 0; y < 2; ++y) {
        [unroll] for (uint x = 0; x < 2; ++x) {
            int2 at = clamp(base + int2(x, y), int2(0, 0), int2(w, h) - 1);
            float sample = swofty_sky_shadow.Load(int4(at, 0, 0));
            float weight = (x ? f.x : 1 - f.x) * (y ? f.y : 1 - f.y);
            visibility += weight * (cmp >= sample ? 1.0 : 0.0);
        }
    }
    return true;
}

float swofty_point_falloff(float distance, float range)
{
    if (range <= 0 || distance >= range)
        return 0;
    float ratio = distance / range;
    float window = saturate(1.0 - ratio * ratio * ratio * ratio);
    return window * window / (1.0 + distance * distance);
}

bool swofty_direct_sample(float3 direction, float3 radiance, float diffuse_scale, bool specular,
                          out SwoftyDirectLightSample light)
{
    light = (SwoftyDirectLightSample)0;
    float length_squared = dot(direction, direction);
    if (!isfinite(length_squared) || length_squared <= 0 || !all(isfinite(radiance)) || !isfinite(diffuse_scale))
        return false;
    light.direction = normalize(direction);
    light.diffuse = max(0.0, radiance) * max(0.0, diffuse_scale);
    light.specular = specular ? max(0.0, radiance) : 0.0;
    return true;
}
#endif

// Prefiltered specular environment radiance before exposure or material BRDF.
// Direction points away from the surface along the reflected ray in world space.
bool scene_specular_radiance(float3 position, float3 reflection_direction, float perceptual_roughness, out float3 radiance)
{
    radiance = 0;
#ifdef __spirv__
    return false;
#else
    return swofty_specular_probe_radiance(position, reflection_direction, perceptual_roughness, radiance);
#endif
}

// Six normals at one world position share the volume or probe lookup.
bool scene_diffuse_irradiance_batch(float3 position, float3 normals[6], out float3 irradiance[6])
{
#ifdef __spirv__
    [unroll] for (uint j = 0; j < 6; ++j)
        irradiance[j] = 0;
    return false;
#else
    return swofty_diffuse_irradiance(position, normals, 6, irradiance);
#endif
}

bool scene_diffuse_irradiance(float3 position, float3 normal, out float3 irradiance)
{
    irradiance = 0;
#ifdef __spirv__
    return false;
#else
    float3 normals[6];
    normals[0] = normal;
    [unroll] for (uint j = 1; j < 6; ++j)
        normals[j] = 0;
    float3 values[6];
    bool valid = swofty_diffuse_irradiance(position, normals, 1, values);
    irradiance = values[0];
    return valid;
#endif
}

bool scene_sky_light_at(uint index, float3 position, out SwoftyDirectLightSample light)
{
    light = (SwoftyDirectLightSample)0;
#ifdef __spirv__
    return false;
#else
    if ((swofty_scene_lighting_valid() & 4u) == 0 || !all(isfinite(position)))
        return false;
    uint4 active = asuint(swofty_scene_lighting_data(176));
    uint count, stride;
    swofty_sky_lights.GetDimensions(count, stride);
    if (index >= active.z + active.w || index >= count)
        return false;
    SwoftySkyLight record = swofty_sky_lights[index];
    if (!all(isfinite(record.colour)))
        return false;
    if (max(record.colour.r, max(record.colour.g, record.colour.b)) <= 0)
        return true;
    float visibility = 1;
    if (record.shadowsEnabled != 0 && !swofty_sky_visibility(position, visibility))
        return false;
    return swofty_direct_sample(record.direction, record.colour * visibility, record.diffuseScale, true, light);
#endif
}

bool scene_point_light_at(uint index, float3 position, out SwoftyDirectLightSample light)
{
    light = (SwoftyDirectLightSample)0;
#ifdef __spirv__
    return false;
#else
    if ((swofty_scene_lighting_valid() & 4u) == 0 || !all(isfinite(position)))
        return false;
    uint count, stride;
    swofty_point_lights.GetDimensions(count, stride);
    if (index >= asuint(swofty_scene_lighting_data(176).x) || index >= count)
        return false;
    SwoftyPointLight record = swofty_point_lights[index];
    if (!(record.geoLightGroupMask & 5u))
        return true;
    float3 delta = record.position - position;
    float distance = length(delta);
    if (!isfinite(distance) || !isfinite(record.range))
        return false;
    float attenuation = swofty_point_falloff(distance, record.range);
    if (attenuation <= 0 || dot(delta, delta) < .00001)
        return true;
    return swofty_direct_sample(delta, record.colour * attenuation,
        (record.geoLightGroupMask & 1u) ? record.diffuseScale : 0, (record.geoLightGroupMask & 4u) != 0, light);
#endif
}

bool scene_spot_light_at(uint index, float3 position, out SwoftyDirectLightSample light)
{
    light = (SwoftyDirectLightSample)0;
#ifdef __spirv__
    return false;
#else
    if ((swofty_scene_lighting_valid() & 4u) == 0 || !all(isfinite(position)))
        return false;
    uint count, stride;
    swofty_spot_lights.GetDimensions(count, stride);
    if (index >= asuint(swofty_scene_lighting_data(176).y) || index >= count)
        return false;
    SwoftySpotLight record = swofty_spot_lights[index];
    if (!(record.geoLightGroupMask & 5u))
        return true;
    float3 delta = record.position - position;
    float distance = length(delta);
    if (!isfinite(distance) || !isfinite(record.range))
        return false;
    if (distance >= record.range || dot(delta, delta) < .00001)
        return true;
    float cosine = saturate(dot(delta / distance, -record.direction));
    if (!isfinite(cosine) || !isfinite(record.cosCutoff))
        return false;
    if (cosine <= record.cosCutoff)
        return true;
    if (record.useVideoForColour || record.iesIndex >= 0)
        return false;
    float window = saturate(1 - pow(distance / record.range, 4));
    float attenuation = window * window / (1 + distance * distance) *
        exp(-record.cosFalloffFolded * (cosine - 1) * (cosine - 1)) * smoothstep(0, .02, cosine - record.cosCutoff);
    return swofty_direct_sample(delta, record.colour * attenuation,
        (record.geoLightGroupMask & 1u) ? record.diffuseScale : 0, (record.geoLightGroupMask & 4u) != 0, light);
#endif
}


// Whether "previous" holds last frame's picture; false on the first frame and after a camera cut,
// a resize or a frame without passes.
bool has_previous()
{
    return swofty_has_previous != 0;
}

// The game's view this frame: SWOFTY_VIEW_COCKPIT and the others, or SWOFTY_VIEW_UNKNOWN while the
// core cannot tell. view_is(SWOFTY_VIEW_PAUSED) tests a flag.
uint view_kind()
{
    return swofty_view_valid ? swofty_view : SWOFTY_VIEW_UNKNOWN;
}

bool view_is(uint flag)
{
    return swofty_view_valid && (swofty_view_flags & flag) != 0;
}

// A hash of pixel, frame and salt, from 0 to 1, for grain and dithering.
float random(uint2 pixel, uint salt)
{
    uint h = pixel.x * 1973u + pixel.y * 9277u + swofty_random * 26699u + salt * 7919u;
    h = (h ^ 61u) ^ (h >> 16);
    h *= 9u;
    h ^= h >> 4;
    h *= 0x27d4eb2du;
    h ^= h >> 15;
    return float(h) / 4294967295.0;
}

float3 srgb_to_linear(float3 c)
{
    return select(c <= 0.04045, c / 12.92, pow((c + 0.055) / 1.055, 2.4));
}

float3 linear_to_srgb(float3 c)
{
    c = max(c, 0);
    return select(c <= 0.0031308, c * 12.92, 1.055 * pow(c, 1.0 / 2.4) - 0.055);
}

float3 pq_to_linear(float3 c)
{
    const float m1 = 0.1593017578125, m2 = 78.84375, c1 = 0.8359375, c2 = 18.8515625, c3 = 18.6875;
    float3 p = pow(max(c, 0), 1.0 / m2);
    return pow(max(p - c1, 0) / (c2 - c3 * p), 1.0 / m1) * 10000.0 / 80.0;
}

float3 linear_to_pq(float3 c)
{
    const float m1 = 0.1593017578125, m2 = 78.84375, c1 = 0.8359375, c2 = 18.8515625, c3 = 18.6875;
    float3 y = pow(max(c * 80.0 / 10000.0, 0), m1);
    return pow((c1 + c2 * y) / (1 + c3 * y), m2);
}

// The picture in linear light: 1 is SDR white in SDR and 80 nits in HDR.
float3 to_linear(float3 c)
{
    if (swofty_encoding == SWOFTY_POSTFX_HDR10)
        return pq_to_linear(c);
    if (swofty_encoding == SWOFTY_POSTFX_SCRGB)
        return c;
    return srgb_to_linear(c);
}

float3 from_linear(float3 c)
{
    if (swofty_encoding == SWOFTY_POSTFX_HDR10)
        return linear_to_pq(c);
    if (swofty_encoding == SWOFTY_POSTFX_SCRGB)
        return c;
    return linear_to_srgb(c);
}

float luminance(float3 linear_rgb)
{
    return dot(linear_rgb, float3(0.2126, 0.7152, 0.0722));
}

#ifdef __spirv__
#define SWOFTY_NOT_FINITE(c) (any(isnan(c)) || any(isinf(c)))
#else
#define SWOFTY_NOT_FINITE(c) any(!isfinite(c))
#endif

#ifndef SWOFTY_RAW
#ifndef SWOFTY_EFFECT
#define SWOFTY_EFFECT effect
#endif

float4 SWOFTY_EFFECT(float2 uv, uint2 pixel);

[numthreads(8, 8, 1)] void main(uint3 id : SV_DispatchThreadID)
{
    if (any(id.xy >= swofty_size))
        return;
    float2 uv = (float2(id.xy) + 0.5) * swofty_texel;
    float4 c = SWOFTY_EFFECT(uv, id.xy);
    // A pass that returns NaN or infinity keeps the pixel it was given: the picture where it writes the
    // picture, black in its own textures.
    if (SWOFTY_NOT_FINITE(c))
        c = all(swofty_size == swofty_scene_size) ? scene_at(int2(id.xy)) : float4(0, 0, 0, 0);
    swofty_output[id.xy] = c;
}
#endif

#endif
