#pragma once

#include <atomic>
#include <cmath>
#include <cstdint>
#include <cstring>
#include <initializer_list>
#include <thread>
#include <utility>

#include <swofty_api.h>

// Physics tuning (SwoftyPhysicsOps): the physics material records by code, the loose barrier props' activation impulse,
// rope and chain joints, and the car collision effects' scrape speed and scrape cooldown. Offsets are the KB build's,
// from research/r1-contact-re.md and re/research/barriers_tecpro_tyres.md; the core turns each part on only when its
// rows have an independent agree.

namespace swofty_core::hooks::physics_tuning {

// A material record (the library entry, also what a contact's +0x48/+0x50 and a geom's +0xe0 point at): +0 the code,
// then ten core floats from +4, then the extension blocks from +0x50 (the MECHANICS block's +0x5c is the body damage
// scale). The pair builder (Ne_PhysMaterial_CombinePair) rewrites +0x18..+0x28 only when a side has +0x18 or +0x1c
// above zero; otherwise its cache keeps the previous pair's values.
constexpr uintptr_t MATERIAL_CODE = 0x0, MATERIAL_FIELDS = 0x4;
constexpr uint32_t MATERIAL_FIELD_COUNT = SWOFTY_MATERIAL_FIELD_COUNT, CORE_FIELDS = SWOFTY_MATERIAL_DAMAGE_SCALE,
                   SOFT_FIRST = SWOFTY_MATERIAL_SOFT_K_MIN, MAX_MATERIALS = 128;

constexpr uintptr_t field_offset(uint32_t field) { return MATERIAL_FIELDS + 4 * uintptr_t(field); }

struct Range {
    float lo, hi;
};

constexpr Range MATERIAL_RANGES[MATERIAL_FIELD_COUNT] = {
    {0, 1}, {0, 10}, {0, 1}, {0, 100}, {0, 100}, {0, 1e7f}, {0, 1e7f}, {0, 1e7f}, {0, 1e7f}, {0, 500}, {0, 100},
};

struct Material {
    uint32_t code = 0;
    float f[MATERIAL_FIELD_COUNT] = {};
};

inline bool soft(const Material &m)
{
    for (uint32_t i = SOFT_FIRST; i < CORE_FIELDS; i++)
        if (m.f[i] > 0)
            return true;
    return false;
}

inline bool gates_softness(const float *f) { return f[SOFT_FIRST] > 0 || f[SOFT_FIRST + 1] > 0; }

// A write that leaves softness on a record whose minimum K and S are both zero never reaches a pair, so it is refused.
inline int check_write(const Material &now, uint32_t field, float value, Material &next)
{
    if (field >= MATERIAL_FIELD_COUNT || !std::isfinite(value) || value < MATERIAL_RANGES[field].lo ||
        value > MATERIAL_RANGES[field].hi)
        return SWOFTY_ASSET_INVALID;
    next = now;
    next.f[field] = value;
    if (soft(next) && !gates_softness(next.f))
        return SWOFTY_ASSET_INVALID;
    return SWOFTY_ASSET_OK;
}

// The library Ne_Phys_ParseMaterials fills: count records of stride bytes from records, in XML order; damage is the
// offset of the damage scale in a record (0 when it is not known).
struct Library {
    uintptr_t records = 0;
    uint32_t count = 0, stride = 0;
    uintptr_t damage = 0;
};

// The racing vehicles module (GameRacingVehicles: Game_RacingVehicles_Initialise's object, also [CarLive +0xd8]):
// +0x120 the material library, +0x128 the MECHANICS extension's index (-1 when its registration was refused), +0xe0
// the collision effects manager. The library's +0x10 is its extension entries (0x18 each, +0 the block's offset in a
// record); the records are [[[lib +0x28] +8] +0x28]: +8 base, +0x10 count (u32), +0x18 stride. The stride and the
// block offsets are set at run time (stride = align16(extension bytes + 0x50)), so both are read, never assumed.
constexpr uintptr_t CAR_MODULE = 0xd8, MODULE_VFX = 0xe0, MODULE_LIBRARY = 0x120, MODULE_MECHANICS = 0x128;
constexpr uintptr_t LIB_EXT_BYTES = 0x8, LIB_EXTENSIONS = 0x10, LIB_WORLD = 0x28, WORLD_STORE = 0x8, STORE_ARRAY = 0x28,
                    ARRAY_BASE = 0x8, ARRAY_COUNT = 0x10, ARRAY_STRIDE = 0x18, EXTENSION_STRIDE = 0x18, EXTENSIONS_FROM = 0x50,
                    MECHANICS_DAMAGE = 0x5c;

template <class Read> bool read_ptr(uintptr_t at, Read &&read, uintptr_t &out)
{
    out = 0;
    return at && read(at, &out, sizeof out) && out;
}

template <class Read> bool library_of(uintptr_t module, Read &&read, Library &out)
{
    uintptr_t lib, world, store, arr, base, stride = 0, entries, block = 0, ext_bytes = 0;
    uint32_t count = 0;
    int32_t mechanics = -1;
    if (!read_ptr(module + MODULE_LIBRARY, read, lib) || !read_ptr(lib + LIB_WORLD, read, world) ||
        !read_ptr(world + WORLD_STORE, read, store) || !read_ptr(store + STORE_ARRAY, read, arr) ||
        !read_ptr(arr + ARRAY_BASE, read, base) || !read(arr + ARRAY_COUNT, &count, sizeof count) ||
        !read(arr + ARRAY_STRIDE, &stride, sizeof stride) || !read(lib + LIB_EXT_BYTES, &ext_bytes, sizeof ext_bytes))
        return false;
    if (!count || count > MAX_MATERIALS || stride < field_offset(CORE_FIELDS) || stride > 0x1000 ||
        stride != ((ext_bytes + EXTENSIONS_FROM + 15) & ~uintptr_t(15)))
        return false;
    out = {base, count, uint32_t(stride), 0};
    if (read(module + MODULE_MECHANICS, &mechanics, sizeof mechanics) && mechanics >= 0 && mechanics < 16 &&
        read_ptr(lib + LIB_EXTENSIONS, read, entries) &&
        read(entries + uintptr_t(mechanics) * EXTENSION_STRIDE, &block, sizeof block) && block >= EXTENSIONS_FROM &&
        block + MECHANICS_DAMAGE + 4 <= stride)
        out.damage = block + MECHANICS_DAMAGE;
    return true;
}

inline uintptr_t material_field_at(const Library &lib, uintptr_t rec, uint32_t field)
{
    if (field < CORE_FIELDS)
        return rec + field_offset(field);
    return field == SWOFTY_MATERIAL_DAMAGE_SCALE && lib.damage ? rec + lib.damage : 0;
}

template <class Read> bool read_material(const Library &lib, uintptr_t rec, Read &&read, Material &m)
{
    if (!read(rec + MATERIAL_CODE, &m.code, sizeof m.code) || !read(rec + MATERIAL_FIELDS, m.f, CORE_FIELDS * sizeof(float)))
        return false;
    uintptr_t damage = material_field_at(lib, rec, SWOFTY_MATERIAL_DAMAGE_SCALE);
    m.f[SWOFTY_MATERIAL_DAMAGE_SCALE] = NAN;
    return !damage || read(damage, &m.f[SWOFTY_MATERIAL_DAMAGE_SCALE], sizeof(float));
}

template <class Read> uintptr_t find(const Library &lib, uint32_t code, Read &&read)
{
    if (!lib.records || !lib.stride)
        return 0;
    for (uint32_t i = 0; i < lib.count && i < MAX_MATERIALS; i++) {
        uintptr_t rec = lib.records + uintptr_t(i) * lib.stride;
        uint32_t c = 0;
        if (read(rec + MATERIAL_CODE, &c, sizeof c) && c == code)
            return rec;
    }
    return 0;
}

// The stock values of every record the core writes, kept so reset() puts them back.
class Stock {
public:
    const Material *get(uint32_t code) const
    {
        for (uint32_t i = 0; i < n_; i++)
            if (m_[i].code == code)
                return &m_[i];
        return nullptr;
    }
    bool keep(const Material &m)
    {
        if (get(m.code))
            return true;
        if (n_ == MAX_MATERIALS)
            return false;
        m_[n_++] = m;
        return true;
    }
    void clear() { n_ = 0; }

private:
    Material m_[MAX_MATERIALS];
    uint32_t n_ = 0;
};

// Ne_PhysMaterial_CombinePair's stale softness: when neither side gates softness the game leaves +0x18..+0x28 of its
// pair cache as the previous pair left them. The fix writes their geometric mean, which is what the game writes when
// a side does gate it. Nothing to do when the result is one of the two records (a == b) or a side gates it.
inline bool fix_pair_softness(const float *a, const float *b, float *pair)
{
    if (pair == a || pair == b || gates_softness(a) || gates_softness(b))
        return false;
    for (uint32_t i = SOFT_FIRST; i < CORE_FIELDS; i++) {
        float p = a[i] * b[i];
        pair[i] = p > 0 ? std::sqrt(p) : 0;
    }
    return true;
}

// Contacts point at the library records themselves (round 3), so a write reaches the next contact, except where a
// solver worker's pair cache still holds the combined record of the same two materials. Each worker context (pointers
// at [inner +0x20], count u32 [inner +8], inner = [[lib +0x28] +8]) keeps its cache at +0x20 (matA) and +0x28 (matB),
// and only context creation clears it. Zeroing both at the end of a step makes each worker's next pair recompute.
constexpr uintptr_t INNER_COUNT = 0x8, INNER_CONTEXTS = 0x20, CONTEXT_PAIR_A = 0x20, CONTEXT_PAIR_B = 0x28;
constexpr uint32_t MAX_CONTEXTS = 64;

template <class Read> uintptr_t inner_world(uintptr_t module, Read &&read)
{
    uintptr_t lib, world, inner;
    return read_ptr(module + MODULE_LIBRARY, read, lib) && read_ptr(lib + LIB_WORLD, read, world) &&
                   read_ptr(world + WORLD_STORE, read, inner)
               ? inner
               : 0;
}

template <class Read, class Write> uint32_t forget_pairs(uintptr_t inner, Read &&read, Write &&write)
{
    uint32_t count = 0, n = 0;
    uintptr_t contexts;
    if (!inner || !read(inner + INNER_COUNT, &count, sizeof count) || count > MAX_CONTEXTS ||
        !read_ptr(inner + INNER_CONTEXTS, read, contexts))
        return 0;
    for (uint32_t i = 0; i < count; i++) {
        uintptr_t ctx;
        if (read_ptr(contexts + 8 * uintptr_t(i), read, ctx) && write(ctx + CONTEXT_PAIR_A) && write(ctx + CONTEXT_PAIR_B))
            n++;
    }
    return n;
}

// Pair overrides: fields that replace the geometric mean CombinePair writes for two given records. The table is
// keyed by the records' addresses (resolved from the codes when set), at most MAX_PAIRS.
//
// Setters edit a writer-side copy under a spin flag and mark it dirty. publish() runs at the end of a physics step,
// when no CombinePair is in flight: it copies the writer-side table into the buffer not published last and swaps it
// in. A published buffer is only rewritten two publishes later, so a solver thread that loaded it reads it whole.
// clear() unpublishes at once (a null pointer is always safe to read).
constexpr uint32_t MAX_PAIRS = 32;
constexpr uint32_t PAIR_FIELDS = (1u << CORE_FIELDS) - 1, PAIR_SOFTNESS = PAIR_FIELDS & ~((1u << SOFT_FIRST) - 1);

struct PairEntry {
    uintptr_t a = 0, b = 0;
    uint32_t code_a = 0, code_b = 0, mask = 0;
    float f[CORE_FIELDS] = {};
};

struct PairTable {
    uint32_t count = 0;
    PairEntry e[MAX_PAIRS];
};

inline bool pair_valid(const SwoftyMaterialPair &p)
{
    if (!p.mask || (p.mask & ~PAIR_FIELDS))
        return false;
    for (uint32_t i = 0; i < CORE_FIELDS; i++)
        if ((p.mask & (1u << i)) &&
            (!std::isfinite(p.values[i]) || p.values[i] < MATERIAL_RANGES[i].lo || p.values[i] > MATERIAL_RANGES[i].hi))
            return false;
    return true;
}

// Writes an override's fields into the combined record's fields (the same layout as a library record's).
inline void apply_pair(const PairEntry &e, float *fields)
{
    for (uint32_t i = 0; i < CORE_FIELDS; i++)
        if (e.mask & (1u << i))
            fields[i] = e.f[i];
}

class PairOverrides {
public:
    int set(uintptr_t rec_a, uint32_t code_a, uintptr_t rec_b, uint32_t code_b, const SwoftyMaterialPair &p)
    {
        if (!rec_a || !rec_b || rec_a == rec_b || code_a == code_b || !pair_valid(p))
            return SWOFTY_ASSET_INVALID;
        if (rec_b < rec_a) {
            std::swap(rec_a, rec_b);
            std::swap(code_a, code_b);
        }
        PairEntry e;
        e.a = rec_a, e.b = rec_b, e.code_a = code_a, e.code_b = code_b, e.mask = p.mask;
        for (uint32_t i = 0; i < CORE_FIELDS; i++)
            e.f[i] = p.values[i];
        Hold h(busy_);
        uint32_t i = index(rec_a, rec_b);
        if (i == master_.count) {
            if (master_.count == MAX_PAIRS)
                return SWOFTY_REFUSED;
            master_.count++;
        }
        master_.e[i] = e;
        dirty_.store(true, std::memory_order_release);
        return SWOFTY_ASSET_OK;
    }

