#pragma once
// A fake game for the tests of the `ue` and `mixin` tables: a name pool and an object array with a package, a class with
// one property of each kind, its functions and an object of it; the game's heap; ProcessEvent; and the core started over
// it, with two addons' plugins.
#include <atomic>
#include <cstdlib>
#include <cstring>
#include <deque>
#include <map>
#include <set>
#include <string>
#include <vector>

#include <swofty_f1m/std.hpp>

#include "core.hpp"
#include "live.hpp"
#include "log.hpp"
#include "platform.hpp"
#include "plugins.hpp"
#include "sites.hpp"
#include "ue.hpp"

#include "check.hpp"

struct World final : f1m::Platform {
    static inline World *self;
    // Below this nothing reads, as a bad pointer would not.
    static constexpr uintptr_t FIRST = 0x100000;

    std::deque<std::vector<uint8_t>> blobs;
    std::map<std::string, uint32_t> names;
    std::map<std::string, uintptr_t> types;
    std::set<void *> heap;
    uint32_t cursor = 0;
    int32_t objects = 0;
    uintptr_t pool = 0, block = 0, arr = 0, chunk = 0;
    uintptr_t cls_class = 0, cls_function = 0, cls_package = 0, cls_base = 0, cls_race = 0, cls_enum = 0, cls_struct = 0;
    uintptr_t package = 0, level = 0, race = 0, set_lap = 0, tick = 0, odd = 0;

    // The functions the core attached to, by address: what stands for the game's own, and what it goes to now.
    std::map<uintptr_t, void *> own, detours;
    std::string attach_fails;
    std::vector<std::pair<uintptr_t, size_t>> sections;
    int ran = 0;
    bool faults = false;
    std::string note;

    bool read(uintptr_t at, void *out, size_t n) override
    {
        if (at < FIRST)
            return false;
        std::memcpy(out, reinterpret_cast<const void *>(at), n);
        return true;
    }
    bool write(uintptr_t at, const void *in, size_t n) override
    {
        if (at < FIRST)
            return false;
        std::memcpy(reinterpret_cast<void *>(at), in, n);
        return true;
    }
    bool call(uintptr_t fn, uintptr_t a, uintptr_t b, uintptr_t c, uintptr_t *ret) override
    {
        if (fn == row("ue.process_event")) {
            process(a, b, c);
            return !faults;
        }
        if (fn == row("ue.fmemory_malloc")) {
            void *p = std::calloc(1, a);
            heap.insert(p);
            *ret = reinterpret_cast<uintptr_t>(p);
            return true;
        }
        if (fn == row("ue.fmemory_free")) {
            void *p = reinterpret_cast<void *>(a);
            check::expect(heap.erase(p) == 1, "what goes back to the game's heap came from it");
            std::free(p);
            return true;
        }
        return false;
    }
    bool call4(uintptr_t, uintptr_t, uintptr_t, uintptr_t, uintptr_t, uintptr_t *) override { return false; }
    bool call_float(uintptr_t, uintptr_t, float, uintptr_t *) override { return false; }
    bool call_float3(uintptr_t, uintptr_t, uintptr_t, float, uintptr_t, uintptr_t *) override { return false; }
    bool call6(uintptr_t, const std::array<uintptr_t, 6> &, uintptr_t *) override { return false; }
    bool try_lock(uintptr_t) override { return true; }
    void unlock(uintptr_t) override {}
    uint32_t thread_id() override
    {
        static std::atomic<uint32_t> next{1};
        thread_local const uint32_t id = next++;
        return id;
    }
    std::string hook(f1m::Hook, uintptr_t, uintptr_t, bool) override { return {}; }
    std::string attach(uintptr_t at, void *detour, void **original, bool) override
    {
        if (!attach_fails.empty())
            return attach_fails;
        *original = own.at(at);
        detours[at] = detour;
        return {};
    }
    // A handler that faults throws here.
    bool run_guarded(const std::function<void()> &body) override
    {
        try {
            body();
            return true;
        } catch (int) {
            return false;
        }
    }
    std::vector<std::pair<uintptr_t, size_t>> code() override { return sections; }

    static uintptr_t row(const char *id)
    {
        for (size_t i = 0; i < f1m::site_row_count(); i++)
            if (!std::strcmp(SWOFTY_F1M_SITE_ROWS[i].id, id))
                return 0x10000 + i * 0x400;
        return 0;
    }

