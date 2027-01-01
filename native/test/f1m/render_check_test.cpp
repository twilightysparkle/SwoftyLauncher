// The render data check (render_check.hpp) over a made up object array: what it compares, what it passes over, that it
// logs one difference and stops, and that a pass is spread over ticks.
#include <array>
#include <cstdint>
#include <cstring>
#include <deque>
#include <string>
#include <vector>

#include "render_check.hpp"

#include "check.hpp"

namespace {

using check::expect;

struct Memory final : f1m::Platform {
    static constexpr uintptr_t FIRST = 0x100000;
    std::deque<std::vector<uint8_t>> blobs;
    // Reads that reach here fail, as freed memory may.
    uintptr_t gone = 0;
    // The slot that holds `then` from the read after its first.
    uintptr_t once = 0, then = 0;

    bool read(uintptr_t at, void *out, size_t n) override
    {
        if (at < FIRST || (gone && at == gone))
            return false;
        std::memcpy(out, reinterpret_cast<const void *>(at), n);
        if (once && at == once) {
            once = 0;
            set(at, then);
        }
        return true;
    }
    bool write(uintptr_t, const void *, size_t) override
    {
        expect(false, "the check writes nothing");
        return false;
    }
    bool call(uintptr_t, uintptr_t, uintptr_t, uintptr_t, uintptr_t *) override { return false; }
    bool call4(uintptr_t, uintptr_t, uintptr_t, uintptr_t, uintptr_t, uintptr_t *) override { return false; }
    bool call_float(uintptr_t, uintptr_t, float, uintptr_t *) override { return false; }
    bool call_float3(uintptr_t, uintptr_t, uintptr_t, float, uintptr_t, uintptr_t *) override { return false; }
    bool call6(uintptr_t, const std::array<uintptr_t, 6> &, uintptr_t *) override { return false; }
    bool try_lock(uintptr_t) override { return true; }
    void unlock(uintptr_t) override {}
    uint32_t thread_id() override { return 1; }
    std::string hook(f1m::Hook, uintptr_t, uintptr_t, bool) override { return {}; }

    uintptr_t alloc(size_t n)
    {
        blobs.emplace_back(n, 0);
        return reinterpret_cast<uintptr_t>(blobs.back().data());
    }
    template <class T> void set(uintptr_t at, T value) { std::memcpy(reinterpret_cast<void *>(at), &value, sizeof value); }
};

struct Game {
    static constexpr int32_t SLOTS = 4096;

    Memory m;
    uintptr_t pool = 0, block = 0, objects = 0, chunk = 0, table = 0, controller_code = 0;
    uintptr_t cls_object = 0, cls_ism = 0, cls_hism = 0, cls_mesh = 0, level = 0;
    uint32_t cursor = 0;
    int32_t count = 0;

    Game()
    {
        pool = m.alloc(0x100);
        block = m.alloc(f1m::ue::BLOCK_BYTES);
        m.set(pool + f1m::ue::POOL_BLOCKS, block);
        objects = m.alloc(0x40);
        chunk = m.alloc(size_t(SLOTS) * f1m::ue::ITEM_SIZE);
        const uintptr_t chunks = m.alloc(8);
        m.set(chunks, chunk);
        m.set(objects + f1m::ue::ARRAY_OBJECTS, chunks);
        cls_object = make_class("Object", 0);
        cls_mesh = make_class("StaticMeshComponent", cls_object);
        cls_ism = make_class("InstancedStaticMeshComponent", cls_mesh);
        cls_hism = make_class("HierarchicalInstancedStaticMeshComponent", cls_ism);
        level = make(cls_object, "Level");
        controller_code = m.alloc(0x20);
        std::memcpy(reinterpret_cast<void *>(controller_code), f1m::render_check::DESTROY_OBJECT.data(),
                    f1m::render_check::DESTROY_OBJECT.size());
        table = m.alloc(0x10);
        m.set(table, controller_code);
    }

