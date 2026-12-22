#pragma once

#include <atomic>
#include <cstddef>
#include <cstdint>
#include <cstdio>
#include <string>

#include "core/diagnostics/crash/dred_logic.hpp"

// The pure parts of the GPU call trace (d3d12/removal_trace.cpp): when it arms, which call a device removal is
// attributed to, the command lists whose Close failed, the caps on repeated lines, and the lines themselves.

namespace render::removal_trace {

inline constexpr const char *ENV = "SWOFTY_GPU_TRACE";
inline constexpr const char *TAG = "[gpu-trace] ";

struct Decision {
    bool on = false;
    // Whether the decision is worth a line; a normal launch says nothing.
    bool told = false;
    std::string why;
};

// The trace arms on the launch after a session that ended with a removed device, or on SWOFTY_GPU_TRACE=1. `rival`
// names a module that hooks the same D3D12 entry points, empty when there is none. `repeats` says the marker of that
// removal could not be cleared or saved, so every later launch would read it again.
inline Decision decide(const char *env, bool prior_removed, bool repeats, const std::string &rival)
{
    if (env && env[0] == '0' && !env[1])
        return {false, prior_removed, std::string(ENV) + "=0"};
    if (env && env[0] == '1' && !env[1])
        return {true, true, std::string(ENV) + "=1"};
    if (!prior_removed)
        return {};
    if (repeats)
        return {false, true,
                std::string("the removal marker cannot be cleared or saved, so it would arm on every launch (") + ENV +
                    "=1 arms it anyway)"};
    if (!rival.empty())
        return {false, true, rival + " hooks the same D3D12 entry points (" + ENV + "=1 arms it anyway)"};
    return {true, true, "the previous session ended with a removed GPU device"};
}

// What GetDeviceRemovedReason before and after one call says about that call.
enum class Verdict : uint8_t { healthy, flipped, already_removed };

inline Verdict judge(int32_t before, int32_t after)
{
    if (before < 0)
        return Verdict::already_removed;
    return after < 0 ? Verdict::flipped : Verdict::healthy;
}

// Lets the first `limit` lines of one kind through.
class Cap {
public:
    constexpr explicit Cap(uint32_t limit) : limit_(limit) {}

    // 1 to limit for a line to write, 0 once the limit is reached.
    uint32_t take()
    {
        if (n_.load(std::memory_order_relaxed) >= limit_)
            return 0;
        uint32_t at = n_.fetch_add(1, std::memory_order_relaxed);
        return at < limit_ ? at + 1 : 0;
    }

    const char *suffix(uint32_t taken) const { return taken == limit_ ? " (later ones are not logged)" : ""; }

private:
    uint32_t limit_;
    std::atomic<uint32_t> n_{0};
};

// The command lists whose last Close failed. The oldest goes when a new one does not fit. The caller locks.
class FailedLists {
public:
    static constexpr size_t kKept = 16;

    void add(uintptr_t list)
    {
        drop(list);
        if (n_ == kKept)
            drop(lists_[0]);
        lists_[n_++] = list;
    }

    void drop(uintptr_t list)
    {
        size_t out = 0;
        for (size_t i = 0; i < n_; i++)
            if (lists_[i] != list)
                lists_[out++] = lists_[i];
        n_ = out;
    }

    size_t size() const { return n_; }

    bool has(uintptr_t list) const
    {
        for (size_t i = 0; i < n_; i++)
            if (lists_[i] == list)
                return true;
        return false;
    }

    std::string text() const
    {
        std::string out;
        for (size_t i = 0; i < n_; i++) {
            char b[24];
            std::snprintf(b, sizeof b, "%s0x%llx", i ? " " : "", (unsigned long long)lists_[i]);
            out += b;
        }
        return out.empty() ? "none" : out;
    }

private:
    uintptr_t lists_[kKept] = {};
    size_t n_ = 0;
};

inline std::string hresult_text(int32_t hr)
{
    uint32_t h = uint32_t(hr);
    const char *name = runtime::dred::removal_name(h);
    if (!h)
        name = "S_OK";
    else if (h == 0x80004005)
        name = "E_FAIL";
    else if (h == 0x80070057)
        name = "E_INVALIDARG";
    else if (h == 0x8007000e)
        name = "E_OUTOFMEMORY";
    char b[80];
    std::snprintf(b, sizeof b, "0x%08x %s", h, name);
    return b;
}

inline std::string named(const std::string &name) { return name.empty() ? "unnamed" : "\"" + name + "\""; }

struct Call {
    const char *name = "";
    uint64_t object = 0;
    std::string object_name;
    // Command lists submitted, for ExecuteCommandLists; 0 for every other call.
    uint32_t lists = 0;
    bool submitted_failed = false;
    // What the call itself returned: unset when it returns no HRESULT or had not run yet.
    bool returned = false;
    int32_t result = 0;
};

// The one line that says where the removal was first seen, which need not be the call that caused it. `last_healthy` is the last checked call that returned with the
// device healthy.
inline std::string removal_line(Verdict v, const Call &c, int32_t reason, const char *last_healthy, const std::string &failed)
{
    char at[64];
    std::snprintf(at, sizeof at, " on 0x%llx ", (unsigned long long)c.object);
    std::string out = std::string(TAG) + "removal: ";
    out += std::string("device removed, first seen ") + (v == Verdict::flipped ? "during " : "before ") + c.name + at +
           named(c.object_name);
    if (c.returned)
        out += " (that call returned " + hresult_text(c.result) + ")";
    else if (v == Verdict::flipped)
        out += " (that call returns no HRESULT)";
    out += ", reason " + hresult_text(reason);
    if (v != Verdict::flipped)
        out += std::string("; the last checked call that left it healthy was ") + last_healthy;
    if (c.lists)
        out += "; " + std::to_string(c.lists) +
               " list(s) submitted, one with a failed Close: " + (c.submitted_failed ? "yes" : "no");
    out += "; lists with a failed Close: " + failed;
    return out;
}

struct ResourceShape {
    int dimension = 0, format = 0, flags = 0, layout = 0;
    uint64_t width = 0;
    uint32_t height = 0, depth = 0, mips = 0, samples = 0;
};

inline std::string resource_text(const ResourceShape &r)
{
    static const char *const kinds[] = {"unknown", "buffer", "texture1d", "texture2d", "texture3d"};
    char b[200];
    std::snprintf(b, sizeof b, "%s %llux%ux%u mips %u format %d samples %u flags 0x%x layout %d",
                  r.dimension >= 0 && r.dimension < 5 ? kinds[r.dimension] : "?", (unsigned long long)r.width, r.height, r.depth,
                  r.mips, r.format, r.samples, unsigned(r.flags), r.layout);
    return b;
}

}