    int reset(uint32_t code_a, uint32_t code_b)
    {
        Hold h(busy_);
        for (uint32_t i = 0; i < master_.count; i++) {
            const PairEntry &e = master_.e[i];
            if ((e.code_a == code_a && e.code_b == code_b) || (e.code_a == code_b && e.code_b == code_a)) {
                master_.e[i] = master_.e[--master_.count];
                dirty_.store(true, std::memory_order_release);
                break;
            }
        }
        return SWOFTY_ASSET_OK;
    }

    // Whether anything was set or published, so the caller knows to clear the workers' cached pairs.
    bool clear()
    {
        Hold h(busy_);
        bool had = master_.count || live_.load(std::memory_order_relaxed);
        master_.count = 0;
        live_.store(nullptr, std::memory_order_release);
        dirty_.store(false, std::memory_order_relaxed);
        return had;
    }

    // At the end of a physics step. Never waits: a setter mid-edit leaves it for the next step. True when it published.
    bool publish()
    {
        if (!dirty_.load(std::memory_order_acquire) || busy_.exchange(true, std::memory_order_acquire))
            return false;
        PairTable &t = buffers_[next_];
        t.count = master_.count;
        for (uint32_t i = 0; i < t.count; i++)
            t.e[i] = master_.e[i];
        next_ ^= 1;
        live_.store(t.count ? &t : nullptr, std::memory_order_release);
        dirty_.store(false, std::memory_order_relaxed);
        busy_.store(false, std::memory_order_release);
        return true;
    }

