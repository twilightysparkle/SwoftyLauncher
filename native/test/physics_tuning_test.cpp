// Host-native unit test for the core's physics tuning (native/src/core/hooks/physics_tuning_logic.hpp) and the SDK's
// physics header. Built and run by native/test/run_tests.sh physics_tuning.

#include "core/hooks/physics_tuning_logic.hpp"

#include <swofty/systems/physics.hpp>

#include <algorithm>
#include <cmath>
#include <cstddef>
#include <cstdint>
#include <cstdio>
#include <cstring>
#include <mutex>
#include <shared_mutex>
#include <string>
#include <thread>
#include <utility>
#include <vector>

namespace pt = swofty_core::hooks::physics_tuning;
namespace ph = swofty::physics;

static int failed = 0;

static void expect(bool ok, const char *what)
{
    std::printf("%s: %s\n", ok ? "ok  " : "FAIL", what);
    if (!ok)
        failed++;
}

static bool near(float a, float b) { return std::fabs(a - b) < 1e-5f; }

static_assert(offsetof(SwoftyPhysicsOps, available) == 8 && offsetof(SwoftyPhysicsOps, material_get) == 16 &&
              offsetof(SwoftyPhysicsOps, material_reset) == 32 && offsetof(SwoftyPhysicsOps, breakable_set) == 48 &&
              offsetof(SwoftyPhysicsOps, collision_vfx_set) == 64 && offsetof(SwoftyPhysicsOps, state) == 72 &&
              offsetof(SwoftyPhysicsOps, pair_set) == 80 && offsetof(SwoftyPhysicsOps, pair_reset) == 88 &&
              offsetof(SwoftyPhysicsOps, pair_reset_all) == 96 && offsetof(SwoftyPhysicsOps, template_get) == 104 &&
              offsetof(SwoftyPhysicsOps, template_set) == 112 && offsetof(SwoftyPhysicsOps, template_reset) == 120 &&
              offsetof(SwoftyPhysicsOps, template_reset_all) == 128 && sizeof(SwoftyPhysicsOps) == 136);
static_assert(offsetof(SwoftyMaterialPair, values) == 8 && sizeof(SwoftyMaterialPair) == 48);
static_assert(pt::PAIR_SOFTNESS == 0x3e0 && pt::PAIR_FIELDS == 0x3ff);
static_assert(pt::field_offset(SWOFTY_MATERIAL_RESTITUTION) == 0x4 && pt::field_offset(SWOFTY_MATERIAL_SOFT_K_MIN) == 0x18 &&
              pt::field_offset(SWOFTY_MATERIAL_SOFT_S_MIN) == 0x1c &&
              pt::field_offset(SWOFTY_MATERIAL_SPEED_FOR_MAX_SOFTNESS) == 0x28);

static auto reader()
{
    return [](uintptr_t at, void *out, size_t n) {
        std::memcpy(out, reinterpret_cast<const void *>(at), n);
        return true;
    };
}

static pt::Material stock(uint32_t code, float friction)
{
    pt::Material m;
    m.code = code;
    m.f[SWOFTY_MATERIAL_FRICTION] = friction;
    m.f[SWOFTY_MATERIAL_CFM] = 0.01f;
    m.f[SWOFTY_MATERIAL_CORRECTION_VELOCITY] = 1;
    return m;
}

static void test_writes()
{
    pt::Material now = stock(ph::material("BARR"), 0.4f), next;
    expect(pt::check_write(now, SWOFTY_MATERIAL_RESTITUTION, 0.3f, next) == SWOFTY_ASSET_OK &&
               near(next.f[SWOFTY_MATERIAL_RESTITUTION], 0.3f) && near(next.f[SWOFTY_MATERIAL_FRICTION], 0.4f),
           "a write in range changes only its field");
    expect(pt::check_write(now, SWOFTY_MATERIAL_RESTITUTION, 1.5f, next) == SWOFTY_ASSET_INVALID,
           "restitution above 1 is refused");
    expect(pt::check_write(now, SWOFTY_MATERIAL_FRICTION, NAN, next) == SWOFTY_ASSET_INVALID, "a NaN is refused");
    expect(pt::check_write(now, SWOFTY_MATERIAL_FIELD_COUNT, 1, next) == SWOFTY_ASSET_INVALID, "an unknown field is refused");
    expect(pt::check_write(now, SWOFTY_MATERIAL_SOFT_K_MAX, 5e4f, next) == SWOFTY_ASSET_INVALID,
           "softness on a record with no minimum K or S is refused");
    expect(pt::check_write(now, SWOFTY_MATERIAL_SOFT_K_MIN, 1e4f, next) == SWOFTY_ASSET_OK && pt::soft(next),
           "a minimum K opens softness");
    pt::Material gated = next;
    expect(pt::check_write(gated, SWOFTY_MATERIAL_SOFT_K_MAX, 5e4f, next) == SWOFTY_ASSET_OK,
           "a maximum K on a gated record is taken");
    gated = next;
    expect(pt::check_write(gated, SWOFTY_MATERIAL_SOFT_K_MIN, 0, next) == SWOFTY_ASSET_INVALID,
           "taking the minimum away while softness is left is refused");
    expect(pt::check_write(gated, SWOFTY_MATERIAL_SOFT_K_MAX, 0, next) == SWOFTY_ASSET_OK, "softness can be taken away first");
    expect(pt::check_write(now, SWOFTY_MATERIAL_DAMAGE_SCALE, 0.2f, next) == SWOFTY_ASSET_OK &&
               pt::check_write(now, SWOFTY_MATERIAL_DAMAGE_SCALE, 500, next) == SWOFTY_ASSET_INVALID,
           "the damage scale is range checked");
}

static void test_library()
{
    struct alignas(4) Record {
        uint32_t code;
        float f[10];
        uint8_t pad[0x10];
    } recs[3] = {};
    recs[0].code = ph::material("ASPH");
    recs[1].code = ph::material("BARR");
    recs[1].f[SWOFTY_MATERIAL_FRICTION] = 0.4f;
    recs[2].code = ph::material("TYRW");
    pt::Library lib{reinterpret_cast<uintptr_t>(recs), 3, sizeof(Record)};
    uintptr_t barr = pt::find(lib, ph::material("BARR"), reader());
    expect(barr == reinterpret_cast<uintptr_t>(&recs[1]), "a record is found by code at the library's stride");
    expect(*reinterpret_cast<float *>(barr + pt::field_offset(SWOFTY_MATERIAL_FRICTION)) == 0.4f, "a field reads at its offset");
    expect(!pt::find(lib, ph::material("NONE"), reader()), "an unknown code is not found");
    expect(!pt::find(pt::Library{}, ph::material("BARR"), reader()), "no library finds nothing");

    pt::Stock s;
    expect(s.keep(stock(1, 0.4f)) && s.keep(stock(1, 0.9f)) && near(s.get(1)->f[SWOFTY_MATERIAL_FRICTION], 0.4f),
           "the stock copy is the first one kept");
    bool all = true;
    for (uint32_t i = 2; i <= pt::MAX_MATERIALS; i++)
        all = all && s.keep(stock(i, 0));
    expect(all && !s.keep(stock(9999, 0)) && !s.get(9999), "the stock copies stop at the cap");
}

// The library as the racing vehicles module holds it: +0x120 library, +0x128 MECHANICS index; library +0x10 extension
// entries, +0x28 world; [[world +8] +0x28] the record array.
struct FakeLibrary {
    alignas(16) uint8_t module[0x140] = {}, lib[0x40] = {}, world[0x20] = {}, inner[0x40] = {}, arr[0x28] = {};
    alignas(16) uint8_t entries[2 * 0x18] = {}, recs[3 * 0x180] = {};
    alignas(16) uint8_t ctx[2][0x40] = {};
    uintptr_t contexts[2] = {};

    template <class T> static void put(uint8_t *at, T v) { std::memcpy(at, &v, sizeof v); }
    static uintptr_t a(const void *p) { return reinterpret_cast<uintptr_t>(p); }

