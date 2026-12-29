// Host unit test of career.looks (native/f1m/core/looks.cpp) over a fake game: a name pool, an object array, classes
// with their properties, class default objects, archetypes and instances in plain memory, and a ProcessEvent that
// answers Conv_StringToName and LoadAsset_Blocking. Covers the writes of a look set (soft paths, object pointers,
// class defaults and archetypes of a class and its subclasses, a class loaded on demand), the refusals (a path outside
// /Game/Swofty/Seasons, a live car), the failures that leave everything stock, and the restore that puts back exactly
// the stock bytes. The soft paths writes walk a pit crew item list laid out as the game's (structs, arrays, map values) and
// put each stock material path they name back at the restore and the career unload.
#include <algorithm>
#include <chrono>
#include <cstring>
#include <deque>
#include <functional>
#include <map>
#include <memory>
#include <set>
#include <string>
#include <vector>

#include <swofty/json.hpp>

#include "capabilities.hpp"
#include "looks.hpp"
#include "sites.hpp"
#include "ue.hpp"

#include "check.hpp"

using check::expect;
using check::has;
using namespace f1m;

namespace {

constexpr uintptr_t PE = 0x7000, TRYLOAD = 0x7100;

struct World final : Platform {
    std::deque<std::vector<uint8_t>> blobs;
    std::vector<std::pair<uintptr_t, size_t>> mem;
    std::map<std::string, uint32_t> names;
    std::vector<uintptr_t> items;
    std::vector<uint8_t> *pool = nullptr, *block = nullptr, *arr = nullptr, *chunk = nullptr, *chunks = nullptr;
    uint32_t cursor = 0;
    uintptr_t cls_class = 0, cls_function = 0, field_struct = 0, field_object = 0, field_str = 0, field_soft = 0, field_map = 0,
              field_enum = 0;
    std::map<std::string, uintptr_t> assets;
    std::map<std::string, std::function<void()>> on_load;
    uintptr_t conv = 0, conv_cdo = 0, load = 0, load_cdo = 0;
    int fail_write_at = -1, writes = 0, calls = 0, tryloads = 0;
    std::vector<std::pair<uintptr_t, size_t>> written;
    bool break_load = false;

    bool call4(uintptr_t, uintptr_t, uintptr_t, uintptr_t, uintptr_t, uintptr_t *) override { return false; }
    bool call_float(uintptr_t, uintptr_t, float, uintptr_t *) override { return false; }
    bool call_float3(uintptr_t, uintptr_t, uintptr_t, float, uintptr_t, uintptr_t *) override { return false; }
    bool call6(uintptr_t, const std::array<uintptr_t, 6> &, uintptr_t *) override { return false; }
    uint32_t thread_id() override { return 0; }

    uintptr_t alloc(size_t n)
    {
        blobs.emplace_back(n, 0);
        auto at = reinterpret_cast<uintptr_t>(blobs.back().data());
        mem.emplace_back(at, n);
        return at;
    }
    bool mapped(uintptr_t at, size_t n) const
    {
        for (const auto &[lo, size] : mem)
            if (at >= lo && at - lo <= size && size - (at - lo) >= n)
                return true;
        return false;
    }
    bool read(uintptr_t at, void *out, size_t n) override
    {
        if (!mapped(at, n))
            return false;
        std::memcpy(out, reinterpret_cast<const void *>(at), n);
        return true;
    }
    bool write(uintptr_t at, const void *in, size_t n) override
    {
        if (!mapped(at, n) || writes++ == fail_write_at)
            return false;
        std::memcpy(reinterpret_cast<void *>(at), in, n);
        written.emplace_back(at, n);
        return true;
    }
    bool touched_instance() const
    {
        for (uintptr_t o : items) {
            uint32_t flags = 0;
            std::memcpy(&flags, reinterpret_cast<const void *>(o + ue::OBJ_FLAGS), 4);
            if (flags & (ue::RF_CLASS_DEFAULT | ue::RF_ARCHETYPE))
                continue;
            for (const auto &[at, n] : written)
                if (at < o + 0x200 && at + n > o)
                    return true;
        }
        return false;
    }
    bool call(uintptr_t fn, uintptr_t obj, uintptr_t func, uintptr_t parms, uintptr_t *ret) override;
    bool try_lock(uintptr_t) override { return true; }
    void unlock(uintptr_t) override {}
    std::string hook(Hook, uintptr_t, uintptr_t, bool) override { return {}; }

    template <class T> void set(uintptr_t at, T v) { std::memcpy(reinterpret_cast<void *>(at), &v, sizeof v); }
    template <class T> T get(uintptr_t at) const
    {
        T v;
        std::memcpy(&v, reinterpret_cast<const void *>(at), sizeof v);
        return v;
    }

    uint32_t name(const std::string &text)
    {
        auto it = names.find(text);
        if (it != names.end())
            return it->second;
        uint32_t off = cursor;
        set<uint16_t>(reinterpret_cast<uintptr_t>(block->data()) + off, static_cast<uint16_t>(text.size() << 6));
        std::memcpy(block->data() + off + 2, text.data(), text.size());
        cursor += static_cast<uint32_t>((2 + text.size() + 1) & ~size_t(1));
        return names[text] = off / 2;
    }

    World()
    {
        uintptr_t pool_at = alloc(0x100), block_at = alloc(0x20000), arr_at = alloc(0x40), chunk_at = alloc(0x18 * 4096),
                  chunks_at = alloc(8);
        (void)pool_at;
        (void)arr_at;
        pool = &blobs[0];
        block = &blobs[1];
        arr = &blobs[2];
        chunk = &blobs[3];
        chunks = &blobs[4];
        set<uintptr_t>(pool_at + ue::POOL_BLOCKS, block_at);
        set<uintptr_t>(chunks_at, chunk_at);
        set<uintptr_t>(arr_at + ue::ARRAY_OBJECTS, chunks_at);
        name("None");
        cls_class = object(0, "Class");
        set<uintptr_t>(cls_class + ue::OBJ_CLASS, cls_class);
        cls_function = object(0, "Function");
        uintptr_t fc_struct = alloc(0x20), fc_object = alloc(0x20), fc_str = alloc(0x20), fc_soft = alloc(0x20),
                  fc_map = alloc(0x20), fc_enum = alloc(0x20);
        set<uint32_t>(fc_struct, name("StructProperty"));
        set<uint32_t>(fc_object, name("ObjectProperty"));
        set<uint32_t>(fc_str, name("StrProperty"));
        set<uint32_t>(fc_soft, name("SoftObjectProperty"));
        set<uint32_t>(fc_map, name("MapProperty"));
        set<uint32_t>(fc_enum, name("EnumProperty"));
        field_map = fc_map;
        field_enum = fc_enum;
        field_struct = fc_struct;
        field_object = fc_object;
        field_str = fc_str;
        field_soft = fc_soft;
        conv_setup();
    }

    uintptr_t pool_addr() const { return reinterpret_cast<uintptr_t>(pool->data()); }
    uintptr_t array_addr() const { return reinterpret_cast<uintptr_t>(arr->data()); }

    uintptr_t object(uintptr_t cls, const std::string &nm, uint32_t flags = 0, uintptr_t outer = 0, uintptr_t super = 0)
    {
        uintptr_t o = alloc(0x200);
        set<uint32_t>(o + ue::OBJ_FLAGS, flags);
        set<uintptr_t>(o + ue::OBJ_CLASS, cls);
        set<uint32_t>(o + ue::OBJ_NAME, name(nm));
        set<uintptr_t>(o + ue::OBJ_OUTER, outer);
        set<uintptr_t>(o + ue::STRUCT_SUPER, super);
        auto n = static_cast<uint32_t>(items.size());
        set<int32_t>(o + ue::OBJ_INDEX, static_cast<int32_t>(n));
        set<int32_t>(reinterpret_cast<uintptr_t>(chunk->data()) + n * ue::ITEM_SIZE + ue::ITEM_SERIAL, 7);
        items.push_back(o);
        set<uintptr_t>(reinterpret_cast<uintptr_t>(chunk->data()) + n * ue::ITEM_SIZE, o);
        set<int32_t>(array_addr() + ue::ARRAY_COUNT, static_cast<int32_t>(items.size()));
        return o;
    }
    void item_cluster(uintptr_t o, int32_t v)
    {
        for (size_t i = 0; i < items.size(); i++)
            if (items[i] == o)
                set<int32_t>(reinterpret_cast<uintptr_t>(chunk->data()) + i * ue::ITEM_SIZE + ue::ITEM_CLUSTER, v);
    }
    void item_flags(uintptr_t o, uint32_t f)
    {
        for (size_t i = 0; i < items.size(); i++)
            if (items[i] == o)
                set<uint32_t>(reinterpret_cast<uintptr_t>(chunk->data()) + i * ue::ITEM_SIZE + ue::ITEM_FLAGS, f);
    }
    void first_gc(int32_t index) { set<int32_t>(array_addr() + ue::ARRAY_FIRST_GC, index); }
    uintptr_t cls(const std::string &nm, uintptr_t super = 0) { return object(cls_class, nm, 0, 0, super); }
    uintptr_t prop(uintptr_t owner, const std::string &nm, uintptr_t fclass, uint32_t offset, uint32_t size, uintptr_t inner = 0)
    {
        uintptr_t f = alloc(0xa0);
        set<uintptr_t>(f + ue::FIELD_CLASS, fclass);
        set<uint32_t>(f + ue::FIELD_NAME, name(nm));
        set<uint32_t>(f + ue::PROP_ELEMENT_SIZE, size);
        set<uint32_t>(f + ue::PROP_OFFSET, offset);
        set<uintptr_t>(f + ue::PROP_INNER, inner);
        set<uintptr_t>(f + ue::FIELD_NEXT, get<uintptr_t>(owner + ue::STRUCT_CHILD_PROPS));
        set<uintptr_t>(owner + ue::STRUCT_CHILD_PROPS, f);
        return f;
    }
    uintptr_t cdo(uintptr_t c, uint32_t flags = ue::RF_CLASS_DEFAULT)
    {
        return object(c, "Default__" + std::string(nm_of(c)), flags);
    }
    std::string nm_of(uintptr_t o) { return Reflection(*this, array_addr(), pool_addr()).object_name(o); }
    uintptr_t pkg_class = 0;
    uintptr_t asset(const std::string &path, const std::string &nm, uintptr_t c = 0)
    {
        if (!pkg_class)
            pkg_class = cls("Package");
        uintptr_t pkg = object(pkg_class, path.substr(0, path.find('.')));
        uintptr_t o = object(c, nm, 0, pkg);
        assets[path] = o;
        return o;
    }
    void team_map(uintptr_t owner)
    {
        uintptr_t key = alloc(0xa0), value = alloc(0xa0);
        set<uintptr_t>(key + ue::FIELD_CLASS, field_enum);
        set<uint32_t>(key + ue::PROP_ELEMENT_SIZE, 1);
        set<uintptr_t>(value + ue::FIELD_CLASS, field_soft);
        set<uint32_t>(value + ue::PROP_ELEMENT_SIZE, 48);
        set<uint32_t>(value + ue::PROP_OFFSET, 8);
        uintptr_t f = prop(owner, "TeamsToMaterialsMap", field_map, 0x30, ue::MAP_SIZE, key);
        set<uintptr_t>(f + ue::PROP_MAP_VALUE, value);
    }
    struct Value {
        uint8_t key;
        std::string package, asset;
    };
    void fill_map(uintptr_t da, const std::vector<Value> &values, uint32_t free_slots = 0)
    {
        uint32_t n = static_cast<uint32_t>(values.size()) + free_slots;
        uintptr_t data = alloc(64 * n);
        uint32_t bits = 0;
        for (uint32_t i = 0, v = 0; i < n; i++) {
            if (i % 2 == 1 && i / 2 < free_slots)
                continue;
            const Value &x = values[v++];
            set<uint8_t>(data + i * 64, x.key);
            set<uint32_t>(data + i * 64 + 8 + 16, name(x.package));
            set<uint32_t>(data + i * 64 + 8 + 24, name(x.asset));
            bits |= 1u << i;
        }
        set<uintptr_t>(da + 0x30 + ue::MAP_DATA, data);
        set<int32_t>(da + 0x30 + ue::MAP_NUM, static_cast<int32_t>(n));
        set<int32_t>(da + 0x30 + ue::MAP_NUM + 4, static_cast<int32_t>(n));
        set<uint32_t>(da + 0x30 + ue::MAP_BITS_INLINE, bits);
        set<int32_t>(da + 0x30 + ue::MAP_BITS_NUM, static_cast<int32_t>(n));
    }
    uintptr_t map_value(uintptr_t da, uint8_t key)
    {
        uintptr_t data = get<uintptr_t>(da + 0x30 + ue::MAP_DATA);
        int32_t n = get<int32_t>(da + 0x30 + ue::MAP_NUM);
        uint32_t bits = get<uint32_t>(da + 0x30 + ue::MAP_BITS_INLINE);
        for (int32_t i = 0; i < n; i++)
            if ((bits >> i & 1) && get<uint8_t>(data + i * 64) == key)
                return data + i * 64 + 8;
        return 0;
    }
    std::string map_text(uintptr_t da, uint8_t key)
    {
        uintptr_t v = map_value(da, key);
        return v ? text_of(get<uint32_t>(v + 16)) + "." + text_of(get<uint32_t>(v + 24)) : std::string("(none)");
    }
    void free_object(uintptr_t o)
    {
        for (size_t i = 0; i < items.size(); i++)
            if (items[i] == o)
                set<uintptr_t>(reinterpret_cast<uintptr_t>(chunk->data()) + i * ue::ITEM_SIZE, uintptr_t(0));
    }

    struct Layout {
        uint32_t in_off = 0, rv_off = 16;
    };
    void conv_setup()
    {
        uintptr_t lib_s = cls("KismetStringLibrary"), lib_y = cls("KismetSystemLibrary");
        conv_cdo = object(lib_s, "Default__KismetStringLibrary", ue::RF_CLASS_DEFAULT);
        load_cdo = object(lib_y, "Default__KismetSystemLibrary", ue::RF_CLASS_DEFAULT);
        conv = object(cls_function, "Conv_StringToName", 0, lib_s);
        load = object(cls_function, "LoadAsset_Blocking", 0, lib_y);
        prop(conv, "InString", field_str, 0, 16);
        prop(conv, "ReturnValue", field_struct, 16, 8);
        set<uint32_t>(conv + ue::STRUCT_PROPS_SIZE, 24);
        prop(load, "Asset", field_soft, 0, 48);
        prop(load, "ReturnValue", field_object, 48, 8);
        set<uint32_t>(load + ue::STRUCT_PROPS_SIZE, 56);
    }
    std::string text_of(uint32_t index) { return Reflection(*this, array_addr(), pool_addr()).name(index); }
};

bool World::call(uintptr_t fn, uintptr_t path, uintptr_t func, uintptr_t parms, uintptr_t *ret)
{
    if (fn == TRYLOAD) {
        tryloads++;
        auto it = assets.find(text_of(get<uint32_t>(path)) + "." + text_of(get<uint32_t>(path + 8)));
        *ret = it == assets.end() ? 0 : it->second;
        return true;
    }
    if (fn != PE)
        return false;
    calls++;
    *ret = 0;
    if (func == conv) {
        auto data = get<uintptr_t>(parms);
        auto num = get<int32_t>(parms + 8);
        std::string s;
        for (int32_t i = 0; i + 1 < num; i++)
            s.push_back(static_cast<char>(get<char16_t>(data + i * 2)));
        set<uint32_t>(parms + 16, name(s));
        return true;
    }
    if (func == load) {
        if (break_load)
            return false;
        std::string path = text_of(get<uint32_t>(parms + 16)) + "." + text_of(get<uint32_t>(parms + 24));
        if (auto cb = on_load.find(path); cb != on_load.end()) {
            cb->second();
            on_load.erase(cb);
        }
        auto it = assets.find(path);
        set<uintptr_t>(parms + 48, it == assets.end() ? 0 : it->second);
        return true;
    }
    return false;
}

const char *CAR = "/Game/Swofty/Seasons/2021/Cars/DA_CarDataAsset.DA_CarDataAsset";
const char *MAT = "/Game/Swofty/Seasons/2021/Cars/DA_CarTeamMaterial.DA_CarTeamMaterial";
const char *WHEEL = "/Game/Swofty/Seasons/2021/Cars/DA_CarTeamMaterial_FrontRight.DA_CarTeamMaterial_FrontRight";

std::chrono::steady_clock::time_point still_clock() { return {}; }

struct Scene {
    World w;
    uintptr_t car_actor, bp_car, ui_car, controller_bp, wheel_bp;
    uintptr_t cdo_car, cdo_bp, cdo_ui, tmpl_ctrl, cdo_ctrl, cdo_wheel, a_car, a_mat, a_wheel;
    uintptr_t cls_tm, cls_cda, stock_mat, stock_wheel, soft_struct;
    const char *STOCK_MAT = "/Game/Cars/TeamCars/DA_CarTeamMaterial.DA_CarTeamMaterial";
    const char *STOCK_WHEEL = "/Game/Cars/TeamCars/DA_CarTeamMaterial_FrontRight.DA_CarTeamMaterial_FrontRight";
    uint8_t stock_path[16], stock_ptr[8];