    // On a solver thread: no lock, no allocation.
    const PairEntry *find(uintptr_t a, uintptr_t b) const
    {
        const PairTable *t = live_.load(std::memory_order_acquire);
        if (!t)
            return nullptr;
        if (b < a)
            std::swap(a, b);
        for (uint32_t i = 0; i < t->count; i++)
            if (t->e[i].a == a && t->e[i].b == b)
                return &t->e[i];
        return nullptr;
    }

private:
    struct Hold {
        std::atomic<bool> &f;
        explicit Hold(std::atomic<bool> &flag) : f(flag)
        {
            while (f.exchange(true, std::memory_order_acquire))
                std::this_thread::yield();
        }
        ~Hold() { f.store(false, std::memory_order_release); }
    };

    uint32_t index(uintptr_t a, uintptr_t b) const
    {
        uint32_t i = 0;
        while (i < master_.count && !(master_.e[i].a == a && master_.e[i].b == b))
            i++;
        return i;
    }

    PairTable master_, buffers_[2];
    uint32_t next_ = 0;
    std::atomic<const PairTable *> live_{nullptr};
    std::atomic<bool> busy_{false}, dirty_{false};
};

// Loose barrier props. The rope a loose piece hangs on (descriptor +0x188, distance mode +0x1a0 = 1) is 0.3 m for
// TecPro and 1.0 m for tyre walls, the only two values the game writes there, so the stock length tells the kind.
// Chain joints (TecPro neighbours, +0x1a0 = 0): linear limits at +0x20 (lower) and +0x30 (upper), rotation limit
// +0x144 and its K +0x14c, twist limit +0x160 and its K +0x168.
constexpr uintptr_t JOINT_REST = 0x188, JOINT_MODE = 0x1a0, JOINT_LIMIT_LO = 0x20, JOINT_LIMIT_HI = 0x30, JOINT_ROTATION = 0x144,
                    JOINT_ROTATION_K = 0x14c, JOINT_TWIST = 0x160, JOINT_TWIST_K = 0x168;
constexpr uintptr_t BREAKABLE_NAME = 0x28, BREAKABLE_ACTIVATION = 0xe8;
constexpr float STOCK_ROPE[SWOFTY_PROP_COUNT] = {0.3f, 1.0f};
constexpr float STOCK_ACTIVATION = 200.0f;

constexpr Range BREAKABLE_RANGES[SWOFTY_BREAKABLE_FIELD_COUNT] = {
    {1, 1e6f}, {0.05f, 10}, {0.1f, 10}, {0.1f, 10}, {0.1f, 10},
};

inline int prop_of_rope(float stock)
{
    for (int p = 0; p < int(SWOFTY_PROP_COUNT); p++)
        if (std::fabs(stock - STOCK_ROPE[p]) < 1e-4f)
            return p;
    return -1;
}

inline int prop_of_name(const char *name)
{
    if (!name)
        return -1;
    if (std::strstr(name, "tecpro"))
        return SWOFTY_PROP_TECPRO;
    if (std::strstr(name, "physical_tyres"))
        return SWOFTY_PROP_TYRE_WALL;
    return -1;
}

// What an addon set per prop kind; 0 means stock (every valid value is above 0).
class Breakables {
public:
    int set(uint32_t prop, uint32_t field, float value)
    {
        if (prop >= SWOFTY_PROP_COUNT || field >= SWOFTY_BREAKABLE_FIELD_COUNT ||
            (field >= SWOFTY_BREAKABLE_CHAIN_LINEAR_SCALE && prop != SWOFTY_PROP_TECPRO))
            return SWOFTY_ASSET_INVALID;
        if (value != 0 && (!std::isfinite(value) || value < BREAKABLE_RANGES[field].lo || value > BREAKABLE_RANGES[field].hi))
            return SWOFTY_ASSET_INVALID;
        v_[prop][field].store(value, std::memory_order_relaxed);
        return SWOFTY_ASSET_OK;
    }
    float get(uint32_t prop, uint32_t field) const
    {
        float v = v_[prop][field].load(std::memory_order_relaxed);
        if (v != 0)
            return v;
        if (field == SWOFTY_BREAKABLE_ACTIVATION_IMPULSE)
            return STOCK_ACTIVATION;
        return field == SWOFTY_BREAKABLE_ROPE_LENGTH ? STOCK_ROPE[prop] : 1.0f;
    }
    bool changed(uint32_t prop, uint32_t field) const { return v_[prop][field].load(std::memory_order_relaxed) != 0; }

private:
    std::atomic<float> v_[SWOFTY_PROP_COUNT][SWOFTY_BREAKABLE_FIELD_COUNT] = {};
};

// The last rope descriptor a thread rewrote: both rope sites reuse one descriptor over a loop, so a length the core
// wrote is still there at the next call and must not be read as a stock one.
struct RopeMemo {
    uintptr_t desc = 0;
    float wrote = 0;
    int prop = -1;
};

// The rope sites: the descriptor's stock rest length picks the prop kind and the set length replaces it.
inline bool apply_rope(const Breakables &b, uintptr_t desc, RopeMemo &memo)
{
    auto *rest = reinterpret_cast<float *>(desc + JOINT_REST);
    int prop = memo.desc == desc && *rest == memo.wrote ? memo.prop : prop_of_rope(*rest);
    if (prop < 0 || !b.changed(uint32_t(prop), SWOFTY_BREAKABLE_ROPE_LENGTH))
        return false;
    *rest = b.get(uint32_t(prop), SWOFTY_BREAKABLE_ROPE_LENGTH);
    memo = {desc, *rest, prop};
    return true;
}

// The chain site: scales the linear limits, the rotation and twist limits and their stiffness.
inline bool apply_chain(const Breakables &b, uintptr_t desc)
{
    constexpr uint32_t P = SWOFTY_PROP_TECPRO;
    bool any = false;
    if (b.changed(P, SWOFTY_BREAKABLE_CHAIN_LINEAR_SCALE)) {
        float k = b.get(P, SWOFTY_BREAKABLE_CHAIN_LINEAR_SCALE);
        for (uintptr_t at : {JOINT_LIMIT_LO, JOINT_LIMIT_HI})
            for (uintptr_t i = 0; i < 3; i++)
                reinterpret_cast<float *>(desc + at)[i] *= k;
        any = true;
    }
    if (b.changed(P, SWOFTY_BREAKABLE_CHAIN_ANGULAR_SCALE)) {
        float k = b.get(P, SWOFTY_BREAKABLE_CHAIN_ANGULAR_SCALE);
        *reinterpret_cast<float *>(desc + JOINT_ROTATION) *= k;
        *reinterpret_cast<float *>(desc + JOINT_TWIST) *= k;
        any = true;
    }
    if (b.changed(P, SWOFTY_BREAKABLE_CHAIN_STIFFNESS_SCALE)) {
        float k = b.get(P, SWOFTY_BREAKABLE_CHAIN_STIFFNESS_SCALE);
        *reinterpret_cast<float *>(desc + JOINT_ROTATION_K) *= k;
        *reinterpret_cast<float *>(desc + JOINT_TWIST_K) *= k;
        any = true;
    }
    return any;
}

// A Breakables component's activation impulse (comp+0xe8) is written only by Game_Breakable_ParseActivation and read
// by its contact callback on every contact, so a write after the parse holds for the component's life. Components
// are built again at each session load (Restart Session keeps them), so the parsed TecPro and tyre wall components
// are kept for the session and a later set reaches them. Plastic and polystyrene props copy the value into their geom
// at setup and are not among them.
struct ParsedProp {
    uintptr_t comp = 0, name = 0;
    int prop = -1;
    float stock = 0, value = 0;
};

// The component's world matrix is four rows of four floats from +0x150 with the position in the last: setup (vtable
// +0x38) copies it into each piece's geom and Game_Breakable_ActivateCore places the loose pieces with it. +0xf4 is
// set once ActivateCore has bound the component to a loose-copy slot.
constexpr uintptr_t BREAKABLE_POSITION = 0x180, BREAKABLE_ACTIVE = 0xf4;
constexpr uint32_t PROP_OTHER = SWOFTY_PROP_COUNT, PROP_KINDS = SWOFTY_PROP_COUNT + 1;
constexpr uint32_t MAX_PARSED_PROPS = 1024, MAX_OTHER_NAMES = 16;

template <class Read> bool position_of(uintptr_t comp, Read &&read, float (&pos)[3])
{
    return read(comp + BREAKABLE_POSITION, pos, sizeof pos);
}

inline uint32_t name_hash(const char *s)
{
    uint32_t h = 2166136261u;
    for (; s && *s; s++)
        h = (h ^ uint8_t(*s)) * 16777619u;
    return h;
}

struct Tally {
    uint32_t count = 0;
    float lo = 0, hi = 0;