    FakeLibrary()
    {
        put(module + pt::MODULE_LIBRARY, a(lib));
        put(module + pt::MODULE_MECHANICS, int32_t(0));
        put(lib + pt::LIB_EXT_BYTES, uintptr_t(0x130));
        put(lib + pt::LIB_EXTENSIONS, a(entries));
        put(lib + pt::LIB_WORLD, a(world));
        put(world + pt::WORLD_STORE, a(inner));
        put(inner + pt::STORE_ARRAY, a(arr));
        put(arr + pt::ARRAY_BASE, a(recs));
        put(arr + pt::ARRAY_COUNT, uint32_t(3));
        put(arr + pt::ARRAY_STRIDE, uintptr_t(0x180));
        put(entries, uintptr_t(0x50));
        put(entries + 0x18, uintptr_t(0xd0));
        const uint32_t codes[3] = {ph::material("DRUB"), ph::material("SCON"), ph::material("TYRW")};
        for (int i = 0; i < 3; i++) {
            put(recs + i * 0x180, codes[i]);
            put(recs + i * 0x180 + pt::field_offset(SWOFTY_MATERIAL_FRICTION), 0.4f);
            put(recs + i * 0x180 + 0x50 + pt::MECHANICS_DAMAGE, 1.0f);
        }
        contexts[0] = a(ctx[0]), contexts[1] = a(ctx[1]);
        put(inner + pt::INNER_COUNT, uint32_t(2));
        put(inner + pt::INNER_CONTEXTS, a(contexts));
        for (auto &c : ctx) {
            put(c + pt::CONTEXT_PAIR_A, a(recs));
            put(c + pt::CONTEXT_PAIR_B, a(recs + 0x180));
        }
    }
};

static void test_library_chain()
{
    static FakeLibrary f;
    pt::Library lib;
    expect(pt::library_of(f.a(f.module), reader(), lib) && lib.records == f.a(f.recs) && lib.count == 3 && lib.stride == 0x180,
           "library: the record array from the module");
    expect(lib.damage == 0x50 + 0x5c, "library: the damage scale sits in the MECHANICS block the extension entry names");
    uintptr_t scon = pt::find(lib, ph::material("SCON"), reader());
    pt::Material m;
    expect(scon == f.a(f.recs + 0x180) && pt::read_material(lib, scon, reader(), m) &&
               near(m.f[SWOFTY_MATERIAL_FRICTION], 0.4f) && near(m.f[SWOFTY_MATERIAL_DAMAGE_SCALE], 1.0f),
           "library: a record's core fields and damage scale read");
    expect(pt::material_field_at(lib, scon, SWOFTY_MATERIAL_DAMAGE_SCALE) == scon + 0xac &&
               pt::material_field_at(lib, scon, SWOFTY_MATERIAL_SPEED_FOR_MAX_SOFTNESS) == scon + 0x28,
           "library: field addresses (damage at +0xac on the stock layout)");
    FakeLibrary::put(f.module + pt::MODULE_MECHANICS, int32_t(1));
    expect(pt::library_of(f.a(f.module), reader(), lib) && lib.damage == 0xd0 + 0x5c, "library: the index picks the entry");
    FakeLibrary::put(f.entries + 0x18, uintptr_t(0x170));
    expect(pt::library_of(f.a(f.module), reader(), lib) && !lib.damage &&
               !pt::material_field_at(lib, scon, SWOFTY_MATERIAL_DAMAGE_SCALE),
           "library: a block that would run past the record gives no damage scale");
    FakeLibrary::put(f.module + pt::MODULE_MECHANICS, int32_t(-1));
    expect(pt::library_of(f.a(f.module), reader(), lib) && lib.count == 3 && !lib.damage,
           "library: a refused MECHANICS registration (-1) leaves the records and no damage scale");
    FakeLibrary::put(f.module + pt::MODULE_MECHANICS, int32_t(0));
    FakeLibrary::put(f.arr + pt::ARRAY_BASE, uintptr_t(0));
    expect(!pt::library_of(f.a(f.module), reader(), lib), "library: nothing before the records exist");
    FakeLibrary::put(f.arr + pt::ARRAY_BASE, f.a(f.recs));
    FakeLibrary::put(f.lib + pt::LIB_EXT_BYTES, uintptr_t(0x1b0));
    expect(!pt::library_of(f.a(f.module), reader(), lib),
           "library: a stride that is not align16(extension bytes + 0x50) is refused");
    FakeLibrary::put(f.lib + pt::LIB_EXT_BYTES, uintptr_t(0x128));
    expect(pt::library_of(f.a(f.module), reader(), lib) && lib.stride == 0x180, "library: the stride rounds up to 16");
    FakeLibrary::put(f.lib + pt::LIB_EXT_BYTES, uintptr_t(0x130));
    FakeLibrary::put(f.arr + pt::ARRAY_COUNT, uint32_t(5000));
    expect(!pt::library_of(f.a(f.module), reader(), lib), "library: a count past the cap is refused");
    FakeLibrary::put(f.arr + pt::ARRAY_COUNT, uint32_t(3));

    expect(pt::inner_world(f.a(f.module), reader()) == f.a(f.inner), "pairs: the inner world from the module");
    auto zero = [](uintptr_t at) {
        *reinterpret_cast<uintptr_t *>(at) = 0;
        return true;
    };
    uintptr_t a0 = 0, b1 = 0, keep = 0;
    FakeLibrary::put(f.ctx[0] + 0x30, uintptr_t(0x4458494d));
    expect(pt::forget_pairs(f.a(f.inner), reader(), zero) == 2, "pairs: every worker context is cleared");
    std::memcpy(&a0, f.ctx[0] + pt::CONTEXT_PAIR_A, 8), std::memcpy(&b1, f.ctx[1] + pt::CONTEXT_PAIR_B, 8);
    std::memcpy(&keep, f.ctx[0] + 0x30, 8);
    expect(!a0 && !b1 && keep == 0x4458494d, "pairs: both cached pointers go, the combined record stays");
    FakeLibrary::put(f.inner + pt::INNER_COUNT, uint32_t(500));
    expect(!pt::forget_pairs(f.a(f.inner), reader(), zero) && !pt::forget_pairs(0, reader(), zero),
           "pairs: a count past the cap or no world clears nothing");
}

static void test_pair()
{
    float a[12] = {}, b[12] = {}, pair[12];
    a[SWOFTY_MATERIAL_SOFT_K_MAX] = 4;
    b[SWOFTY_MATERIAL_SOFT_K_MAX] = 9;
    for (float &p : pair)
        p = 7;
    expect(pt::fix_pair_softness(a, b, pair) && near(pair[SWOFTY_MATERIAL_SOFT_K_MAX], 6) &&
               pair[SWOFTY_MATERIAL_SOFT_K_MIN] == 0 && pair[SWOFTY_MATERIAL_SPEED_FOR_MAX_SOFTNESS] == 0,
           "an ungated pair's softness becomes the geometric mean, not the last pair's");
    expect(pair[SWOFTY_MATERIAL_FRICTION] == 7 && pair[10] == 7 && pair[11] == 7,
           "the fix leaves the fields the game computes and nothing past +0x28");
    expect(!pt::fix_pair_softness(a, b, a), "a pair that is one of its records is left alone");
    b[SWOFTY_MATERIAL_SOFT_S_MIN] = 1;
    pair[SWOFTY_MATERIAL_SOFT_K_MAX] = 7;
    expect(!pt::fix_pair_softness(a, b, pair) && pair[SWOFTY_MATERIAL_SOFT_K_MAX] == 7,
           "a pair the game recomputes is left alone");
}

