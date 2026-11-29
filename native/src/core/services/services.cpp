#include "core/runtime/runtime.hpp"
#include "core/runtime/settings.hpp"

#include <swofty/mixin.hpp>

#include "core/hooks/guard.hpp"
#include "core/services/services.hpp"
#include "core/render/badges/badge_keys.hpp"

#include <swofty/badge_keys.hpp>

namespace swofty_core::hooks {
std::string describe_fault(unsigned long code, uintptr_t at, const char *what);
}

namespace swofty_core::services {
namespace {

std::string caller(const void *from)
{
    std::string dll;
    std::string id = settings_addon(from, dll);
    HMODULE m = nullptr, self = nullptr;
    GetModuleHandleExW(GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
                       reinterpret_cast<LPCWSTR>(from), &m);
    GetModuleHandleExW(GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
                       reinterpret_cast<LPCWSTR>(&caller), &self);
    if (m == self)
        return {};
    return id.empty() ? (dll.empty() ? std::string("an unlisted dll") : dll) : id;
}

int s_badge_keys(const char *family, const char *const *from, const char *const *to, uint32_t count)
{
    if (!family || !*family || (count && (!from || !to)))
        return SWOFTY_ASSET_INVALID;
    badge_keys::Map map;
    for (uint32_t i = 0; i < count; i++) {
        if (!from[i] || !to[i] || !*from[i] || !*to[i])
            return SWOFTY_ASSET_INVALID;
        map[from[i]] = to[i];
    }
    const auto owner = caller(__builtin_return_address(0));
    swofty::log("[services] hud.badge_keys %s by %s: %u key(s)", family, owner.empty() ? "the core" : owner.c_str(), count);
    badge_keys::store().publish(owner, family, std::move(map));
    return SWOFTY_ASSET_OK;
}

const swofty::badge_keys::Service badge_keys_service{sizeof(swofty::badge_keys::Service), s_badge_keys};

Registry &registry()
{
    static Registry r([](const std::string &s) { swofty::log("%s", s.c_str()); },
                      [](SwoftyServiceFn fn, void *user, const void *table, size_t size, uint32_t version, std::string *what) {
                          hooks::guard::Seen seen{0, 0, {}};
                          if (hooks::guard::isolated_service(fn, user, table, size, version, &seen))
                              return true;
                          *what = hooks::describe_fault(seen.code, seen.at, seen.what);
                          return false;
                      });
    static const bool core_services = r.publish("", swofty::badge_keys::Service::name, swofty::badge_keys::Service::version,
                                                &badge_keys_service, sizeof badge_keys_service) == SWOFTY_ASSET_OK;
    (void)core_services;
    return r;
}

int s_available() { return 1; }

int s_publish(const char *name, uint32_t version, const void *table, size_t size)
{
    return registry().publish(caller(__builtin_return_address(0)), name ? name : "", version, table, size);
}

int s_when(const char *name, uint32_t min_version, size_t min_size, SwoftyServiceFn fn, void *user)
{
    return registry().when(caller(__builtin_return_address(0)), name ? name : "", min_version, min_size, fn, user);
}

const SwoftyServices services_table = {SWOFTY_SERVICES_VERSION, s_available, s_publish, s_when};

}

const SwoftyServices *table() { return &services_table; }

void report_missing()
{
    for (auto &line : registry().missing())
        swofty::log("%s", line.c_str());
}

}

extern "C" __declspec(dllexport) const SwoftyServices *SwoftyCoreServices(void) { return swofty_core::services::table(); }