    Scene()
    {
        car_actor = w.cls("CarActor");
        bp_car = w.cls("BP_BaseCar2022_Actor_C", car_actor);
        ui_car = w.cls("UICar_C", car_actor);
        uintptr_t ctrl = w.cls("CarMaterialController", w.cls("ActorComponent"));
        controller_bp = w.cls("BP_CarMaterialController_C", ctrl);
        wheel_bp = w.cls("BP_WheelFront_A_Right_C");
        cls_tm = w.cls("TeamMaterials");
        cls_cda = w.cls("CarDataAsset");
        soft_struct = w.object(w.cls_class, "SoftObjectPath");
        w.prop(car_actor, "CarDataAssetObject", w.field_struct, 0x100, 32, soft_struct);
        w.prop(car_actor, "CarDataAsset", w.field_object, 0x140, 8, cls_cda);
        w.prop(ctrl, "TeamMaterialData", w.field_object, 0x100, 8, cls_tm);
        w.prop(bp_car, "BP_CarMaterialController", w.field_object, 0x180, 8, controller_bp);
        w.prop(wheel_bp, "MaterialData", w.field_object, 0x100, 8, cls_tm);
        w.prop(wheel_bp, "Label", w.field_str, 0x120, 16);
        cdo_car = w.cdo(car_actor);
        cdo_bp = w.cdo(bp_car);
        cdo_ui = w.cdo(ui_car);
        cdo_ctrl = w.cdo(controller_bp);
        tmpl_ctrl = w.object(controller_bp, "BP_CarMaterialController_GEN_VARIABLE", ue::RF_ARCHETYPE);
        cdo_wheel = w.cdo(wheel_bp);
        a_car = w.asset(CAR, "DA_CarDataAsset", cls_cda);
        a_mat = w.asset(MAT, "DA_CarTeamMaterial", cls_tm);
        a_wheel = w.asset(WHEEL, "DA_CarTeamMaterial_FrontRight", cls_tm);
        stock_mat = w.asset(STOCK_MAT, "DA_CarTeamMaterial", cls_tm);
        stock_wheel = w.asset(STOCK_WHEEL, "DA_CarTeamMaterial_FrontRight", cls_tm);
        for (uintptr_t c : {cdo_car, cdo_bp, cdo_ui}) {
            w.set<uint32_t>(c + 0x100, w.name("/Game/Cars/DA_CarDataAsset"));
            w.set<uint32_t>(c + 0x108, w.name("DA_CarDataAsset"));
            w.set<uintptr_t>(c + 0x118, 0xdeadbeef);
        }
        for (uintptr_t c : {cdo_ctrl, tmpl_ctrl})
            w.set<uintptr_t>(c + 0x100, stock_mat);
        w.set<uintptr_t>(cdo_wheel + 0x100, stock_wheel);
    }
    std::string soft(uintptr_t o) { return w.text_of(w.get<uint32_t>(o + 0x100)) + "." + w.text_of(w.get<uint32_t>(o + 0x108)); }
    bool stock()
    {
        return soft(cdo_car) == "/Game/Cars/DA_CarDataAsset.DA_CarDataAsset" && soft(cdo_bp) == soft(cdo_car) &&
               soft(cdo_ui) == soft(cdo_car) && w.get<uintptr_t>(cdo_ctrl + 0x100) == stock_mat &&
               w.get<uintptr_t>(tmpl_ctrl + 0x100) == stock_mat && w.get<uintptr_t>(cdo_wheel + 0x100) == stock_wheel;
    }
    Looks make() { return Looks(w, Reflection(w, w.array_addr(), w.pool_addr()), PE); }
};

std::string set_json(const std::string &extra = {})
{
    return std::string("{\"set\":\"2021\",\"writes\":[") +
           "{\"class\":\"CarActor\",\"property\":\"CarDataAssetObject\",\"asset\":\"" + CAR + "\"}," +
           "{\"class\":\"CarMaterialController\",\"property\":\"TeamMaterialData\",\"asset\":\"" + MAT + "\"}," +
           "{\"class\":\"BP_WheelFront_A_Right_C\",\"property\":\"MaterialData\",\"asset\":\"" + WHEEL + "\"}" + extra + "]}";
}

std::string gated_json()
{
    std::string j = set_json();
    j.replace(1, 0, "\"gate\":\"cars\",");
    return j;
}

void writes_and_restore()
{
    Scene s;
    Looks l = s.make();
    std::string out;
    Status st = l.apply(set_json(), &out);
    expect(st.ok() && l.applied(), "a look set applies: " + text(st) + " " + out);
    expect(has(out, "\"targets\":6"), "it wrote the class default of CarActor and of both subclasses, the controller's default "
                                      "and archetype, the wheel's default: " +
                                          out);
    expect(s.soft(s.cdo_car) == CAR && s.soft(s.cdo_bp) == CAR && s.soft(s.cdo_ui) == CAR,
           "the soft path on every CarActor class default is the season asset, a subclass's too");
    expect(s.w.get<uintptr_t>(s.cdo_ctrl + 0x100) == s.a_mat && s.w.get<uintptr_t>(s.tmpl_ctrl + 0x100) == s.a_mat,
           "an object pointer is the loaded asset, on the class default and the archetype");
    expect(s.w.get<uintptr_t>(s.cdo_wheel + 0x100) == s.a_wheel, "the wheel blueprint's default is the season wheel asset");
    expect(s.w.get<uintptr_t>(s.cdo_car + 0x118) == 0xdeadbeef && s.w.get<uint32_t>(s.cdo_car + 0x110) == 0,
           "nothing else on the object changed (the sub path and its neighbours)");
    std::string status = l.status_json();
    expect(has(status, "\"applied\":true") && has(status, "\"stock\":false"), "status says applied and not stock: " + status);
    st = l.restore(&out);
    expect(st.ok() && s.stock() && !l.applied() && has(out, "\"stock\":true") && has(out, "\"was_applied\":true"),
           "restore puts every stock value back, byte for byte: " + out);
    expect(has(l.status_json(), "\"applied\":false"), "status says nothing applied after the restore");
    st = l.restore(&out);
    expect(st.ok() && has(out, "\"was_applied\":false") && s.stock(), "a second restore is a no-op");
}

void stock_object_freed()
{
    Scene s;
    Looks l = s.make();
    std::string out;
    expect(l.apply(set_json(), &out).ok() && has(out, "DA_CarTeamMaterial") && has(out, "\"stock_log\""),
           "apply logs the stock next to the look: " + out);
    s.w.free_object(s.stock_mat);
    uintptr_t again = s.w.asset(s.STOCK_MAT, "DA_CarTeamMaterial", s.cls_tm);
    Status st = l.restore(&out);
    expect(st.ok() && s.w.get<uintptr_t>(s.cdo_ctrl + 0x100) == again && s.w.get<uintptr_t>(s.tmpl_ctrl + 0x100) == again &&
               s.w.get<uintptr_t>(s.cdo_ctrl + 0x100) != s.stock_mat,
           "a stock object freed while the look was on is loaded again by its path and that pointer is written, not the dangling "
           "one: " +
               out);
    expect(s.w.get<uintptr_t>(s.cdo_wheel + 0x100) == s.stock_wheel && !l.applied(),
           "a stock object still alive is written as it was");

    Scene u;
    Looks m = u.make();
    m.apply(set_json(), &out);
    u.w.free_object(u.stock_mat);
    u.w.assets.erase(u.STOCK_MAT);
    st = m.restore(&out);
    expect(st.code == Code::failed && has(st.reason, "gone and could not be loaded again") && m.applied() &&
               u.w.get<uintptr_t>(u.cdo_ctrl + 0x100) == u.a_mat && has(out, "\"stock\":false"),
           "a stock object that cannot be loaded again is never written: the season value stays and restore fails loudly: " +
               text(st));
    u.w.assets[u.STOCK_MAT] = u.w.asset(u.STOCK_MAT, "DA_CarTeamMaterial", u.cls_tm);
    st = m.restore(&out);
    expect(st.ok() && !m.applied() && u.w.get<uintptr_t>(u.cdo_ctrl + 0x100) == u.w.assets[u.STOCK_MAT],
           "and a later restore finishes it once the object loads");
}

void same_name_is_not_alive()
{
    Scene s;
    Looks l = s.make();
    std::string out;
    l.apply(set_json(), &out);
    s.w.set<int32_t>(reinterpret_cast<uintptr_t>(s.w.chunk->data()) +
                         s.w.get<int32_t>(s.stock_wheel + ue::OBJ_INDEX) * ue::ITEM_SIZE + ue::ITEM_SERIAL,
                     99);
    uintptr_t again = s.w.asset(s.STOCK_WHEEL, "DA_CarTeamMaterial_FrontRight", s.cls_tm);
    Status st = l.restore(&out);
    expect(st.ok() && s.w.get<uintptr_t>(s.cdo_wheel + 0x100) == again,
           "a slot whose serial changed is not the object: it is loaded again by path");
}

void type_checks()
{
    Scene s;
    Looks l = s.make();
    std::string out;
    uintptr_t other = s.w.cls("SomethingElse");
    s.w.asset("/Game/Swofty/Seasons/2021/Cars/DA_Wrong.DA_Wrong", "DA_Wrong", other);
    Status st = l.apply("{\"set\":\"x\",\"writes\":[{\"class\":\"CarMaterialController\",\"property\":\"TeamMaterialData\","
                        "\"asset\":\"/Game/Swofty/Seasons/2021/Cars/DA_Wrong.DA_Wrong\"}]}",
                        &out);
    expect(st.code == Code::failed && has(st.reason, "refused") && s.stock() && !l.applied(),
           "an asset of another class than the stock value is refused: " + text(st));
    st = l.apply("{\"set\":\"x\",\"writes\":[{\"class\":\"CarActor\",\"property\":\"CarDataAsset\",\"asset\":\"" +
                     std::string(CAR) + "\"}]}",
                 &out);
    expect(st.ok(),
           "an empty stock pointer is checked against the property's class instead, and a car data asset passes: " + text(st));
    l.restore(&out);
    expect(s.w.get<uintptr_t>(s.cdo_car + 0x140) == 0, "and its empty stock comes back empty");
    st = l.apply("{\"set\":\"x\",\"writes\":[{\"class\":\"CarActor\",\"property\":\"CarDataAsset\",\"asset\":\"" +
                     std::string(MAT) + "\"}]}",
                 &out);
    expect(st.code == Code::failed && s.w.get<uintptr_t>(s.cdo_car + 0x140) == 0,
           "an empty stock pointer and an asset that is not of the property's class: refused");
    s.w.set<uintptr_t>(s.cdo_car + 0x140, 0);
    uintptr_t fake = s.w.object(s.w.cls_class, "NotAPath");
    s.w.prop(s.car_actor, "Odd", s.w.field_struct, 0x1a0, 32, fake);
    st = l.apply("{\"set\":\"x\",\"writes\":[{\"class\":\"CarActor\",\"property\":\"Odd\",\"asset\":\"" + std::string(CAR) +
                     "\"}]}",
                 &out);
    expect(st.code == Code::failed && has(st.reason, "StructProperty"),
           "a 32-byte struct that is not a SoftObjectPath is refused: " + text(st));
}

void soft_pointer_weak_part()
{
    Scene s;
    uintptr_t holder = s.w.cls("SoftHolder");
    s.w.prop(holder, "Ref", s.w.field_soft, 0x180, 48);
    uintptr_t cdo = s.w.cdo(holder);
    s.w.set<uint32_t>(cdo + 0x180, 5);
    s.w.set<uint32_t>(cdo + 0x184, 7);
    s.w.set<uint32_t>(cdo + 0x188, 0xabcd);
    s.w.set<uint32_t>(cdo + 0x18c, 0x1234);
    s.w.set<uint32_t>(cdo + 0x190, s.w.name("/Game/Cars/X"));
    s.w.set<uint32_t>(cdo + 0x198, s.w.name("X"));
    Looks l = s.make();
    std::string out;
    Status st = l.apply("{\"set\":\"x\",\"writes\":[{\"class\":\"SoftHolder\",\"property\":\"Ref\",\"asset\":\"" +
                            std::string(CAR) + "\"}]}",
                        &out);
    expect(st.ok() && s.w.get<uint32_t>(cdo + 0x180) == 0 &&
               s.w.text_of(s.w.get<uint32_t>(cdo + 0x190)) == "/Game/Swofty/Seasons/2021/Cars/DA_CarDataAsset",
           "a soft pointer (weak 8, tag 4, pad 4, then the names) gets the names at +16 and its weak pointer zeroed: " +
               text(st));
    expect(s.w.get<uint32_t>(cdo + 0x184) == 0 && s.w.get<uint32_t>(cdo + 0x188) == 0 && s.w.get<uint32_t>(cdo + 0x18c) == 0,
           "the weak pointer's serial and the Tag and padding bytes (+8 to +16) are written as 0");
    l.restore(&out);
    expect(s.w.get<uint32_t>(cdo + 0x180) == 5 && s.w.get<uint32_t>(cdo + 0x188) == 0xabcd &&
               s.w.get<uint32_t>(cdo + 0x18c) == 0x1234 && s.w.text_of(s.w.get<uint32_t>(cdo + 0x198)) == "X",
           "the weak part, the tag bytes and the names come back");
}

void late_class_default()
{
    Scene s;
    Looks l = s.make();
    std::string out;
    l.apply(set_json(), &out);
    uintptr_t late_cls = s.w.cls("UICar_Late_C", s.car_actor);
    uintptr_t late = s.w.cdo(late_cls);
    s.w.set<uint32_t>(late + 0x100, s.w.get<uint32_t>(s.cdo_car + 0x100));
    s.w.set<uint32_t>(late + 0x108, s.w.get<uint32_t>(s.cdo_car + 0x108));
    expect(has(l.status_json(), "\"strays\":1"), "status counts a class default created while applied that copied the look");
    Status st = l.restore(&out);
    expect(st.ok() && has(out, "\"strays_fixed\":1") && s.soft(late) == "/Game/Cars/DA_CarDataAsset.DA_CarDataAsset" && s.stock(),
           "restore puts the stock path back on it too: " + out);
}

void probe_reads_only()
{
    Scene s;
    Looks l = s.make();
    std::string out;
    int calls = s.w.calls, writes = s.w.writes;
    Status st = l.probe("{\"writes\":[{\"class\":\"CarActor\",\"property\":\"CarDataAssetObject\"},{\"class\":"
                        "\"CarMaterialController\",\"property\":\"TeamMaterialData\"}]}",
                        &out);
    expect(st.ok() && has(out, "\"cdo\":3") && has(out, "\"archetype\":0") && has(out, "\"instances\":0") &&
               has(out, "\"type\":\"StructProperty\"") && has(out, "\"offset\":256") && has(out, "\"archetype\":1") &&
               has(out, "item_bits") && has(out, "/Game/Cars/DA_CarDataAsset.DA_CarDataAsset") &&
               has(out, "TeamMaterials /Game/Cars/TeamCars/DA_CarTeamMaterial.DA_CarTeamMaterial"),
           "probe lists the class defaults, archetypes and instances with the property's type and offset: " + out);
    expect(s.w.calls == calls && s.w.writes == writes && !l.applied() && s.stock(),
           "probe calls nothing in the game and writes nothing");
    s.w.object(s.bp_car, "BP_BaseCar2022_Actor_C_0");
    st = l.probe("{\"writes\":[{\"class\":\"CarActor\",\"property\":\"CarDataAssetObject\"}]}", &out);
    expect(has(out, "\"instances\":1") && has(out, "BP_BaseCar2022_Actor_C_0"), "an instance is counted and named");
    expect(l.probe("{}", &out).code == Code::refused, "a probe with no writes is refused");
}

void exact_class()
{
    Scene s;
    uintptr_t base = s.w.cls("BP_WheelBase_C");
    s.w.set<uintptr_t>(s.wheel_bp + ue::STRUCT_SUPER, base);
    s.w.prop(base, "MaterialData", s.w.field_object, 0x100, 8);
    uintptr_t base_cdo = s.w.cdo(base);
    s.w.set<uintptr_t>(base_cdo + 0x100, s.stock_mat);
    Looks l = s.make();
    std::string out;
    Status st = l.apply(std::string("{\"set\":\"x\",\"writes\":[{\"class\":\"BP_WheelBase_C\",\"exact\":true,\"property\":"
                                    "\"MaterialData\",\"asset\":\"") +
                            MAT + "\"}]}",
                        &out);
    expect(st.ok() && has(out, "\"targets\":1") && s.w.get<uintptr_t>(base_cdo + 0x100) == s.a_mat &&
               s.w.get<uintptr_t>(s.cdo_wheel + 0x100) == s.stock_wheel,
           "an exact write hits the parent's default only, not its subclasses': " + out);
    st = l.apply(
        std::string("{\"set\":\"x\",\"writes\":[{\"class\":\"BP_WheelBase_C\",\"property\":\"MaterialData\",\"asset\":\"") + MAT +
            "\"}]}",
        &out);
    expect(st.ok() && has(out, "\"targets\":2") && s.w.get<uintptr_t>(s.cdo_wheel + 0x100) == s.a_mat,
           "without exact the subclass's default is written too");
    l.restore(&out);
    expect(s.w.get<uintptr_t>(base_cdo + 0x100) == s.stock_mat && s.w.get<uintptr_t>(s.cdo_wheel + 0x100) == s.stock_wheel,
           "both restored");
}

void second_set_restores_first()
{
    Scene s;
    Looks l = s.make();
    std::string out;
    l.apply(set_json(), &out);
    s.w.asset("/Game/Swofty/Seasons/2022/Cars/DA_CarTeamMaterial.DA_CarTeamMaterial", "DA_CarTeamMaterial", s.cls_tm);
    Status st = l.apply("{\"set\":\"2022\",\"writes\":[{\"class\":\"CarMaterialController\",\"property\":\"TeamMaterialData\","
                        "\"asset\":\"/Game/Swofty/Seasons/2022/Cars/DA_CarTeamMaterial.DA_CarTeamMaterial\"}]}",
                        &out);
    expect(st.ok() && s.soft(s.cdo_car) == "/Game/Cars/DA_CarDataAsset.DA_CarDataAsset" &&
               s.w.get<uintptr_t>(s.cdo_wheel + 0x100) == s.stock_wheel,
           "a second set puts the first back before it writes, so what it does not name is stock");
    l.restore(&out);
    expect(s.stock(), "and restore after it is stock");
}

void refusals()
{
    Scene s;
    Looks l = s.make();
    std::string out;
    auto one = [&](const std::string &asset) {
        return "{\"set\":\"x\",\"writes\":[{\"class\":\"CarActor\",\"property\":\"CarDataAssetObject\",\"asset\":\"" + asset +
               "\"}]}";
    };
    expect(l.apply(one("/Game/Cars/DA_CarDataAsset.DA_CarDataAsset"), &out).code == Code::refused && s.stock(),
           "a stock asset path is refused (only /Game/Swofty/Seasons/ paths)");
    expect(l.apply(one("/Game/Swofty/Seasons/../Cars/X.X"), &out).code == Code::refused, "a path with .. is refused");
    expect(l.apply(one("/Game/Swofty/Seasons/2021/X"), &out).code == Code::refused, "a path with no asset name is refused");
    expect(l.apply("{\"set\":\"x\",\"writes\":[]}", &out).code == Code::refused && l.apply("nope", &out).code == Code::refused,
           "an empty or malformed set is refused");
    expect(l.apply("{\"set\":\"x\",\"writes\":[{\"class\":\"Car Actor\",\"property\":\"P\",\"asset\":\"" + std::string(CAR) +
                       "\"}]}",
                   &out)
                   .code == Code::refused,
           "a class name with a space is refused");
    expect(s.stock() && !l.applied() && s.w.calls == 0, "refusals touch nothing and call nothing in the game");
}

void busy_with_a_live_car()
{
    Scene s;
    Looks l = s.make();
    std::string out;
    uintptr_t car = s.w.object(s.bp_car, "BP_BaseCar2022_Actor_C_0");
    Status st = l.apply(set_json(), &out);
    expect(st.ok() && l.pending() && !l.applied() && s.stock() && has(out, "\"pending\":true"),
           "a live car makes the set pending and nothing is written: " + text(st));
    s.w.item_flags(car, 1u << 23);
    st = l.apply(set_json(), &out);
    expect(st.ok() && l.pending() && s.stock(),
           "the clustered-reachable bit 23 a live car can carry does not hide it: " + text(st));
    s.w.item_flags(car, 0);
    uintptr_t comp = s.w.object(s.controller_bp, "BP_CarMaterialController_C_3");
    st = l.apply(set_json(), &out);
    expect(st.ok() && l.pending() && s.stock(), "a live material controller blocks it too");
    (void)comp;
}

struct Logged {
    std::vector<std::string> lines;
    size_t count(const std::string &what) const
    {
        size_t n = 0;
        for (const auto &l : lines)
            n += l.find(what) != std::string::npos;
        return n;
    }
};

void pending_applies_at_zero()
{
    Scene s;
    Looks l = s.make();
    Logged log;
    l.on_log([&](const std::string &x) { log.lines.push_back(x); });
    std::string out;
    uintptr_t car = s.w.object(s.bp_car, "BP_BaseCar2022_Actor_C_0");
    uintptr_t comp = s.w.object(s.controller_bp, "BP_CarMaterialController_C_3");
    Status st = l.apply(set_json(), &out);
    expect(st.ok() && l.pending() && has(out, "\"pending\":true") && s.stock() && s.w.calls == 0,
           "set with cars alive loads nothing, writes nothing and is pending: " + out);
    expect(has(l.status_json(), "\"state\":\"pending\""), "status says pending");
    for (int64_t t = 1000; t < 4000; t += 100)
        l.tick(t);
    expect(l.pending() && s.stock() && s.w.calls == 0, "ticks with cars alive change nothing");
    expect(log.count("census") == 3, "one census line per second while pending (" + std::to_string(log.count("census")) + ")");
    s.w.free_object(car);
    l.tick(4100);
    expect(l.pending() && s.stock(), "one car left: still pending");
    s.w.free_object(comp);
    l.tick(4150);
    expect(l.pending() && s.stock(), "a tick inside the check interval does not count");
    l.tick(4300);
    expect(!l.pending() && l.applied() && !s.stock() && has(l.status_json(), "\"state\":\"applied\""),
           "the first tick with zero alive applies the set");
    expect(log.count("pending: applied") == 1, "one line says it applied");
    l.tick(9000);
    expect(log.count("pending: applied") == 1, "nothing more once applied");
    l.restore(&out);
    expect(s.stock() && has(l.status_json(), "\"state\":\"none\""), "restore puts stock back");
}

void pending_expires()
{
    Scene s;
    Looks l = s.make();
    Logged log;
    l.on_log([&](const std::string &x) { log.lines.push_back(x); });
    std::string out;
    s.w.object(s.bp_car, "BP_BaseCar2022_Actor_C_0");
    s.w.object(s.bp_car, "BP_BaseCar2022_Actor_C_1");
    expect(l.apply(set_json(), &out).ok() && l.pending(), "pending");
    for (int64_t t = 0; t < looks::PENDING_TIMEOUT_MS - 200; t += 100)
        l.tick(t);
    expect(l.pending(), "still pending before the timeout");
    l.tick(looks::PENDING_TIMEOUT_MS + 100);
    std::string status = l.status_json();
    expect(!l.pending() && !l.applied() && s.stock() && s.w.calls == 0, "expired: no writes, no game calls");
    expect(has(status, "\"state\":\"expired\"") && has(status, "cars never reached zero (min 2)"), "status says why: " + status);
    expect(log.count("pending: expired") == 1,
           "exactly one line says why it expired (" + std::to_string(log.count("pending: expired")) + ")");
    size_t lines = log.lines.size();
    l.tick(looks::PENDING_TIMEOUT_MS + 5000);
    expect(log.lines.size() == lines && s.stock(), "nothing more after it expired");
}

void pending_count_min_tracks()
{
    Scene s;
    Looks l = s.make();
    std::string out;
    uintptr_t a = s.w.object(s.bp_car, "BP_BaseCar2022_Actor_C_0");
    s.w.object(s.bp_car, "BP_BaseCar2022_Actor_C_1");
    l.apply(set_json(), &out);
    s.w.free_object(a);
    l.tick(100);
    s.w.object(s.bp_car, "BP_BaseCar2022_Actor_C_2");
    s.w.object(s.bp_car, "BP_BaseCar2022_Actor_C_3");
    l.tick(300);
    l.tick(looks::PENDING_TIMEOUT_MS + 300);
    expect(has(l.status_json(), "(min 1)") && s.stock(), "the minimum alive count seen is reported: " + l.status_json());
}

void restore_clears_pending()
{
    Scene s;
    Looks l = s.make();
    Logged log;
    l.on_log([&](const std::string &x) { log.lines.push_back(x); });
    std::string out;
    uintptr_t car = s.w.object(s.bp_car, "BP_BaseCar2022_Actor_C_0");
    l.apply(set_json(), &out);
    Status st = l.restore(&out);
    expect(st.ok() && !l.pending() && s.stock() && has(l.status_json(), "\"state\":\"cancelled\""),
           "restore (what the menu and unload call) drops the pending set");
    expect(log.count("pending: dropped") == 1, "exactly one line says why");
    s.w.free_object(car);
    l.tick(1000);
    l.tick(2000);
    expect(!l.applied() && s.stock() && s.w.calls == 0, "a dropped set never applies, even at zero cars");
    expect(log.count("pending:") == log.count("pending: set") + 1, "and logs nothing more");
}

void second_set_replaces_pending()
{
    Scene s;
    Looks l = s.make();
    Logged log;
    l.on_log([&](const std::string &x) { log.lines.push_back(x); });
    std::string out;
    uintptr_t car = s.w.object(s.bp_car, "BP_BaseCar2022_Actor_C_0");
    l.apply(set_json(), &out);
    std::string second = set_json();
    second.replace(second.find("\"2021\""), 6, "\"2022\"");
    expect(l.apply(second, &out).ok() && l.pending() && has(l.status_json(), "\"pending_set\":\"2022\""),
           "the second set is the pending one");
    expect(log.count("pending: dropped set 2021") == 1 && has(log.lines.size() > 1 ? log.lines[1] : "", "replaced by set 2022"),
           "the first one is logged as replaced, once");
    s.w.free_object(car);
    l.tick(1000);
    std::string status = l.status_json();
    expect(l.applied() && has(status, "\"set\":\"2022\"") && log.count("pending: applied") == 1,
           "only the second applies, once: " + status);
    expect(log.count("pending: applied set 2021") == 0, "the first never applies");
}

void menu_return_drops_pending()
{
    Scene s;
    Looks l = s.make();
    std::string out;
    uintptr_t car = s.w.object(s.bp_car, "BP_BaseCar2022_Actor_C_0");
    l.apply(set_json(), &out);
    expect(l.pending(), "pending before the menu");
    s.w.free_object(car);
    Status st = l.restore(&out);
    l.tick(1000);
    expect(st.ok() && !l.pending() && !l.applied() && s.stock() && s.w.calls == 0,
           "the menu's restore drops the pending set and a later zero count writes nothing");
    expect(has(l.status_json(), "cancelled by restore"), "status says why");
    l.apply(set_json(), &out);
    expect(l.applied() && !l.pending(), "with no cars alive a set applies at once");
}

void destroyed_cars_do_not_count()
{
    for (int variant = 0; variant < 5; variant++) {
        Scene s;
        Looks l = s.make();
        Logged log;
        l.on_log([&](const std::string &x) { log.lines.push_back(x); });
        std::string out;
        std::vector<uintptr_t> cars;
        for (int i = 0; i < 7; i++)
            cars.push_back(s.w.object(s.bp_car, "CutsceneCar_C_" + std::to_string(i)));
        expect(l.apply(set_json(), &out).ok() && l.pending() && s.stock(), "7 cars alive: pending");
        l.tick(100);
        l.tick(300);
        expect(l.pending() && has(l.status_json(), "\"min_alive\":7"), "7 alive stays pending");
        const uint32_t item[] = {1u << 21, 1u << 28, 1u << 29, 0, 0};
        for (uintptr_t c : cars) {
            if (variant < 3)
                s.w.item_flags(c, item[variant]);
            else
                s.w.set<uint32_t>(c + 0x8, variant == 3 ? 0x8000u : 0x10000u);
        }
        l.tick(500);
        const char *what[] = {"Garbage", "Unreachable", "PendingKill", "RF_BeginDestroyed", "RF_FinishDestroyed"};
        expect(!l.pending() && l.applied() && !s.stock() && has(l.status_json(), "\"state\":\"applied\""),
               std::string("7 cars all flagged ") + what[variant] + ": count 0, the set applies");
        expect(log.count("pending: applied") == 1, "one applied line");
    }
    Scene s;
    Looks l = s.make();
    std::string out;
    std::vector<uintptr_t> cars;
    for (int i = 0; i < 3; i++)
        cars.push_back(s.w.object(s.bp_car, "Car_" + std::to_string(i)));
    s.w.item_flags(cars[0], 1u << 21);
    s.w.item_flags(cars[1], 1u << 23);
    l.apply(set_json(), &out);
    l.tick(100);
    expect(l.pending() && has(l.status_json(), "\"min_alive\":2"),
           "a garbage car is skipped, the others (also bit 23) still count");
    Scene d;
    Looks m = d.make();
    d.w.object(d.bp_car, "Car_0");
    d.w.item_flags(d.w.object(d.bp_car, "Car_1"), 1u << 21);
    m.apply(set_json(), &out);
    m.tick(100);
    expect(has(m.status_json(), "\"min_alive\":1"), "the count the guard reports and the count the tick uses agree");
}

void census_logs_pass_time()
{
    Scene s;
    Looks l = s.make();
    Logged log;
    l.on_log([&](const std::string &x) { log.lines.push_back(x); });
    std::string out;
    s.w.object(s.bp_car, "Car_0");
    l.apply(set_json(), &out);
    l.tick(100);
    l.tick(250);
    bool us = false;
    for (const auto &x : log.lines)
        us = us || (has(x, "census") && has(x, " us, check every 100 ms"));
    expect(us, "the census line logs the pass time in us and the check interval");
}

void failed_apply_at_zero_is_failed()
{
    Scene s;
    Looks l = s.make();
    Logged log;
    l.on_log([&](const std::string &x) { log.lines.push_back(x); });
    std::string out;
    uintptr_t car = s.w.object(s.bp_car, "Car_0");
    std::string bad = set_json();
    bad.replace(bad.find("DA_CarDataAsset"), 15, "DA_Missing");
    expect(l.apply(bad, &out).ok() && l.pending(), "a set with a missing asset still defers (nothing is loaded yet)");
    s.w.free_object(car);
    l.tick(100);
    std::string status = l.status_json();
    expect(!l.pending() && !l.applied() && s.stock() && has(status, "\"state\":\"failed\"") && !has(status, "expired"),
           "an apply that fails at the zero point reads failed, not expired: " + status);
    expect(log.count("pending: failed") == 1 && log.count("expired") == 0, "one line says it failed");
}

struct GateScene {
    Scene s;
    uintptr_t cutscene, mystery;
    GateScene()
    {
        cutscene = s.w.cls("CutsceneCar_C", s.car_actor);
        mystery = s.w.cls("MysteryCar_C", s.car_actor);
        uintptr_t c = s.w.cdo(cutscene);
        s.w.set<uint32_t>(c + 0x100, s.w.name("/Game/Cars/DA_CarDataAsset"));
        s.w.set<uint32_t>(c + 0x108, s.w.name("DA_CarDataAsset"));
    }
    void cutscenes(int n, const char *name = "CutsceneCar_0")
    {
        for (int i = 0; i < n; i++) {
            uintptr_t o = s.w.object(cutscene, name);
            s.w.set<uint32_t>(o + 0x100, s.w.name("/Game/Cars/DA_CarDataAsset"));
            s.w.set<uint32_t>(o + 0x108, s.w.name("DA_CarDataAsset"));
        }
    }
};

void gate_only_cutscene_cars()
{
    GateScene g;
    Scene &s = g.s;
    Looks l = s.make();
    Logged log;
    l.on_log([&](const std::string &x) { log.lines.push_back(x); });
    std::string out;
    g.cutscenes(5);
    s.w.object(s.controller_bp, "BP_CarMaterialController_C_3");
    s.w.object(s.wheel_bp, "BP_WheelFront_A_Right_C_9");
    Status st = l.apply(gated_json(), &out);
    expect(st.ok() && l.applied() && !l.pending() && !s.stock(),
           "only CutsceneCar_C cars (and wheels, a controller) alive: the set applies at once: " + text(st));
    expect(!s.w.touched_instance(), "no write touched a live instance");
    expect(has(out, "\"gate\":\"cars\"") &&
               has(out, "CutsceneCar_0.CarDataAssetObject=/Game/Cars/DA_CarDataAsset.DA_CarDataAsset"),
           "the result reads back the live cutscene cars (still stock): " + out);
    expect(log.count("census before write: blocking 0, exempt 5") == 1 &&
               log.count("census after write: blocking 0, exempt 5") == 1,
           "a census before and after the write, five same-named cars counted as five");
    expect(log.count("BP_BaseCar2022_Actor_C=0") == 2 && log.count("CutsceneCar_C=5") == 2 && log.count("UICar_C=0") == 2,
           "per-class tallies with untruncated names, zero race cars");
    expect(has(l.status_json(), "\"gate\":\"cars\"") && has(l.status_json(), "\"state\":\"applied\""), "status shows the gate");
    l.restore(&out);
    std::string status = l.status_json();
    expect(s.stock() && has(status, "\"state\":\"none\"") && has(status, "\"gate\":\"\"") && has(status, "\"stock\":true"),
           "the restore leaves state none and stock: " + status);
}

void follow_set()
{
    GateScene g;
    Scene &s = g.s;
    Looks l = s.make();
    Logged log;
    l.on_log([&](const std::string &x) { log.lines.push_back(x); });
    std::string out;
    uintptr_t cut = s.w.object(g.cutscene, "CutsceneCar_0");
    s.w.set<uint32_t>(cut + 0x100, s.w.name("/Game/Cars/DA_CarDataAsset"));
    s.w.set<uint32_t>(cut + 0x108, s.w.name("DA_CarDataAsset"));
    uintptr_t live_car = s.w.object(s.bp_car, "BP_BaseCar2022_Actor_C_1");
    s.w.set<uint32_t>(live_car + 0x100, s.w.name("/Game/Cars/DA_CarDataAsset"));
    s.w.set<uint32_t>(live_car + 0x108, s.w.name("DA_CarDataAsset"));
    uintptr_t live_ctrl = s.w.object(s.controller_bp, "BP_CarMaterialController_C_4");
    s.w.set<uintptr_t>(live_ctrl + 0x100, s.stock_mat);
    std::string j = gated_json();
    j.replace(1, 0, "\"follow\":true,\"live_hard\":true,");
    Status st = l.apply(j, &out);
    expect(st.ok() && l.applied() && !l.pending() && l.following() && has(out, "\"follow\":true"),
           "a following set applies at once even with a live race car: " + text(st) + " " + out);
    expect(s.soft(s.cdo_bp) == CAR && !s.w.touched_instance(), "the apply itself writes defaults only");
    l.tick(1000);
    expect(s.soft(live_car) != CAR && s.w.get<uintptr_t>(live_ctrl + 0x100) == s.stock_mat,
           "an instance seen for the first time is not written yet");
    l.tick(1100);
    expect(s.soft(live_car) == CAR && s.w.get<uintptr_t>(live_ctrl + 0x100) == s.a_mat,
           "an instance seen on two passes in a row gets the look, the live race car and the live controller");
    expect(s.soft(cut) != CAR, "a cutscene car is never written");
    expect(log.count("follow: wrote 2 new target(s) (2 live, 0 map values)") == 1, "the pass logs what it wrote");
    size_t before_logs = log.lines.size();
    l.tick(1200);
    expect(log.lines.size() == before_logs, "a pass with nothing to do is silent");
    uintptr_t later = s.w.object(s.bp_car, "BP_BaseCar2022_Actor_C_2");
    s.w.set<uint32_t>(later + 0x100, s.w.name("/Game/Cars/DA_CarDataAsset"));
    s.w.set<uint32_t>(later + 0x108, s.w.name("DA_CarDataAsset"));
    l.tick(1220);
    l.tick(1300);
    expect(s.soft(later) != CAR, "a pass is not run before its interval, and a new car waits for a second sighting");
    l.tick(1400);
    expect(s.soft(later) == CAR, "a car spawned later gets the look once it was seen twice");
    s.w.set<uint32_t>(s.cdo_bp + 0x100, s.w.name("/Game/Cars/DA_CarDataAsset"));
    s.w.set<uint32_t>(s.cdo_bp + 0x108, s.w.name("DA_CarDataAsset"));
    l.tick(1500);
    expect(s.soft(s.cdo_bp) == CAR && has(l.status_json(), "\"follow_rewritten\":1"),
           "a class default the game set back is written again: " + l.status_json());
    uintptr_t reloaded = s.w.cdo(s.bp_car);
    s.w.set<uint32_t>(reloaded + 0x100, s.w.name("/Game/Cars/DA_CarDataAsset"));
    s.w.set<uint32_t>(reloaded + 0x108, s.w.name("DA_CarDataAsset"));
    l.tick(1600);
    expect(s.soft(reloaded) == CAR, "a class default created after the set (a reloaded blueprint class) gets the look");
    st = l.restore(&out);
    expect(st.ok() && !l.following() && s.soft(live_car) == "/Game/Cars/DA_CarDataAsset.DA_CarDataAsset" &&
               s.w.get<uintptr_t>(live_ctrl + 0x100) == s.stock_mat && s.soft(later) == s.soft(s.cdo_ui) &&
               s.soft(s.cdo_ui) != CAR,
           "restore puts the stock value back on live instances too and stops following: " + out);
    l.tick(2000);
    l.tick(2100);
    expect(s.soft(live_car) != CAR, "no pass after the restore");
}

void follow_set_sliced()
{
    GateScene g;
    Scene &s = g.s;
    Looks l = s.make();
    Logged log;
    l.on_log([&](const std::string &x) { log.lines.push_back(x); });
    std::string out;
    uintptr_t filler = s.w.cls("FillerActor");
    for (int i = 0; i < 3000; i++)
        s.w.object(filler, "Filler");
    l.tune_follow_slice(1, 512);
    uintptr_t live_car = s.w.object(s.bp_car, "BP_BaseCar2022_Actor_C_1");
    s.w.set<uint32_t>(live_car + 0x100, s.w.name("/Game/Cars/DA_CarDataAsset"));
    s.w.set<uint32_t>(live_car + 0x108, s.w.name("DA_CarDataAsset"));
    std::string j = gated_json();
    j.replace(1, 0, "\"follow\":true,\"live_hard\":true,");
    Status st = l.apply(j, &out);
    expect(st.ok() && l.following(), "a following set applies over a large object array: " + text(st) + " " + out);
    int64_t t = 1000;
    int ticks = 0;
    for (; ticks < 400 && s.soft(live_car) != CAR; ticks++)
        l.tick(t += 30);
    expect(s.soft(live_car) == CAR && ticks < 400,
           "a live car gets the look through sliced passes after " + std::to_string(ticks) + " ticks");
    uintptr_t later = s.w.object(s.bp_car, "BP_BaseCar2022_Actor_C_2");
    s.w.set<uint32_t>(later + 0x100, s.w.name("/Game/Cars/DA_CarDataAsset"));
    s.w.set<uint32_t>(later + 0x108, s.w.name("DA_CarDataAsset"));
    int64_t began = t;
    for (ticks = 0; ticks < 400 && s.soft(later) != CAR; ticks++)
        l.tick(t += 30);
    expect(s.soft(later) == CAR, "a car spawned later still gets the look");
    expect(t - began < 4000, "within a few seconds: " + std::to_string(t - began) + " ms");
    bool sliced = false;
    for (const auto &x : log.lines)
        sliced = sliced || (has(x, "follow: census") && has(x, " slice(s) of "));
    expect(sliced, "the census line reports the sweep cost and its slices");
    expect(l.restore(&out).ok() && s.soft(live_car) != CAR, "restore still puts the stock value back");
}

void follow_waits_for_finished_objects()
{
    GateScene g;
    Scene &s = g.s;
    Looks l = s.make();
    std::string out;
    uintptr_t car = s.w.object(s.bp_car, "BP_BaseCar2022_Actor_C_1");
    s.w.set<uint32_t>(car + 0x100, s.w.name("/Game/Cars/DA_CarDataAsset"));
    s.w.set<uint32_t>(car + 0x108, s.w.name("DA_CarDataAsset"));
    std::string j = gated_json();
    j.replace(1, 0, "\"follow\":true,");
    expect(l.apply(j, &out).ok(), "a following set applies: " + out);
    int64_t t = 1000;
    for (uint32_t flag : {ue::RF_NEED_INITIALIZATION, ue::RF_NEED_LOAD, ue::RF_NEED_POST_LOAD, ue::RF_NEED_POST_LOAD_SUBOBJECTS,
                          ue::RF_WILL_BE_LOADED, ue::RF_BEGIN_DESTROYED}) {
        s.w.set<uint32_t>(car + ue::OBJ_FLAGS, flag);
        for (int i = 0; i < 3; i++)
            l.tick(t += 100);
        expect(s.soft(car) != CAR, "an object with flag " + std::to_string(flag) + " is not written");
    }
    s.w.set<uint32_t>(car + ue::OBJ_FLAGS, ue::RF_WAS_LOADED);
    for (int i = 0; i < 3; i++)
        l.tick(t += 100);
    expect(s.soft(car) != CAR, "a loaded object that is not load-completed is not written");
    s.w.set<uint32_t>(car + ue::OBJ_FLAGS, ue::RF_WAS_LOADED | ue::RF_LOAD_COMPLETED);
    for (int i = 0; i < 3; i++)
        l.tick(t += 100);
    expect(s.soft(car) == CAR, "a finished object is written");
    uintptr_t dying_cdo = s.w.cdo(s.bp_car, ue::RF_CLASS_DEFAULT | ue::RF_BEGIN_DESTROYED);
    for (int i = 0; i < 3; i++)
        l.tick(t += 100);
    expect(s.soft(dying_cdo) != CAR, "a class default that is being destroyed is not written either");
}

void follow_restores_with_the_career()
{
    GateScene g;
    Scene &s = g.s;
    bool career = false;
    std::string out;
    uintptr_t car = s.w.object(s.bp_car, "BP_BaseCar2022_Actor_C_1");
    s.w.set<uint32_t>(car + 0x100, s.w.name("/Game/Cars/DA_CarDataAsset"));
    s.w.set<uint32_t>(car + 0x108, s.w.name("DA_CarDataAsset"));
    {
        Looks l = s.make();
        l.on_career([&] { return career; });
        std::string j = gated_json();
        j.replace(1, 0, "\"follow\":true,");
        expect(l.apply(j, &out).ok(), "a following set applies at the menu: " + out);
        l.tick(1000);
        expect(l.following(), "no career yet: it keeps following");
        career = true;
        l.tick(1100);
        l.tick(1200);
        expect(l.following() && s.soft(car) == CAR, "a career loaded: it follows and writes the live car");
        career = false;
        l.tick(1300);
        l.tick(1400);
        expect(l.following() && s.soft(car) == CAR, "one null read of the event manager is not an unload");
        career = true;
        l.tick(1500);
        career = false;
        for (int64_t at = 1600; at < 2000; at += 100)
            l.tick(at);
        expect(l.following(), "a gap shorter than the debounce, after a read that saw the career, is not an unload");
        l.tick(2100);
        expect(!l.following() && !l.applied() && s.stock() && s.soft(car) != CAR,
               "the career gone for the debounce: the stock values are back, on the live car too, and it stopped");
        l.tick(2200);
        expect(s.soft(car) != CAR, "nothing is written after");
        career = true;
        std::string j2 = gated_json();
        j2.replace(1, 0, "\"follow\":true,");
        expect(l.apply(j2, &out).ok() && l.following(), "a second set applies");
    }
    expect(s.stock(), "destroying the Looks puts the stock values back");
}

void follow_leaves_live_hard_pointers()
{
    GateScene g;
    Scene &s = g.s;
    Looks l = s.make();
    std::string out;
    uintptr_t live_car = s.w.object(s.bp_car, "BP_BaseCar2022_Actor_C_1");
    s.w.set<uint32_t>(live_car + 0x100, s.w.name("/Game/Cars/DA_CarDataAsset"));
    s.w.set<uint32_t>(live_car + 0x108, s.w.name("DA_CarDataAsset"));
    uintptr_t live_ctrl = s.w.object(s.controller_bp, "BP_CarMaterialController_C_4");
    s.w.set<uintptr_t>(live_ctrl + 0x100, s.stock_mat);
    std::string j = gated_json();
    j.replace(1, 0, "\"follow\":true,");
    expect(l.apply(j, &out).ok(), "a following set without live_hard applies: " + out);
    l.tick(1000);
    l.tick(1100);
    expect(s.soft(live_car) == CAR, "a live soft path is written");
    expect(s.w.get<uintptr_t>(live_ctrl + 0x100) == s.stock_mat,
           "a live object pointer is left alone unless live_hard is set; the class defaults are written");
    expect(s.w.get<uintptr_t>(s.cdo_ctrl + 0x100) == s.a_mat, "the controller's class default holds the look");
    uintptr_t reloaded = s.w.cdo(s.controller_bp);
    s.w.set<uintptr_t>(reloaded + 0x100, s.stock_mat);
    l.tick(1200);
    expect(s.w.get<uintptr_t>(reloaded + 0x100) == s.a_mat, "a reloaded controller class default is written on the next pass");
    l.restore(&out);
    expect(s.w.get<uintptr_t>(live_ctrl + 0x100) == s.stock_mat && s.soft(live_car) != CAR, "restore leaves stock");
}

void gate_refuses_other_cars()
{
    {
        GateScene g;
        Looks l = g.s.make();
        std::string out;
        g.cutscenes(5);
        g.s.w.object(g.s.bp_car, "BP_BaseCar2022_Actor_C_0");
        expect(l.apply(gated_json(), &out).ok() && l.pending() && g.s.stock() && g.s.w.writes == 0 && has(out, "\"alive\":1"),
               "one race car among the cutscene cars: pending, nothing written: " + out);
        for (int64_t t = 0; t < 4000; t += 500)
            l.tick(t);
        expect(l.pending() && g.s.stock() && g.s.w.writes == 0, "and it stays that way");
    }
    {
        GateScene g;
        Looks l = g.s.make();
        std::string out;
        g.s.w.object(g.s.ui_car, "UICar_C_1");
        expect(l.apply(gated_json(), &out).ok() && l.pending() && g.s.w.writes == 0, "a UICar race preview refuses");
    }
    {
        GateScene g;
        Looks l = g.s.make();
        std::string out;
        g.s.w.object(g.mystery, "MysteryCar_0");
        expect(l.apply(gated_json(), &out).ok() && l.pending() && g.s.w.writes == 0, "an unknown CarActor class refuses");
    }
    {
        GateScene g;
        Looks l = g.s.make();
        std::string out;
        g.s.w.object(g.s.w.cls("CutsceneCar_C_2", g.s.car_actor), "X_0");
        g.s.w.object(g.s.w.cls("XCutsceneCar_C", g.s.car_actor), "X_1");
        expect(l.apply(gated_json(), &out).ok() && l.pending() && has(out, "\"alive\":2"),
               "the exemption is an exact class name, no pattern: " + out);
    }
}

void gate_dying_and_counts()
{
    GateScene g;
    Scene &s = g.s;
    Looks l = s.make();
    std::string out;
    uintptr_t car = s.w.object(s.bp_car, "BP_BaseCar2022_Actor_C_0");
    uintptr_t cut = s.w.object(g.cutscene, "CutsceneCar_0");
    for (int i = 0; i < 4; i++)
        s.w.object(s.bp_car, "BP_BaseCar2022_Actor_C_0");
    l.apply(gated_json(), &out);
    l.tick(500);
    expect(l.pending() && has(l.status_json(), "\"min_alive\":5"), "five same-named race cars count as five: " + l.status_json());
    s.w.item_flags(cut, 1u << 29);
    l.tick(1000);
    expect(l.pending() && has(l.status_json(), "\"min_alive\":5"), "a dying cutscene car changes nothing");
    for (uintptr_t o : s.w.items) {
        uint32_t f = 0;
        std::memcpy(&f, reinterpret_cast<void *>(o + ue::OBJ_FLAGS), 4);
        if (!(f & 0x30) && s.w.get<uintptr_t>(o + ue::OBJ_CLASS) == s.bp_car)
            s.w.set<uint32_t>(o + ue::OBJ_FLAGS, ue::RF_BEGIN_DESTROYED);
    }
    (void)car;
    l.tick(1500);
    expect(l.applied() && !s.w.touched_instance(), "every race car dying: the set applies at the tick, instances untouched");
}

void gate_default_unchanged_and_refusals()
{
    GateScene g;
    Scene &s = g.s;
    Looks l = s.make();
    std::string out;
    g.cutscenes(2);
    s.w.object(s.wheel_bp, "BP_WheelFront_A_Right_C_9");
    expect(l.apply(set_json(), &out).ok() && l.pending() && has(out, "\"alive\":3") && s.w.writes == 0,
           "without the gate every live instance of a written class blocks, cutscene cars and wheels included: " + out);
    expect(l.apply("{\"set\":\"x\",\"gate\":\"pattern*\",\"writes\":[{\"class\":\"CarActor\",\"property\":\"CarDataAssetObject\","
                   "\"asset\":\"" +
                       std::string(CAR) + "\"}]}",
                   &out)
                   .code == Code::refused,
           "an unknown gate is refused");
}

void gate_session_and_failed_write()
{
    GateScene g;
    Scene &s = g.s;
    Looks l = s.make();
    bool session = true;
    l.on_session([&] { return session; });
    std::string out;
    g.cutscenes(2);
    expect(l.apply(gated_json(), &out).ok() && l.pending() && s.w.writes == 0 && has(out, "\"session\":true"),
           "a loaded session world blocks: " + out);
    l.tick(500);
    expect(l.pending() && s.stock(), "still blocked at the tick");
    session = false;
    l.tick(1000);
    expect(l.applied() && !s.stock(), "applies at the first tick after the session is gone");
    l.restore(&out);
    GateScene f;
    Looks m = f.s.make();
    f.s.w.fail_write_at = 2;
    f.cutscenes(1);
    Status st = m.apply(gated_json(), &out);
    expect(st.code == Code::failed && f.s.stock() && !m.applied(), "a write that does not read back is rolled back: " + text(st));
}

std::string with_targets(const std::string &list, std::string json = set_json())
{
    json.replace(1, 0, "\"targets\":" + list + ",");
    return json;
}

void targets_select_the_writes()
{
    Scene s;
    Looks l = s.make();
    std::string out;
    Status st = l.apply(with_targets("[\"CarActor.CarDataAssetObject\"]"), &out);
    expect(st.ok() && l.applied() && has(out, "\"writes\":1"), "targets keeps only the soft write: " + text(st) + " " + out);
    expect(s.w.get<uintptr_t>(s.cdo_ctrl + 0x100) == s.stock_mat && s.w.get<uintptr_t>(s.cdo_wheel + 0x100) == s.stock_wheel &&
               s.soft(s.cdo_car) != "/Game/Cars/DA_CarDataAsset.DA_CarDataAsset",
           "no hard pointer is written, the soft path is");
    for (const auto &w : s.w.written)
        expect(w.second != 8, "no 8 byte (pointer) write happened");
    l.restore(&out);
    expect(s.stock(), "restore puts it back");
    Scene t;
    Looks m = t.make();
    expect(m.apply(with_targets("[\"CarActor.Nope\"]"), &out).code == Code::refused && t.w.writes == 0,
           "a target no write has is refused");
    expect(m.apply(with_targets("[]"), &out).code == Code::refused, "an empty targets is refused");
    expect(m.apply(with_targets("\"CarActor.CarDataAssetObject\""), &out).code == Code::refused, "targets must be a list");
    expect(m.apply(with_targets("[\"CarMaterialController.TeamMaterialData\"]"), &out).ok() && has(out, "\"writes\":1"),
           "a hard-pointer-only variant works too");
}

void hard_pointers_are_checked()
{
    std::string out;
    {
        Scene s;
        Looks l = s.make();
        Logged log;
        l.on_log([&](const std::string &x) { log.lines.push_back(x); });
        Status st = l.apply(set_json(), &out);
        expect(st.ok() && l.applied() && log.count("hard pointer") >= 3,
               "every hard pointer is logged: " + std::to_string(log.count("hard pointer")));
        bool full = false;
        for (const auto &x : log.lines)
            full = full || (has(x, "hard pointer Default__") && has(x, " at 0x") && has(x, "holder index") &&
                            has(x, "item flags 0x") && has(x, "cluster 0") && has(x, "index ") && has(x, "stock "));
        expect(full, "the line has the address, names, flags and InternalIndex");
    }
    {
        Scene s;
        Looks l = s.make();
        s.w.item_cluster(s.a_mat, 12);
        Status st = l.apply(set_json(), &out);
        expect(st.code == Code::failed && has(st.reason, "garbage collection cluster") && s.stock() && s.w.writes == 0 &&
                   !l.applied(),
               "a pointee in a cluster is refused, nothing written: " + text(st));
    }
    {
        Scene s;
        Looks l = s.make();
        s.w.item_cluster(s.cdo_ctrl, -3);
        Status st = l.apply(set_json(), &out);
        expect(st.code == Code::failed && has(st.reason, "holder") && s.stock() && s.w.writes == 0,
               "a holder in a cluster is refused: " + text(st));
    }
    for (uint32_t bit : {21u, 28u, 29u}) {
        Scene s;
        Looks l = s.make();
        s.w.item_flags(s.a_mat, 1u << bit);
        Status st = l.apply(set_json(), &out);
        expect(st.code == Code::failed && has(st.reason, "garbage, unreachable or pending kill") && s.stock() && s.w.writes == 0,
               "a pointee flagged " + std::to_string(bit) + " is refused: " + text(st));
    }
    {
        Scene s;
        Looks l = s.make();
        s.w.item_cluster(s.cdo_car, 5);
        Status st = l.apply(with_targets("[\"CarActor.CarDataAssetObject\"]"), &out);
        expect(st.ok() && l.applied(), "a clustered holder does not matter for a soft write: " + text(st));
    }
    {
        Scene s;
        Looks l = s.make();
        s.w.item_cluster(s.cdo_ctrl, 7);
        std::string probe = "{\"writes\":[{\"class\":\"CarMaterialController\",\"property\":\"TeamMaterialData\"}]}";
        Status st = l.probe(probe, &out);
        expect(st.ok() && has(out, "\"cluster\":7") && has(out, "\"value_cluster\":0") && has(out, "\"value_index\":") &&
                   s.w.writes == 0,
               "the probe prints the holder and value cluster and index, read only: " + out);
    }
}

std::string hard_car_json(const std::string &extra = {})
{
    return set_json(std::string(",{\"class\":\"CarActor\",\"property\":\"CarDataAsset\",\"asset\":\"") + CAR + "\"}" + extra);
}

void unscanned_holders_get_no_hard_pointer()
{
    std::string out;
    {
        Scene s;
        s.w.first_gc(s.w.get<int32_t>(s.cdo_car + ue::OBJ_INDEX) + 1);
        Looks l = s.make();
        Logged log;
        l.on_log([&](const std::string &x) { log.lines.push_back(x); });
        Status st = l.apply(hard_car_json(), &out);
        expect(st.ok() && l.applied() && has(out, "\"gc_blind_skipped\":1") && has(out, "\"unscanned_hard\":false"),
               "a set with a hard pointer into a disregard-for-GC class default applies without it: " + text(st) + " " + out);
        expect(s.w.get<uintptr_t>(s.cdo_car + 0x140) == 0, "Default__CarActor (below ObjFirstGCIndex) gets no hard pointer");
        expect(s.soft(s.cdo_car) == CAR, "and still gets the soft path the game loads itself");
        expect(s.w.get<uintptr_t>(s.cdo_bp + 0x140) == s.a_car && s.w.get<uintptr_t>(s.cdo_ui + 0x140) == s.a_car,
               "class defaults the collector traces get the hard pointer");
        expect(log.count("disregard-for-GC pool") == 1 && log.count("the game loads the set's soft path itself") == 1,
               "the skipped target is logged once");
        l.restore(&out);
        expect(s.stock() && s.w.get<uintptr_t>(s.cdo_bp + 0x140) == 0 && s.w.get<uintptr_t>(s.cdo_ui + 0x140) == 0,
               "restore puts everything written back");
    }
    {
        Scene s;
        s.w.first_gc(s.w.get<int32_t>(s.cdo_car + ue::OBJ_INDEX) + 1);
        Looks l = s.make();
        Status st = l.apply(hard_car_json().replace(1, 0, "\"unscanned_hard\":true,"), &out);
        expect(st.ok() && s.w.get<uintptr_t>(s.cdo_car + 0x140) == s.a_car && has(out, "\"gc_blind_skipped\":0"),
               "\"unscanned_hard\": true keeps the old path: " + text(st) + " " + out);
        l.restore(&out);
        expect(s.stock() && s.w.get<uintptr_t>(s.cdo_car + 0x140) == 0, "and restores it");
    }
    {
        Scene s;
        s.w.first_gc(-1);
        Looks l = s.make();
        Status st = l.apply(hard_car_json(), &out);
        expect(st.ok() && s.w.get<uintptr_t>(s.cdo_ctrl + 0x100) == s.stock_mat && s.w.get<uintptr_t>(s.cdo_bp + 0x140) == 0 &&
                   s.soft(s.cdo_bp) == CAR,
               "an ObjFirstGCIndex that does not read writes no hard pointer at all, soft paths still: " + out);
    }
    {
        GateScene g;
        Scene &s = g.s;
        s.w.first_gc(s.w.get<int32_t>(s.cdo_car + ue::OBJ_INDEX) + 1);
        Looks l = s.make();
        std::string j = hard_car_json();
        j.replace(1, 0, "\"follow\":true,\"live_hard\":true,");
        expect(l.apply(j, &out).ok() && s.w.get<uintptr_t>(s.cdo_car + 0x140) == 0, "a following set applies: " + out);
        uintptr_t reloaded = s.w.cdo(s.bp_car);
        uintptr_t car = s.w.object(s.bp_car, "BP_BaseCar2022_Actor_C_1");
        for (int64_t t = 1000; t <= 1400; t += 100)
            l.tick(t);
        expect(s.w.get<uintptr_t>(s.cdo_car + 0x140) == 0, "the follow never writes the hard pointer into Default__CarActor");
        expect(s.w.get<uintptr_t>(reloaded + 0x140) == s.a_car && s.w.get<uintptr_t>(car + 0x140) == s.a_car &&
                   s.soft(reloaded) == CAR,
               "a reloaded class default and a live car the collector traces get it");
        l.restore(&out);
        expect(s.w.get<uintptr_t>(reloaded + 0x140) == 0 && s.w.get<uintptr_t>(car + 0x140) == 0, "restore puts them back");
    }
    {
        Scene s;
        s.w.first_gc(s.w.get<int32_t>(s.cdo_car + ue::OBJ_INDEX) + 1);
        Looks l = s.make();
        std::string probe = "{\"writes\":[{\"class\":\"CarActor\",\"property\":\"CarDataAsset\"}]}";
        expect(l.probe(probe, &out).ok() && has(out, "\"first_gc_index\":") && has(out, "\"gc_traced\":false") &&
                   has(out, "\"gc_traced\":true") && s.w.writes == 0,
               "the probe shows ObjFirstGCIndex and which holders the collector traces: " + out);
    }
}

struct MapScene {
    Scene s;
    const std::string STOCK_BODY = "/Game/Cars/TeamCars/MI_Body", SEASON_BODY = "/Game/Swofty/Seasons/2021/Cars/MI_Body";
    MapScene()
    {
        s.w.team_map(s.cls_tm);
        stock_values(s.stock_mat);
        s.w.fill_map(
            s.a_mat,
            {{1, SEASON_BODY + "_1", "MI_Body_1"}, {2, SEASON_BODY + "_2", "MI_Body_2"}, {9, SEASON_BODY + "_9", "MI_Body_9"}});
        s.w.fill_map(s.stock_wheel, {{1, STOCK_BODY + "_W1", "MI_Body_W1"}});
        s.w.fill_map(s.a_wheel, {{1, SEASON_BODY + "_W1", "MI_Body_W1"}});
    }
    void stock_values(uintptr_t da)
    {
        s.w.fill_map(
            da, {{1, STOCK_BODY + "_1", "MI_Body_1"}, {2, STOCK_BODY + "_2", "MI_Body_2"}, {3, STOCK_BODY + "_3", "MI_Body_3"}},
            1);
    }
    bool stock(uintptr_t da)
    {
        return s.w.map_text(da, 1) == STOCK_BODY + "_1.MI_Body_1" && s.w.map_text(da, 2) == STOCK_BODY + "_2.MI_Body_2" &&
               s.w.map_text(da, 3) == STOCK_BODY + "_3.MI_Body_3";
    }
    bool season(uintptr_t da)
    {
        return s.w.map_text(da, 1) == SEASON_BODY + "_1.MI_Body_1" && s.w.map_text(da, 2) == SEASON_BODY + "_2.MI_Body_2" &&
               s.w.map_text(da, 3) == STOCK_BODY + "_3.MI_Body_3" && s.w.map_text(da, 9) == "(none)";
    }
};

void team_materials_are_redirected()
{
    std::string out;
    {
        MapScene m;
        Scene &s = m.s;
        Looks l = s.make();
        Logged log;
        l.on_log([&](const std::string &x) { log.lines.push_back(x); });
        uintptr_t weak = s.w.map_value(s.stock_mat, 1);
        s.w.set<uint64_t>(weak, 0x0000000700001234ull);
        Status st = l.apply(set_json(), &out);
        expect(st.ok() && has(out, "\"redirected\":2") && has(out, "TeamsToMaterialsMap (2 values)"),
               "both team material writes are redirected: " + text(st) + " " + out);
        expect(s.w.get<uintptr_t>(s.cdo_ctrl + 0x100) == s.stock_mat && s.w.get<uintptr_t>(s.tmpl_ctrl + 0x100) == s.stock_mat &&
                   s.w.get<uintptr_t>(s.cdo_wheel + 0x100) == s.stock_wheel,
               "no holder gets an object pointer: they keep the stock data asset");
        expect(m.season(s.stock_mat) && s.w.map_text(s.stock_wheel, 1) == m.SEASON_BODY + "_W1.MI_Body_W1",
               "the stock data assets' map values for the season's keys name the season materials, the rest stay stock");
        expect(s.w.get<uint64_t>(weak) == 0, "the weak pointer of a redirected value is cleared, so the game resolves the path");
        expect(s.soft(s.cdo_car) == CAR && s.soft(s.cdo_bp) == CAR, "the soft path writes are made as before");
        expect(log.count("keeps its stock TeamMaterials") == 2, "each redirect is logged");
        s.w.set<uint64_t>(s.w.map_value(s.stock_mat, 1), 0x0000000900004321ull);
        expect(has(l.status_json(), "\"stock\":false"), "status reads the redirected values back");
        st = l.restore(&out);
        expect(st.ok() && m.stock(s.stock_mat) && s.w.map_text(s.stock_wheel, 1) == m.STOCK_BODY + "_W1.MI_Body_W1" &&
                   s.stock() && !has(out, "held another value"),
               "restore puts the stock paths back, a weak pointer the game filled is no drift: " + out);
    }
    {
        MapScene m;
        Scene &s = m.s;
        Looks l = s.make();
        std::string j = set_json();
        j.replace(1, 0, "\"map_redirect\":false,");
        Status st = l.apply(j, &out);
        expect(st.ok() && has(out, "\"redirected\":0") && s.w.get<uintptr_t>(s.cdo_ctrl + 0x100) == s.a_mat &&
                   m.stock(s.stock_mat),
               "\"map_redirect\": false writes the object pointers as before: " + out);
    }
    {
        MapScene m;
        Scene &s = m.s;
        s.w.set<uintptr_t>(s.tmpl_ctrl + 0x100, 0);
        Looks l = s.make();
        Logged log;
        l.on_log([&](const std::string &x) { log.lines.push_back(x); });
        Status st = l.apply(set_json(), &out);
        expect(st.ok() && has(out, "\"redirected\":1") && s.w.get<uintptr_t>(s.cdo_ctrl + 0x100) == s.a_mat &&
                   s.w.get<uintptr_t>(s.cdo_wheel + 0x100) == s.stock_wheel && log.count("is written as an object pointer") == 1,
               "a write with a holder that has no stock data asset is written as a pointer, the other is redirected: " + out);
    }
    {
        MapScene m;
        Scene &s = m.s;
        s.w.fill_map(s.a_wheel, {{4, m.SEASON_BODY + "_W4", "MI_Body_W4"}});
        Looks l = s.make();
        Status st = l.apply(set_json(), &out);
        expect(st.ok() && has(out, "\"redirected\":1") && s.w.get<uintptr_t>(s.cdo_wheel + 0x100) == s.a_wheel,
               "a season asset with none of the stock keys is written as a pointer: " + out);
    }
}

void follow_redirects_a_reloaded_data_asset()
{
    MapScene m;
    Scene &s = m.s;
    Looks l = s.make();
    Logged log;
    l.on_log([&](const std::string &x) { log.lines.push_back(x); });
    std::string out, j = set_json();
    j.replace(1, 0, "\"follow\":true,");
    expect(l.apply(j, &out).ok() && m.season(s.stock_mat), "a following set redirects: " + out);
    s.w.set<uint64_t>(s.w.map_value(s.stock_mat, 2), 0x0000000500000077ull);
    l.tick(1000);
    expect(!has(l.status_json(), "\"follow_rewritten\":1") && log.count("follow: wrote") == 0,
           "a weak pointer the game filled is not written again");
    uintptr_t old = s.stock_mat;
    s.w.free_object(old);
    uintptr_t again = s.w.asset(s.STOCK_MAT, "DA_CarTeamMaterial", s.cls_tm);
    m.stock_values(again);
    uintptr_t ctrl = s.w.cdo(s.controller_bp);
    s.w.set<uintptr_t>(ctrl + 0x100, again);
    l.tick(1100);
    expect(m.season(again) && s.w.get<uintptr_t>(ctrl + 0x100) == again,
           "the stock data asset the game loaded again gets the season paths; its holder keeps it");
    expect(log.count("2 map values") == 1, "the pass logs the map values it wrote");
    uintptr_t season_copy = s.w.asset("/Game/Swofty/Seasons/2021/Cars/DA_Other.DA_Other", "DA_CarTeamMaterial", s.cls_tm);
    m.stock_values(season_copy);
    l.tick(1200);
    expect(m.stock(season_copy), "a data asset at another path is left alone");
    Status st = l.restore(&out);
    expect(st.ok() && m.stock(again), "restore puts the reloaded asset's stock paths back: " + out);
}

void follow_finds_a_reloaded_class_with_no_target_left()
{
    Scene s;
    Looks l = s.make();
    std::string out, j = set_json();
    j.replace(1, 0, "\"follow\":true,\"map_redirect\":false,");
    expect(l.apply(j, &out).ok() && s.w.get<uintptr_t>(s.cdo_wheel + 0x100) == s.a_wheel, "a following set applies: " + out);
    s.w.free_object(s.cdo_wheel);
    l.tick(1000);
    expect(!has(l.status_json(), "\"property\":\"MaterialData\",\"targets\":1"), "the freed class default is no target any more");
    uintptr_t again = s.w.cdo(s.wheel_bp);
    s.w.set<uintptr_t>(again + 0x100, s.stock_wheel);
    l.tick(1100);
    expect(s.w.get<uintptr_t>(again + 0x100) == s.a_wheel,
           "a class default loaded again after every target of its write was gone still gets the look");
    l.restore(&out);
    expect(s.w.get<uintptr_t>(again + 0x100) == s.stock_wheel, "and restore puts its stock value back");
}

void follow_clears_dangling_pointers()
{
    GateScene g;
    Scene &s = g.s;
    s.w.first_gc(s.w.get<int32_t>(s.cdo_car + ue::OBJ_INDEX) + 1);
    Looks l = s.make();
    Logged log;
    l.on_log([&](const std::string &x) { log.lines.push_back(x); });
    std::string out, j = hard_car_json();
    j.replace(1, 0, "\"follow\":true,");
    expect(l.apply(j, &out).ok(), "a following set applies: " + out);
    uintptr_t gone = s.w.asset("/Game/Swofty/Seasons/2021/Cars/DA_Old.DA_Old", "DA_Old", s.cls_cda);
    s.w.free_object(gone);
    uintptr_t reloaded = s.w.cdo(s.bp_car);
    s.w.set<uintptr_t>(reloaded + 0x140, gone);
    s.w.set<uintptr_t>(s.cdo_car + 0x140, gone);
    uintptr_t car = s.w.object(s.bp_car, "BP_BaseCar2022_Actor_C_1");
    s.w.set<uintptr_t>(car + 0x140, gone);
    l.tick(1000);
    expect(log.count("pointer check at the first career state") == 0, "no career state, no career pointer check");
    expect(s.w.get<uintptr_t>(reloaded + 0x140) == s.a_car,
           "a reloaded class default that inherited a freed pointer gets the look (the collector traces it)");
    expect(s.w.get<uintptr_t>(s.cdo_car + 0x140) == 0,
           "Default__CarActor's freed pointer is cleared: the game loads the soft path");
    expect(log.count("which is not a live CarDataAsset") == 2, "each cleared pointer is logged");
    l.tick(1100);
    expect(s.w.get<uintptr_t>(car + 0x140) == 0, "a live car's freed pointer is cleared once it was seen twice (no live_hard)");
    expect(has(l.status_json(), "\"applied\":true"), "the set stays on");
}

void follow_sightings_use_a_fingerprint()
{
    GateScene g;
    Scene &s = g.s;
    Looks l = s.make();
    std::string out, j = gated_json();
    j.replace(1, 0, "\"follow\":true,");
    expect(l.apply(j, &out).ok(), "a following set applies: " + out);
    uintptr_t car = s.w.object(s.bp_car, "BP_BaseCar2022_Actor_C_1");
    l.tick(1000);
    s.w.set<uint32_t>(car + ue::OBJ_NAME, s.w.name("BP_BaseCar2022_Actor_C_7"));
    l.tick(1100);
    expect(s.soft(car) != CAR, "an address that holds another object on the next pass is a first sighting again");
    l.tick(1200);
    expect(s.soft(car) == CAR, "and gets the look once it was seen twice as the same object");
}

void pointer_checks_are_logged()
{
    GateScene g;
    Scene &s = g.s;
    bool career = false;
    Looks l = s.make();
    l.on_career([&] { return career; });
    Logged log;
    l.on_log([&](const std::string &x) { log.lines.push_back(x); });
    std::string out, j = hard_car_json();
    j.replace(1, 0, "\"follow\":true,");
    expect(l.apply(j, &out).ok() && has(out, "\"first_gc_index\":0"), "a following set applies: " + out);
    bool full = false;
    for (const auto &x : log.lines)
        full = full || (has(x, "pointer check after apply: ObjFirstGCIndex 0") && has(x, "0 dangling") &&
                        has(x, "CarDataAsset look DA_CarDataAsset alive") && has(x, "redirected map values 0 of 0"));
    expect(full, "the apply logs a pointer check with ObjFirstGCIndex, the look's object and no dangling pointer");
    uintptr_t gone = s.w.asset("/Game/Swofty/Seasons/2021/Cars/DA_Old.DA_Old", "DA_Old", s.cls_cda);
    s.w.free_object(gone);
    s.w.set<uintptr_t>(s.cdo_ui + 0x140, gone);
    s.w.free_object(s.cdo_bp);
    career = true;
    l.tick(1000);
    l.tick(1100);
    expect(log.count("pointer check at the first career state") == 1, "the first career state logs one pointer check");
    bool named = false;
    for (const auto &x : log.lines)
        named =
            named || (has(x, "pointer check at the first career state") && has(x, "1 dangling: Default__UICar_C.CarDataAsset") &&
                      has(x, "not in their slot any more (BP_BaseCar2022_Actor_C"));
    expect(named, "it names the dangling holder and the targets whose object is gone");
}

uintptr_t spawn_car(Scene &s, const std::string &name)
{
    uintptr_t car = s.w.object(s.bp_car, name);
    s.w.set<uint32_t>(car + 0x100, s.w.name("/Game/Cars/DA_CarDataAsset"));
    s.w.set<uint32_t>(car + 0x108, s.w.name("DA_CarDataAsset"));
    uintptr_t comp = s.w.object(s.controller_bp, "BP_CarMaterialController", 0, car);
    s.w.set<uintptr_t>(comp + 0x100, s.stock_mat);
    s.w.set<uintptr_t>(car + 0x180, comp);
    return car;
}

std::string path_at(Scene &s, uintptr_t path)
{
    return s.w.text_of(s.w.get<uint32_t>(path)) + "." + s.w.text_of(s.w.get<uint32_t>(path + 8));
}

void setup_hooks_serve_car_writes()
{
    Scene s;
    Looks l = s.make();
    l.set_setup_hooks(true, true, TRYLOAD);
    Logged log;
    l.on_log([&](const std::string &x) { log.lines.push_back(x); });
    std::string out;
    Status st = l.apply(hard_car_json(), &out);
    expect(st.ok() && has(out, std::string("\"relay\":\"") + CAR + "\"") && has(out, "\"setup_writes\":1") &&
               has(out, "\"targets\":1"),
           "with the setup hooks only the wheel's class default is a target: " + text(st) + " " + out);
    const std::string stock = "/Game/Cars/DA_CarDataAsset.DA_CarDataAsset";
    expect(s.soft(s.cdo_car) == stock && s.soft(s.cdo_bp) == stock && s.soft(s.cdo_ui) == stock &&
               s.w.get<uintptr_t>(s.cdo_bp + 0x140) == 0 && s.w.get<uintptr_t>(s.cdo_ui + 0x140) == 0,
           "no CarActor class default gets the car data asset, as a soft path or a pointer");
    expect(s.w.get<uintptr_t>(s.cdo_ctrl + 0x100) == s.stock_mat && s.w.get<uintptr_t>(s.tmpl_ctrl + 0x100) == s.stock_mat,
           "the material controller's default and archetype keep their stock pointer");
    expect(s.w.get<uintptr_t>(s.cdo_wheel + 0x100) == s.a_wheel, "a write of a class that is not a component is made as before");
    expect(log.count("relay: CarActor.CarDataAssetObject is not written") == 1 &&
               log.count("relay: CarActor.CarDataAsset is not written") == 1 &&
               log.count("setup: CarMaterialController.TeamMaterialData is not written into class defaults") == 1,
           "each write a hook serves is logged");

    uintptr_t car = spawn_car(s, "BP_BaseCar2022_Actor_C_0");
    uintptr_t path = l.car_da_path(car + 0x100);
    expect(path && path_at(s, path) == CAR && s.w.get<uint64_t>(path + 16) == 0 && s.w.get<uint64_t>(path + 24) == 0,
           "a car's setup loads the season car data asset's path, with an empty sub path");
    expect(l.car_da_loaded(car + 0x100, s.a_car), "a car data asset is kept");
    expect(!l.car_da_loaded(car + 0x100, s.stock_mat) && !l.car_da_loaded(car + 0x100, 0) &&
               log.count("so it loads its own /Game/Cars/DA_CarDataAsset.DA_CarDataAsset") == 2,
           "anything else makes the setup load the car's own path, and is logged");
    expect(l.car_da_path(s.cdo_wheel + 0x100) == 0 && l.car_da_path(0x100) == 0,
           "a path that is not a car's CarDataAssetObject loads itself");

    uintptr_t comp = s.w.get<uintptr_t>(car + 0x180);
    s.w.set<uintptr_t>(car + 0x140, s.stock_mat);
    l.car_setup_pre(car);
    expect(s.w.get<uintptr_t>(car + 0x140) == 0 && log.count("from an earlier setup") == 1,
           "a car that kept a car data asset from an earlier setup has it cleared, so its setup loads the season's");
    s.w.set<uintptr_t>(car + 0x140, s.a_car);
    l.car_setup_pre(car);
    expect(s.w.get<uintptr_t>(car + 0x140) == s.a_car, "the season's own car data asset is left in place");
    s.w.set<uintptr_t>(car + 0x140, 0);
    l.car_setup(car);
    expect(s.w.get<uintptr_t>(comp + 0x100) == s.a_mat, "the car's own controller gets the season material after its setup");
    expect(log.count("setup: BP_BaseCar2022_Actor_C_0 (BP_BaseCar2022_Actor_C); CarDataAsset (empty); BP_CarMaterialController "
                     "TeamMaterialData "
                     "DA_CarTeamMaterial -> DA_CarTeamMaterial") == 1,
           "the setup write is logged");
    int writes = s.w.writes;
    l.car_setup(car);
    expect(s.w.writes == writes, "a component that already holds the look is not written again");
    uintptr_t ui = s.w.object(s.ui_car, "UICar_C_0");
    l.car_setup(ui);
    l.car_setup(ui);
    expect(log.count("setup: UICar_C has no component of a setup write's class") == 1, "a car class with no such component is "
                                                                                       "logged once");
    std::string status = l.status_json();
    expect(log.count("which no relayed write names") == 1 && log.count("is not an object in its slot") == 1,
           "a load the relay does not serve is logged with why");
    expect(has(status, "\"relay_calls\":3") && has(status, "\"relay_skips\":2") && has(status, "\"relay_loads\":1") &&
               has(status, "\"relay_fallbacks\":2") && has(status, "\"setup_written\":1") && has(status, "\"setup_cars\":4"),
           "status counts the relay's loads and the setup writes: " + status);

    st = l.restore(&out);
    expect(st.ok() && s.stock() && s.w.get<uintptr_t>(comp + 0x100) == s.stock_mat,
           "restore puts the wheel and the car's component back: " + out);
    expect(l.car_da_path(car + 0x100) == 0, "after the restore every car loads its own path");
    l.car_setup(car);
    expect(s.w.get<uintptr_t>(comp + 0x100) == s.stock_mat, "and no setup is written");
}

void setup_hooks_keep_the_old_path()
{
    std::string out;
    {
        Scene s;
        Looks l = s.make();
        l.set_setup_hooks(true, true, TRYLOAD);
        std::string j = set_json();
        j.replace(1, 0, "\"setup_relay\":false,\"setup_materials\":false,");
        Status st = l.apply(j, &out);
        expect(st.ok() && has(out, "\"targets\":6") && has(out, "\"relay\":\"\"") && s.soft(s.cdo_car) == CAR &&
                   s.w.get<uintptr_t>(s.cdo_ctrl + 0x100) == s.a_mat,
               "\"setup_relay\": false and \"setup_materials\": false write the class defaults as before: " + out);
        uintptr_t car = spawn_car(s, "BP_BaseCar2022_Actor_C_0");
        l.car_setup(car);
        expect(l.car_da_path(car + 0x100) == 0 && s.w.get<uintptr_t>(s.w.get<uintptr_t>(car + 0x180) + 0x100) == s.stock_mat,
               "and the hooks do nothing");
        expect(l.restore(&out).ok() && s.stock(), "restore: " + out);
    }
    {
        Scene s;
        s.w.set<uintptr_t>(s.a_car + ue::OBJ_CLASS, s.cls_tm);
        Looks l = s.make();
        l.set_setup_hooks(true, false, TRYLOAD);
        Logged log;
        l.on_log([&](const std::string &x) { log.lines.push_back(x); });
        Status st = l.apply(set_json(), &out);
        expect(st.ok() && s.soft(s.cdo_car) == CAR && s.w.get<uintptr_t>(s.cdo_ctrl + 0x100) == s.a_mat &&
                   log.count("relay: not used (" + std::string(CAR) + " is a TeamMaterials, not a CarDataAsset)") == 1,
               "a season asset that is not a car data asset is not relayed: the class defaults get the path: " + out);
    }
    {
        Scene s;
        Looks l = s.make();
        l.set_setup_hooks(true, true, TRYLOAD);
        std::string other = "/Game/Swofty/Seasons/2022/Cars/DA_CarDataAsset.DA_CarDataAsset";
        s.w.asset(other, "DA_CarDataAsset", s.cls_cda);
        Status st =
            l.apply(set_json(",{\"class\":\"CarActor\",\"property\":\"CarDataAsset\",\"asset\":\"" + other + "\"}"), &out);
        expect(st.ok() && has(out, "\"relay\":\"\"") && s.soft(s.cdo_car) == CAR,
               "a set that names two car data assets is not relayed: " + out);
    }
}

void setup_loads_a_gone_material_again()
{
    Scene s;
    Looks l = s.make();
    l.set_setup_hooks(true, true, TRYLOAD);
    std::string out;
    expect(l.apply(set_json(), &out).ok(), "applies: " + out);
    s.w.free_object(s.a_mat);
    uintptr_t again = s.w.asset(MAT, "DA_CarTeamMaterial", s.cls_tm);
    uintptr_t car = spawn_car(s, "BP_BaseCar2022_Actor_C_0");
    l.car_setup(car);
    uintptr_t comp = s.w.get<uintptr_t>(car + 0x180);
    expect(s.w.get<uintptr_t>(comp + 0x100) == again && s.w.tryloads == 1,
           "a season material the collector freed is loaded again with TryLoad before the write");
    uintptr_t car2 = spawn_car(s, "BP_BaseCar2022_Actor_C_1");
    s.w.free_object(again);
    s.w.assets.erase(MAT);
    Logged log;
    l.on_log([&](const std::string &x) { log.lines.push_back(x); });
    l.car_setup(car2);
    expect(s.w.get<uintptr_t>(s.w.get<uintptr_t>(car2 + 0x180) + 0x100) == s.stock_mat &&
               log.count("not written: " + std::string(MAT) + " is gone and TryLoad did not load it again") == 1,
           "one that does not load again is not written, and logged");
    l.restore(&out);
    expect(s.w.get<uintptr_t>(comp + 0x100) == s.stock_mat, "restore puts the first car's component back: " + out);
}

void setup_leaves_redirected_materials_to_the_map()
{
    MapScene m;
    Scene &s = m.s;
    Looks l = s.make();
    l.set_setup_hooks(true, true, TRYLOAD);
    std::string out;
    Status st = l.apply(set_json(), &out);
    expect(st.ok() && has(out, "\"redirected\":2") && has(out, "\"setup_writes\":0"),
           "a redirected team material write is not a setup write: " + text(st) + " " + out);
    Logged log;
    l.on_log([&](const std::string &x) { log.lines.push_back(x); });
    uintptr_t car = spawn_car(s, "BP_BaseCar2022_Actor_C_0");
    s.w.set<uintptr_t>(car + 0x140, s.a_car);
    l.car_setup(car);
    expect(s.w.get<uintptr_t>(s.w.get<uintptr_t>(car + 0x180) + 0x100) == s.stock_mat && m.season(s.stock_mat),
           "the car keeps the stock data asset, whose map names the season materials");
    expect(log.count(std::string("setup: BP_BaseCar2022_Actor_C_0 (BP_BaseCar2022_Actor_C); CarDataAsset ") + CAR) == 1,
           "each car setup logs the car data asset the car got");
}

void setup_logs_the_map_state()
{
    MapScene m;
    Scene &s = m.s;
    Looks l = s.make();
    l.set_setup_hooks(true, true, TRYLOAD);
    std::string out, j = set_json();
    j.replace(1, 0, "\"follow\":true,");
    expect(l.apply(j, &out).ok(), "a following set applies: " + out);
    Logged log;
    l.on_log([&](const std::string &x) { log.lines.push_back(x); });
    l.tick(1000);
    uintptr_t car = spawn_car(s, "BP_BaseCar2022_Actor_C_0");
    s.w.set<uintptr_t>(car + 0x140, s.a_car);
    l.car_setup(car);
    expect(log.count("state at setup: BP_BaseCar2022_Actor_C_0") == 1 && log.count("DA_CarTeamMaterial 2/2") == 1,
           "a setup logs how many season values the stock data asset's map holds");
    m.stock_values(s.stock_mat);
    uintptr_t other = spawn_car(s, "BP_BaseCar2022_Actor_C_1");
    s.w.set<uintptr_t>(other + 0x140, s.a_car);
    l.car_setup(other);
    expect(log.count("DA_CarTeamMaterial 0/2") == 1, "a map the game rebuilt with stock values is counted as not held");
}

void setup_gives_a_rebuilt_map_the_season_paths_again()
{
    MapScene m;
    Scene &s = m.s;
    Looks l = s.make();
    l.set_setup_hooks(true, true, TRYLOAD);
    std::string out, j = set_json();
    j.replace(1, 0, "\"follow\":true,");
    expect(l.apply(j, &out).ok(), "a following set applies: " + out);
    Logged log;
    l.on_log([&](const std::string &x) { log.lines.push_back(x); });
    l.tick(1000);
    expect(m.season(s.stock_mat), "the follow pass leaves the season paths in the stock data asset");
    m.stock_values(s.stock_mat);
    expect(m.stock(s.stock_mat), "the game rebuilt the map with its stock paths");
    uintptr_t car = spawn_car(s, "BP_BaseCar2022_Actor_C_0");
    s.w.set<uintptr_t>(car + 0x140, s.a_car);
    l.car_setup(car);
    expect(m.season(s.stock_mat), "a car's setup gives the rebuilt map the season paths before the next follow pass");
    expect(log.count("resync at setup: wrote") == 1, "the resync is logged");
    uintptr_t old = s.stock_mat;
    s.w.free_object(old);
    uintptr_t again = s.w.asset(s.STOCK_MAT, "DA_CarTeamMaterial", s.cls_tm);
    m.stock_values(again);
    uintptr_t other = spawn_car(s, "BP_BaseCar2022_Actor_C_1");
    s.w.set<uintptr_t>(other + 0x140, s.a_car);
    l.car_setup(other);
    expect(m.season(again) && log.count("1 stock data asset(s) gone, 1 loaded again by path") == 1,
           "a stock data asset the game loaded again is found by its path and given the season paths before the car reads it");
    l.tick(1001);
    expect(m.season(again), "and the next follow pass leaves it that way");
}

void setup_reloads_an_unloaded_stock_asset_nobody_has_loaded()
{
    MapScene m;
    Scene &s = m.s;
    Looks l = s.make();
    l.set_setup_hooks(true, true, TRYLOAD);
    std::string out, j = set_json();
    j.replace(1, 0, "\"follow\":true,");
    expect(l.apply(j, &out).ok(), "a following set applies: " + out);
    Logged log;
    l.on_log([&](const std::string &x) { log.lines.push_back(x); });
    l.tick(1000);
    expect(m.season(s.stock_mat), "the follow pass leaves the season paths in the stock data asset");
    s.w.free_object(s.stock_mat);
    s.w.assets.erase(s.STOCK_MAT);
    expect(!s.w.assets.count(s.STOCK_MAT), "the stock data asset is unloaded and no object of its path is alive");
    uintptr_t car = spawn_car(s, "BP_BaseCar2022_Actor_C_0");
    s.w.set<uintptr_t>(car + 0x140, s.a_car);
    l.car_setup_pre(car);
    l.car_setup(car);
    expect(log.count("not loadable") == 1, "a stock asset that TryLoad cannot load is counted, and the follow pass looks for it");
    uintptr_t again = s.w.asset(s.STOCK_MAT, "DA_CarTeamMaterial", s.cls_tm);
    m.stock_values(again);
    uintptr_t other = spawn_car(s, "BP_BaseCar2022_Actor_C_1");
    s.w.set<uintptr_t>(other + 0x140, s.a_car);
    l.car_setup_pre(other);
    l.car_setup(other);
    expect(m.season(again), "the map the game built again names the season materials when the car's setup runs");
    Status st = l.restore(&out);
    expect(st.ok() && m.stock(again), "restore puts the reloaded asset's stock paths back: " + out);
}

void relay_reloads_an_unloaded_stock_asset()
{
    MapScene m;
    Scene &s = m.s;
    Looks l = s.make();
    l.set_setup_hooks(true, true, TRYLOAD);
    std::string out, j = set_json();
    j.replace(1, 0, "\"follow\":true,");
    expect(l.apply(j, &out).ok(), "a following set applies: " + out);
    l.tick(1000);
    s.w.free_object(s.stock_mat);
    uintptr_t again = s.w.asset(s.STOCK_MAT, "DA_CarTeamMaterial", s.cls_tm);
    m.stock_values(again);
    uintptr_t car = spawn_car(s, "BP_BaseCar2022_Actor_C_0");
    s.w.set<uintptr_t>(car + 0x140, s.a_car);
    expect(l.car_da_path(car + 0x100) != 0, "the relay serves the car");
    expect(m.season(again), "a stock data asset freed and loaded again before the car's setup has the season paths at setup");
}

void the_first_car_load_after_an_apply_is_traced()
{
    MapScene m;
    Scene &s = m.s;
    Looks l = s.make();
    l.set_setup_hooks(true, true, TRYLOAD);
    std::string out, j = set_json();
    j.replace(1, 0, "\"follow\":true,");
    expect(l.apply(j, &out).ok(), "a following set applies: " + out);
    Logged log;
    l.on_log([&](const std::string &x) { log.lines.push_back(x); });
    l.tick(1000);
    expect(log.count("first car load") == 0, "a follow pass of the tick is not traced");
    s.w.free_object(s.stock_mat);
    s.w.assets.erase(s.STOCK_MAT);
    uintptr_t car = spawn_car(s, "BP_BaseCar2022_Actor_C_0");
    l.repair_now(10000);
    expect(log.count("first car load: car checks begin") == 0, "the car checks come with the relay's load");
    expect(log.count("first car load: follow pass begins") == 1 && log.count("first car load: follow pass done") == 1,
           "the follow pass before the first car load is traced");
    expect(l.car_da_path(car + 0x100) != 0, "the relay serves the car");
    expect(log.count("first car load: car checks begin") == 1 && log.count("first car load: car checks done") == 1,
           "the car checks have a line before and after");
    const std::string load = std::string("first car load: stock asset load of ") + s.STOCK_MAT;
    expect(log.count(load + " begins") == 1 && log.count(load + " returned nothing") == 1,
           "each stock asset load of the first car load has a line before and after");
    size_t lines = log.count("first car load");
    l.repair_now(20000);
    l.car_da_path(car + 0x100);
    expect(log.count("first car load") == lines, "no later car load is traced");
    MapScene still;
    Looks idle = still.s.make();
    idle.set_setup_hooks(true, true, TRYLOAD);
    Logged quiet;
    expect(idle.apply(set_json(), &out).ok(), "a set that does not follow applies: " + out);
    idle.on_log([&](const std::string &x) { quiet.lines.push_back(x); });
    idle.repair_now(1000);
    expect(quiet.count("first car load: follow pass not needed") == 1, "a follow pass that is not needed says so");
}

void env_dropstock_gives_the_maps_their_stock_paths_back()
{
    MapScene m;
    Scene &s = m.s;
    Looks l = s.make();
    l.set_setup_hooks(true, true, TRYLOAD);
    l.set_env("dropstock");
    std::string out, j = set_json();
    j.replace(1, 0, "\"follow\":true,");
    expect(l.apply(j, &out).ok() && has(out, "\"env\":\"dropstock\""), "a following set applies with dropstock: " + out);
    Logged log;
    l.on_log([&](const std::string &x) { log.lines.push_back(x); });
    l.tick(1000);
    expect(m.season(s.stock_mat), "the follow pass leaves the season paths in the stock data asset");
    uintptr_t car = spawn_car(s, "BP_BaseCar2022_Actor_C_0");
    s.w.set<uintptr_t>(car + 0x140, s.a_car);
    l.car_setup_pre(car);
    expect(m.stock(s.stock_mat) && log.count("dropstock: 3 redirected map value(s)") == 1,
           "before the setup the redirected map has its stock paths and the stock assets are forgotten");
    l.car_setup(car);
    expect(m.season(s.stock_mat) && log.count("0 stock data asset(s) gone, 2 loaded again by path") == 1,
           "the car's setup loads the stock asset by its path and the map names the season materials again");
}

void setup_takes_materials_the_map_does_not()
{
    MapScene m;
    Scene &s = m.s;
    Looks l = s.make();
    l.set_setup_hooks(true, true, TRYLOAD);
    std::string out;
    std::string j = set_json();
    j.replace(1, 0, "\"map_redirect\":false,");
    Status st = l.apply(j, &out);
    expect(st.ok() && has(out, "\"setup_writes\":1") && m.stock(s.stock_mat) &&
               s.w.get<uintptr_t>(s.cdo_ctrl + 0x100) == s.stock_mat,
           "with \"map_redirect\": false the controller write is made on each car after its setup instead: " + out);
    uintptr_t car2 = spawn_car(s, "BP_BaseCar2022_Actor_C_1");
    l.car_setup(car2);
    expect(s.w.get<uintptr_t>(s.w.get<uintptr_t>(car2 + 0x180) + 0x100) == s.a_mat, "and the new car gets the season asset");
}

void moved_maps_are_not_written()
{
    MapScene m;
    Scene &s = m.s;
    Looks l = s.make();
    std::string out;
    expect(l.apply(set_json(), &out).ok() && m.season(s.stock_mat), "applies: " + out);
    uintptr_t old = s.w.get<uintptr_t>(s.stock_mat + 0x30 + ue::MAP_DATA);
    m.stock_values(s.stock_mat);
    uintptr_t now = s.w.get<uintptr_t>(s.stock_mat + 0x30 + ue::MAP_DATA);
    s.w.written.clear();
    Status st = l.restore(&out);
    bool into_old = std::any_of(s.w.written.begin(), s.w.written.end(),
                                [&](const auto &w) { return w.first >= old && w.first < old + 64 * 4; });
    expect(st.ok() && now != old && !into_old && m.stock(s.stock_mat),
           "a data asset whose map the game built again (same object, same slot) gets nothing written at its old "
           "element addresses at the restore: " +
               out);
    expect(has(out, "DA_CarTeamMaterial is gone") || has(out, "TeamMaterials is gone"), "and the restore says so: " + out);
}

void env_turns_parts_off()
{
    std::string out;
    {
        MapScene m;
        Scene &s = m.s;
        Looks l = s.make();
        l.set_setup_hooks(true, true, TRYLOAD);
        l.set_env("noredirect,norelay");
        Status st = l.apply(set_json(), &out);
        expect(st.ok() && has(out, "\"redirected\":0") && has(out, "\"relay\":\"\"") && has(out, "\"setup_writes\":1") &&
                   has(out, "\"env\":\"noredirect,norelay\"") && s.soft(s.cdo_car) == CAR && m.stock(s.stock_mat),
               "SWOFTY_F1M_LOOKS=noredirect,norelay writes no map value and relays nothing; the setup write stays: " + out);
    }
    {
        Scene s;
        Looks l = s.make();
        l.set_setup_hooks(true, true, TRYLOAD);
        l.set_env("nosetup");
        Status st = l.apply(set_json(), &out);
        expect(st.ok() && has(out, "\"setup_writes\":0") && s.w.get<uintptr_t>(s.cdo_ctrl + 0x100) == s.a_mat &&
                   has(out, std::string("\"relay\":\"") + CAR + "\""),
               "SWOFTY_F1M_LOOKS=nosetup writes the controller's class defaults again: " + out);
    }
}

void failures_leave_stock()
{
    Scene s;
    Looks l = s.make();
    std::string out;
    s.w.assets.erase(WHEEL);
    Status st = l.apply(set_json(), &out);
    expect(st.code == Code::failed && has(st.reason, "did not load") && s.stock() && !l.applied(),
           "an asset that does not load fails with nothing written: " + text(st));
    s.w.assets[WHEEL] = s.a_wheel;
    st = l.apply("{\"set\":\"x\",\"writes\":[{\"class\":\"CarActor\",\"property\":\"Nope\",\"asset\":\"" + std::string(CAR) +
                     "\"}]}",
                 &out);
    expect(st.code == Code::failed && has(st.reason, "no property Nope") && s.stock(), "an unknown property fails: " + text(st));
    st = l.apply("{\"set\":\"x\",\"writes\":[{\"class\":\"BP_WheelFront_A_Right_C\",\"property\":\"Label\",\"asset\":\"" +
                     std::string(WHEEL) + "\"}]}",
                 &out);
    expect(st.code == Code::failed && has(st.reason, "StrProperty") && s.stock(),
           "a property that is not a soft path or an object pointer fails: " + text(st));
    st = l.apply("{\"set\":\"x\",\"writes\":[{\"class\":\"NoSuchClass\",\"property\":\"P\",\"asset\":\"" + std::string(CAR) +
                     "\"}]}",
                 &out);
    expect(st.code == Code::failed && has(st.reason, "not in memory") && s.stock(),
           "a class the game has not loaded fails, naming class_asset: " + text(st));
    s.w.break_load = true;
    st = l.apply(set_json(), &out);
    expect(st.code == Code::failed && has(st.reason, "faulted") && s.stock(), "a loader call that faults fails: " + text(st));
    s.w.break_load = false;
    s.w.writes = 0;
    s.w.fail_write_at = 3;
    st = l.apply(set_json(), &out);
    expect(st.code == Code::failed && has(st.reason, "put back") && !l.applied(),
           "a write that does not read back fails: " + text(st));
    s.w.fail_write_at = -1;
    expect(s.stock(), "and the writes before it were put back");
}

void class_loaded_on_demand()
{
    Scene s;
    Looks l = s.make();
    std::string out;
    const char *bp = "/Game/Cars/Wheels/BP_WheelRear_A_Left.BP_WheelRear_A_Left_C";
    uintptr_t rear = 0, rear_cdo = 0;
    s.w.assets[bp] = s.w.object(0, "BP_WheelRear_A_Left_C");
    s.w.on_load[bp] = [&] {
        rear = s.w.cls("BP_WheelRear_A_Left_C");
        s.w.prop(rear, "MaterialData", s.w.field_object, 0x100, 8);
        rear_cdo = s.w.cdo(rear);
        s.w.set<uintptr_t>(rear_cdo + 0x100, s.stock_wheel);
    };
    Status st =
        l.apply("{\"set\":\"x\",\"writes\":[{\"class\":\"BP_WheelRear_A_Left_C\",\"property\":\"MaterialData\",\"asset\":\"" +
                    std::string(WHEEL) + "\",\"class_asset\":\"" + bp + "\"}]}",
                &out);
    expect(st.ok() && s.w.get<uintptr_t>(rear_cdo + 0x100) == s.a_wheel,
           "a class that is not in memory is loaded through class_asset first: " + text(st));
    l.restore(&out);
    expect(s.w.get<uintptr_t>(rear_cdo + 0x100) == s.stock_wheel, "and its default is restored");
}

void drift_and_gone()
{
    Scene s;
    Looks l = s.make();
    std::string out;
    l.apply(set_json(), &out);
    s.w.set<uintptr_t>(s.cdo_wheel + 0x100, 0x9999);
    Status st = l.restore(&out);
    expect(st.ok() && has(out, "held another value") && s.w.get<uintptr_t>(s.cdo_wheel + 0x100) == s.stock_wheel,
           "a value the game changed under us is reported as drift and still put back to stock: " + out);
    l.apply(set_json(), &out);
    s.w.set<uint32_t>(s.cdo_ui + ue::OBJ_NAME, s.w.name("Reused"));
    uintptr_t other = s.w.cls("Other");
    s.w.set<uintptr_t>(s.cdo_ui + ue::OBJ_CLASS, other);
    st = l.restore(&out);
    expect(has(out, "is gone") && s.w.get<uintptr_t>(s.cdo_wheel + 0x100) == s.stock_wheel,
           "an object the game freed is skipped and reported, the rest restored: " + out);
}

void capability_gate()
{
    CapabilityTable t;
    TableInputs in;
    in.build = "Steam 1.11.0";
    Arm arm;
    arm.capabilities = {"game", "career.looks"};
    const std::string addon = "swofty.f1m-seasons-2021";
    arm.addons.push_back({addon, arm.capabilities});
    in.arm = arm;
    in.row_missing = [](const std::string &row) {
        for (const auto &r : SWOFTY_F1M_SITE_ROWS)
            if (row == r.id)
                return r.pattern ? std::string() : std::string("not found yet");
        return std::string("unknown");
    };
    t.compute(in);
    expect(t.status("career.looks").ok() && t.check_call("career.looks", "set", arm, &addon, nullptr).ok(),
           "career.looks is ok on the shipped rows for an addon that lists it, with no session grant: " +
               text(t.status("career.looks")));
    in.row_missing = [](const std::string &row) { return row == "ue.process_event" ? std::string("x") : std::string(); };
    t.compute(in);
    expect(t.status("career.looks").reason == "ue.process_event",
           "a build where its row does not resolve: unavailable: ue.process_event");
    in.build.clear();
    t.compute(in);
    expect(t.status("career.looks").reason == "build", "an unknown build: unavailable: build");
    in.build = "Steam 1.11.0";
    arm.capabilities = {"game"};
    arm.addons[0].second = {"game"};
    in.arm = arm;
    in.row_missing = [](const std::string &) { return std::string(); };
    t.compute(in);
    expect(!t.status("career.looks").ok() && has(t.status("career.looks").reason, "not armed"),
           "not armed unless an addon lists it");
    const CapabilityDef *d = capability_def("career.looks");
    expect(d && d->session == "-" && std::find(d->rows.begin(), d->rows.end(), "ue.process_event") != d->rows.end() &&
               std::find(d->rows.begin(), d->rows.end(), "race.manager_tick") == d->rows.end() &&
               std::find(d->rows.begin(), d->rows.end(), "career.looks.proven") == d->rows.end(),
           "it needs ue.process_event and no hook row and no proof row");
}

} // namespace