    void add(float v)
    {
        lo = count && lo <= v ? lo : v;
        hi = count && hi >= v ? hi : v;
        count++;
    }
};

// One name among the components that are neither TecPro nor tyre wall: the first component with it and how many.
struct OtherName {
    uintptr_t comp = 0, name = 0;
    uint32_t hash = 0, count = 0;
};

class ParsedProps {
public:
    // Keeps one component; false when the session's list is full.
    bool remember(const ParsedProp &p)
    {
        for (uint32_t i = 0; i < n_; i++)
            if (p_[i].comp == p.comp) {
                p_[i] = p;
                return true;
            }
        if (n_ == MAX_PARSED_PROPS) {
            dropped_++;
            return false;
        }
        p_[n_++] = p;
        return true;
    }

    void saw(uint32_t kind, float impulse) { seen_[kind].add(impulse); }

    void saw_other(uintptr_t comp, uintptr_t name, uint32_t hash, float impulse)
    {
        seen_[PROP_OTHER].add(impulse);
        for (uint32_t i = 0; i < n_other_; i++)
            if (other_[i].hash == hash) {
                other_[i].count++;
                return;
            }
        if (n_other_ < MAX_OTHER_NAMES)
            other_[n_other_++] = {comp, name, hash, 1};
    }

    void refused() { refused_++; }