    // UObject::ProcessEvent as the game calls it.
    void process(uintptr_t obj, uintptr_t function, uintptr_t params)
    {
        auto it = detours.find(row("ue.process_event"));
        auto *fn = it == detours.end() ? &process_event : reinterpret_cast<void (*)(uintptr_t, uintptr_t, uintptr_t)>(it->second);
        fn(obj, function, params);
    }
    static void process_event(uintptr_t obj, uintptr_t function, uintptr_t params)
    {
        World &w = *self;
        w.ran++;
        if (function != w.set_lap)
            return;
        w.set<int32_t>(params + 28, w.get<int32_t>(obj + 0x100));
        w.set<int32_t>(obj + 0x100, w.get<int32_t>(params));
        w.set<int32_t>(params + 24, w.get<int32_t>(params) * 2);
        w.note = w.string(params + 8);
    }

    template <class T> void set(uintptr_t at, T v) { std::memcpy(reinterpret_cast<void *>(at), &v, sizeof v); }
    template <class T> T get(uintptr_t at) const
    {
        T v;
        std::memcpy(&v, reinterpret_cast<const void *>(at), sizeof v);
        return v;
    }
    std::string string(uintptr_t at) const
    {
        const auto data = get<uintptr_t>(at);
        std::string s;
        for (int32_t i = 0; i + 1 < get<int32_t>(at + 8); i++)
            s.push_back(static_cast<char>(get<char16_t>(data + static_cast<uintptr_t>(i) * 2)));
        return s;
    }
    uintptr_t alloc(size_t n)
    {
        blobs.emplace_back(n, 0);
        return reinterpret_cast<uintptr_t>(blobs.back().data());
    }
    uint32_t name(const std::string &text)
    {
        if (auto it = names.find(text); it != names.end())
            return it->second;
        const uint32_t off = cursor;
        set<uint16_t>(block + off, static_cast<uint16_t>(text.size() << 6));
        std::memcpy(reinterpret_cast<void *>(block + off + 2), text.data(), text.size());
        cursor += static_cast<uint32_t>((2 + text.size() + 1) & ~size_t(1));
        set<uint32_t>(pool + f1m::ue::POOL_CURSOR, cursor);
        return names[text] = off / 2;
    }
    uintptr_t item(uintptr_t obj) const
    {
        return chunk + static_cast<uintptr_t>(get<int32_t>(obj + f1m::ue::OBJ_INDEX)) * f1m::ue::ITEM_SIZE;
    }
    uintptr_t object(uintptr_t cls, const std::string &nm, uintptr_t outer = 0, uint32_t flags = 0)
    {
        using namespace f1m;
        const uintptr_t o = alloc(0x400);
        set<uintptr_t>(o + ue::OBJ_CLASS, cls);
        set<uint32_t>(o + ue::OBJ_NAME, name(nm));
        set<uintptr_t>(o + ue::OBJ_OUTER, outer);
        set<uint32_t>(o + ue::OBJ_FLAGS, flags);
        set<int32_t>(o + ue::OBJ_INDEX, objects);
        set<uintptr_t>(chunk + static_cast<uintptr_t>(objects) * ue::ITEM_SIZE, o);
        set<int32_t>(arr + ue::ARRAY_COUNT, ++objects);
        return o;
    }
    uintptr_t field(const std::string &type, const std::string &nm, uint32_t offset, uint32_t size, uint64_t flags = 0,
                    int32_t dim = 1)
    {
        using namespace f1m;
        if (!types.count(type)) {
            types[type] = alloc(0x20);
            set<uint32_t>(types[type], name(type));
        }
        const uintptr_t f = alloc(0xa0);
        set<uintptr_t>(f + ue::FIELD_CLASS, types[type]);
        set<uint32_t>(f + ue::FIELD_NAME, name(nm));
        set<uint32_t>(f + ue::PROP_ELEMENT_SIZE, size);
        set<uint32_t>(f + ue::PROP_OFFSET, offset);
        set<int32_t>(f + ue::PROP_ARRAY_DIM, dim);
        set<uint64_t>(f + ue::PROP_FLAGS, flags);
        return f;
    }
    uintptr_t prop(uintptr_t owner, const std::string &type, const std::string &nm, uint32_t offset, uint32_t size,
                   uint64_t flags = 0, int32_t dim = 1)
    {
        using namespace f1m;
        const uintptr_t f = field(type, nm, offset, size, flags, dim);
        uintptr_t link = owner + ue::STRUCT_CHILD_PROPS;
        while (get<uintptr_t>(link))
            link = get<uintptr_t>(link) + ue::FIELD_NEXT;
        set<uintptr_t>(link, f);
        return f;
    }
    void boolean(uint32_t offset, const std::string &nm, uint8_t byte_mask, uint8_t field_mask)
    {
        const uintptr_t f = prop(cls_race, "BoolProperty", nm, offset, 1);
        const uint8_t b[4] = {1, 0, byte_mask, field_mask};
        std::memcpy(reinterpret_cast<void *>(f + f1m::ue::PROP_BOOL), b, sizeof b);
    }
    uintptr_t function(const std::string &nm, uint8_t count, uint16_t size, uint16_t result)
    {
        using namespace f1m;
        const uintptr_t f = object(cls_function, nm, cls_race);
        set<uint8_t>(f + ue::FUNC_NUM_PARMS, count);
        set<uint16_t>(f + ue::FUNC_PARMS_SIZE, size);
        set<uint16_t>(f + ue::FUNC_RETURN_OFFSET, result);
        set<uint32_t>(f + ue::STRUCT_PROPS_SIZE, size);
        return f;
    }