void follow_pauses_trusts_and_holds_after_a_hitch()
{
    GateScene g;
    Scene &s = g.s;
    Looks l = s.make();
    int applied = 0, trusted = 0;
    std::string paused = "a strike";
    l.on_pause([&] { return paused; });
    l.on_applied([&] { applied++; });
    l.on_trusted([&] { trusted++; });
    std::string out;
    std::string j = gated_json();
    j.replace(1, 0, "\"follow\":true,");
    Status st = l.apply(j, &out);
    expect(!st.ok() && st.code == Code::refused && has(st.reason, "paused") && has(st.reason, "a strike") && !l.applied() &&
               s.w.writes == 0 && applied == 0,
           "a paused guard refuses a set and writes nothing: " + text(st));
    st = l.restore(&out);
    expect(st.ok() && trusted == 0, "restore works while paused and has nothing to trust");
    paused.clear();
    st = l.apply(j, &out);
    expect(st.ok() && l.following() && applied == 1 && trusted == 0, "an allowed following set reports the apply once");
    uintptr_t car = s.w.object(s.bp_car, "BP_BaseCar2022_Actor_C_1");
    s.w.set<uint32_t>(car + 0x100, s.w.name("/Game/Cars/DA_CarDataAsset"));
    s.w.set<uint32_t>(car + 0x108, s.w.name("DA_CarDataAsset"));
    l.tick(1000);
    l.hitch(1020);
    l.tick(1100);
    l.tick(1200);
    expect(s.soft(car) != CAR, "no pass runs within the hold after a hitch");
    l.tick(1500);
    l.tick(1600);
    expect(s.soft(car) == CAR, "the passes resume once the hold is over");
    l.tick(1000 + looks::TRUST_MS - 1);
    expect(trusted == 0, "a set is not trusted before TRUST_MS");
    l.tick(1000 + looks::TRUST_MS + 100);
    expect(trusted == 1, "a set that stayed on TRUST_MS is trusted once");
    l.tick(1000 + looks::TRUST_MS * 2);
    expect(trusted == 1, "and only once");
    st = l.restore(&out);
    expect(st.ok() && trusted == 1, "a restore after the trust does not report again");
    st = l.apply(j, &out);
    expect(st.ok() && applied == 2, "the next apply reports again");
    st = l.restore(&out);
    expect(st.ok() && trusted == 2, "a restore that put everything back trusts the set");
}

