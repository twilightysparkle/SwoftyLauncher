#pragma once

#include <atomic>
#include <cstdint>
#include <cstdio>
#include <span>
#include <string>

// What the log says about a swapchain resize that failed: what was asked for, what the swapchain has, and how many
// references are left on the back buffers. DXGI refuses a resize while anything still holds one. On Windows a
// swapchain's back buffers share one count, so it tells how many holds there are and not on which buffer.
namespace render::refused_resize {

constexpr int MOST = 3;
constexpr long UNREADABLE = -1;

struct Shape {
    uint32_t buffers, width, height, format, flags;
};

// Counts the refusals of one game run that get lines.
class Budget {
public:
    // The number of this refusal from 1 on, or 0 when it gets no line.
    int take()
    {
        int n = used.load(std::memory_order_relaxed);
        while (n < MOST)
            if (used.compare_exchange_weak(n, n + 1, std::memory_order_relaxed))
                return n + 1;
        return 0;
    }

private:
    std::atomic<int> used{0};
};

// One resize method of a swapchain can call the other; only the outer call of a thread counts.
class Outermost {
public:
    explicit Outermost(int &depth) : depth(depth) { depth++; }
    ~Outermost() { depth--; }
    Outermost(const Outermost &) = delete;
    Outermost &operator=(const Outermost &) = delete;
    bool is() const { return depth == 1; }

private:
    int &depth;
};

inline std::string shape_text(const Shape &s)
{
    char b[96];
    std::snprintf(b, sizeof b, "%u buffer(s), %ux%u, format %u, flags 0x%x", s.buffers, s.width, s.height, s.format, s.flags);
    return b;
}

inline std::string references_text(std::span<const long> references)
{
    std::string out;
    for (size_t i = 0; i < references.size(); i++) {
        out += (i ? ", " : "") + std::to_string(i) + ": ";
        out += references[i] == UNREADABLE ? "unreadable" : std::to_string(references[i]);
    }
    return out.empty() ? "none read" : out;
}

}
