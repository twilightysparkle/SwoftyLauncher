#pragma once
#include "core/render/postfx/view_logic.hpp"
#include "core/render/stock_lens.hpp"

#include <algorithm>
#include <array>
#include <atomic>
#include <string>
#include <vector>

namespace render::postfx {

constexpr uint32_t STOCK_LENS_VIEWS =
    (1u << COCKPIT) | (1u << TCAM) | (1u << TCAM_OFFSET) | (1u << NOSE) | (1u << NOSE_ALT) | (1u << WING);

// Each target has one view mask for each combination of paused and replay.
// Draw hooks consult it with the current view, including on the first frame of a camera switch.
class StockLensSnapshot {
    static constexpr size_t TARGETS = static_cast<size_t>(StockEffect::dry_screen_splats) + 1;
    static constexpr uint32_t MODES = (PAUSED | REPLAY) + 1;
    static_assert(MODES * VIEWS <= 64);

public:
    using Masks = std::array<uint64_t, TARGETS>;

    static uint64_t view_mask(const When &when)
    {
        const uint64_t views = when.views & STOCK_LENS_VIEWS;
        uint64_t mask = 0;
        for (uint32_t mode = 0; mode < MODES; ++mode)
            if (!(when.skip & mode))
                mask |= views << (mode * VIEWS);
        return mask;
    }

    void publish(const Masks &masks)
    {
        for (size_t i = 0; i < state.size(); ++i)
            if (state[i].load(std::memory_order_relaxed) != masks[i])
                state[i].store(masks[i], std::memory_order_relaxed);
    }

    bool suppresses(StockEffect target, uint32_t view, uint32_t flags, bool valid) const
    {
        if (!valid || view >= VIEWS || (flags & (MENU | CUTSCENE | PHOTO | SPECTATING)))
            return false;
        const uint32_t mode = flags & (PAUSED | REPLAY);
        return (state[static_cast<size_t>(target)].load(std::memory_order_relaxed) & (uint64_t{1} << (mode * VIEWS + view))) != 0;
    }

private:
    std::array<std::atomic<uint64_t>, TARGETS> state{};
};

class StockLensRequests {
    struct Request {
        std::string addon, pass;
        StockEffect target;
        const void *module;
    };

    enum class Activation { initializing, ready, rejected, retrying };
    struct Module {
        std::string addon;
        const void *handle;
        Activation state;
    };

    static auto find_module(auto &modules, const void *handle)
    {
        return std::find_if(modules.begin(), modules.end(), [handle](const Module &m) { return m.handle == handle; });
    }

    bool eligible_module(const std::string &addon, const void *handle, bool initializing = false) const
    {
        const auto it = find_module(modules, handle);
        if (it != modules.end())
            return it->state == Activation::ready || (initializing && it->state != Activation::rejected);
        // Once a DLL in an addon fails, a call from an unattributed helper could come from that
        // DLL's surviving callbacks. Independent initialized DLLs keep their own authority.
        return std::none_of(modules.begin(), modules.end(), [&](const Module &m) {
            return m.addon == addon && (m.state == Activation::rejected || m.state == Activation::retrying);
        });
    }

public:
    bool empty() const { return requests.empty(); }

    bool set(const std::string &addon, const std::string &pass, bool enabled, StockEffect target, const void *module,
             bool initializing = false)
    {
        if (!eligible_module(addon, module, initializing))
            return false;
        auto matches = [&](const Request &request) {
            return request.addon == addon && request.pass == pass && request.target == target;
        };
        if (!enabled) {
            std::erase_if(requests, [&](const Request &r) { return matches(r) && (!initializing || r.module == module); });
            return true;
        }
        if (std::none_of(requests.begin(), requests.end(),
                         [&](const Request &request) { return matches(request) && request.module == module; }))
            requests.push_back({addon, pass, target, module});
        return true;
    }

    void begin_module(const std::string &addon, const void *handle)
    {
        const auto it = find_module(modules, handle);
        if (it == modules.end())
            modules.push_back({addon, handle, Activation::initializing});
        else
            it->state = it->state == Activation::rejected ? Activation::retrying : Activation::initializing;
    }

    void activate_module(const void *handle)
    {
        const auto it = find_module(modules, handle);
        if (it != modules.end())
            it->state = Activation::ready;
    }

    bool is_revoked(const void *handle) const
    {
        const auto it = find_module(modules, handle);
        return it != modules.end() && (it->state == Activation::rejected || it->state == Activation::retrying);
    }

    bool revoke_module(const std::string &addon, const void *handle)
    {
        const auto it = find_module(modules, handle);
        if (it == modules.end())
            modules.push_back({addon, handle, Activation::rejected});
        else
            it->state = Activation::rejected;
        return std::erase_if(requests, [&](const Request &r) {
                   return r.module == handle || (r.addon == addon && find_module(modules, r.module) == modules.end());
               }) != 0;
    }

    void add_views(StockLensSnapshot::Masks &masks, const std::string &addon, const std::string &pass, const When &when) const
    {
        const uint64_t views = StockLensSnapshot::view_mask(when);
        for (const auto &request : requests)
            if (request.addon == addon && request.pass == pass && eligible_module(addon, request.module))
                masks[static_cast<size_t>(request.target)] |= views;
    }

private:
    std::vector<Request> requests;
    std::vector<Module> modules;
};

}