    World()
    {
        using namespace f1m;
        self = this;
        pool = alloc(0x100);
        block = alloc(0x8000);
        arr = alloc(0x40);
        chunk = alloc(ue::ITEM_SIZE * 256);
        const uintptr_t chunks = alloc(8);
        set<uintptr_t>(pool + ue::POOL_BLOCKS, block);
        set<uintptr_t>(chunks, chunk);
        set<uintptr_t>(arr + ue::ARRAY_OBJECTS, chunks);
        name("None");
        cls_class = object(0, "Class");
        set<uintptr_t>(cls_class + ue::OBJ_CLASS, cls_class);
        cls_function = object(cls_class, "Function");
        cls_package = object(cls_class, "Package");
        cls_enum = object(cls_class, "Enum");
        cls_struct = object(cls_class, "ScriptStruct");
        package = object(cls_package, "/Script/Race");
        cls_base = object(cls_class, "Object", package);
        cls_race = object(cls_class, "RaceThing", package);
        set<uintptr_t>(cls_race + ue::STRUCT_SUPER, cls_base);
        const uintptr_t vector = object(cls_struct, "Vector2", package);
        prop(vector, "DoubleProperty", "X", 0, 8);
        prop(vector, "DoubleProperty", "Y", 8, 8);
        const uintptr_t mode = object(cls_enum, "ERaceMode", package);
        const uintptr_t values = alloc(32);
        set<uint32_t>(values, name("ERaceMode::Slow"));
        set<int64_t>(values + 8, 1);
        set<uint32_t>(values + 16, name("ERaceMode::Fast"));
        set<int64_t>(values + 24, 4);
        set<uintptr_t>(mode + ue::ENUM_NAMES, values);
        set<int32_t>(mode + ue::ENUM_NAMES + 8, 2);
        set<int32_t>(mode + ue::ENUM_NAMES + 12, 2);

        prop(cls_race, "IntProperty", "Lap", 0x100, 4);
        prop(cls_race, "FloatProperty", "Speed", 0x104, 4);
        prop(cls_race, "UInt16Property", "Fuel", 0x108, 2);
        boolean(0x110, "Whole", 1, 0xff);
        boolean(0x111, "BitA", 2, 2);
        boolean(0x111, "BitB", 4, 4);
        set<uintptr_t>(prop(cls_race, "EnumProperty", "Mode", 0x112, 1) + ue::PROP_ENUM, mode);
        prop(cls_race, "ByteProperty", "Plain", 0x113, 1);
        prop(cls_race, "NameProperty", "Tag", 0x118, 8);
        prop(cls_race, "StrProperty", "Title", 0x120, 16);
        set<uintptr_t>(prop(cls_race, "ObjectProperty", "Next", 0x130, 8) + ue::PROP_INNER, cls_race);
        set<uintptr_t>(prop(cls_race, "StructProperty", "Where", 0x138, 16) + ue::PROP_INNER, vector);
        prop(cls_race, "IntProperty", "Grid", 0x148, 4, 0, 3);
        const uintptr_t laps = prop(cls_race, "ArrayProperty", "Laps", 0x158, 16);
        set<uintptr_t>(laps + ue::PROP_INNER, field("IntProperty", "Laps", 0, 4));
        prop(cls_race, "TextProperty", "Label", 0x168, 0x18);
        boolean(0x190, "Broken", 3, 3);

        object(cls_race, "Default__RaceThing", package, ue::RF_CLASS_DEFAULT);
        level = object(cls_base, "Level", object(cls_package, "/Game/Maps"));
        race = object(cls_race, "Race", level);
        set<int32_t>(race + 0x100, 7);
        set<float>(race + 0x104, 1.5f);
        set<uint16_t>(race + 0x108, 65000);
        set<uint8_t>(race + 0x111, 4 | 0x80);
        set<uint8_t>(race + 0x112, 4);
        set<uint32_t>(race + 0x118, name("Monza"));
        set<uint32_t>(race + 0x11c, 3);
        set<uintptr_t>(race + 0x130, race);
        set<double>(race + 0x138, 2.5);
        set<int32_t>(race + 0x14c, 22);
        const uintptr_t list = alloc(16);
        set<int32_t>(list, 90);
        set<int32_t>(list + 4, 91);
        set<uintptr_t>(race + 0x158, list);
        set<int32_t>(race + 0x160, 2);
        set<int32_t>(race + 0x164, 4);

        set_lap = function("SetLap", 4, 32, 28);
        prop(set_lap, "IntProperty", "NewLap", 0, 4, 0x80);
        prop(set_lap, "StrProperty", "Note", 8, 16, 0x80);
        prop(set_lap, "IntProperty", "Doubled", 24, 4, 0x180);
        prop(set_lap, "IntProperty", "ReturnValue", 28, 4, 0x580);
        tick = function("Tick", 0, 0, 0xffff);
        odd = function("Odd", 1, 64, 0xffff);
        prop(odd, "IntProperty", "A", 0, 4, 0x80);

        own[row("ue.process_event")] = reinterpret_cast<void *>(&process_event);
    }
};