void follow_never_writes_a_condemned_pointer()
{
    GateScene g;
    Scene &s = g.s;
    Looks l = s.make();
    std::string out;
    std::string j = gated_json();
    j.replace(1, 0, "\"follow\":true,");
    expect(l.apply(j, &out).ok() && s.w.get<uintptr_t>(s.cdo_ctrl + 0x100) == s.a_mat, "a following set applies: " + out);
    for (uint32_t bit : {21u, 28u, 29u}) {
        s.w.item_flags(s.a_mat, 1u << bit);
        uintptr_t reloaded = s.w.cdo(s.controller_bp);
        s.w.set<uintptr_t>(reloaded + 0x100, s.stock_mat);
        s.w.set<uintptr_t>(s.cdo_ctrl + 0x100, s.stock_mat);
        l.tick(1000 + bit * 1000);
        l.tick(1200 + bit * 1000);
        expect(s.w.get<uintptr_t>(reloaded + 0x100) != s.a_mat && s.w.get<uintptr_t>(s.cdo_ctrl + 0x100) != s.a_mat,
               "an asset the collector has condemned (bit " + std::to_string(bit) +
                   ") is written to neither a new class default nor one the game set back");
        s.w.item_flags(s.a_mat, 0);
        l.tick(1400 + bit * 1000);
        expect(s.w.get<uintptr_t>(s.cdo_ctrl + 0x100) == s.a_mat, "and the writes resume once it is sound again");
    }
}

