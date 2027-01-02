#pragma once

#include <cstddef>
#include <cstdint>
#include <cstring>

namespace frontend::view {

// struct ViewSet, struct SceneViewParams and struct CameraDescription (re/db/structs). The camera updater keeps its view
// set in rsi and the view's index in r15 at site_Render_MainViewParamsCall, with the object it is about to fill in rcx.
constexpr uint64_t SET_VIEWS = 0x168;
constexpr uint64_t SLOT_CAMERA = 0;
constexpr uint64_t SLOT_CAMERA_NJ = 2;
constexpr uint64_t SLOT_CAMERA_PR = 6;
constexpr uint64_t SET_INDICES = 2;
constexpr uint64_t PARAMS_CAMERA = 0x10;
constexpr uint64_t CAMERA_PLANES = 0x2c;
constexpr uint64_t CAMERA_MATRICES = 0x70;
constexpr size_t MATRIX_FLOATS = 16;

// `out` is written only when the site's registers lead to all three objects and the one being filled is among them.
template <class Read, class Cameras> bool view_cameras(Read read, uint64_t set, uint64_t index, uint64_t object, Cameras *out)
{
    if (!set || !object || !out || index >= SET_INDICES)
        return false;
    const auto slot = [&](uint64_t at) {
        uint64_t p = 0;
        return read(set + SET_VIEWS + (at + index) * sizeof(uint64_t), p) ? p : 0;
    };
    const uint64_t camera = slot(SLOT_CAMERA), camera_nj = slot(SLOT_CAMERA_NJ);
    if (slot(SLOT_CAMERA_PR) != object || !camera || !camera_nj)
        return false;
    out->view = static_cast<uint32_t>(index);
    out->view_object = reinterpret_cast<void *>(object);
    out->camera = reinterpret_cast<void *>(camera + PARAMS_CAMERA);
    out->camera_nj = reinterpret_cast<void *>(camera_nj + PARAMS_CAMERA);
    return true;
}

template <class Read, class Camera> bool camera_read(Read read, uint64_t description, Camera *out)
{
    float planes[2], matrices[3 * MATRIX_FLOATS];
    if (!description || !out || !read(description + CAMERA_PLANES, planes) || !read(description + CAMERA_MATRICES, matrices))
        return false;
    out->near_plane = planes[0];
    out->far_plane = planes[1];
    std::memcpy(out->projection, matrices, sizeof out->projection);
    std::memcpy(out->world_to_view, matrices + MATRIX_FLOATS, sizeof out->world_to_view);
    std::memcpy(out->camera_to_world, matrices + 2 * MATRIX_FLOATS, sizeof out->camera_to_world);
    return true;
}

template <class Write, class Camera> bool camera_write(Write write, uint64_t description, const Camera *in)
{
    float matrices[3 * MATRIX_FLOATS];
    if (!description || !in)
        return false;
    std::memcpy(matrices, in->projection, sizeof in->projection);
    std::memcpy(matrices + MATRIX_FLOATS, in->world_to_view, sizeof in->world_to_view);
    std::memcpy(matrices + 2 * MATRIX_FLOATS, in->camera_to_world, sizeof in->camera_to_world);
    return write(description + CAMERA_MATRICES, matrices);
}

}