// The core on a build it knows, with every row found and the api on, and the plugins of a.one and b.two listed. Every call
// of the test's comes from the plugin `as` was told last.
struct Started {
    check::TempDir dir{"tables"};
    // Whether the launcher starts the game for a multiplayer room.
    bool room = false;
    std::map<std::string, f1m::RowResult> rows;

    explicit Started(World &w)
    {
        for (size_t i = 0; i < f1m::site_row_count(); i++) {
            f1m::RowResult r;
            r.id = SWOFTY_F1M_SITE_ROWS[i].id;
            r.match = r.site = r.address = World::row(r.id.c_str());
            rows[r.id] = r;
        }
        rows["ue.guobjectarray"].address = w.arr;
        rows["ue.name_pool"].address = w.pool;
        platform = &w;
    }
    void start()
    {
        const std::string sha = "1198feb7b1f39653fe51f04c9b0acb4d125a67d0e8ba6bda1fa353b3368ab356";
        f1m::Env env;
        env.exe = dir.path / "F1Manager24" / "Binaries" / "Win64" / "F1Manager24.exe";
        env.native_dir = env.exe.parent_path() / "swofty" / "native";
        env.paks_dir = dir.path / "Paks";
        env.saved_dir = dir.path / "Saved";
        env.exe_sha256 = sha;
        env.now = 1'800'000'000;
        env.port_answers = [](uint16_t) { return false; };
        env.bridge = false;
        env.platform = platform;
        env.scan = [this](const std::set<std::string> *only) {
            std::vector<f1m::RowResult> out;
            for (const auto &[id, r] : rows)
                if (!only || only->count(id))
                    out.push_back(r);
            return out;
        };
        std::filesystem::create_directories(env.paks_dir);
        check::write(env.native_dir / "arm.json",
                     "{\"schema\": 1, \"exe_sha256\": \"" + sha + "\", \"capabilities\": [\"api\"], \"addons\": {}}");
        if (room)
            check::write(
                env.native_dir / "session.json",
                "{\"schema\": 1, \"nonce\": \"0123456789abcdef0123456789abcdef\", \"issued\": 1799999995, \"expires\": "
                "1800003600, \"capabilities\": [\"career.live\", \"career.humans\", \"race.control\", \"race.puppet\"]}");
        const std::string data = (dir.path / "data").string();
        check::write(env.native_dir / "plugins.json",
                     "{\"schema\": 1, \"plugins\": [{\"file\": \"000-a.one-0.dll\", \"addon\": \"a.one\", \"name\": \"One\", "
                     "\"version\": \"1.0.0\", \"dir\": \"d\", \"data\": \"" +
                         data +
                         "\", \"options\": {\"on\": true, \"n\": 3, \"t\": \"x\"}}, {\"file\": \"001-b.two-0.dll\", \"addon\": "
                         "\"b.two\", \"name\": \"Two\", \"version\": \"1.0.0\", \"dir\": \"d\", \"data\": \"" +
                         data + "\", \"options\": {}}]}");
        f1m::core().start(env);
    }
    static const f1m::Plugin *as(const char *file)
    {
        for (const char *f : {"000-a.one-0.dll", "001-b.two-0.dll"})
            f1m::plugins().unloaded(f1m::plugins().named(f));
        const f1m::Plugin *p = f1m::plugins().named(file);
        if (p)
            f1m::plugins().loaded(p, 1, UINTPTR_MAX);
        return p;
    }
    ~Started()
    {
        f1m::core().stop();
        f1m::log().close();
    }

private:
    World *platform = nullptr;
};