void car_slots_are_logged_once()
{
    Scene s;
    uintptr_t mesh_comp = s.w.cls("SkeletalMeshComponent", s.w.cls("MeshComponent"));
    uintptr_t mesh_cls = s.w.cls("SkeletalMesh");
    uintptr_t slot_struct = s.w.alloc(0xa0);
    s.w.set<uint32_t>(slot_struct + ue::PROP_ELEMENT_SIZE, 24);
    s.w.prop(mesh_comp, "OverrideMaterials", s.w.field_object, 0x100, 16);
    s.w.prop(mesh_comp, "SkeletalMesh", s.w.field_object, 0x110, 8, mesh_cls);
    s.w.prop(mesh_cls, "Materials", s.w.field_object, 0x100, 16, slot_struct);
    s.w.prop(s.bp_car, "Body", s.w.field_object, 0x1c0, 8, mesh_comp);
    uintptr_t mi_cls = s.w.cls("MaterialInstanceConstant");
    uintptr_t placeholder =
        s.w.asset("/Game/Swofty/Seasons/2021/Cars/Shared/MI_Shared2021_Livery", "MI_Shared2021_Livery", mi_cls);
    uintptr_t season = s.w.asset("/Game/Swofty/Seasons/2021/Cars/Ferrari/MI_Ferrari2021_Livery", "MI_Ferrari2021_Livery", mi_cls);
    auto car_with = [&](const std::string &name, uintptr_t set) {
        uintptr_t car = spawn_car(s, name);
        uintptr_t comp = s.w.object(mesh_comp, "Body_" + name, 0, car);
        uintptr_t mesh = s.w.object(mesh_cls, "SK_Shared2021_Body");
        uintptr_t slots = s.w.alloc(48);
        s.w.set<uintptr_t>(slots, placeholder);
        s.w.set<uint32_t>(slots + 8, s.w.name("Team_Livery_Twill"));
        s.w.set<uintptr_t>(mesh + 0x100, slots);
        s.w.set<int32_t>(mesh + 0x108, 1);
        s.w.set<uintptr_t>(comp + 0x110, mesh);
        if (set) {
            uintptr_t over = s.w.alloc(8);
            s.w.set<uintptr_t>(over, set);
            s.w.set<uintptr_t>(comp + 0x100, over);
            s.w.set<int32_t>(comp + 0x108, 1);
        }
        s.w.set<uintptr_t>(car + 0x1c0, comp);
        return car;
    };
    Looks l = s.make();
    std::string out, j = set_json();
    j.replace(1, 0, "\"follow\":true,");
    Logged log;
    l.on_log([&](const std::string &x) { log.lines.push_back(x); });
    expect(l.apply(j, &out).ok(), "a following set applies: " + out);
    uintptr_t good = car_with("Car_Good", season), bad = car_with("Car_Bad", 0);
    l.car_setup(good);
    l.car_setup(bad);
    l.tick(1000);
    expect(log.count("slots: ") == 0, "nothing is logged before the delay: the controller sets the livery after the setup");
    l.tick(1000 + looks::SLOT_DELAY_MS + 100);
    expect(log.count("slots: Car_Good") == 1 && log.count("Team_Livery_Twill set MI_Ferrari2021_Livery") == 1 &&
               log.count("MI_Ferrari2021_Livery (MaterialInstanceConstant) "
                         "/Game/Swofty/Seasons/2021/Cars/Ferrari/MI_Ferrari2021_Livery.MI_Ferrari2021_Livery [season]") == 1,
           "a car with the team livery logs its slot, the material and its season path");
    expect(log.count("slots: Car_Bad") == 1 && log.count("Team_Livery_Twill mesh MI_Shared2021_Livery") == 1 &&
               log.count("[PLACEHOLDER]") == 1,
           "a car that kept the mesh's own material logs the placeholder");
    l.tick(1000 + 3 * looks::SLOT_DELAY_MS);
    expect(log.count("slots: ") == 2, "each car is logged once");
}