static void test_breakables()
{
    expect(pt::prop_of_rope(0.3f) == SWOFTY_PROP_TECPRO && pt::prop_of_rope(1.0f) == SWOFTY_PROP_TYRE_WALL &&
               pt::prop_of_rope(0.5f) == -1,
           "the stock rope length tells the prop kind");
    expect(pt::prop_of_name("objects/tecpro_barrier_a") == SWOFTY_PROP_TECPRO &&
               pt::prop_of_name("physical_tyres_stack") == SWOFTY_PROP_TYRE_WALL && pt::prop_of_name("cone") == -1 &&
               pt::prop_of_name(nullptr) == -1,
           "the object name tells the prop kind");

    pt::Breakables b;
    expect(near(b.get(SWOFTY_PROP_TECPRO, SWOFTY_BREAKABLE_ACTIVATION_IMPULSE), 200) &&
               near(b.get(SWOFTY_PROP_TECPRO, SWOFTY_BREAKABLE_ROPE_LENGTH), 0.3f) &&
               near(b.get(SWOFTY_PROP_TYRE_WALL, SWOFTY_BREAKABLE_ROPE_LENGTH), 1.0f) &&
               near(b.get(SWOFTY_PROP_TECPRO, SWOFTY_BREAKABLE_CHAIN_LINEAR_SCALE), 1),
           "unset values read as stock");
    expect(b.set(SWOFTY_PROP_TYRE_WALL, SWOFTY_BREAKABLE_CHAIN_LINEAR_SCALE, 2) == SWOFTY_ASSET_INVALID,
           "chain scales are TecPro only");
    expect(b.set(SWOFTY_PROP_TECPRO, SWOFTY_BREAKABLE_ROPE_LENGTH, 50) == SWOFTY_ASSET_INVALID &&
               b.set(SWOFTY_PROP_TECPRO, SWOFTY_BREAKABLE_ACTIVATION_IMPULSE, -1) == SWOFTY_ASSET_INVALID &&
               b.set(SWOFTY_PROP_COUNT, SWOFTY_BREAKABLE_ROPE_LENGTH, 1) == SWOFTY_ASSET_INVALID,
           "values out of range and unknown props are refused");

    alignas(16) uint8_t rope[0x1b0] = {};
    pt::RopeMemo memo;
    auto rest = [&] { return reinterpret_cast<float *>(rope + pt::JOINT_REST); };
    *rest() = 0.3f;
    expect(!pt::apply_rope(b, reinterpret_cast<uintptr_t>(rope), memo) && *rest() == 0.3f, "an unset rope keeps its length");
    expect(b.set(SWOFTY_PROP_TECPRO, SWOFTY_BREAKABLE_ROPE_LENGTH, 0.8f) == SWOFTY_ASSET_OK &&
               pt::apply_rope(b, reinterpret_cast<uintptr_t>(rope), memo) && near(*rest(), 0.8f),
           "a TecPro rope takes the set length");
    *rest() = 1.0f;
    expect(!pt::apply_rope(b, reinterpret_cast<uintptr_t>(rope), memo) && *rest() == 1.0f,
           "a tyre wall rope is left when only TecPro is set");
    *rest() = 0.7f;
    expect(!pt::apply_rope(b, reinterpret_cast<uintptr_t>(rope), memo) && *rest() == 0.7f, "an unknown rope is left");
    pt::RopeMemo loop;
    alignas(16) uint8_t reused[0x1b0] = {};
    *reinterpret_cast<float *>(reused + pt::JOINT_REST) = 0.3f;
    b.set(SWOFTY_PROP_TECPRO, SWOFTY_BREAKABLE_ROPE_LENGTH, 1.0f);
    b.set(SWOFTY_PROP_TYRE_WALL, SWOFTY_BREAKABLE_ROPE_LENGTH, 2.0f);
    pt::apply_rope(b, reinterpret_cast<uintptr_t>(reused), loop);
    pt::apply_rope(b, reinterpret_cast<uintptr_t>(reused), loop);
    expect(near(*reinterpret_cast<float *>(reused + pt::JOINT_REST), 1.0f),
           "a reused descriptor keeps the TecPro length the core wrote, even when it equals the tyre stock");
    b.set(SWOFTY_PROP_TYRE_WALL, SWOFTY_BREAKABLE_ROPE_LENGTH, 0);
    expect(b.set(SWOFTY_PROP_TECPRO, SWOFTY_BREAKABLE_ROPE_LENGTH, 0) == SWOFTY_ASSET_OK &&
               near(b.get(SWOFTY_PROP_TECPRO, SWOFTY_BREAKABLE_ROPE_LENGTH), 0.3f),
           "0 puts the stock length back");

    alignas(16) uint8_t chain[0x1b0] = {};
    auto f = [&](uintptr_t at) { return reinterpret_cast<float *>(chain + at); };
    const float lo[3] = {-0.1f, -0.05f, -0.05f}, hi[3] = {0.1f, 0.05f, 0.05f};
    std::memcpy(f(pt::JOINT_LIMIT_LO), lo, sizeof lo);
    std::memcpy(f(pt::JOINT_LIMIT_HI), hi, sizeof hi);
    *f(pt::JOINT_ROTATION) = 0.2f;
    *f(pt::JOINT_ROTATION_K) = 1000;
    *f(pt::JOINT_TWIST) = 0.1f;
    *f(pt::JOINT_TWIST_K) = 500;
    expect(!pt::apply_chain(b, reinterpret_cast<uintptr_t>(chain)) && *f(pt::JOINT_ROTATION) == 0.2f, "an unset chain is left");
    b.set(SWOFTY_PROP_TECPRO, SWOFTY_BREAKABLE_CHAIN_LINEAR_SCALE, 2);
    b.set(SWOFTY_PROP_TECPRO, SWOFTY_BREAKABLE_CHAIN_STIFFNESS_SCALE, 0.5f);
    expect(pt::apply_chain(b, reinterpret_cast<uintptr_t>(chain)) && near(f(pt::JOINT_LIMIT_LO)[0], -0.2f) &&
               near(f(pt::JOINT_LIMIT_HI)[2], 0.1f) && near(*f(pt::JOINT_ROTATION), 0.2f) &&
               near(*f(pt::JOINT_ROTATION_K), 500) && near(*f(pt::JOINT_TWIST_K), 250),
           "the chain scales its limits and stiffness, and only what is set");

    alignas(16) static uint8_t comp[0x100] = {}, cone[0x100] = {}, again[0x100] = {};
    static const char *tecpro = "props/tecpro_wall", *cone_name = "props/cone";
    auto setup = [](uint8_t *c, const char *name, float impulse) {
        std::memcpy(c + pt::BREAKABLE_NAME, &name, sizeof name);
        std::memcpy(c + pt::BREAKABLE_ACTIVATION, &impulse, sizeof impulse);
    };
    auto impulse = [](uint8_t *c) { return *reinterpret_cast<float *>(c + pt::BREAKABLE_ACTIVATION); };
    auto name_of = [](uintptr_t at) { return reinterpret_cast<const char *>(at); };
    auto at = [](uint8_t *c) { return reinterpret_cast<uintptr_t>(c); };
    pt::ParsedProps props;
    setup(comp, tecpro, 200);
    setup(cone, cone_name, 50);
    expect(!pt::parsed_activation(b, props, 3, at(comp), reader(), name_of) && impulse(comp) == 200 && !props.count(),
           "a parse that failed leaves the prop untouched and unkept");
    expect(pt::parsed_activation(b, props, 0, at(comp), reader(), name_of) && impulse(comp) == 200 && props.count() == 1,
           "a TecPro prop with nothing set keeps its impulse and is kept");
    expect(!pt::parsed_activation(b, props, 0, at(cone), reader(), name_of) && impulse(cone) == 50 && props.count() == 1,
           "another prop is neither written nor kept");
    b.set(SWOFTY_PROP_TECPRO, SWOFTY_BREAKABLE_ACTIVATION_IMPULSE, 1500);
    expect(props.rewrite(SWOFTY_PROP_TECPRO, 1500, reader()) == 1 && impulse(comp) == 1500,
           "a set after the parse reaches the kept component");
    expect(props.rewrite(SWOFTY_PROP_TYRE_WALL, 900, reader()) == 0 && impulse(comp) == 1500,
           "a set for the other kind leaves it");
    setup(again, tecpro, 300);
    expect(pt::parsed_activation(b, props, 0, at(again), reader(), name_of) && impulse(again) == 1500,
           "a TecPro prop parsed after the set takes it at once");
    expect(props.rewrite(SWOFTY_PROP_TECPRO, 0, reader()) == 2 && impulse(comp) == 200 && impulse(again) == 300,
           "setting 0 puts each component's parsed value back");
    *reinterpret_cast<float *>(again + pt::BREAKABLE_ACTIVATION) = 7;
    expect(props.rewrite(SWOFTY_PROP_TECPRO, 1200, reader()) == 1 && impulse(again) == 7 && impulse(comp) == 1200,
           "a component whose value changed under it (freed and again) is left alone");
    setup(again, tecpro, 1200);
    expect(props.rewrite(SWOFTY_PROP_TECPRO, 1300, reader()) == 1 && impulse(again) == 1200, "and stays forgotten");
    props.clear();
    expect(!props.count() && props.rewrite(SWOFTY_PROP_TECPRO, 1400, reader()) == 0 && impulse(comp) == 1300,
           "a session change forgets every component");
}

alignas(16) static uint8_t g_props[8][0x200];

