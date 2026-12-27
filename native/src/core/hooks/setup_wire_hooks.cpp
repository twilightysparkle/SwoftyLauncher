#include "core/hooks/setup_wire_hooks.hpp"

#include "core/apply/content/setup_wire.hpp"
#include "core/hooks/setup_layout_hooks.hpp"
#include "core/runtime/build.hpp"
#include "core/runtime/loader/hook_install.hpp"
#include "core/runtime/runtime.hpp"

#include <swofty/mem.hpp>
#include <swofty/mixin.hpp>

#include <windows.h>

#include <safetyhook.hpp>

#include <atomic>
#include <cstdint>
#include <cstring>
#include <string>
#include <vector>

// The car setup messages of a network session (setup_wire.hpp has their form). Steam 1.0.145, found by byte scan:
//   F1CarSetupDataManagerBase::serialize    (0x140c0ebf0): rcx the component, r8 the bit buffer; every car of the session
//   F1CarSetupDataManagerBase::deserialize  (0x140c0f4a0): the same arguments; its caller ignores the answer
//   F1CarSetupBinding::serialize            (0x140c0f0b0): rcx the car's binding, rdx the bit buffer; one car
//   F1CarSetupBinding::deserialize          (0x140c0fde0): the same arguments; false when the buffer ran out
//   the slider loop of each binding function, after r9d = steps cell + 1 and before the bit read or write; rbx the slider
// The bit buffer: +0x10 the data, +0x1c its bytes, +0x20 its bits, +0x24 the read position, +0x28 the read error,
// +0x29 set when every value has a type tag before it (never seen on; the hooks leave such a buffer to the game).
//
// Reading: the message's length says which steps cells its sender had, so it is read with those, whatever layout is on
// here. A message that fits no known cells and holds a driver kind the game does not have is dropped whole before the
// game reads it: the game would build a driver of kind 3 and, with the NETWORK/V log on, read its name past the end of a
// three entry table. The game does not ask for a dropped message again; the cars keep the setups they have here.
// Writing: a layout that is on before the setup screen opened (setup_layout_hooks.cpp) is not on in a launcher without
// these hooks, so until the screen opened the cars go out in the widths without it, as such a launcher expects them, unless
// the room said that every game in it has these hooks on (setup_layout_hooks room_reads_layout).