const std::string CREW_DA = "/Game/Characters/ModularCharacters/ModularCharactersData/Pitcrew.Pitcrew";
const std::string CREW = "/Game/Characters/Staff/PitCrew/Team/";
const std::string TORSO_F = CREW + "Ferrari/Materials/MI_Pitcrew_Torso_Ferrari.MI_Pitcrew_Torso_Ferrari";
const std::string TORSO_R = CREW + "RedBull/Materials/MI_Pitcrew_Torso_Redbull.MI_Pitcrew_Torso_Redbull";
const std::string LOGO_R = CREW + "RedBull/Materials/MI_Pitcrew_Logo_Redbull.MI_Pitcrew_Logo_Redbull";
const std::string HELMET_F = CREW + "Ferrari/Materials/MI_Pitcrew_Helmet_Ferrari.MI_Pitcrew_Helmet_Ferrari";
const std::string MISSING = CREW + "Ferrari/Materials/MI_Pitcrew_Gone.MI_Pitcrew_Gone";
const std::string MESH = "/Game/Characters/Staff/PitCrew/Meshes/SK_PitCrew_Torso.SK_PitCrew_Torso";
const std::string SEASON = "/Game/Swofty/Seasons/2022/Crew/";
const std::string S_TORSO_F = SEASON + "MI_Crew2022_Ferrari_Torso.MI_Crew2022_Ferrari_Torso";
const std::string S_TORSO_R = SEASON + "MI_Crew2022_RedBull_Torso.MI_Crew2022_RedBull_Torso";
const std::string S_HELMET_F = SEASON + "MI_Crew2022_Ferrari_Helmet.MI_Crew2022_Ferrari_Helmet";
const std::string S_GONE = SEASON + "MI_Crew2022_Ferrari_Gone.MI_Crew2022_Ferrari_Gone";

