#include "core/guards/engine/heap_sizes_logic.hpp"
#include "core/apply/moments.hpp"
#include "core/guards/guard.hpp"
#include "core/runtime/runtime.hpp"

#include <windows.h>

#include <swofty/mixin.hpp>

#include <atomic>
#include <cstdint>
#include <cstring>
#include <vector>

namespace {

namespace hs = runtime::heap_sizes;

constexpr const char *MIXIN = "swofty_core.dll (heap sizes)";
constexpr const char *SITE_PLAIN = "site_Ne_MemoryMapHeapSize";
constexpr const char *SITE_INTERNAL = "site_Ne_MemoryMapInternalHeapSize";

hs::Choice choices[hs::kHeapCount];
std::atomic<bool> applied[hs::kHeapCount];
bool armed[hs::kHeapCount];

hs::Config read_config(const uint8_t *config)
{
    hs::Config c;
    std::memcpy(&c.virt, config + hs::kConfigVirtual, sizeof c.virt);
    std::memcpy(&c.expand, config + hs::kConfigExpand, sizeof c.expand);
    std::memcpy(&c.pagesize, config + hs::kConfigPagesize, sizeof c.pagesize);
    return c;
}

uint64_t apply(SwoftyContext *c, hs::Factory factory, uint64_t size)
{
    hs::Config config = read_config(reinterpret_cast<const uint8_t *>(c->rdi));
    char frame[hs::kNameLen + 1] = {};
    if (factory == hs::Factory::plain)
        hs::frame_name(reinterpret_cast<const uint8_t *>(c->rsp), frame);
    const hs::Spec *spec = hs::find(factory, size, config, factory == hs::Factory::plain ? frame : nullptr);
    if (!spec)
        return size;
    size_t i = spec - hs::kHeaps;
    if (!armed[i] || applied[i].exchange(true))
        return size;
    swofty::log("%s", hs::apply_line(*spec, config, frame, size, choices[i]).c_str());
    return choices[i].bytes;
}

void plain_size(SwoftyContext *c) { c->r9 = apply(c, hs::Factory::plain, c->r9); }

void internal_size(SwoftyContext *c) { c->r15 = apply(c, hs::Factory::internal, c->r15); }

namespace guards = swofty_core::guards;

class HeapSizes final : public guards::Guard {
public:
    HeapSizes() : Guard(guards::CoreSetId::heap_sizes) {}

private:
    void build(std::vector<runtime::CoreMixins> &out) override
    {
        MEMORYSTATUSEX mem = {};
        mem.dwLength = sizeof mem;
        uint64_t physical = GlobalMemoryStatusEx(&mem) ? mem.ullTotalPhys : 0;
        bool early = runtime::load_stage() == "early";
        bool room = early && swofty_core::apply::moments::room_boot();
        bool plain = false, internal = false;
        bool resolved[2] = {};
        bool checked[2] = {};
        for (size_t i = 0; i < hs::kHeapCount; i++) {
            const hs::Spec &s = hs::kHeaps[i];
            char v[16] = {};
            DWORD n = GetEnvironmentVariableA(s.env, v, sizeof v);
            const char *env = n && n < sizeof v ? v : nullptr;
            choices[i] = hs::choose(s, env, physical, room);
            if (n >= sizeof v || choices[i].bad_env)
                swofty::log("%s", hs::bad_env_line(s).c_str());
            if (!choices[i].raised(s)) {
                swofty::log("%s", hs::kept_line(s, env).c_str());
                continue;
            }
            if (!early) {
                swofty::log("%s", hs::late_line(s, runtime::load_stage().c_str()).c_str());
                continue;
            }
            size_t f = s.factory == hs::Factory::plain ? 0 : 1;
            const char *site = f == 0 ? SITE_PLAIN : SITE_INTERNAL;
            if (!checked[f]) {
                checked[f] = true;
                resolved[f] = swofty::api->resolve(site) != 0;
            }
            if (!resolved[f]) {
                swofty::log("%s", hs::unresolved_line(s, site).c_str());
                continue;
            }
            armed[i] = true;
            (f == 0 ? plain : internal) = true;
        }
        if (!plain && !internal)
            return;
        runtime::CoreMixins set{MIXIN, {}};
        if (plain)
            set.mixins.push_back({SITE_PLAIN, SWOFTY_MIXIN_SITE, 100, (void *)&plain_size, nullptr});
        if (internal)
            set.mixins.push_back({SITE_INTERNAL, SWOFTY_MIXIN_SITE, 100, (void *)&internal_size, nullptr});
        out.push_back(std::move(set));
    }

    void settle() override
    {
        if (!runtime::core_mixins_active(MIXIN))
            return;
        for (size_t i = 0; i < hs::kHeapCount; i++)
            if (armed[i])
                swofty::log("%s", hs::armed_line(hs::kHeaps[i], choices[i]).c_str());
    }
};

HeapSizes guard;

}

namespace runtime {

bool save_heap_raised(uint64_t &bytes)
{
    constexpr size_t i = 1;
    static_assert(hs::kHeaps[i].name[0] == 'S');
    bool on = applied[i].load();
    bytes = on ? choices[i].bytes : hs::kHeaps[i].stock;
    return on;
}

}