    // Writes value (0: each component's parsed value) into every kept component of a prop kind. A component is only
    // written while it still holds the name pointer and the value it had when last written, so one freed and reused
    // since is left alone and forgotten.
    template <class Read> uint32_t rewrite(uint32_t prop, float value, Read &&read)
    {
        uint32_t n = 0;
        for (uint32_t i = 0; i < n_; i++) {
            ParsedProp &p = p_[i];
            if (p.prop != int(prop))
                continue;
            uintptr_t name = 0;
            float now = 0;
            if (!read(p.comp + BREAKABLE_NAME, &name, sizeof name) || name != p.name ||
                !read(p.comp + BREAKABLE_ACTIVATION, &now, sizeof now) || std::memcmp(&now, &p.value, sizeof now)) {
                p.prop = -1;
                continue;
            }
            p.value = value != 0 ? value : p.stock;
            *reinterpret_cast<float *>(p.comp + BREAKABLE_ACTIVATION) = p.value;
            n++;
        }
        return n;
    }

    // The impulse each kept component of a kind holds now; one whose name pointer changed (freed since) is skipped.
    template <class Read> Tally in_force(uint32_t prop, Read &&read) const
    {
        Tally t;
        for (uint32_t i = 0; i < n_; i++) {
            float now = 0;
            if (p_[i].prop == int(prop) && holds(p_[i].comp, p_[i].name, read) &&
                read(p_[i].comp + BREAKABLE_ACTIVATION, &now, sizeof now))
                t.add(now);
        }
        return t;
    }

    // Hands the first max kept components that still hold their name to emit(component, placed, position, impulse);
    // placed is false when the position could not be read.
    template <class Read, class Emit> uint32_t pieces(uint32_t max, Read &&read, Emit &&emit) const
    {
        uint32_t n = 0;
        for (uint32_t i = 0; i < n_ && n < max; i++) {
            const ParsedProp &p = p_[i];
            float pos[3] = {}, now = 0;
            if (p.prop < 0 || !holds(p.comp, p.name, read) || !read(p.comp + BREAKABLE_ACTIVATION, &now, sizeof now))
                continue;
            bool placed = position_of(p.comp, read, pos);
            emit(p, placed, pos, now);
            n++;
        }
        return n;
    }

    template <class Read> static bool holds(uintptr_t comp, uintptr_t name, Read &&read)
    {
        uintptr_t now = 0;
        return read(comp + BREAKABLE_NAME, &now, sizeof now) && now == name;
    }