// The pit crew's item list data asset as the game lays it out (ObjectDump, Steam 1.11.0): partsList is a TMap<part,
// FModularItemList>, each list a TArray<FModularItem>, each item a soft mesh, a TArray<FAlternateMaterial> and a
// TMap<team, FAlternateMaterial> whose materialSlots hold the soft materials, beside a byte map and an enum array that
// hold no soft reference. One FSoftObjectPath property sits on the data asset itself.
struct CrewScene {
    Scene s;
    World &w;
    uintptr_t cls_da = 0, st_slot = 0, st_alt = 0, st_item = 0, st_list = 0, fc_array = 0, fc_name = 0, fc_byte = 0, fc_bool = 0,
              by_team_value = 0, da = 0;
    struct Refs {
        uintptr_t torso_f_map = 0, torso_f_list = 0, torso_r = 0, logo_r = 0, helmet_f = 0, mesh = 0, fallback = 0,
                  body_parts = 0, teams = 0;
    } refs;

    CrewScene() : w(s.w)
    {
        uintptr_t script_struct = w.cls("ScriptStruct");
        fc_array = field_class("ArrayProperty");
        fc_name = field_class("NameProperty");
        fc_byte = field_class("ByteProperty");
        fc_bool = field_class("BoolProperty");
        st_slot = structure(script_struct, "AlternateMaterialSlot", 0x38);
        w.prop(st_slot, "SlotName", fc_name, 0, 8);
        w.prop(st_slot, "Material", w.field_soft, 8, 48);
        st_alt = structure(script_struct, "AlternateMaterial", 0x20);
        w.prop(st_alt, "materialName", w.field_str, 0, 16);
        w.prop(st_alt, "materialSlots", fc_array, 0x10, 16, field(w.field_struct, 0, 0x38, st_slot));
        st_item = structure(script_struct, "ModularItem", 0x108);
        w.prop(st_item, "ItemName", w.field_str, 0, 16);
        w.prop(st_item, "Item", w.field_soft, 0x10, 48);
        w.prop(st_item, "isMale", fc_bool, 0x40, 1);
        w.prop(st_item, "alternateMaterials", fc_array, 0x48, 16, field(w.field_struct, 0, 0x20, st_alt));
        by_team_value = field(w.field_struct, 8, 0x20, st_alt);
        map_prop(st_item, "alternateMaterialsByTeam", 0x58, field(w.field_enum, 0, 1), by_team_value);
        map_prop(st_item, "appropriateBodyParts", 0xa8, field(w.field_enum, 0, 1), field(fc_byte, 1, 1));
        w.prop(st_item, "appropriateTeams", fc_array, 0xf8, 16, field(w.field_enum, 0, 1));
        st_list = structure(script_struct, "ModularItemList", 0x10);
        w.prop(st_list, "Items", fc_array, 0, 16, field(w.field_struct, 0, 0x108, st_item));
        cls_da = w.cls("ModularCharacterItemListDataAsset", w.cls("PrimaryDataAsset"));
        w.prop(cls_da, "CharacterType", w.field_enum, 0x30, 1);
        map_prop(cls_da, "partsList", 0x38, field(w.field_enum, 0, 1), field(w.field_struct, 8, 0x10, st_list));
        w.prop(cls_da, "Fallback", w.field_struct, 0x90, 32, s.soft_struct);
        da = w.asset(CREW_DA, "Pitcrew", cls_da);
        refs = fill(da);
    }
    uintptr_t field_class(const std::string &name)
    {
        uintptr_t f = w.alloc(0x20);
        w.set<uint32_t>(f, w.name(name));
        return f;
    }
    uintptr_t structure(uintptr_t script_struct, const std::string &name, int32_t size)
    {
        uintptr_t st = w.object(script_struct, name);
        w.set<int32_t>(st + ue::STRUCT_PROPS_SIZE, size);
        w.set<int32_t>(st + ue::STRUCT_MIN_ALIGNMENT, 8);
        return st;
    }
    uintptr_t field(uintptr_t fclass, uint32_t offset, uint32_t size, uintptr_t inner = 0)
    {
        uintptr_t f = w.alloc(0xa0);
        w.set<uintptr_t>(f + ue::FIELD_CLASS, fclass);
        w.set<uint32_t>(f + ue::FIELD_NAME, w.name("Inner"));
        w.set<uint32_t>(f + ue::PROP_ELEMENT_SIZE, size);
        w.set<uint32_t>(f + ue::PROP_OFFSET, offset);
        w.set<uintptr_t>(f + ue::PROP_INNER, inner);
        return f;
    }
    void map_prop(uintptr_t owner, const std::string &name, uint32_t offset, uintptr_t key, uintptr_t value)
    {
        uintptr_t f = w.prop(owner, name, w.field_map, offset, ue::MAP_SIZE, key);
        w.set<uintptr_t>(f + ue::PROP_MAP_VALUE, value);
    }
    uintptr_t array(uintptr_t at, int32_t n, uint32_t stride)
    {
        uintptr_t data = n ? w.alloc(static_cast<size_t>(n) * stride) : 0;
        w.set<uintptr_t>(at + ue::TARRAY_DATA, data);
        w.set<int32_t>(at + ue::TARRAY_NUM, n);
        w.set<int32_t>(at + ue::TARRAY_MAX, n);
        return data;
    }
    std::vector<uintptr_t> map(uintptr_t at, const std::vector<uint8_t> &keys, uint32_t stride)
    {
        auto n = static_cast<uint32_t>(keys.size());
        uintptr_t data = n ? w.alloc(static_cast<size_t>(n) * stride) : 0;
        uint32_t bits = 0;
        std::vector<uintptr_t> out;
        for (uint32_t i = 0; i < n; i++) {
            w.set<uint8_t>(data + i * stride, keys[i]);
            bits |= 1u << i;
            out.push_back(data + i * stride);
        }
        w.set<uintptr_t>(at + ue::MAP_DATA, data);
        w.set<int32_t>(at + ue::MAP_NUM, static_cast<int32_t>(n));
        w.set<int32_t>(at + ue::MAP_NUM + 4, static_cast<int32_t>(n));
        w.set<uint32_t>(at + ue::MAP_BITS_INLINE, bits);
        w.set<int32_t>(at + ue::MAP_BITS_NUM, static_cast<int32_t>(n));
        return out;
    }
    void names(uintptr_t at, const std::string &path)
    {
        w.set<uint32_t>(at, w.name(path.substr(0, path.find('.'))));
        w.set<uint32_t>(at + 8, w.name(path.substr(path.find('.') + 1)));
    }
    std::vector<uintptr_t> alt(uintptr_t at, const std::vector<std::string> &materials)
    {
        uintptr_t slots = array(at + 0x10, static_cast<int32_t>(materials.size()), 0x38);
        std::vector<uintptr_t> out;
        for (size_t i = 0; i < materials.size(); i++) {
            w.set<uint32_t>(slots + i * 0x38, w.name("Slot" + std::to_string(i)));
            names(slots + i * 0x38 + 8 + 16, materials[i]);
            out.push_back(slots + i * 0x38 + 8);
        }
        return out;
    }
    Refs fill(uintptr_t at)
    {
        Refs r;
        names(at + 0x90, TORSO_F);
        r.fallback = at + 0x90;
        auto parts = map(at + 0x38, {1, 2}, 0x20);
        uintptr_t torso = array(parts[0] + 8, 2, 0x108), helmet = array(parts[1] + 8, 1, 0x108);
        for (uintptr_t item : {torso, torso + 0x108, helmet})
            names(item + 0x10 + 16, MESH);
        r.mesh = torso + 0x10;
        r.torso_f_list = alt(array(torso + 0x48, 1, 0x20), {TORSO_F})[0];
        auto teams = map(torso + 0x58, {1, 3}, 0x30);
        r.torso_f_map = alt(teams[0] + 8, {TORSO_F})[0];
        auto red = alt(teams[1] + 8, {TORSO_R, LOGO_R});
        r.torso_r = red[0];
        r.logo_r = red[1];
        auto body = map(torso + 0xa8, {1, 2}, 12);
        w.set<uint8_t>(body[0] + 1, 1);
        w.set<uint8_t>(body[1] + 1, 0);
        r.body_parts = body[0];
        r.teams = array(torso + 0xf8, 2, 1);
        w.set<uint8_t>(r.teams, 1);
        w.set<uint8_t>(r.teams + 1, 3);
        r.helmet_f = alt(map(helmet + 0x58, {1}, 0x30)[0] + 8, {HELMET_F})[0];
        w.set<uint64_t>(r.torso_f_map, 0x0000000700001234ull);
        w.set<uint32_t>(r.torso_f_map + 8, 0x55);
        return r;
    }
    std::string text(uintptr_t at, uint32_t names_at = 16)
    {
        return w.text_of(w.get<uint32_t>(at + names_at)) + "." + w.text_of(w.get<uint32_t>(at + names_at + 8));
    }
    bool season(const Refs &r)
    {
        return text(r.torso_f_map) == S_TORSO_F && text(r.torso_f_list) == S_TORSO_F && text(r.torso_r) == S_TORSO_R &&
               text(r.helmet_f) == S_HELMET_F && text(r.fallback, 0) == S_TORSO_F && text(r.logo_r) == LOGO_R &&
               text(r.mesh) == MESH;
    }
    bool stock(const Refs &r)
    {
        return text(r.torso_f_map) == TORSO_F && text(r.torso_f_list) == TORSO_F && text(r.torso_r) == TORSO_R &&
               text(r.helmet_f) == HELMET_F && text(r.fallback, 0) == TORSO_F && text(r.logo_r) == LOGO_R && text(r.mesh) == MESH;
    }
};