static uint8_t *prop(int i, const char *name, float impulse, float x, float y, float z)
{
    uint8_t *c = g_props[i];
    std::memset(c, 0, sizeof g_props[i]);
    std::memcpy(c + pt::BREAKABLE_NAME, &name, sizeof name);
    std::memcpy(c + pt::BREAKABLE_ACTIVATION, &impulse, sizeof impulse);
    const float pos[3] = {x, y, z};
    std::memcpy(c + pt::BREAKABLE_POSITION, pos, sizeof pos);
    return c;
}

static void test_census()
{
    pt::Breakables b;
    pt::ParsedProps props;
    auto name_of = [](uintptr_t at) { return reinterpret_cast<const char *>(at); };
    auto at = [](uint8_t *c) { return reinterpret_cast<uintptr_t>(c); };
    static const char *tec = "props/tecpro_a", *tyre = "props/physical_tyres_b", *cone = "props/cone", *poly = "props/poly";
    b.set(SWOFTY_PROP_TYRE_WALL, SWOFTY_BREAKABLE_ACTIVATION_IMPULSE, 900);
    pt::parsed_activation(b, props, 0, at(prop(0, tec, 200, 1, 2, 3)), reader(), name_of);
    pt::parsed_activation(b, props, 0, at(prop(1, tyre, 200, -4, 5, -6)), reader(), name_of);
    pt::parsed_activation(b, props, 0, at(prop(2, cone, 50, 7, 8, 9)), reader(), name_of);
    pt::parsed_activation(b, props, 0, at(prop(3, cone, 70, 0, 0, 0)), reader(), name_of);
    pt::parsed_activation(b, props, 0, at(prop(4, poly, 5, 0, 0, 0)), reader(), name_of);
    pt::parsed_activation(b, props, 2, at(prop(5, tec, 200, 0, 0, 0)), reader(), name_of);
    expect(props.seen(SWOFTY_PROP_TECPRO).count == 1 && props.seen(SWOFTY_PROP_TYRE_WALL).count == 1 &&
               props.seen(pt::PROP_OTHER).count == 3 && props.refusals() == 1 && props.count() == 2,
           "census: every parsed comp is counted by kind, a refused parse apart, and only TecPro and tyre walls kept");
    const pt::Tally &other = props.seen(pt::PROP_OTHER);
    expect(near(other.lo, 5) && near(other.hi, 70) && props.others() == 2 && props.other(0).count == 2 &&
               !std::strcmp(name_of(props.other(0).name), cone) && props.other(0).comp == at(g_props[2]),
           "census: other comps keep one entry per name with its count, the first comp and the impulse range");
    pt::Tally tyres = props.in_force(SWOFTY_PROP_TYRE_WALL, reader());
    expect(tyres.count == 1 && near(tyres.lo, 900) && near(tyres.hi, 900), "census: the impulse in force is the one written");
    *reinterpret_cast<float *>(g_props[0] + pt::BREAKABLE_ACTIVATION) = 333;
    pt::Tally tec_now = props.in_force(SWOFTY_PROP_TECPRO, reader());
    expect(tec_now.count == 1 && near(tec_now.lo, 333), "census: in_force reads each kept comp live");
    std::vector<std::pair<int, float>> seen;
    uint32_t n = props.pieces(40, reader(), [&](const pt::ParsedProp &p, bool placed, const float *pos, float impulse) {
        seen.push_back({p.prop, placed ? pos[0] + pos[1] + pos[2] + impulse : -1});
    });
    expect(n == 2 && seen[0].first == int(SWOFTY_PROP_TECPRO) && near(seen[0].second, 6 + 333) &&
               seen[1].first == int(SWOFTY_PROP_TYRE_WALL) && near(seen[1].second, -5 + 900),
           "census: pieces hands each kept comp with its position and impulse, in parse order");
    expect(props.pieces(1, reader(), [](const pt::ParsedProp &, bool, const float *, float) {}) == 1,
           "census: pieces stops at max");
    static char moved_name[] = "props/tecpro_a";
    const char *moved = moved_name;
    std::memcpy(g_props[0] + pt::BREAKABLE_NAME, &moved, sizeof moved);
    expect(props.pieces(40, reader(), [](const pt::ParsedProp &, bool, const float *, float) {}) == 1 &&
               props.in_force(SWOFTY_PROP_TECPRO, reader()).count == 0,
           "census: a comp whose name pointer changed (freed since) is skipped");
    pt::ParsedProps full;
    for (uint32_t i = 0; i < pt::MAX_PARSED_PROPS + 3; i++)
        full.remember({0x1000 + i * 0x10, 1, 0, 200, 200});
    expect(full.count() == pt::MAX_PARSED_PROPS && full.dropped() == 3, "census: comps past the kept list are counted");
    props.clear();
    expect(!props.count() && !props.seen(pt::PROP_OTHER).count && !props.others() && !props.refusals(),
           "census: a session change clears the counts");
    expect(pt::name_hash("a") != pt::name_hash("b") && pt::name_hash(nullptr) == pt::name_hash(""), "census: name hash");
}

static void test_woken()
{
    alignas(16) static uint8_t report[0x60] = {}, mat_a[4], mat_b[4];
    const uint32_t carb = ph::material("CARB"), drub = ph::material("DRUB");
    std::memcpy(mat_a, &carb, 4);
    std::memcpy(mat_b, &drub, 4);
    const float hit = 512;
    const void *pa = mat_a, *pb = mat_b;
    std::memcpy(report + pt::REPORT_IMPULSE, &hit, sizeof hit);
    std::memcpy(report + pt::REPORT_MATERIAL_A, &pa, sizeof pa);
    std::memcpy(report + pt::REPORT_MATERIAL_B, &pb, sizeof pb);
    pt::Woken w = pt::woken(0x1234, 0x100, true, reinterpret_cast<uintptr_t>(report));
    expect(w.comp == 0x1234 && near(w.impulse, 512) && w.material_a == carb && w.material_b == drub && !w.forced && w.took,
           "woken: the report gives the impulse and both materials; only mode's low byte counts");
    pt::Woken lone = pt::woken(0x99, 1, false, 0);
    expect(std::isnan(lone.impulse) && !lone.material_a && lone.forced && !lone.took, "woken: no report in flight");

    static pt::WokenLog wl;
    expect(!wl.pending() && wl.drain([](const pt::Woken &, uint32_t) {}) == 0, "woken log: empty");
    for (uint32_t i = 0; i < 25; i++)
        wl.add(pt::Woken{0x100 + i, float(i), 0, 0, false, true});
    std::vector<uintptr_t> got;
    std::vector<uint32_t> nth;
    expect(wl.pending(), "woken log: filled slots are pending");
    uint32_t n = wl.drain([&](const pt::Woken &x, uint32_t k) { got.push_back(x.comp), nth.push_back(k); });
    expect(n == pt::WOKEN_LOGGED && got.size() == pt::WOKEN_LOGGED && got.front() == 0x100 && got.back() == 0x113 &&
               nth.front() == 1 && nth.back() == pt::WOKEN_LOGGED && !wl.pending(),
           "woken log: the first 20 come out once, in order, numbered from 1");
    expect(wl.drain([](const pt::Woken &, uint32_t) {}) == 0, "woken log: a second drain hands out nothing");
    expect(wl.reset() == 25 && !wl.pending(), "woken log: reset gives the session's count, past the logged ones");
    wl.add(pt::Woken{0x777, 1, 0, 0, true, false});
    got.clear();
    wl.drain([&](const pt::Woken &x, uint32_t k) { got.push_back(x.comp + k); });
    expect(got.size() == 1 && got[0] == 0x778, "woken log: after a reset the next session starts at 1");
    wl.reset();

    constexpr int THREADS = 4, EACH = 50;
    std::atomic<bool> done{false};
    std::vector<uintptr_t> drained;
    std::thread drainer([&] {
        while (!done.load()) {
            wl.drain([&](const pt::Woken &x, uint32_t) { drained.push_back(x.comp); });
            std::this_thread::yield();
        }
        wl.drain([&](const pt::Woken &x, uint32_t) { drained.push_back(x.comp); });
    });
    std::vector<std::thread> adders;
    for (int t = 0; t < THREADS; t++)
        adders.emplace_back([&, t] {
            for (int i = 0; i < EACH; i++)
                wl.add(pt::Woken{uintptr_t(t * 1000 + i + 1), 1, 2, 3, false, true});
        });
    for (auto &a : adders)
        a.join();
    done = true;
    drainer.join();
    bool whole = drained.size() == pt::WOKEN_LOGGED;
    for (uintptr_t c : drained)
        whole = whole && c && std::count(drained.begin(), drained.end(), c) == 1;
    expect(whole && wl.reset() == uint32_t(THREADS * EACH),
           "woken log: threads fill 20 slots, each handed out once, all counted");

    pt::Touches touches;
    touches.add(50, 200);
    touches.add(450, 200);
    touches.add(300, 900);
    touches.add(NAN, 1);
    pt::Touches::Taken t = touches.take();
    expect(t.count == 4 && near(t.hardest, 450) && near(t.needed, 200), "touches: the count and the hardest with its need");
    t = touches.take();
    expect(!t.count && !t.hardest, "touches: take starts the session again");
    std::vector<std::thread> hitters;
    for (int k = 0; k < THREADS; k++)
        hitters.emplace_back([&, k] {
            for (int i = 0; i < 1000; i++)
                touches.add(float(k * 1000 + i), float(k));
        });
    for (auto &h : hitters)
        h.join();
    t = touches.take();
    expect(t.count == uint32_t(THREADS * 1000) && near(t.hardest, float(THREADS * 1000 - 1)),
           "touches: threads keep the hardest");

    pt::JointTally joints;
    joints.add(true);
    joints.add(false);
    joints.add(true);
    auto [made, rewrote] = joints.take();
    auto [made2, rewrote2] = joints.take();
    expect(made == 3 && rewrote == 2 && !made2 && !rewrote2, "joint tally: made and rewritten, per session");
}

