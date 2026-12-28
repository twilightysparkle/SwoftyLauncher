#pragma once

#include "core/render/postfx/callout_lock.hpp"

#include <d3d12.h>

#include <string>

namespace render::postfx {

// A name the game or a driver gave a resource while another thread held the post-processing lock. The resource may be
// gone when it is applied, so it is only a key: what has to be read from it is read before it is posted.
struct NamedResource {
    ID3D12Resource *resource = nullptr;
    std::wstring name;
    D3D12_RESOURCE_DESC desc{};
    bool described = false;
};

using PipelineLock = DeferringLock<NamedResource>;

}