namespace {

namespace c = swofty_core::apply::content;
namespace layout_hooks = swofty_core::setup_layout_hooks;

const runtime::Sig S_WRITE_ALL{"F1CarSetupDataManager_Serialize",
                               "41 57 41 56 41 55 41 54 56 57 55 53 48 81 EC 88 00 00 00 4C 89 C6 48 89 CF 41 80 78 29 00 74 1B "
                               "C6 44 24 20 00 48 89 F1 BA 03 00 00 00",
                               0xc0ebf0,
                               runtime::Sig::addr,
                               0,
                               0,
                               0};
const runtime::Sig S_READ_ALL{"F1CarSetupDataManager_Deserialize",
                              "41 57 41 56 41 55 41 54 56 57 55 53 48 81 EC 98 00 00 00 4C 89 C6 48 89 CF 41 80 78 29 00 74 2E "
                              "C7 44 24 38 00 00 00 00",
                              0xc0f4a0,
                              runtime::Sig::addr,
                              0,
                              0,
                              0};
const runtime::Sig S_WRITE_CAR{"F1CarSetupBinding_Serialize",
                               "41 57 41 56 41 55 41 54 56 57 55 53 48 83 EC 38 48 89 D6 48 89 CF 0F B6 51 01 48 89 F1 45 31 C0 "
                               "41 B9 05 00 00 00",
                               0xc0f0b0,
                               runtime::Sig::addr,
                               0,
                               0,
                               0};
const runtime::Sig S_READ_CAR{"F1CarSetupBinding_Deserialize",
                              "41 57 41 56 41 55 41 54 56 57 55 53 48 83 EC 38 48 89 D6 48 89 CF C7 44 24 30 00 00 00 00 48 8D "
                              "54 24 30 48 89 F1 45 31 C0 41 B9 05 00 00 00",
                              0xc0fde0,
                              runtime::Sig::addr,
                              0,
                              0,
                              0};
const runtime::Sig S_WRITE_WIDTH{"site_F1CarSetupBinding_Serialize_Width",
                                 "48 89 F1 45 31 C0 E8 ?? ?? ?? ?? 41 BD 01 00 00 00 89 D9 49 D3 E5 48 8B 6F 08",
                                 0xc0f30f,
                                 runtime::Sig::addr,
                                 0,
                                 0,
                                 0};
const runtime::Sig S_READ_WIDTH{"site_F1CarSetupBinding_Deserialize_Width",
                                "48 89 F1 4C 89 F2 45 31 C0 E8 ?? ?? ?? ?? 84 C0 0F 84 ?? ?? ?? ?? 80 7E 29 00 74",
                                0xc100d9,
                                runtime::Sig::addr,
                                0,
                                0,
                                0};

safetyhook::InlineHook h_write_all, h_read_all, h_write_car, h_read_car;
safetyhook::MidHook h_write_width, h_read_width;
std::atomic<bool> g_on{false};
thread_local const c::SetupSteps *t_write, *t_read;

struct Use {
    const c::SetupSteps *&slot, *before;
    Use(const c::SetupSteps *&s, const c::SetupSteps *now) : slot(s), before(s) { slot = now; }
    ~Use() { slot = before; }
    Use(const Use &) = delete;
    Use &operator=(const Use &) = delete;
};

std::atomic<bool> g_said_other{false}, g_said_drop{false};

bool first(std::atomic<bool> &said) { return !said.exchange(true, std::memory_order_relaxed); }

bool tagged(uintptr_t buffer)
{
    uint8_t tags = 1;
    return !swofty::mem::read(buffer + 0x29, tags) || tags;
}

bool read_buffer(uintptr_t buffer, c::WireBits &out)
{
    uintptr_t data = 0;
    uint32_t bytes = 0;
    uint8_t error = 1;
    if (tagged(buffer) || !swofty::mem::read(buffer + 0x10, data) || !swofty::mem::read(buffer + 0x1c, bytes) ||
        !swofty::mem::read(buffer + 0x20, out.total) || !swofty::mem::read(buffer + 0x24, out.at) ||
        !swofty::mem::read(buffer + 0x28, error) || error || !data || !bytes || !swofty::mem::readable(data, bytes))
        return false;
    out.data = {reinterpret_cast<const uint8_t *>(data), bytes};
    return true;
}

template <class Choose, class Read> uint64_t read_as_sent(uintptr_t buffer, Choose &&choose, Read &&read)
{
    c::WireBits bits;
    std::vector<c::WireTable> tables;
    if (!g_on.load(std::memory_order_acquire) || !read_buffer(buffer, bits) || !layout_hooks::wire_read_tables(tables))
        return read();
    c::WireChoice choice = choose(bits, tables);
    if (choice.read == c::WireRead::drop) {
        if (first(g_said_drop))
            swofty::log("[setups] a car setup message fits no steps this game knows: dropped, its cars keep the setups they have "
                        "here (logged once)");
        return 0;
    }
    if (choice.read == c::WireRead::other && first(g_said_other))
        swofty::log("[setups] a car setup message came in the steps of %s, not this game's: read with those (logged once)",
                    tables[choice.table].name.c_str());
    Use use(t_read, &tables[choice.table].steps);
    return read();
}

uint64_t d_write_all(void *self, void *arg, void *buffer)
{
    c::SetupSteps steps{};
    if (!g_on.load(std::memory_order_acquire) || !layout_hooks::wire_write_steps(steps))
        return h_write_all.call<uint64_t>(self, arg, buffer);
    Use use(t_write, &steps);
    return h_write_all.call<uint64_t>(self, arg, buffer);
}

uint64_t d_write_car(void *binding, void *buffer)
{
    c::SetupSteps steps{};
    if (t_write || !g_on.load(std::memory_order_acquire) || !layout_hooks::wire_write_steps(steps))
        return h_write_car.call<uint64_t>(binding, buffer);
    Use use(t_write, &steps);
    return h_write_car.call<uint64_t>(binding, buffer);
}

uint64_t d_read_all(void *self, void *arg, void *buffer)
{
    return read_as_sent(uintptr_t(buffer), c::choose_bulk, [&] { return h_read_all.call<uint64_t>(self, arg, buffer); });
}

uint64_t d_read_car(void *binding, void *buffer)
{
    auto read = [&] { return h_read_car.call<uint64_t>(binding, buffer); };
    return t_read ? read() : read_as_sent(uintptr_t(buffer), c::choose_car, read);
}

void set_width(safetyhook::Context &ctx, const c::SetupSteps *steps)
{
    if (steps && ctx.rbx < uintptr_t(c::SETUP_SLIDER_COUNT))
        ctx.r9 = uint32_t((*steps)[size_t(ctx.rbx)]) + 1;
}

void m_write_width(safetyhook::Context &ctx) { set_width(ctx, t_write); }
void m_read_width(safetyhook::Context &ctx) { set_width(ctx, t_read); }

bool switched_off(const char *name)
{
    char v[8] = {};
    return GetEnvironmentVariableA(name, v, sizeof v) && v[0] == '0';
}

}