// A fake template library: [module+0x38] = library, its vector of templates at +0x38..+0x40, each template's vtable
// right after its class name string, the name at +8.
struct FakeTemplates {
    alignas(16) uint8_t module[0x40] = {}, library[0x50] = {};
    alignas(16) uint8_t classes[2][0x40] = {};
    alignas(16) uint8_t t[4][0x120] = {};
    uintptr_t vec[4] = {};

    FakeTemplates()
    {
        const char *names[] = {"RigidBodyPT", "ConstraintPT"};
        for (int k = 0; k < 2; k++) {
            char *c = reinterpret_cast<char *>(classes[k]);
            std::memcpy(c + 4, "rAngularMax", 11);
            std::memcpy(c + 0x30 - 6 - std::strlen(names[k]) - 1, names[k], std::strlen(names[k]));
        }
        make(0, "_rbTyreWall", 0);
        make(1, "_rbDRUB", 0);
        make(2, "cDeformableTyreWallLateral", 1);
        make(3, "sDeformableRubber", -1);
        uintptr_t lib = uintptr_t(library), begin = uintptr_t(vec), end = begin + sizeof vec;
        std::memcpy(module + pt::MODULE_TEMPLATES, &lib, 8);
        std::memcpy(library + pt::LIBRARY_TEMPLATES, &begin, 8);
        std::memcpy(library + pt::LIBRARY_TEMPLATES + 8, &end, 8);
    }

    void make(int i, const char *name, int kind)
    {
        uintptr_t vt = kind < 0 ? uintptr_t(classes[0]) + 8 : uintptr_t(classes[kind]) + 0x30;
        std::memcpy(t[i], &vt, 8);
        std::memcpy(t[i] + pt::TEMPLATE_NAME, name, std::strlen(name) + 1);
        float three = 3, one = 1, damping = 1, never = 1.8446743e19f;
        std::memcpy(t[i] + 0x90, &three, 4);
        std::memcpy(t[i] + 0x30, &one, 4);
        std::memcpy(t[i] + 0x94, &damping, 4);
        std::memcpy(t[i] + 0xb4, &never, 4);
        vec[i] = uintptr_t(t[i]);
    }

    uintptr_t at() const { return uintptr_t(module); }
    float f(int i, uintptr_t off) const { return *reinterpret_cast<const float *>(t[i] + off); }
};

static void test_templates()
{
    static FakeTemplates lib;
    auto write = [](uintptr_t at, float v) { *reinterpret_cast<float *>(at) = v; };
    expect(pt::template_kind(uintptr_t(lib.t[0]), reader()) == int(SWOFTY_TEMPLATE_RIGID_BODY) &&
               pt::template_kind(uintptr_t(lib.t[2]), reader()) == int(SWOFTY_TEMPLATE_CONSTRAINT) &&
               pt::template_kind(uintptr_t(lib.t[3]), reader()) == -1,
           "templates: the class string before the vtable gives the kind; anything else is neither");
    uintptr_t at = 0;
    expect(pt::find_template(lib.at(), SWOFTY_TEMPLATE_RIGID_BODY, "_rbDRUB", reader(), at) == SWOFTY_ASSET_OK &&
               at == uintptr_t(lib.t[1]),
           "templates: a rigid-body template is found by name");
    expect(pt::find_template(lib.at(), SWOFTY_TEMPLATE_CONSTRAINT, "_rbDRUB", reader(), at) == SWOFTY_ASSET_INVALID &&
               pt::find_template(lib.at(), SWOFTY_TEMPLATE_RIGID_BODY, "_rbNone", reader(), at) == SWOFTY_ASSET_INVALID &&
               pt::find_template(lib.at(), SWOFTY_TEMPLATE_RIGID_BODY, "sDeformableRubber", reader(), at) == SWOFTY_ASSET_INVALID,
           "templates: another kind or an unknown name is invalid");
    alignas(16) static uint8_t bare[0x40] = {}, empty_lib[0x50] = {};
    uintptr_t e = uintptr_t(empty_lib);
    std::memcpy(bare + pt::MODULE_TEMPLATES, &e, 8);
    expect(pt::find_template(0, 0, "_rbDRUB", reader(), at) == SWOFTY_ASSET_LATE &&
               pt::find_template(uintptr_t(bare), 0, "_rbDRUB", reader(), at) == SWOFTY_ASSET_LATE,
           "templates: no module or no parsed templates is late");

    pt::TemplateSets sets;
    expect(sets.set(SWOFTY_TEMPLATE_RIGID_BODY, "_rbTyreWall", SWOFTY_BODY_MAX_LINEAR_SPEED, 0) == SWOFTY_ASSET_INVALID &&
               sets.set(SWOFTY_TEMPLATE_RIGID_BODY, "_rbTyreWall", SWOFTY_BODY_FIELD_COUNT, 1) == SWOFTY_ASSET_INVALID &&
               sets.set(SWOFTY_TEMPLATE_CONSTRAINT, "c", SWOFTY_JOINT_ROTATION_LIMIT, 4) == SWOFTY_ASSET_INVALID &&
               sets.set(SWOFTY_TEMPLATE_RIGID_BODY, "", 0, 1) == SWOFTY_ASSET_INVALID &&
               sets.set(SWOFTY_TEMPLATE_RIGID_BODY, "an_overly_long_template_name_xyz", 0, 1) == SWOFTY_ASSET_INVALID &&
               sets.set(SWOFTY_TEMPLATE_KIND_COUNT, "_rbTyreWall", 0, 1) == SWOFTY_ASSET_INVALID && !sets.count(),
           "templates: a value out of range, an unknown field or kind and a bad name are refused");
    expect(sets.set(SWOFTY_TEMPLATE_RIGID_BODY, "_rbTyreWall", SWOFTY_BODY_MAX_LINEAR_SPEED, 30) == SWOFTY_ASSET_OK &&
               sets.set(SWOFTY_TEMPLATE_RIGID_BODY, "_rbTyreWall", SWOFTY_BODY_LINEAR_DAMPING, 0.2f) == SWOFTY_ASSET_OK &&
               sets.set(SWOFTY_TEMPLATE_CONSTRAINT, "cDeformableTyreWallLateral", SWOFTY_JOINT_BREAK_LINEAR_IMPULSE, 4000) ==
                   SWOFTY_ASSET_OK &&
               sets.set(SWOFTY_TEMPLATE_RIGID_BODY, "_rbMissing", SWOFTY_BODY_MAX_LINEAR_SPEED, 5) == SWOFTY_ASSET_OK &&
               sets.count() == 3,
           "templates: sets are kept per template");
    float v = 0;
    expect(sets.get(SWOFTY_TEMPLATE_RIGID_BODY, "_rbTyreWall", SWOFTY_BODY_LINEAR_DAMPING, v) && near(v, 0.2f) &&
               !sets.get(SWOFTY_TEMPLATE_RIGID_BODY, "_rbTyreWall", SWOFTY_BODY_MAX_ANGULAR_SPEED_X, v) &&
               !sets.get(SWOFTY_TEMPLATE_CONSTRAINT, "_rbTyreWall", SWOFTY_BODY_LINEAR_DAMPING, v),
           "templates: get answers only what was set, for that kind");
    std::vector<std::string> missing;
    uint32_t wrote = sets.apply(lib.at(), reader(), write, [&](const pt::TemplateSets::Entry &x, int why) {
        missing.push_back(std::string(x.name) + ":" + std::to_string(why));
    });
    expect(wrote == 2 && near(lib.f(0, 0x90), 30) && near(lib.f(0, 0x94), 0.2f) && near(lib.f(2, 0xb4), 4000) &&
               near(lib.f(1, 0x90), 3) && missing.size() == 1 &&
               missing[0] == "_rbMissing:" + std::to_string(SWOFTY_ASSET_INVALID),
           "templates: apply writes each set field into its template and names the missing ones");
    sets.apply(lib.at(), reader(), write, [](const pt::TemplateSets::Entry &, int) {});
    const pt::TemplateSets::Entry *tyre = nullptr;
    for (uint32_t i = 0; i < sets.count(); i++)
        if (!std::strcmp(sets.entry(i).name, "_rbTyreWall"))
            tyre = &sets.entry(i);
    expect(tyre && near(tyre->stock[SWOFTY_BODY_MAX_LINEAR_SPEED], 3) && near(tyre->stock[SWOFTY_BODY_LINEAR_DAMPING], 1),
           "templates: a second apply keeps the stock value from before the first write");
    expect(sets.reset(lib.at(), SWOFTY_TEMPLATE_RIGID_BODY, "_rbTyreWall", SWOFTY_BODY_MAX_LINEAR_SPEED, reader(), write) ==
                   SWOFTY_ASSET_OK &&
               near(lib.f(0, 0x90), 3) && near(lib.f(0, 0x94), 0.2f) &&
               !sets.get(SWOFTY_TEMPLATE_RIGID_BODY, "_rbTyreWall", SWOFTY_BODY_MAX_LINEAR_SPEED, v),
           "templates: a field reset writes its stock value back and leaves the others");
    expect(sets.reset(lib.at(), SWOFTY_TEMPLATE_RIGID_BODY, "_rbTyreWall", SWOFTY_TEMPLATE_ALL_FIELDS, reader(), write) ==
                   SWOFTY_ASSET_OK &&
               near(lib.f(0, 0x94), 1) && sets.count() == 2,
           "templates: resetting every field drops the template");
    expect(sets.reset(lib.at(), SWOFTY_TEMPLATE_RIGID_BODY, "_rbNever", 0, reader(), write) == SWOFTY_ASSET_OK &&
               sets.reset(lib.at(), SWOFTY_TEMPLATE_RIGID_BODY, "_rbTyreWall", 99, reader(), write) == SWOFTY_ASSET_INVALID,
           "templates: resetting what was never set is fine, a bad field is not");
    lib.make(3, "cDeformableTyreWallLateral", 1);
    *reinterpret_cast<float *>(lib.t[3] + 0xb4) = 7;
    lib.vec[2] = uintptr_t(lib.t[3]);
    sets.apply(lib.at(), reader(), write, [](const pt::TemplateSets::Entry &, int) {});
    expect(near(lib.f(3, 0xb4), 4000), "templates: a template found at a new address gets the value too");
    sets.reset_all(lib.at(), reader(), write);
    expect(!sets.count() && near(lib.f(3, 0xb4), 7) && near(lib.f(2, 0xb4), 4000),
           "templates: reset_all writes back the stock read at the new address and leaves the old object");
    char name[16];
    for (uint32_t i = 0; i < pt::MAX_TEMPLATE_SETS; i++) {
        std::snprintf(name, sizeof name, "_rb%u", i);
        sets.set(SWOFTY_TEMPLATE_RIGID_BODY, name, 0, 1);
    }
    expect(sets.set(SWOFTY_TEMPLATE_RIGID_BODY, "_rbOneMore", 0, 1) == SWOFTY_REFUSED &&
               sets.set(SWOFTY_TEMPLATE_RIGID_BODY, "_rb3", 1, 2) == SWOFTY_ASSET_OK,
           "templates: a 33rd template is refused, a known one still takes fields");
}