    void clear()
    {
        n_ = n_other_ = refused_ = dropped_ = 0;
        for (Tally &t : seen_)
            t = {};
    }
    uint32_t count() const { return n_; }
    const Tally &seen(uint32_t kind) const { return seen_[kind]; }
    uint32_t refusals() const { return refused_; }
    uint32_t dropped() const { return dropped_; }
    uint32_t others() const { return n_other_; }
    const OtherName &other(uint32_t i) const { return other_[i]; }

private:
    ParsedProp p_[MAX_PARSED_PROPS];
    OtherName other_[MAX_OTHER_NAMES];
    Tally seen_[PROP_KINDS];
    uint32_t n_ = 0, n_other_ = 0, refused_ = 0, dropped_ = 0;
};

// After Game_Breakable_ParseActivation(comp, props) returned 0 (a non-zero return left the fields untouched): a
// TecPro or tyre wall component (by the name at [comp+0x28]) takes the set impulse and is kept for later sets; any
// other is only counted. name_of(address) gives the name string at an address.
template <class Read, class NameOf>
bool parsed_activation(const Breakables &b, ParsedProps &props, int parsed, uintptr_t comp, Read &&read, NameOf &&name_of)
{
    uintptr_t name = 0;
    float stock = 0;
    if (parsed != 0 && comp)
        props.refused();
    if (parsed != 0 || !comp || !read_ptr(comp + BREAKABLE_NAME, read, name) ||
        !read(comp + BREAKABLE_ACTIVATION, &stock, sizeof stock))
        return false;
    const char *text = name_of(name);
    int prop = prop_of_name(text);
    if (prop < 0) {
        props.saw_other(comp, name, name_hash(text), stock);
        return false;
    }
    float value = stock;
    if (b.changed(uint32_t(prop), SWOFTY_BREAKABLE_ACTIVATION_IMPULSE)) {
        value = b.get(uint32_t(prop), SWOFTY_BREAKABLE_ACTIVATION_IMPULSE);
        *reinterpret_cast<float *>(comp + BREAKABLE_ACTIVATION) = value;
    }
    props.saw(uint32_t(prop), value);
    props.remember({comp, name, prop, stock, value});
    return true;
}

// The contact report Game_Breakable_OnContact(report, ?, ?, comp) gets: the two sides' material records at +0x10
// and +0x18 (each with its code at +0) and the impulse at +0x50, which wakes the component at comp+0xe8 or more.
constexpr uintptr_t REPORT_MATERIAL_A = 0x10, REPORT_MATERIAL_B = 0x18, REPORT_IMPULSE = 0x50;

// One component Game_Breakable_ActivateCore(comp, mode, ?) woke. mode 1 is OnContact's group 0x17 path, which skips
// the impulse test; impulse is NaN and the codes 0 when no contact report was in flight on the thread.
struct Woken {
    uintptr_t comp = 0;
    float impulse = 0;
    uint32_t material_a = 0, material_b = 0;
    bool forced = false, took = false;
};

// Reads the report as the game handed it, on the thread that runs the contact.
inline Woken woken(uintptr_t comp, uintptr_t mode, bool took, uintptr_t report)
{
    Woken w{comp, NAN, 0, 0, (mode & 0xff) != 0, took};
    if (!report)
        return w;
    w.impulse = *reinterpret_cast<const float *>(report + REPORT_IMPULSE);
    if (auto *a = *reinterpret_cast<const uint32_t *const *>(report + REPORT_MATERIAL_A))
        w.material_a = *a;
    if (auto *b = *reinterpret_cast<const uint32_t *const *>(report + REPORT_MATERIAL_B))
        w.material_b = *b;
    return w;
}

constexpr uint32_t WOKEN_LOGGED = 20;

// The first WOKEN_LOGGED components woken in a session, written by the physics thread that woke them and handed out
// once each on another thread; the rest are only counted. One thread at a time drains or resets.
class WokenLog {
public:
    void add(const Woken &w)
    {
        uint32_t i = n_.fetch_add(1, std::memory_order_relaxed);
        if (i >= WOKEN_LOGGED)
            return;
        Slot &s = s_[i];
        s.comp.store(w.comp, std::memory_order_relaxed);
        s.impulse.store(w.impulse, std::memory_order_relaxed);
        s.material_a.store(w.material_a, std::memory_order_relaxed);
        s.material_b.store(w.material_b, std::memory_order_relaxed);
        s.flags.store(uint8_t(w.forced) | uint8_t(w.took) << 1, std::memory_order_relaxed);
        s.ready.store(true, std::memory_order_release);
    }

    bool pending() const
    {
        uint32_t n = n_.load(std::memory_order_relaxed);
        return next_.load(std::memory_order_relaxed) < (n < WOKEN_LOGGED ? n : WOKEN_LOGGED);
    }

    // emit(woken, nth from 1) for each filled slot not handed out yet, in order; stops at one still being written.
    template <class Emit> uint32_t drain(Emit &&emit)
    {
        uint32_t i = next_.load(std::memory_order_relaxed), from = i;
        for (; i < WOKEN_LOGGED && s_[i].ready.load(std::memory_order_acquire); i++) {
            const Slot &s = s_[i];
            uint8_t f = s.flags.load(std::memory_order_relaxed);
            emit(Woken{s.comp.load(std::memory_order_relaxed), s.impulse.load(std::memory_order_relaxed),
                       s.material_a.load(std::memory_order_relaxed), s.material_b.load(std::memory_order_relaxed), (f & 1) != 0,
                       (f & 2) != 0},
                 i + 1);
        }
        next_.store(i, std::memory_order_relaxed);
        return i - from;
    }

    // The session's count; the log starts again.
    uint32_t reset()
    {
        for (Slot &s : s_)
            s.ready.store(false, std::memory_order_relaxed);
        next_.store(0, std::memory_order_relaxed);
        return n_.exchange(0, std::memory_order_relaxed);
    }

private:
    struct Slot {
        std::atomic<uintptr_t> comp{0};
        std::atomic<float> impulse{0};
        std::atomic<uint32_t> material_a{0}, material_b{0};
        std::atomic<uint8_t> flags{0};
        std::atomic<bool> ready{false};
    };
    Slot s_[WOKEN_LOGGED];
    std::atomic<uint32_t> n_{0}, next_{0};
};

// The session's contacts on barrier components and the hardest one, with the impulse its component needed.
class Touches {
public:
    struct Taken {
        uint32_t count = 0;
        float hardest = 0, needed = 0;
    };

    void add(float impulse, float needed)
    {
        n_.fetch_add(1, std::memory_order_relaxed);
        float h = hardest_.load(std::memory_order_relaxed);
        while (impulse > h && !hardest_.compare_exchange_weak(h, impulse, std::memory_order_relaxed)) {
        }
        if (impulse > h)
            needed_.store(needed, std::memory_order_relaxed);
    }

    Taken take()
    {
        return {n_.exchange(0, std::memory_order_relaxed), hardest_.exchange(0, std::memory_order_relaxed),
                needed_.exchange(0, std::memory_order_relaxed)};
    }

private:
    std::atomic<uint32_t> n_{0};
    std::atomic<float> hardest_{0}, needed_{0};
};

// Joints made at one kind of site in a session and how many of them the core rewrote.
class JointTally {
public:
    void add(bool rewrote)
    {
        made_.fetch_add(1, std::memory_order_relaxed);
        if (rewrote)
            rewrote_.fetch_add(1, std::memory_order_relaxed);
    }