namespace swofty_core::setup_wire_hooks {

bool armed() { return g_on.load(std::memory_order_acquire); }

void arm()
{
    if (switched_off("SWOFTY_SETUP_WIRE")) {
        swofty::log("[setups] setup messages: off (SWOFTY_SETUP_WIRE=0), the game reads and writes them with its own steps");
        return;
    }
    uintptr_t write_all = runtime::find(S_WRITE_ALL, "setups", "setups"),
              read_all = runtime::find(S_READ_ALL, "setups", "setups");
    uintptr_t write_car = runtime::find(S_WRITE_CAR, "setups", "setups"),
              read_car = runtime::find(S_READ_CAR, "setups", "setups");
    uintptr_t write_width = runtime::find(S_WRITE_WIDTH, "setups", "setups");
    uintptr_t read_width = runtime::find(S_READ_WIDTH, "setups", "setups");
    if (!write_all || !read_all || !write_car || !read_car || !write_width || !read_width) {
        swofty::log(
            "[setups] setup messages: a site did not resolve on this build; the game reads and writes them with its own steps");
        return;
    }
    runtime::loader::Installed done = runtime::loader::install(h_write_width, write_width, S_WRITE_WIDTH.what, m_write_width);
    if (done)
        done = runtime::loader::install(h_read_width, read_width, S_READ_WIDTH.what, m_read_width);
    if (done)
        done = runtime::loader::install(h_write_all, write_all, S_WRITE_ALL.what, reinterpret_cast<void *>(&d_write_all));
    if (done)
        done = runtime::loader::install(h_read_all, read_all, S_READ_ALL.what, reinterpret_cast<void *>(&d_read_all));
    if (done)
        done = runtime::loader::install(h_write_car, write_car, S_WRITE_CAR.what, reinterpret_cast<void *>(&d_write_car));
    if (done)
        done = runtime::loader::install(h_read_car, read_car, S_READ_CAR.what, reinterpret_cast<void *>(&d_read_car));
    if (!done) {
        h_read_car = {};
        h_write_car = {};
        h_read_all = {};
        h_write_all = {};
        h_read_width = {};
        h_write_width = {};
        swofty::log("[setups] setup messages: a hook failed (%s); the game reads and writes them with its own steps",
                    done.error.c_str());
        return;
    }
    g_on.store(true, std::memory_order_release);
    swofty::log("[setups] setup messages armed: a message is read with the steps its sender had");
}

}
