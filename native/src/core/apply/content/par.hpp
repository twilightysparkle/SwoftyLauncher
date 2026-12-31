#pragma once

#include <algorithm>
#include <atomic>
#include <cstddef>
#include <exception>
#include <functional>
#include <thread>
#include <vector>

namespace swofty_core::apply::content::par {

inline constexpr unsigned MAX_THREADS = 8;

// Runs first on every thread each() starts, not on the calling one.
using Start = void (*)();

inline void each(size_t n, const std::function<void(size_t)> &fn, Start start = nullptr)
{
    unsigned cores = std::thread::hardware_concurrency();
    size_t workers = std::min<size_t>(n, std::clamp<unsigned>(cores > 1 ? cores - 1 : 1, 1, MAX_THREADS));
    std::atomic<size_t> next{0};
    std::vector<std::exception_ptr> failed(n);
    auto drain = [&] {
        for (size_t i; (i = next.fetch_add(1)) < n;) {
            try {
                fn(i);
            } catch (...) {
                failed[i] = std::current_exception();
            }
        }
    };
    std::vector<std::thread> pool;
    for (size_t k = 1; k < workers; k++) {
        try {
            pool.emplace_back([&] {
                if (start)
                    start();
                drain();
            });
        } catch (...) {
            break;
        }
    }
    drain();
    for (auto &t : pool)
        t.join();
    for (auto &e : failed)
        if (e)
            std::rethrow_exception(e);
}

}