    std::pair<uint32_t, uint32_t> take()
    {
        return {made_.exchange(0, std::memory_order_relaxed), rewrote_.exchange(0, std::memory_order_relaxed)};
    }

private:
    std::atomic<uint32_t> made_{0}, rewrote_{0};
};

// The car collision effects manager (CarCollisionVfx), [module +0xe0], taken from Game_RacingVehicles_Initialise's
// object after it returns. +0x5a0 is the slide speed above which a scrape effect spawns, +0x5a4 the seconds between
// one car's scrape effects; Initialise copies both from constants (1.0, 0.2) when it builds the manager, and nothing
// else writes them.
constexpr uintptr_t VFX_FIELDS[SWOFTY_COLLISION_VFX_FIELD_COUNT] = {0x5a0, 0x5a4};
constexpr Range VFX_RANGES[SWOFTY_COLLISION_VFX_FIELD_COUNT] = {{0, 100}, {0, 10}};

template <class Read> uintptr_t vfx_manager(uintptr_t module, Read &&read)
{
    uintptr_t mgr;
    return module && read_ptr(module + MODULE_VFX, read, mgr) ? mgr : 0;
}

inline bool vfx_valid(uint32_t field, float value)
{
    return field < SWOFTY_COLLISION_VFX_FIELD_COUNT && std::isfinite(value) && value >= VFX_RANGES[field].lo &&
           value <= VFX_RANGES[field].hi;
}

// Rigid-body (RigidBodyPT) and constraint (ConstraintPT) templates. Game_Read_PhysicsWorldConfig(module) creates the
// template library at module+0x38; its Template * vector is at +0x38..+0x40 and each template's name (31 chars at
// most) at +8, which Game_PhysicsObjects_LoadResource matches with strcmp. Ne_PhysDeform_BuildTyreWallSoftBody copies
// the fields below into each prop body and joint descriptor as the track's props are built.
constexpr uintptr_t MODULE_TEMPLATES = 0x38, LIBRARY_TEMPLATES = 0x38, TEMPLATE_NAME = 0x8;
constexpr uint32_t TEMPLATE_NAME_BYTES = 32, MAX_TEMPLATES = 4096, MAX_TEMPLATE_SETS = 32, TEMPLATE_FIELDS_MAX = 10;
constexpr float NO_LIMIT = 1.9e19f;

struct TemplateField {
    uintptr_t at;
    Range range;
    const char *name;
};

constexpr TemplateField BODY_FIELDS[SWOFTY_BODY_FIELD_COUNT] = {
    {0x90, {0.01f, NO_LIMIT}, "maxLinSpeed"}, {0x30, {0.01f, NO_LIMIT}, "maxAngVelX"}, {0x34, {0.01f, NO_LIMIT}, "maxAngVelY"},
    {0x38, {0.01f, NO_LIMIT}, "maxAngVelZ"},  {0x94, {0, 100}, "linDamping"},          {0x40, {0, 100}, "angDamping.x"},
    {0x44, {0, 100}, "angDamping.y"},         {0x48, {0, 100}, "angDamping.z"},
};
constexpr TemplateField JOINT_FIELDS[SWOFTY_JOINT_FIELD_COUNT] = {
    {0xb4, {1, NO_LIMIT}, "breakLinearImpulse"}, {0xb8, {1, NO_LIMIT}, "breakAngularImpulse"},
    {0x8c, {0, 3.1416f}, "rotationLimitAngle"},  {0xa4, {0, 3.1416f}, "twistLimitAngle"},
    {0x30, {-10, 10}, "linearLimitAABBMin.x"},   {0x34, {-10, 10}, "linearLimitAABBMin.y"},
    {0x38, {-10, 10}, "linearLimitAABBMin.z"},   {0x40, {-10, 10}, "linearLimitAABBMax.x"},
    {0x44, {-10, 10}, "linearLimitAABBMax.y"},   {0x48, {-10, 10}, "linearLimitAABBMax.z"},
};
constexpr uint32_t TEMPLATE_FIELD_COUNT[SWOFTY_TEMPLATE_KIND_COUNT] = {SWOFTY_BODY_FIELD_COUNT, SWOFTY_JOINT_FIELD_COUNT};
constexpr const char *TEMPLATE_CLASS[SWOFTY_TEMPLATE_KIND_COUNT] = {"RigidBodyPT", "ConstraintPT"};

inline const TemplateField *template_field(uint32_t kind, uint32_t field)
{
    if (kind >= SWOFTY_TEMPLATE_KIND_COUNT || field >= TEMPLATE_FIELD_COUNT[kind])
        return nullptr;
    return kind == SWOFTY_TEMPLATE_RIGID_BODY ? &BODY_FIELDS[field] : &JOINT_FIELDS[field];
}

inline bool template_value_ok(uint32_t kind, uint32_t field, float value)
{
    const TemplateField *f = template_field(kind, field);
    return f && std::isfinite(value) && value >= f->range.lo && value <= f->range.hi;
}

inline bool template_name_ok(const char *name) { return name && name[0] && std::strlen(name) < TEMPLATE_NAME_BYTES; }

// A template's class: the game names it in the string the compiler places right before its vtable ("RigidBodyPT",
// then up to 16 zero bytes to the aligned vtable, on both builds read). -1 when neither.
template <class Read> int template_kind(uintptr_t tmpl, Read &&read)
{
    uintptr_t vt = 0;
    char before[32] = {};
    if (!read_ptr(tmpl, read, vt) || vt < sizeof before || !read(vt - sizeof before, before, sizeof before))
        return -1;
    int end = int(sizeof before) - 1;
    while (end >= 0 && !before[end])
        end--;
    if (end < 0 || int(sizeof before) - 1 - end > 16)
        return -1;
    for (uint32_t k = 0; k < SWOFTY_TEMPLATE_KIND_COUNT; k++) {
        int n = int(std::strlen(TEMPLATE_CLASS[k])), from = end + 1 - n;
        if (from >= 1 && !before[from - 1] && !std::memcmp(before + from, TEMPLATE_CLASS[k], size_t(n)))
            return int(k);
    }
    return -1;
}

// Finds a template of a kind by name: SWOFTY_ASSET_OK, SWOFTY_ASSET_LATE while the library is missing or has no
// templates yet, SWOFTY_ASSET_INVALID when the parsed library has no such name of that kind.
template <class Read> int find_template(uintptr_t module, uint32_t kind, const char *name, Read &&read, uintptr_t &out)
{
    uintptr_t lib = 0, begin = 0, end = 0;
    if (!module || !read_ptr(module + MODULE_TEMPLATES, read, lib) || !read(lib + LIBRARY_TEMPLATES, &begin, sizeof begin) ||
        !read(lib + LIBRARY_TEMPLATES + 8, &end, sizeof end) || !begin || end <= begin || (end - begin) % 8 ||
        (end - begin) / 8 > MAX_TEMPLATES)
        return SWOFTY_ASSET_LATE;
    for (uintptr_t at = begin; at < end; at += 8) {
        uintptr_t t = 0;
        char have[TEMPLATE_NAME_BYTES];
        if (!read_ptr(at, read, t) || !read(t + TEMPLATE_NAME, have, sizeof have) ||
            std::memchr(have, 0, sizeof have) == nullptr || std::strcmp(have, name))
            continue;
        if (template_kind(t, read) != int(kind))
            return SWOFTY_ASSET_INVALID;
        out = t;
        return SWOFTY_ASSET_OK;
    }
    return SWOFTY_ASSET_INVALID;
}

// The templates addons set: the value of each set field and the stock value the core found before its first write.
class TemplateSets {
public:
    struct Entry {
        char name[TEMPLATE_NAME_BYTES] = {};
        uint32_t kind = 0, mask = 0, saved = 0;
        uintptr_t at = 0;
        float value[TEMPLATE_FIELDS_MAX] = {}, stock[TEMPLATE_FIELDS_MAX] = {};
    };