static void test_vfx()
{
    alignas(16) static uint8_t mgr[0x600] = {}, module[0x140] = {};
    const uintptr_t at = reinterpret_cast<uintptr_t>(mgr), module_at = reinterpret_cast<uintptr_t>(module);
    expect(!pt::vfx_manager(module_at, reader()), "no manager before Initialise stores one");
    std::memcpy(module + pt::MODULE_VFX, &at, 8);
    expect(pt::vfx_manager(module_at, reader()) == at && !pt::vfx_manager(0, reader()), "the manager is the module's +0xe0");
    expect(pt::VFX_FIELDS[SWOFTY_COLLISION_VFX_SCRAPE_SPEED] == 0x5a0 &&
               pt::VFX_FIELDS[SWOFTY_COLLISION_VFX_SCRAPE_COOLDOWN] == 0x5a4,
           "the thresholds sit at +0x5a0 and +0x5a4");
    expect(pt::vfx_valid(SWOFTY_COLLISION_VFX_SCRAPE_SPEED, 3) && !pt::vfx_valid(SWOFTY_COLLISION_VFX_SCRAPE_COOLDOWN, -1) &&
               !pt::vfx_valid(SWOFTY_COLLISION_VFX_FIELD_COUNT, 1) && !pt::vfx_valid(SWOFTY_COLLISION_VFX_SCRAPE_SPEED, NAN),
           "threshold values are range checked");
}

static SwoftyMaterialPair pair_of(std::initializer_list<std::pair<uint32_t, float>> fields)
{
    SwoftyMaterialPair p{sizeof(SwoftyMaterialPair), 0, {}};
    for (auto [f, v] : fields) {
        p.mask |= 1u << f;
        if (f < SWOFTY_MATERIAL_PAIR_FIELD_COUNT)
            p.values[f] = v;
    }
    return p;
}