std::string crew_write(const std::string &object = CREW_DA)
{
    return "{\"object\":\"" + object + "\",\"soft_paths\":{\"" + TORSO_F + "\":\"" + S_TORSO_F + "\",\"" + TORSO_R + "\":\"" +
           S_TORSO_R + "\",\"" + HELMET_F + "\":\"" + S_HELMET_F + "\",\"" + MISSING + "\":\"" + S_GONE + "\"}}";
}

std::string crew_json(const std::string &writes = crew_write())
{
    return "{\"follow\":true,\"set\":\"2022\",\"writes\":[" + writes + "]}";
}

std::string car_write()
{
    return std::string("{\"class\":\"CarActor\",\"property\":\"CarDataAssetObject\",\"asset\":\"") + CAR + "\"}";
}

void soft_refs_walk_structs_arrays_and_map_values()
{
    CrewScene c;
    Reflection r(c.w, c.w.array_addr(), c.w.pool_addr());
    std::vector<SoftRef> refs;
    expect(r.soft_refs(c.cls_da, c.da, &refs) && refs.size() == 9,
           "the walk finds the 9 soft references of the item list (3 meshes, 5 materials, 1 path): " +
               std::to_string(refs.size()));
    auto at = [&](uintptr_t a, uintptr_t names) {
        return std::any_of(refs.begin(), refs.end(), [&](const SoftRef &x) { return x.at == a && x.names == names; });
    };
    expect(at(c.refs.torso_f_map, c.refs.torso_f_map + 16) && at(c.refs.torso_f_list, c.refs.torso_f_list + 16) &&
               at(c.refs.logo_r, c.refs.logo_r + 16) && at(c.refs.fallback, c.refs.fallback),
           "a map value's, an array element's and a path's references, the names 16 bytes in for a soft pointer only");
    expect(std::none_of(refs.begin(), refs.end(),
                        [&](const SoftRef &x) { return x.at >= c.refs.body_parts && x.at < c.refs.body_parts + 24; }),
           "a map whose values hold no soft reference is not walked");
    c.w.set<uint32_t>(c.by_team_value + ue::PROP_OFFSET, 16);
    refs.clear();
    expect(!Reflection(c.w, c.w.array_addr(), c.w.pool_addr()).soft_refs(c.cls_da, c.da, &refs),
           "a map whose value offset is not the engine's layout for its key and value does not walk");
    c.w.set<uint32_t>(c.by_team_value + ue::PROP_OFFSET, 8);
    c.w.set<int32_t>(c.st_alt + ue::STRUCT_MIN_ALIGNMENT, 3);
    expect(!Reflection(c.w, c.w.array_addr(), c.w.pool_addr()).soft_refs(c.cls_da, c.da, &refs),
           "a struct whose MinAlignment is not a power of two does not walk");
}

void soft_paths_are_found_replaced_and_restored()
{
    CrewScene c;
    Looks l = c.s.make();
    Logged log;
    l.on_log([&](const std::string &x) { log.lines.push_back(x); });
    std::string out;
    uint8_t body[24];
    std::memcpy(body, reinterpret_cast<const void *>(c.refs.body_parts), sizeof body);
    Status st = l.apply(crew_json(), &out);
    expect(st.ok() && l.applied() && has(out, "\"soft_paths\":5"),
           "a soft paths write applies to 5 references: " + text(st) + out);
    expect(c.season(c.refs), "the map value's, the array element's and the path's stock materials name the season ones; the "
                             "logo and the mesh, which the write does not name, stay");
    expect(c.w.get<uint64_t>(c.refs.torso_f_map) == 0 && c.w.get<uint32_t>(c.refs.torso_f_map + 8) == 0,
           "a written soft pointer's weak pointer and tag are cleared, so the game resolves the season path");
    expect(std::memcmp(body, reinterpret_cast<const void *>(c.refs.body_parts), sizeof body) == 0,
           "a map that holds no soft reference is not touched");
    expect(log.count("5 reference(s) to 3 of 4 stock paths get the season paths; not referenced: " + MISSING) == 1,
           "the apply logs what it found and the stock path it did not");
    expect(has(out, "\"object\":\"" + CREW_DA + "\"") && has(out, "3 of 4 stock paths"), "the stock log names it: " + out);
    std::string status = l.status_json();
    expect(has(status, "\"object\":\"" + CREW_DA + "\",\"targets\":5,\"stock\":false"), "status reads it back: " + status);
    c.w.set<uint64_t>(c.refs.torso_f_map, 0x0000000900004321ull);
    st = l.restore(&out);
    expect(st.ok() && !l.applied() && c.stock(c.refs) && has(out, "\"stock\":true") && !has(out, "held another value"),
           "restore puts every stock path back; a weak pointer the game filled is no drift: " + out);
    expect(c.w.get<uint64_t>(c.refs.torso_f_map) == 0x0000000700001234ull && c.w.get<uint32_t>(c.refs.torso_f_map + 8) == 0x55,
           "and the stock weak pointer and tag come back byte for byte");
}

void soft_paths_go_with_the_car_look_and_the_career()
{
    CrewScene c;
    bool career = false;
    std::string out;
    Looks l = c.s.make();
    l.on_career([&] { return career; });
    Status st = l.apply(crew_json(crew_write() + "," + car_write()), &out);
    expect(st.ok() && c.season(c.refs) && c.s.soft(c.s.cdo_car) == CAR,
           "a set with a car write and a soft paths write writes both: " + text(st) + out);
    l.tick(1000);
    career = true;
    l.tick(1100);
    l.tick(1200);
    expect(l.following() && c.season(c.refs), "a follow pass in the career leaves the season paths on");
    career = false;
    for (int64_t at = 1300; at <= 1300 + looks::CAREER_GONE_MS + 100; at += 100)
        l.tick(at);
    expect(!l.following() && !l.applied() && c.stock(c.refs) && c.s.stock(),
           "the career unloaded: the crew's stock paths are back with the car's");
}

// Passes that take 3 ms each run 250 ms apart, and the unload is still seen.
void slow_passes_still_see_the_career_unloaded()
{
    CrewScene c;
    bool career = false;
    std::string out;
    Looks l = c.s.make();
    l.on_career([&] { return career; });
    Looks::pass_clock = +[] {
        static std::chrono::steady_clock::time_point at;
        return at += std::chrono::milliseconds(3);
    };
    expect(l.apply(crew_json(), &out).ok(), "a following soft paths set applies: " + out);
    l.tick(1000);
    career = true;
    l.tick(1300);
    career = false;
    for (int64_t at = 1600; at <= 1600 + looks::CAREER_GONE_MS + looks::FOLLOW_SLOW_MS; at += 100)
        l.tick(at);
    expect(!l.following() && !l.applied() && c.stock(c.refs), "with slow passes the unload is seen and the paths are back");
    Looks::pass_clock = still_clock;
}

void soft_paths_refusals()
{
    CrewScene c;
    Looks l = c.s.make();
    std::string out;
    auto one = [&](const std::string &object, const std::string &pairs) {
        return crew_json("{\"object\":\"" + object + "\",\"soft_paths\":" + pairs + "}");
    };
    std::string pair = "{\"" + TORSO_F + "\":\"" + S_TORSO_F + "\"}";
    expect(l.apply(one("/Script/RaceGame.Default__X", pair), &out).code == Code::refused, "an object outside /Game/ is refused");
    expect(l.apply(one(CREW_DA, "{}"), &out).code == Code::refused, "no soft paths is refused");
    expect(l.apply(one(CREW_DA, "[\"" + TORSO_F + "\"]"), &out).code == Code::refused,
           "soft paths that are not an object are refused");
    expect(l.apply(one(CREW_DA, "{\"" + TORSO_F + "\":\"/Game/Other/MI_X.MI_X\"}"), &out).code == Code::refused,
           "a season path outside /Game/Swofty/Seasons/ is refused");
    expect(l.apply(one(CREW_DA, "{\"/Game/../MI_X.MI_X\":\"" + S_TORSO_F + "\"}"), &out).code == Code::refused,
           "a stock path with .. is refused");
    expect(l.apply(one(CREW_DA, "{\"" + TORSO_F + "\":\"" + SEASON + "MI_X\"}"), &out).code == Code::refused,
           "a season path with no asset name is refused");
    expect(l.apply(crew_json("{\"object\":\"" + CREW_DA + "\",\"class\":\"CarActor\",\"soft_paths\":" + pair + "}"), &out).code ==
               Code::refused,
           "a write with an object and a class is refused");
    std::string many = "{";
    for (size_t i = 0; i <= looks::MAX_SOFT_PATHS; i++)
        many += (i ? "," : "") + std::string("\"/Game/A/MI_") + std::to_string(i) + ".MI_" + std::to_string(i) + "\":\"" +
                S_TORSO_F + "\"";
    expect(l.apply(one(CREW_DA, many + "}"), &out).code == Code::refused, "more than MAX_SOFT_PATHS paths are refused");
    expect(c.stock(c.refs) && !l.applied() && c.w.calls == 0, "refusals touch nothing and call nothing in the game");
    Status st = l.apply(crew_json(crew_write() + "," + car_write()).replace(1, 0, "\"targets\":[\"" + CREW_DA + "\"],"), &out);
    expect(st.ok() && c.season(c.refs) && c.s.soft(c.s.cdo_car) != CAR, "targets names a soft paths write by its object: " + out);
}

void soft_paths_left_out_leave_the_rest()
{
    {
        CrewScene c;
        Looks l = c.s.make();
        Logged log;
        l.on_log([&](const std::string &x) { log.lines.push_back(x); });
        std::string out;
        Status st = l.apply(
            crew_json(crew_write("/Game/Characters/ModularCharacters/ModularCharactersData/Gone.Gone") + "," + car_write()),
            &out);
        expect(st.ok() && c.s.soft(c.s.cdo_car) == CAR && c.stock(c.refs) && has(out, "\"soft_paths\":0") &&
                   log.count("Gone.Gone is left out: the game did not load") == 1,
               "an object that does not load is left out with a note, the car write applies: " + out);
    }
    {
        CrewScene c;
        Looks l = c.s.make();
        Logged log;
        l.on_log([&](const std::string &x) { log.lines.push_back(x); });
        std::string out;
        Status st = l.apply(
            crew_json("{\"object\":\"" + CREW_DA + "\",\"soft_paths\":{\"" + MISSING + "\":\"" + S_GONE + "\"}}," + car_write()),
            &out);
        expect(st.ok() && c.s.soft(c.s.cdo_car) == CAR && c.stock(c.refs) &&
                   log.count("is left out: none of its 1 stock paths is referenced in it") == 1,
               "stock paths the object never references leave the write out (a game update): " + out);
    }
    {
        CrewScene c;
        c.w.set<uint32_t>(c.by_team_value + ue::PROP_OFFSET, 16);
        Looks l = c.s.make();
        Logged log;
        l.on_log([&](const std::string &x) { log.lines.push_back(x); });
        std::string out;
        Status st = l.apply(crew_json(crew_write() + "," + car_write()), &out);
        expect(st.ok() && c.s.soft(c.s.cdo_car) == CAR && c.stock(c.refs) && log.count("does not read as the walk knows it") == 1,
               "a layout the walk does not know writes nothing into the object, the car write applies: " + out);
    }
}

void soft_paths_follow_a_reloaded_object()
{
    CrewScene c;
    Looks l = c.s.make();
    Logged log;
    l.on_log([&](const std::string &x) { log.lines.push_back(x); });
    std::string out;
    expect(l.apply(crew_json(), &out).ok() && c.season(c.refs), "a following soft paths set applies: " + out);
    l.tick(1000);
    expect(log.count("is a copy not seen before") == 0 && c.season(c.refs), "the object it walked is not walked again");
    c.w.free_object(c.da);
    uintptr_t again = c.w.asset(CREW_DA, "Pitcrew", c.cls_da);
    CrewScene::Refs fresh = c.fill(again);
    expect(c.stock(fresh), "the game loaded the item list again, stock");
    l.tick(1100);
    expect(c.season(fresh) && log.count("is a copy not seen before: 5 of its 5 stock soft path(s) get the season paths") == 1,
           "the copy gets the season paths on the next pass");
    expect(log.count("5 soft paths)") == 1, "the pass logs the soft paths it wrote");
    l.tick(1200);
    expect(log.count("is a copy not seen before") == 1, "and is walked once");
    Status st = l.restore(&out);
    expect(st.ok() && c.stock(fresh) && !l.applied(), "restore puts the copy's stock paths back: " + out);
}

void soft_paths_restore_leaves_other_values()
{
    CrewScene c;
    Looks l = c.s.make();
    std::string out;
    l.apply(crew_json(), &out);
    c.names(c.refs.torso_r + 16, "/Game/Other/MI_X.MI_X");
    Status st = l.restore(&out);
    expect(st.ok() && !l.applied() && c.text(c.refs.torso_r) == "/Game/Other/MI_X.MI_X" &&
               c.text(c.refs.torso_f_map) == TORSO_F && c.text(c.refs.helmet_f) == HELMET_F &&
               has(out, "1 soft path(s) held another value and are left as they are"),
           "a reference something else changed is left as it is, the rest is stock: " + out);
}

int main()
{
    // Every pass takes no time, however busy the machine is.
    Looks::pass_clock = still_clock;
    writes_and_restore();
    stock_object_freed();
    same_name_is_not_alive();
    type_checks();
    soft_pointer_weak_part();
    late_class_default();
    probe_reads_only();
    exact_class();
    second_set_restores_first();
    refusals();
    busy_with_a_live_car();
    pending_applies_at_zero();
    pending_expires();
    pending_count_min_tracks();
    restore_clears_pending();
    second_set_replaces_pending();
    menu_return_drops_pending();
    destroyed_cars_do_not_count();
    census_logs_pass_time();
    failed_apply_at_zero_is_failed();
    gate_only_cutscene_cars();
    follow_set();
    follow_set_sliced();
    follow_waits_for_finished_objects();
    follow_restores_with_the_career();
    follow_leaves_live_hard_pointers();
    follow_pauses_trusts_and_holds_after_a_hitch();
    follow_never_writes_a_condemned_pointer();
    gate_refuses_other_cars();
    gate_dying_and_counts();
    gate_default_unchanged_and_refusals();
    gate_session_and_failed_write();
    targets_select_the_writes();
    hard_pointers_are_checked();
    unscanned_holders_get_no_hard_pointer();
    team_materials_are_redirected();
    follow_redirects_a_reloaded_data_asset();
    follow_finds_a_reloaded_class_with_no_target_left();
    follow_clears_dangling_pointers();
    follow_sightings_use_a_fingerprint();
    pointer_checks_are_logged();
    car_slots_are_logged_once();
    setup_hooks_serve_car_writes();
    setup_hooks_keep_the_old_path();
    setup_loads_a_gone_material_again();
    setup_leaves_redirected_materials_to_the_map();
    setup_logs_the_map_state();
    setup_gives_a_rebuilt_map_the_season_paths_again();
    setup_reloads_an_unloaded_stock_asset_nobody_has_loaded();
    relay_reloads_an_unloaded_stock_asset();
    the_first_car_load_after_an_apply_is_traced();
    env_dropstock_gives_the_maps_their_stock_paths_back();
    setup_takes_materials_the_map_does_not();
    moved_maps_are_not_written();
    env_turns_parts_off();
    failures_leave_stock();
    class_loaded_on_demand();
    drift_and_gone();
    capability_gate();
    soft_refs_walk_structs_arrays_and_map_values();
    soft_paths_are_found_replaced_and_restored();
    soft_paths_go_with_the_car_look_and_the_career();
    slow_passes_still_see_the_career_unloaded();
    soft_paths_refusals();
    soft_paths_left_out_leave_the_rest();
    soft_paths_follow_a_reloaded_object();
    soft_paths_restore_leaves_other_values();
    return check::done("f1m looks");
}