    int set(uint32_t kind, const char *name, uint32_t field, float value)
    {
        if (!template_name_ok(name) || !template_value_ok(kind, field, value))
            return SWOFTY_ASSET_INVALID;
        Entry *e = find(kind, name);
        if (!e) {
            if (n_ == MAX_TEMPLATE_SETS)
                return SWOFTY_REFUSED;
            e = &e_[n_++];
            *e = {};
            std::memcpy(e->name, name, std::strlen(name) + 1);
            e->kind = kind;
        }
        e->mask |= 1u << field;
        e->value[field] = value;
        return SWOFTY_ASSET_OK;
    }

    bool get(uint32_t kind, const char *name, uint32_t field, float &value) const
    {
        int i = index(kind, name);
        if (i < 0 || field >= TEMPLATE_FIELDS_MAX || !(e_[i].mask & 1u << field))
            return false;
        value = e_[i].value[field];
        return true;
    }

    // Writes every set field into its template (found by name under module), saving the stock value first. A template
    // found at a new address has its stock read again. missing(entry, why) hears of each one not written.
    template <class Read, class Write, class Missing>
    uint32_t apply(uintptr_t module, Read &&read, Write &&write, Missing &&missing)
    {
        uint32_t n = 0;
        for (uint32_t i = 0; i < n_; i++) {
            Entry &e = e_[i];
            uintptr_t at = 0;
            int found = find_template(module, e.kind, e.name, read, at);
            if (found != SWOFTY_ASSET_OK) {
                missing(e, found);
                continue;
            }
            if (at != e.at)
                e.at = at, e.saved = 0;
            for (uint32_t f = 0; f < TEMPLATE_FIELD_COUNT[e.kind]; f++) {
                if (!(e.mask & 1u << f))
                    continue;
                uintptr_t to = at + template_field(e.kind, f)->at;
                if (!(e.saved & 1u << f)) {
                    if (!read(to, &e.stock[f], sizeof(float)))
                        continue;
                    e.saved |= 1u << f;
                }
                write(to, e.value[f]);
            }
            n++;
        }
        return n;
    }

    // Drops the set fields (every one with SWOFTY_TEMPLATE_ALL_FIELDS) and writes their saved stock values back while
    // the template is still where the core wrote it.
    template <class Read, class Write>
    int reset(uintptr_t module, uint32_t kind, const char *name, uint32_t field, Read &&read, Write &&write)
    {
        if (!template_name_ok(name) || kind >= SWOFTY_TEMPLATE_KIND_COUNT ||
            (field != SWOFTY_TEMPLATE_ALL_FIELDS && field >= TEMPLATE_FIELD_COUNT[kind]))
            return SWOFTY_ASSET_INVALID;
        Entry *e = find(kind, name);
        if (!e)
            return SWOFTY_ASSET_OK;
        restore(*e, module, field == SWOFTY_TEMPLATE_ALL_FIELDS ? ~0u : 1u << field, read, write);
        if (!e->mask)
            *e = e_[--n_];
        return SWOFTY_ASSET_OK;
    }

    template <class Read, class Write> void reset_all(uintptr_t module, Read &&read, Write &&write)
    {
        for (uint32_t i = 0; i < n_; i++)
            restore(e_[i], module, ~0u, read, write);
        n_ = 0;
    }

    uint32_t count() const { return n_; }
    const Entry &entry(uint32_t i) const { return e_[i]; }

private:
    int index(uint32_t kind, const char *name) const
    {
        for (uint32_t i = 0; i < n_; i++)
            if (e_[i].kind == kind && name && !std::strcmp(e_[i].name, name))
                return int(i);
        return -1;
    }
    Entry *find(uint32_t kind, const char *name)
    {
        int i = index(kind, name);
        return i < 0 ? nullptr : &e_[i];
    }

    template <class Read, class Write> void restore(Entry &e, uintptr_t module, uint32_t fields, Read &&read, Write &&write)
    {
        uintptr_t at = 0;
        bool here = e.at && find_template(module, e.kind, e.name, read, at) == SWOFTY_ASSET_OK && at == e.at;
        for (uint32_t f = 0; f < TEMPLATE_FIELD_COUNT[e.kind]; f++) {
            if (!(fields & e.mask & 1u << f))
                continue;
            if (here && e.saved & 1u << f)
                write(at + template_field(e.kind, f)->at, e.stock[f]);
            e.mask &= ~(1u << f);
            e.saved &= ~(1u << f);
        }
    }

    Entry e_[MAX_TEMPLATE_SETS];
    uint32_t n_ = 0;
};

}