static void test_pairs()
{
    alignas(16) static uint8_t recs[3][0x180] = {};
    const uintptr_t tyrw = reinterpret_cast<uintptr_t>(recs[0]), carb = reinterpret_cast<uintptr_t>(recs[1]),
                    scon = reinterpret_cast<uintptr_t>(recs[2]);
    const uint32_t TYRW = ph::material("TYRW"), CARB = ph::material("CARB"), SCON = ph::material("SCON");
    static pt::PairOverrides o;
    auto soft =
        pair_of({{SWOFTY_MATERIAL_SOFT_K_MIN, 1e7f}, {SWOFTY_MATERIAL_SOFT_S_MIN, 2.28e5f}, {SWOFTY_MATERIAL_FRICTION, 0.6f}});
    expect(o.set(tyrw, TYRW, carb, CARB, soft) == SWOFTY_ASSET_OK && !o.find(tyrw, carb),
           "pairs: a set waits for the end of the step");
    expect(o.publish() && o.find(tyrw, carb) && o.find(carb, tyrw) == o.find(tyrw, carb), "pairs: found in both orders");
    expect(!o.publish(), "pairs: nothing to publish twice");
    expect(!o.find(carb, scon) && !o.find(carb, carb), "pairs: another pair and a material with itself find nothing");

    float combined[pt::CORE_FIELDS];
    for (uint32_t i = 0; i < pt::CORE_FIELDS; i++)
        combined[i] = float(i + 1);
    float stock[pt::CORE_FIELDS];
    std::memcpy(stock, combined, sizeof stock);
    if (const pt::PairEntry *e = o.find(carb, tyrw))
        pt::apply_pair(*e, combined);
    expect(combined[SWOFTY_MATERIAL_SOFT_K_MIN] == 1e7f && combined[SWOFTY_MATERIAL_SOFT_S_MIN] == 2.28e5f &&
               combined[SWOFTY_MATERIAL_FRICTION] == 0.6f && combined[SWOFTY_MATERIAL_RESTITUTION] == stock[0] &&
               combined[SWOFTY_MATERIAL_SOFT_K_MAX] == stock[SWOFTY_MATERIAL_SOFT_K_MAX],
           "pairs: only the set fields replace the combined ones");

    expect(o.set(carb, CARB, carb, CARB, soft) == SWOFTY_ASSET_INVALID &&
               o.set(tyrw, TYRW, carb, TYRW, soft) == SWOFTY_ASSET_INVALID,
           "pairs: a material with itself is refused");
    expect(o.set(tyrw, TYRW, carb, CARB, pair_of({})) == SWOFTY_ASSET_INVALID &&
               o.set(tyrw, TYRW, carb, CARB, pair_of({{SWOFTY_MATERIAL_DAMAGE_SCALE, 1}})) == SWOFTY_ASSET_INVALID &&
               o.set(tyrw, TYRW, carb, CARB, pair_of({{SWOFTY_MATERIAL_FRICTION, 50}})) == SWOFTY_ASSET_INVALID &&
               o.set(tyrw, TYRW, carb, CARB, pair_of({{SWOFTY_MATERIAL_SOFT_K_MIN, NAN}})) == SWOFTY_ASSET_INVALID,
           "pairs: an empty mask, damage_scale, a value out of range or not finite is refused");

    expect(o.set(carb, CARB, tyrw, TYRW, pair_of({{SWOFTY_MATERIAL_RESTITUTION, 0.1f}})) == SWOFTY_ASSET_OK && o.publish(),
           "pairs: a set in the other order replaces the pair's override");
    const pt::PairEntry *e = o.find(tyrw, carb);
    expect(e && e->mask == (1u << SWOFTY_MATERIAL_RESTITUTION) && e->f[SWOFTY_MATERIAL_RESTITUTION] == 0.1f,
           "pairs: the replacement is whole, not merged");

    expect(o.reset(SCON, CARB) == SWOFTY_ASSET_OK && !o.publish() && o.find(tyrw, carb),
           "pairs: resetting a pair with no override changes nothing");
    expect(o.reset(CARB, TYRW) == SWOFTY_ASSET_OK && o.find(tyrw, carb) && o.publish() && !o.find(tyrw, carb),
           "pairs: a reset by codes in either order takes effect at the end of the step");

    alignas(16) static uint8_t many[pt::MAX_PAIRS + 2][16] = {};
    int ok = 0;
    for (uint32_t i = 0; i < pt::MAX_PAIRS + 1; i++)
        ok += o.set(reinterpret_cast<uintptr_t>(many[i]), 100 + i, carb, CARB, soft) == SWOFTY_ASSET_OK;
    expect(ok == int(pt::MAX_PAIRS) &&
               o.set(reinterpret_cast<uintptr_t>(many[pt::MAX_PAIRS + 1]), 999, carb, CARB, soft) == SWOFTY_REFUSED,
           "pairs: 32 pairs, then refused");
    expect(o.publish() && o.find(carb, reinterpret_cast<uintptr_t>(many[pt::MAX_PAIRS - 1])), "pairs: the 32nd is published");
    expect(o.clear() && !o.find(carb, reinterpret_cast<uintptr_t>(many[0])) && !o.publish(),
           "pairs: clearing unpublishes at once and asks for the caches to be cleared");
    expect(!o.clear(), "pairs: clearing nothing needs no cache clear");
    expect(o.set(tyrw, TYRW, carb, CARB, soft) == SWOFTY_ASSET_OK && o.publish() && o.find(carb, tyrw),
           "pairs: they can be set again after a clear");
    o.clear();

    // The pair caches: an override published or cleared marks the step's end to zero each worker's matA/matB.
    static FakeLibrary f;
    auto zero = [](uintptr_t at) {
        *reinterpret_cast<uintptr_t *>(at) = 0;
        return true;
    };
    o.set(tyrw, TYRW, carb, CARB, soft);
    bool forget = o.publish();
    uint32_t cleared = forget ? pt::forget_pairs(f.a(f.inner), reader(), zero) : 0;
    uintptr_t left = 1;
    std::memcpy(&left, f.ctx[1] + pt::CONTEXT_PAIR_B, sizeof left);
    expect(cleared == 2 && left == 0, "pairs: a publish clears both workers' cached pairs");
    o.clear();
}

// Solver threads read the published table while a setter edits and the step's end publishes. The game never runs
// CombinePair during FinishStep; the shared lock stands for that.
static void test_pairs_threads()
{
    alignas(16) static uint8_t recs[4][16] = {};
    const uintptr_t a = reinterpret_cast<uintptr_t>(recs[0]), b = reinterpret_cast<uintptr_t>(recs[1]),
                    c = reinterpret_cast<uintptr_t>(recs[2]);
    static pt::PairOverrides o;
    std::shared_mutex stage;
    std::atomic<bool> done{false};
    std::atomic<uint32_t> torn{0}, seen{0};
    std::vector<std::thread> solvers;
    for (int t = 0; t < 3; t++)
        solvers.emplace_back([&] {
            while (!done.load()) {
                std::shared_lock<std::shared_mutex> g(stage);
                for (int i = 0; i < 200; i++)
                    if (const pt::PairEntry *e = o.find(b, a)) {
                        seen++;
                        if (e->f[SWOFTY_MATERIAL_FRICTION] != e->f[SWOFTY_MATERIAL_RESTITUTION] * 2)
                            torn++;
                    }
            }
        });
    std::thread step([&] {
        while (!done.load()) {
            std::unique_lock<std::shared_mutex> g(stage);
            o.publish();
        }
    });
    for (int i = 0; i < 20000 || seen.load() < 1000; i++) {
        float r = float(i % 100) / 200.0f;
        o.set(a, 1, b, 2, pair_of({{SWOFTY_MATERIAL_RESTITUTION, r}, {SWOFTY_MATERIAL_FRICTION, r * 2}}));
        if (i % 7 == 0)
            o.set(a, 1, c, 3, pair_of({{SWOFTY_MATERIAL_FRICTION, 1}}));
        if (i % 13 == 0)
            o.reset(1, 3);
        if (i % 997 == 0)
            o.clear();
    }
    done = true;
    for (auto &t : solvers)
        t.join();
    step.join();
    std::printf("pairs threads: %u reads of the override, %u torn\n", seen.load(), torn.load());
    expect(torn.load() == 0 && seen.load() > 0, "pairs: solver threads only ever read a whole override");
}

static int g_available = 1;
static float g_value = 0;
static uint32_t g_code = 0, g_field = 0;

static int fake_available() { return g_available; }
static int fake_material_get(uint32_t code, uint32_t, float *v)
{
    *v = code == ph::material("BARR") ? 0.4f : 0;
    return code == ph::material("BARR") ? SWOFTY_ASSET_OK : SWOFTY_ASSET_INVALID;
}
static int fake_material_set(uint32_t code, uint32_t field, float v)
{
    g_code = code, g_field = field, g_value = v;
    return SWOFTY_ASSET_OK;
}
static int fake_material_reset(uint32_t) { return SWOFTY_ASSET_LATE; }
static int fake_breakable_get(uint32_t, uint32_t, float *v)
{
    *v = 200;
    return SWOFTY_ASSET_OK;
}
static int fake_breakable_set(uint32_t prop, uint32_t field, float v)
{
    g_code = prop, g_field = field, g_value = v;
    return SWOFTY_ASSET_OK;
}
static int fake_vfx_get(uint32_t, float *) { return SWOFTY_ASSET_LATE; }
static int fake_vfx_set(uint32_t, float) { return SWOFTY_ASSET_UNAVAILABLE; }
static int fake_state(uint32_t part)
{
    return part == SWOFTY_PHYSICS_PART_COLLISION_VFX ? SWOFTY_ASSET_LATE
           : part == SWOFTY_PHYSICS_PART_ROPES       ? SWOFTY_ASSET_UNAVAILABLE
                                                     : SWOFTY_ASSET_OK;
}

static uint32_t g_pair_a = 0, g_pair_b = 0, g_pair_mask = 0;
static float g_pair_friction = 0;
static int fake_pair_set(uint32_t a, uint32_t b, const SwoftyMaterialPair *p)
{
    g_pair_a = a, g_pair_b = b, g_pair_mask = p->mask, g_pair_friction = p->values[SWOFTY_MATERIAL_FRICTION];
    return p->size == sizeof(SwoftyMaterialPair) && !(p->mask >> 10) ? SWOFTY_ASSET_OK : SWOFTY_ASSET_INVALID;
}
static int fake_pair_reset(uint32_t a, uint32_t)
{
    g_pair_a = a;
    return SWOFTY_ASSET_OK;
}
static int fake_pair_reset_all() { return SWOFTY_ASSET_LATE; }