    uint32_t intern(const std::string &s)
    {
        const uint32_t at = cursor;
        const uint16_t header = uint16_t(s.size() << 6);
        m.set(block + at, header);
        std::memcpy(reinterpret_cast<void *>(block + at + 2), s.data(), s.size());
        cursor = (at + 2 + uint32_t(s.size()) + 1) & ~1u;
        m.set(pool + f1m::ue::POOL_CURRENT_BLOCK, uint32_t(0));
        m.set(pool + f1m::ue::POOL_CURSOR, cursor);
        return at / f1m::ue::ENTRY_STRIDE;
    }

    uintptr_t make(uintptr_t cls, const std::string &name, size_t size = 0x700)
    {
        const uintptr_t obj = m.alloc(size);
        m.set(obj + f1m::ue::OBJ_INDEX, count);
        m.set(obj + f1m::ue::OBJ_CLASS, cls);
        m.set(obj + f1m::ue::OBJ_NAME, intern(name));
        m.set(obj + f1m::ue::OBJ_OUTER, level);
        m.set(chunk + uintptr_t(count) * f1m::ue::ITEM_SIZE, obj);
        m.set(objects + f1m::ue::ARRAY_COUNT, ++count);
        return obj;
    }

    uintptr_t make_class(const std::string &name, uintptr_t super)
    {
        const uintptr_t cls = make(0, name, 0x100);
        m.set(cls + f1m::ue::STRUCT_SUPER, super);
        return cls;
    }

    uintptr_t controller()
    {
        const uintptr_t ctl = m.alloc(0x60) + 0x20;
        m.set(ctl, table);
        return ctl;
    }

    uintptr_t component(uintptr_t cls, const std::string &name, uintptr_t ctl)
    {
        const uintptr_t obj = make(cls, name);
        m.set(obj + f1m::render_check::CONTROLLER, ctl);
        return obj;
    }

    f1m::Reflection reflection() { return f1m::Reflection(m, objects, pool); }
};

struct Run {
    Game g;
    int64_t now = 1'000'000, step = 0;
    std::vector<std::string> lines;
    f1m::RenderCheck checker{[this] { return now += step; }};
    f1m::RenderCheck::Log log = [this](const std::string &line) { lines.push_back(line); };

