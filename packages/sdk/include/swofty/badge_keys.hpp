// SPDX-License-Identifier: MIT
#pragma once
#include <cstdint>
#include <map>
#include <string>
#include <vector>

#include <swofty/services.hpp>

namespace swofty::badge_keys {

struct Service {
    static constexpr const char *name = "hud.badge_keys";
    static constexpr uint32_t version = 1;

    uint32_t size;
    int (*set)(const char *family, const char *const *from, const char *const *to, uint32_t count);
};

inline services::Result set(const Service &service, const char *family, const std::map<std::string, std::string> &keys)
{
    std::vector<const char *> from, to;
    for (const auto &[stock, shown] : keys) {
        from.push_back(stock.c_str());
        to.push_back(shown.c_str());
    }
    return services::detail::result(service.set(family, from.data(), to.data(), uint32_t(from.size())));
}

}