static uint32_t g_tmpl_kind = 9, g_tmpl_field = 0;
static std::string g_tmpl_name;
static int fake_template_get(uint32_t kind, const char *name, uint32_t, float *v)
{
    *v = 3;
    return kind == SWOFTY_TEMPLATE_RIGID_BODY && name && !std::strcmp(name, "_rbTyreWall") ? SWOFTY_ASSET_OK
                                                                                           : SWOFTY_ASSET_INVALID;
}
static int fake_template_set(uint32_t kind, const char *name, uint32_t field, float v)
{
    g_tmpl_kind = kind, g_tmpl_name = name, g_tmpl_field = field, g_value = v;
    return SWOFTY_ASSET_LATE;
}
static int fake_template_reset(uint32_t kind, const char *name, uint32_t field)
{
    g_tmpl_kind = kind, g_tmpl_name = name, g_tmpl_field = field;
    return SWOFTY_ASSET_OK;
}
static int fake_template_reset_all() { return SWOFTY_ASSET_OK; }

static void test_sdk()
{
    expect(!ph::available() && !ph::get(ph::material("BARR"), ph::MaterialField::friction) &&
               ph::set(ph::Prop::tecpro, ph::BreakableField::rope_length, 1) == ph::Result::unavailable,
           "no core table: unavailable");
    SwoftyPhysicsOps ops{SWOFTY_PHYSICS_OPS_VERSION,
                         fake_available,
                         fake_material_get,
                         fake_material_set,
                         fake_material_reset,
                         fake_breakable_get,
                         fake_breakable_set,
                         fake_vfx_get,
                         fake_vfx_set,
                         fake_state,
                         fake_pair_set,
                         fake_pair_reset,
                         fake_pair_reset_all,
                         fake_template_get,
                         fake_template_set,
                         fake_template_reset,
                         fake_template_reset_all};
    expect(ph::state(ph::Part::materials) == ph::Result::unavailable, "no core table: every part unavailable");
    ph::set_table(&ops);
    expect(ph::state(ph::Part::materials) == ph::Result::ok && ph::state(ph::Part::collision_vfx) == ph::Result::late &&
               ph::state(ph::Part::ropes) == ph::Result::unavailable,
           "state tells a part that is on, one that is late and one that is off");
    float out = 0;
    expect(ph::get(ph::CollisionVfx::scrape_speed, out) == ph::Result::late &&
               ph::get(ph::material("NONE"), ph::MaterialField::friction, out) == ph::Result::invalid &&
               ph::get(ph::material("BARR"), ph::MaterialField::friction, out) == ph::Result::ok && near(out, 0.4f),
           "the Result getters say why there is no value");
    auto friction = ph::get(ph::material("BARR"), ph::MaterialField::friction);
    expect(ph::available() && friction && near(*friction, 0.4f), "a material field reads through the table");
    expect(!ph::get(ph::material("NONE"), ph::MaterialField::friction), "an unknown code reads empty");
    expect(ph::set(ph::material("TECP"), ph::MaterialField::soft_k_min, 1e4f) == ph::Result::ok &&
               g_code == ph::material("TECP") && g_field == SWOFTY_MATERIAL_SOFT_K_MIN && g_value == 1e4f,
           "a material write passes code, field and value");
    expect(ph::reset(ph::material("TECP")) == ph::Result::late, "reset passes the core's answer");
    expect(ph::set(ph::Prop::tyre_wall, ph::BreakableField::activation_impulse, 900) == ph::Result::ok &&
               g_code == SWOFTY_PROP_TYRE_WALL && g_field == SWOFTY_BREAKABLE_ACTIVATION_IMPULSE && g_value == 900,
           "a breakable write passes prop, field and value");
    expect(ph::get(ph::Prop::tecpro, ph::BreakableField::activation_impulse) == 200.0f, "a breakable value reads");
    expect(!ph::get(ph::CollisionVfx::scrape_speed) &&
               ph::set(ph::CollisionVfx::scrape_cooldown, 0.5f) == ph::Result::unavailable,
           "effect thresholds pass the core's answers");
    g_available = 0;
    expect(!ph::available() && ph::set(ph::material("TECP"), ph::MaterialField::friction, 1) == ph::Result::unavailable &&
               ph::get(ph::Prop::tecpro, ph::BreakableField::rope_length, out) == ph::Result::unavailable,
           "a table whose parts are all off is unavailable");
    g_available = 1;
    expect(ph::set_pair(ph::material("TYRW"), ph::material("CARB"),
                        ph::MaterialPair().set(ph::MaterialField::friction, 0.7f).set(ph::MaterialField::soft_k_min, 1e6f)) ==
                   ph::Result::ok &&
               g_pair_a == ph::material("TYRW") && g_pair_b == ph::material("CARB") &&
               g_pair_mask == ((1u << SWOFTY_MATERIAL_FRICTION) | (1u << SWOFTY_MATERIAL_SOFT_K_MIN)) && g_pair_friction == 0.7f,
           "set_pair passes both codes, the mask and the values");
    expect(ph::set_pair(1, 2, ph::MaterialPair().set(ph::MaterialField::damage_scale, 1)) == ph::Result::invalid,
           "damage_scale is not a pair field");
    expect(ph::reset_pair(5, 6) == ph::Result::ok && g_pair_a == 5 && ph::reset_all_pairs() == ph::Result::late,
           "reset_pair and reset_all_pairs pass the core's answers");
    expect(ph::get("_rbTyreWall", ph::BodyField::max_linear_speed) == 3.0f &&
               ph::get("_rbTyreWall", ph::JointField::twist_limit, out) == ph::Result::invalid,
           "a template field reads through the table with its kind");
    expect(ph::set("cDeformableTyreWallLateral", ph::JointField::break_linear_impulse, 4000) == ph::Result::late &&
               g_tmpl_kind == SWOFTY_TEMPLATE_CONSTRAINT && g_tmpl_name == "cDeformableTyreWallLateral" &&
               g_tmpl_field == SWOFTY_JOINT_BREAK_LINEAR_IMPULSE && g_value == 4000,
           "a template write passes kind, name, field and value");
    expect(ph::reset_body("_rbDRUB") == ph::Result::ok && g_tmpl_kind == SWOFTY_TEMPLATE_RIGID_BODY &&
               g_tmpl_field == SWOFTY_TEMPLATE_ALL_FIELDS &&
               ph::reset("_rbDRUB", ph::BodyField::linear_damping) == ph::Result::ok &&
               g_tmpl_field == SWOFTY_BODY_LINEAR_DAMPING && ph::reset_all_templates() == ph::Result::ok,
           "template resets pass every field or one");
    SwoftyPhysicsOps v3 = ops;
    v3.version = 3;
    ph::set_table(&v3);
    expect(ph::set("_rbTyreWall", ph::BodyField::max_linear_speed, 30) == ph::Result::unavailable &&
               !ph::get("_rbTyreWall", ph::BodyField::max_linear_speed) && ph::reset_all_templates() == ph::Result::unavailable,
           "a version 3 core has no templates");
    ph::set_table(&ops);
    SwoftyPhysicsOps v2 = ops;
    v2.version = 2;
    ph::set_table(&v2);
    expect(ph::set_pair(1, 2, ph::MaterialPair().set(ph::MaterialField::friction, 1)) == ph::Result::unavailable &&
               ph::reset_all_pairs() == ph::Result::unavailable,
           "a version 2 core has no pair overrides");
    ph::set_table(&ops);
    SwoftyPhysicsOps v1 = ops;
    v1.version = 1;
    ph::set_table(&v1);
    expect(ph::state(ph::Part::materials) == ph::Result::unavailable && ph::available(),
           "a version 1 core has no state but still works");
    ph::set_table(nullptr);
}

int main()
{
    setvbuf(stdout, nullptr, _IONBF, 0);
    test_writes();
    test_library();
    test_library_chain();
    test_pair();
    test_breakables();
    test_vfx();
    test_pairs();
    test_pairs_threads();
    test_census();
    test_woken();
    test_templates();
    test_sdk();
    std::printf("%s\n", failed ? "physics_tuning: FAILED" : "physics_tuning: all passed");
    return failed ? 1 : 0;
}
