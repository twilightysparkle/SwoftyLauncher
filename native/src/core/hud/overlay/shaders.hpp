#pragma once

#include "core/hud/overlay/shader_code.hpp"
#include "core/hud/overlay/shader_text.hpp"

namespace hud::overlay {

static_assert(shader_code::TEXT_HASH == shader_text::hash(),
              "shader_code.hpp was compiled from another shader_text.hpp; see the note in shader_text.hpp");

struct ShippedShader {
    const unsigned char *data;
    size_t size;
};

// In the order of shader_text::ENTRIES.
inline constexpr ShippedShader SHIPPED_SHADERS[shader_text::COUNT] = {{shader_code::VS, sizeof shader_code::VS},
                                                                      {shader_code::PS, sizeof shader_code::PS},
                                                                      {shader_code::CVS, sizeof shader_code::CVS},
                                                                      {shader_code::CPS, sizeof shader_code::CPS}};

}
