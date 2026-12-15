#pragma once

#include <cstdint>
#include <utility>

namespace render {
enum class StockEffect : uint32_t { lens_waterdrops = 0, dry_screen_splats = 1 };
}

namespace render::d3d12 {
bool arm_stock_lens();
}

namespace render::postfx {
// A request made through a same-addon helper during synchronous initialization belongs to the initializer.
class StockLensInitScope {
public:
    explicit StockLensInitScope(const void *initializer) : previous(std::exchange(current, initializer)) {}
    ~StockLensInitScope() { current = previous; }

    StockLensInitScope(const StockLensInitScope &) = delete;
    StockLensInitScope &operator=(const StockLensInitScope &) = delete;

    static const void *initializer() { return current; }

private:
    static inline thread_local const void *current = nullptr;
    const void *previous;
};

bool suppress_stock_lens(StockEffect target);
void revoke_stock_lens_requests(const void *module);
void begin_stock_lens_init(const void *module);
void finish_stock_lens_init(const void *module, bool success);
}