    bool start() { return checker.start(g.m, g.table, log); }
    void tick(std::optional<int64_t> stage) { checker.tick(g.m, g.reflection(), stage, log); }
    int mismatches() const
    {
        int n = 0;
        for (const auto &line : lines)
            n += line.find("MISMATCH") != std::string::npos;
        return n;
    }
};

void wrong_table_stays_off()
{
    Run r;
    r.g.m.set(r.g.controller_code, uint8_t(0xcc));
    expect(!r.start() && !r.checker.on() && r.lines.size() == 1, "a table whose first entry is other code: one line, off");
    Run none;
    expect(!none.checker.start(none.g.m, 0, none.log) && none.lines.size() == 1, "no table on this build: one line, off");
}

void right_and_absent_pointers_are_quiet()
{
    Run r;
    r.g.component(r.g.cls_ism, "Fine", r.g.controller());
    r.g.component(r.g.cls_hism, "Unbuilt", 0);
    const uintptr_t bad = r.g.controller();
    r.g.m.set(bad, r.g.table + 0x57);
    r.g.component(r.g.cls_mesh, "NotInstanced", bad);
    for (auto [name, flag] : {std::pair{"Default", f1m::ue::RF_CLASS_DEFAULT}, std::pair{"Loading", f1m::ue::RF_NEED_LOAD},
                              std::pair{"Dying", f1m::ue::RF_BEGIN_DESTROYED}, std::pair{"Half", f1m::ue::RF_WAS_LOADED}})
        r.g.m.set(r.g.component(r.g.cls_hism, name, bad) + f1m::ue::OBJ_FLAGS, flag);
    const uintptr_t unreadable = r.g.controller();
    r.g.m.set(unreadable, r.g.table + 1);
    r.g.component(r.g.cls_hism, "Unreadable", unreadable);
    r.g.m.gone = unreadable;
    expect(r.start(), "the table is taken");
    r.tick(9);
    expect(r.mismatches() == 0 && r.checker.on(),
           "right, null, other class, not built, dying and unreadable components log nothing");
}

void first_difference_is_logged_once()
{
    Run r;
    const uintptr_t ctl = r.g.controller(), other = r.g.controller();
    r.g.m.set(ctl, r.g.table + 0x57);
    r.g.m.set(other, r.g.table + 1);
    r.g.component(r.g.cls_hism, "Trees", ctl);
    r.g.component(r.g.cls_ism, "Crowd", other);
    r.start();
    r.tick(std::nullopt);
    expect(r.mismatches() == 0, "nothing is looked at outside a race weekend");
    r.tick(11);
    r.tick(11);
    expect(r.mismatches() == 1 && !r.checker.on(), "one difference is logged and the check ends");
    const std::string &line = r.lines.back();
    char expected[64];
    std::snprintf(expected, sizeof expected, "table expected 0x%llx found 0x%llx", (unsigned long long)r.g.table,
                  (unsigned long long)(r.g.table + 0x57));
    expect(line.find("weekend stage 11") != std::string::npos && line.find("Trees in Level") != std::string::npos &&
               line.find(expected) != std::string::npos && line.find("bytes that differ") != std::string::npos &&
               line.find("bytes from") == std::string::npos,
           "the line has the stage, the component, both values, what differs and no other memory");
}

void a_stage_change_looks_at_once()
{
    Run r;
    const uintptr_t ctl = r.g.controller();
    r.g.component(r.g.cls_hism, "Grass", ctl);
    r.start();
    r.tick(9);
    r.g.m.set(ctl, r.g.table + 0x57);
    r.tick(9);
    expect(r.mismatches() == 0, "the next pass waits its gap");
    r.tick(10);
    expect(r.mismatches() == 1, "a stage change looks again without waiting");
}

void a_pass_is_spread_over_ticks()
{
    Run r;
    while (r.g.count < 1000)
        r.g.make(r.g.cls_object, "Filler");
    const uintptr_t ctl = r.g.controller();
    r.g.m.set(ctl, r.g.table + 0x57);
    r.g.component(r.g.cls_hism, "Last", ctl);
    r.start();
    // Every look at the clock finds another 100 us gone.
    r.step = 100;
    int ticks = 0;
    while (r.checker.on() && ticks < 100) {
        r.tick(9);
        ticks++;
    }
    expect(r.mismatches() == 1 && ticks > 4, "the clock bounds a tick and the pass goes on in the next");
}

void a_difference_must_be_there_twice()
{
    Run r;
    const uintptr_t ctl = r.g.controller();
    r.g.m.set(ctl, r.g.table + 0x57);
    r.g.component(r.g.cls_hism, "Passing", ctl);
    r.start();
    r.g.m.once = ctl;
    r.g.m.then = r.g.table;
    r.tick(9);
    expect(r.mismatches() == 0 && r.checker.on(), "a difference the second look does not see is not logged");
}

void an_unreachable_component_is_passed_over()
{
    Run r;
    const uintptr_t ctl = r.g.controller();
    r.g.m.set(ctl, r.g.table + 0x57);
    r.g.component(r.g.cls_hism, "Purged", ctl);
    r.g.m.set(r.g.chunk + uintptr_t(r.g.count - 1) * f1m::ue::ITEM_SIZE + f1m::ue::ITEM_FLAGS, f1m::ue::ITEM_UNREACHABLE);
    r.start();
    r.tick(9);
    expect(r.mismatches() == 0 && r.checker.on(), "an unreachable component is not looked into");
}

} // namespace

int main()
{
    wrong_table_stays_off();
    right_and_absent_pointers_are_quiet();
    first_difference_is_logged_once();
    a_stage_change_looks_at_once();
    a_pass_is_spread_over_ticks();
    a_difference_must_be_there_twice();
    an_unreachable_component_is_passed_over();
    std::printf("f1m render check test: %d passed, %d failed\n", check::passes, check::fails);
    return check::fails ? 1 : 0;
}
