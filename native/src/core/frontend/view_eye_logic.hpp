#pragma once

#include <cmath>
#include <cstddef>
#include <cstdint>

namespace frontend::view {

// g_Ui_Camera_ViewBlocks (re/bindings/ui): a block of BLOCK bytes for each view, whose camera to world matrix starts at
// +0xc0; the matrix's fourth row is the eye and a 1.0 the game writes with it. A block it has not written is zero.
constexpr uint32_t VIEWS = 4;
constexpr uint64_t BLOCK = 0x100;
constexpr uint64_t EYE = 0xf0;

// `out` is written only when the view's eye could be read.
template <class Read> bool view_eye(Read read, uint64_t blocks, uint32_t view, float *out)
{
    float eye[4];
    if (!blocks || !out || view >= VIEWS || !read(blocks + view * BLOCK + EYE, eye) || eye[3] != 1.0f || !std::isfinite(eye[0]) ||
        !std::isfinite(eye[1]) || !std::isfinite(eye[2]))
        return false;
    for (size_t i = 0; i < 3; ++i)
        out[i] = eye[i];
    return true;
}

}
